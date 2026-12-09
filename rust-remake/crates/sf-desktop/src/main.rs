#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! 《快打至尊》Rust 重寫版的桌面程式（原貌，可切換 HD）。
//!
//! 用法：`sf-desktop [--training] [--hd=HD 素材目錄] [--hd-on] [原版目錄] [存檔目錄]`，
//! `sf-desktop --version` 印出版號。
//!
//! - 原版目錄：玩家自備、含 `SF.EXE` 等原檔的目錄，只讀。省略時依序找環境變數 `SF_ORIG`、
//!   執行檔旁（macOS `.app` 另找 `Contents/Resources`）的 `original/`、存檔目錄的 `original/`。
//!   啟動前以 125 個檔案的清單核對（[`sf_desktop::original`]）；找不到或不符時在視窗中說明，不啟動遊戲。
//! - 存檔目錄：遊戲寫回的檔案（排行榜的 FIGHT.CFG）放這裡。省略時用作業系統的使用者資料目錄。
//!
//! - 存檔目錄的 `settings.json` 是兩名玩家的鍵盤綁定與快捷（與 Go 版同格式），讀不了時用預設。
//! - 對戰中 Esc 或手把 Start 暫停，再按一次繼續；視窗失焦也暫停。F11 切換全螢幕。關閉視窗即結束。
//! - F9 或 `--training` 開練習模式：雙方鎖滿血、停止倒數、電腦中立，下一個可操作回合生效。
//! - F10 開關設定面板：手把指派、各角色四格快捷與兩人鍵盤重綁，變更立即存進 `settings.json`。
//! - HD 素材目錄（Go 版同一套 `assets/hd`）：`--hd=目錄`、環境變數 `SF_HD`、執行檔旁（macOS
//!   `.app` 另找 `Contents/Resources`）的 `assets/hd`。
//!   素材與原檔核對通過才可用；預設原貌，F12 或 `--hd-on` 開 HD（規格 053 E）。

use std::path::PathBuf;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sf_desktop::hd::assets::Assets;
use sf_desktop::hd::Hd;
use sf_desktop::notice::{self, Line};
use sf_desktop::original::{self, Problem};
use sf_desktop::real_platform::{FrameSlot, RealPlatform};
use sf_desktop::screen::{self, Placement};
use sf_desktop::settings::Settings;
use sf_desktop::sound::Sound;
use sf_desktop::{audio_out, clock, keymap, pad, resource_dirs, run, version, Desktop, Input};
use sf_machine::Halt;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

enum UserEvent {
    /// 遊戲執行緒送出了新畫格。
    Frame,
    /// 遊戲執行緒結束。附說明時視窗不關，改顯示說明（原版被 DOS 結束，規格 054）。
    Finished(Option<Vec<Line>>),
}

struct App {
    window: Option<Rc<Window>>,
    surface: Option<Surface<Rc<Window>, Rc<Window>>>,
    slot: Arc<Mutex<FrameSlot>>,
    inputs: Sender<Input>,
    size: (u32, u32),
    /// 視窗取得過焦點。之前的失焦（例如視窗剛建立、還沒被選取）不算，不暫停。
    focused: bool,
    /// 只顯示說明畫面（[`notice`]），沒有遊戲執行緒；Esc 或 Enter 離開。
    notice: bool,
}

impl App {
    fn send(&self, i: Input) {
        let _ = self.inputs.send(i);
    }

    fn redraw(&mut self) {
        let (Some(window), Some(surface)) = (self.window.as_ref(), self.surface.as_mut()) else { return };
        let size = window.inner_size();
        let (Some(w), Some(h)) = (std::num::NonZeroU32::new(size.width), std::num::NonZeroU32::new(size.height)) else {
            return;
        };
        if (size.width, size.height) != self.size {
            if surface.resize(w, h).is_err() {
                return;
            }
            self.size = (size.width, size.height);
        }
        let Ok(mut buffer) = surface.buffer_mut() else { return };
        {
            let mut s = self.slot.lock().unwrap();
            let p = Placement::fit(size.width, size.height);
            s.picture = (p.w, p.h);
            screen::blit(&s.frame, &mut buffer, size.width, size.height);
            s.fresh = false;
            if let Some(t) = s.title.take() {
                window.set_title(&t);
            }
        }
        let _ = buffer.present();
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(format!("快打至尊 {}", version()))
            .with_inner_size(LogicalSize::new(960.0, 720.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("無法建立視窗：{e}");
                event_loop.exit();
                return;
            }
        };
        // 遊戲自己畫游標。
        window.set_cursor_visible(self.notice);
        let surface = Context::new(window.clone()).and_then(|c| Surface::new(&c, window.clone()));
        match surface {
            Ok(s) => self.surface = Some(s),
            Err(e) => {
                eprintln!("無法建立繪圖面：{e}");
                event_loop.exit();
                return;
            }
        }
        self.window = Some(window);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Frame => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            UserEvent::Finished(None) => event_loop.exit(),
            UserEvent::Finished(Some(lines)) => {
                {
                    let mut s = self.slot.lock().unwrap();
                    s.frame = notice::frame(&lines);
                    s.fresh = true;
                }
                self.notice = true;
                if let Some(w) = &self.window {
                    w.set_cursor_visible(true);
                    w.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.send(Input::Quit);
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::Resized(_) => {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) => {
                if std::mem::take(&mut self.focused) {
                    self.send(Input::FocusLost);
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                // 失焦時的合成事件不送：失焦由 FocusLost 放開全部按鍵。自動重複由宿主依鍵盤規格產生。
                if is_synthetic || event.repeat {
                    return;
                }
                let PhysicalKey::Code(code) = event.physical_key else { return };
                let down = event.state == ElementState::Pressed;
                if self.notice {
                    if down && matches!(code, KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter) {
                        event_loop.exit();
                    }
                    return;
                }
                if code == KeyCode::F11 {
                    if down {
                        if let Some(w) = &self.window {
                            let full = w.fullscreen().is_some();
                            w.set_fullscreen(if full { None } else { Some(Fullscreen::Borderless(None)) });
                        }
                    }
                    return;
                }
                if let Some(scan) = keymap::scan(code) {
                    self.send(if down { Input::KeyDown(scan) } else { Input::KeyUp(scan) });
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = Placement::fit(self.size.0.max(1), self.size.1.max(1));
                let (x, y) = p.to_frame(position.x, position.y);
                self.send(Input::MouseMove { x, y });
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let n = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    _ => return,
                };
                self.send(Input::MouseButton { button: n, down: state == ElementState::Pressed });
            }
            _ => {}
        }
    }
}

/// 原版目錄：第一個參數、環境變數 `SF_ORIG`、附帶檔案目錄的 `original/`、存檔目錄的
/// `original/`，取第一個存在的目錄。另回傳找過的位置，找不到時寫在說明畫面上。
fn original_dir(arg: Option<String>, save: &std::path::Path) -> (Option<PathBuf>, Vec<PathBuf>) {
    let given = arg.map(PathBuf::from).or_else(|| std::env::var_os("SF_ORIG").map(PathBuf::from));
    let tried: Vec<PathBuf> = match given {
        Some(d) => vec![d],
        None => resource_dirs().into_iter().map(|d| d.join("original")).chain([save.join("original")]).collect(),
    };
    (tried.iter().find(|d| d.is_dir()).cloned(), tried)
}

/// HD 素材目錄：`--hd=目錄`、環境變數 `SF_HD`、附帶檔案目錄的 `assets/hd`，依序取第一個。
fn hd_dir(arg: Option<PathBuf>) -> Option<PathBuf> {
    if arg.is_some() {
        return arg;
    }
    if let Some(a) = std::env::var_os("SF_HD") {
        return Some(PathBuf::from(a));
    }
    resource_dirs().into_iter().map(|d| d.join("assets/hd")).find(|d| d.is_dir())
}

/// 原版資料找不到或不符時的說明。
fn original_notice(found: Option<&std::path::Path>, tried: &[PathBuf], problems: &[Problem]) -> Vec<Line> {
    let mut lines = vec![Line::Title(format!("快打至尊 {}", version())), Line::Gap];
    match found {
        None => {
            lines.push(Line::Body(format!(
                "找不到原版遊戲資料。本程式不含原版遊戲，需要你自己的《快打至尊》原版檔案（SF.EXE、SF.COM 等 {} 個檔案；jsdos 檔是 ZIP 壓縮檔，先解開）。",
                original::count()
            )));
            lines.push(Line::Gap);
            lines.push(Line::Body("請把這些檔案放進下列任一個 original 資料夾，再重新啟動：".into()));
            lines.extend(tried.iter().map(|d| Line::Detail(d.display().to_string())));
            lines.push(Line::Gap);
            lines.push(Line::Body("也可以在命令列以第一個參數指定原版目錄。".into()));
        }
        Some(dir) => {
            lines.push(Line::Body(format!("{} 中的原版資料與已驗證的版本不同，無法啟動。", dir.display())));
            lines.push(Line::Body(format!(
                "本程式只接受已驗證的《快打至尊》原版（{} 個檔案逐檔核對大小與 SHA-256）。請改用完整、未修改的原版檔案。",
                original::count()
            )));
            lines.push(Line::Gap);
            const SHOWN: usize = 8;
            lines.extend(problems.iter().take(SHOWN).map(|p| Line::Detail(p.to_string())));
            if problems.len() > SHOWN {
                lines.push(Line::Detail(format!("另有 {} 個檔案不符", problems.len() - SHOWN)));
            }
        }
    }
    lines.push(Line::Gap);
    lines.push(Line::Body("按 Esc 或關閉視窗離開。".into()));
    lines
}

/// 只開說明畫面，關閉後結束。
fn show_notice(lines: Vec<Line>) -> ExitCode {
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法啟動視窗系統：{e}");
            return ExitCode::from(2);
        }
    };
    let slot = Arc::new(Mutex::new(FrameSlot { frame: notice::frame(&lines), fresh: true, ..FrameSlot::default() }));
    let (tx, _rx) = mpsc::channel();
    let mut app = App { window: None, surface: None, slot, inputs: tx, size: (0, 0), focused: false, notice: true };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("視窗事件迴圈錯誤：{e}");
    }
    ExitCode::from(2)
}

/// 原版在計分畫面除法溢位、被 DOS 結束時的說明（規格 054）。實機 DOS 印出 Divide overflow 後回到提示符號。
fn divide_overflow_notice() -> Vec<Line> {
    vec![
        Line::Title("Divide overflow".into()),
        Line::Gap,
        Line::Body("原版在單打的計分畫面拆總分時除法溢位，MS-DOS 印出 Divide overflow 並結束了程式。".into()),
        Line::Body("總分超過 655359 時會發生，這是原版的行為，Rust 版照實機 DOS 結束遊戲。".into()),
        Line::Gap,
        Line::Body("按 Esc 或關閉視窗離開。".into()),
    ]
}

/// 作業系統的使用者資料目錄下的 `superfighter-rust`。
fn save_dir(arg: Option<String>) -> Option<PathBuf> {
    if let Some(a) = arg {
        return Some(PathBuf::from(a));
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(x)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".local/share")
    };
    Some(base.join("superfighter-rust"))
}

fn main() -> ExitCode {
    let (flags, rest): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    if flags.iter().any(|a| a == "--version") {
        println!("{}", version());
        return ExitCode::SUCCESS;
    }
    let training = flags.iter().any(|a| a == "--training");
    let hd_on = flags.iter().any(|a| a == "--hd-on");
    let hd_arg = flags.iter().find_map(|a| a.strip_prefix("--hd=")).map(PathBuf::from);
    if let Some(bad) = flags.iter().find(|a| *a != "--training" && *a != "--hd-on" && !a.starts_with("--hd=")) {
        eprintln!("不認得的選項：{bad}");
        return ExitCode::from(2);
    }
    let mut args = rest.into_iter();
    let orig_arg = args.next();
    let Some(save) = save_dir(args.next()) else {
        eprintln!("找不到使用者資料目錄：請以第二個參數指定存檔目錄");
        return ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(&save) {
        eprintln!("無法建立存檔目錄 {}：{e}", save.display());
        return ExitCode::from(2);
    }
    let (found, tried) = original_dir(orig_arg, &save);
    let problems = found.as_deref().map(original::check).unwrap_or_default();
    let Some(orig) = found.filter(|_| problems.is_empty()) else {
        let lines = original_notice(tried.iter().find(|d| d.is_dir()).map(|d| d.as_path()), &tried, &problems);
        match tried.iter().find(|d| d.is_dir()) {
            None => eprintln!("找不到原版目錄，找過：{tried:?}"),
            Some(d) => eprintln!("原版目錄 {} 有 {} 個檔案不符，例如 {}", d.display(), problems.len(), problems[0]),
        }
        return show_notice(lines);
    };
    eprintln!("快打至尊 {}；原版目錄 {}（{} 個檔案核對通過）", version(), orig.display(), original::count());

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法啟動視窗系統：{e}");
            return ExitCode::from(1);
        }
    };
    let (tx, rx) = mpsc::channel();
    let slot = Arc::new(Mutex::new(FrameSlot::default()));
    let (done_tx, done_rx) = mpsc::channel();
    let notify = event_loop.create_proxy();
    let finished = event_loop.create_proxy();
    let game_slot = slot.clone();
    // 音訊：開不了裝置或找不到 SoundFont 時照常執行，只是沒有聲音或沒有音樂。
    let (audio, sounds) = match audio_out::open() {
        Ok((out, tx)) => (Some(out), Some(tx)),
        Err(e) => {
            eprintln!("沒有聲音：{e}");
            (None, None)
        }
    };
    if let (Some(out), Some(tx)) = (&audio, &sounds) {
        match audio_out::find_soundfont() {
            Some(path) => audio_out::load_soundfont(path, out.rate, tx.clone()),
            None => eprintln!("找不到 SoundFont {}，音樂不發聲", audio_out::SOUNDFONT_NAME),
        }
    }
    // DOS 時間從主機時刻起算（UTC；只影響亂數初值與相對等待）。
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let tick_base = clock::ticks_since_midnight(seconds);
    let settings_path = save.join("settings.json");
    let (settings, problem) = Settings::load(&settings_path);
    let writable = problem.is_none();
    if let Some(e) = problem {
        eprintln!("設定檔讀不了，改用預設，本次變更不寫回：{e}");
    }
    // HD 素材：讀不了或與原檔不符時照常以原貌執行。
    let hd = hd_dir(hd_arg).and_then(|dir| match Assets::load(&dir, &orig) {
        Ok(a) => {
            eprintln!("HD 素材：{}（{} 個姿態、{} 景），F12 切換", dir.display(), a.poses.len(), a.backgrounds.len());
            let mut h = Hd::new(a);
            h.set_enabled(hd_on);
            Some(h)
        }
        Err(e) => {
            eprintln!("HD 素材不可用，只有原貌：{} {e}", dir.display());
            None
        }
    });
    let pads = pad::spawn(tx.clone());
    let stop_sound = sounds.clone();
    std::thread::spawn(move || {
        let notify = Box::new(move || {
            let _ = notify.send_event(UserEvent::Frame);
        });
        let platform = RealPlatform::new(rx, game_slot, notify, sounds);
        let mut desktop = Desktop::new(platform, tick_base);
        desktop.router.set_settings(settings);
        desktop.set_settings_file(settings_path, writable);
        desktop.pads = Some(pads);
        desktop.set_training(training);
        desktop.hd = hd;
        let result = run(&orig, &save, &mut desktop);
        let notice = match &result {
            Ok(Halt::Exit(msg)) if msg == sf_machine::dos::DIVIDE_OVERFLOW => {
                // 實機 DOS 不關 driver；桌面版在程式結束時靜音。
                if let Some(tx) = &stop_sound {
                    let _ = tx.send(Sound::Shutdown);
                }
                Some(divide_overflow_notice())
            }
            _ => None,
        };
        let _ = done_tx.send(result);
        let _ = finished.send_event(UserEvent::Finished(notice));
    });

    let mut app = App { window: None, surface: None, slot, inputs: tx, size: (0, 0), focused: false, notice: false };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("視窗事件迴圈錯誤：{e}");
    }
    app.send(Input::Quit);
    drop(app);
    let code = match done_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(Halt::Exit(msg))) => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            ExitCode::SUCCESS
        }
        Ok(Ok(Halt::Quit)) => ExitCode::SUCCESS,
        Ok(Ok(h)) => {
            eprintln!("遊戲停止：{h:?}");
            ExitCode::from(1)
        }
        Ok(Err(e)) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
        Err(_) => {
            eprintln!("遊戲執行緒沒有在 3 秒內結束");
            ExitCode::from(1)
        }
    };
    if let Some(a) = audio {
        if !a.close(Duration::from_secs(2)) {
            eprintln!("音訊裝置沒有在 2 秒內關閉，直接結束");
        }
    }
    code
}
