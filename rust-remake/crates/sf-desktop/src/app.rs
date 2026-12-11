//! 視窗、說明畫面、音訊與遊戲執行緒的啟動，桌面與 Android 共用（規格 056 A1）。
//!
//! 宿主程式先找好目錄（[`Options`]），建好事件迴圈後交給 [`launch`]。原版目錄找不到或與清單不符
//! 時只開說明畫面；通過時開音訊、讀設定與 HD 素材，在另一個執行緒跑遊戲，事件迴圈負責視窗、
//! 按鍵、滑鼠與送顯示。

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sf_machine::Halt;
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

use crate::device_pad::DevicePads;
use crate::hd::assets::Assets;
use crate::hd::Hd;
use crate::notice::{self, Line};
use crate::original::{self, Problem};
use crate::pad::{PadCommand, PadInfo, PadLink};
use crate::real_platform::{FrameSlot, RealPlatform};
use crate::screen::{self, Placement};
use crate::settings::Settings;
use crate::router::Pad;
use crate::sound::Sound;
use crate::touch::{Phase, Touch};
use crate::{audio_out, clock, keymap, pad, run, version, Desktop, Input};

/// 事件迴圈的使用者事件。
pub enum UserEvent {
    /// 遊戲執行緒送出了新畫格。
    Frame,
    /// 遊戲執行緒結束。附說明時視窗不關，改顯示說明（原版被 DOS 結束，規格 054）。
    Finished(Option<Vec<Line>>),
}

/// 宿主找好的目錄與選項。
pub struct Options {
    /// 遊戲寫檔（排行榜的 FIGHT.CFG）與 `settings.json` 的目錄，須已存在。
    pub save: PathBuf,
    /// 可放原版資料的目錄，依序；取第一個存在的核對。找不到時全部列在說明畫面上。
    pub original: Vec<PathBuf>,
    /// 找不到原版時，接在目錄清單後的補充說明（例如命令列參數）。
    pub original_hint: Option<String>,
    /// 說明畫面最後一行：怎麼離開。
    pub leave_hint: String,
    /// HD 素材目錄；`None` 時只有原貌。
    pub hd: Option<PathBuf>,
    /// 啟動即開 HD。
    pub hd_on: bool,
    /// 啟動即開練習模式。
    pub training: bool,
    /// SoundFont 檔；`None` 時依 [`audio_out::find_soundfont`] 找。
    pub soundfont: Option<PathBuf>,
    /// 顯示觸控按鈕並叫出軟鍵盤輸入名字（Android，規格 056 A2）。
    pub touch: bool,
    /// 叫出（`true`）或收起（`false`）系統軟鍵盤；`None` 時用 winit 的 `set_ime_allowed`。
    /// Android 要另給：winit 送的是隱式要求，手機橫拿（輸入法全螢幕模式）或有實體鍵盤時輸入法會拒絕。
    pub soft_keyboard: Option<Box<dyn Fn(bool)>>,
    /// 目前連著的手把（輸入裝置編號、名稱），依連上的順序；查不到時回傳原因。有給時不開 gilrs，
    /// 改從 winit 的裝置事件讀手把（Android，規格 056 A3）。
    pub gamepads: Option<Box<dyn Fn() -> Result<Vec<(i32, String)>, String>>>,
    /// 每 20 秒把對戰速度與 HD 合成耗時寫進 stderr（Android，規格 056 A4）。
    pub perf_report: bool,
}

/// 多久重查一次連著的手把。
const PAD_POLL: Duration = Duration::from_millis(500);

/// 裝置事件來的手把（[`Options::gamepads`]）。
struct EventPads {
    pads: DevicePads,
    list: Box<dyn Fn() -> Result<Vec<(i32, String)>, String>>,
    /// 設定面板的改指派命令，與給面板顯示的手把名稱。
    commands: Receiver<PadCommand>,
    info: Arc<Mutex<PadInfo>>,
    /// 下次重查的時刻。
    next: Instant,
    /// 上次重查失敗：同樣的錯誤只印一次。
    failed: bool,
}

/// winit 裝置編號在 Android 上對應的輸入裝置編號。
#[cfg(target_os = "android")]
fn input_device(id: DeviceId) -> i32 {
    use winit::platform::android::DeviceIdExtAndroid;
    id.android_device_id()
}

#[cfg(not(target_os = "android"))]
fn input_device(_: DeviceId) -> i32 {
    0
}

/// [`launch`] 的結果。
pub enum Outcome {
    /// 原版目錄找不到或不符，只開了說明畫面。
    Notice,
    /// 遊戲執行緒的結果；`None` 表示關閉視窗後 3 秒內沒有結束。
    Game(Option<Result<Halt, String>>),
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
    /// 觸控按鈕（[`Options::touch`]）與最後送給遊戲執行緒的狀態。
    touch: Option<Touch>,
    touch_sent: Option<Pad>,
    /// 系統軟鍵盤開著，與叫出、收起的方法（[`Options::soft_keyboard`]）。
    ime: bool,
    soft_keyboard: Option<Box<dyn Fn(bool)>>,
    /// 音訊輸出；切到背景（`suspended`）時停下串流，回前景時恢復（規格 056 A3）。
    audio: Option<audio_out::Output>,
    audio_stopped: bool,
    pads: Option<EventPads>,
}

impl App {
    fn send(&self, i: Input) {
        let _ = self.inputs.send(i);
    }

    /// 重查連著的手把、處理面板的改指派，再送出變了的狀態。
    fn poll_pads(&mut self) {
        let Some(e) = &mut self.pads else { return };
        match (e.list)() {
            Ok(list) => {
                e.pads.set_connected(list);
                e.failed = false;
            }
            Err(err) if !e.failed => {
                eprintln!("查不到連著的手把：{err}");
                e.failed = true;
            }
            Err(_) => {}
        }
        while let Ok(PadCommand::Cycle { player, delta }) = e.commands.try_recv() {
            e.pads.cycle(player, delta);
        }
        if let Ok(mut i) = e.info.lock() {
            i.assigned = e.pads.names();
        }
        e.next = Instant::now() + PAD_POLL;
        self.send_pads();
    }

    fn send_pads(&mut self) {
        let Some(e) = &mut self.pads else { return };
        for (player, state) in e.pads.changes() {
            let _ = self.inputs.send(Input::Pad { player, state });
        }
    }

    /// 切到背景或失焦：手把的放開收不到，全部放開。
    fn release_pads(&mut self) {
        if let Some(e) = &mut self.pads {
            e.pads.release();
        }
        self.send_pads();
    }

    /// 觸控狀態變了才送。
    fn send_touch(&mut self) {
        let Some(t) = &self.touch else { return };
        let pad = t.pad();
        if self.touch_sent != Some(pad) {
            self.touch_sent = Some(pad);
            self.send(Input::Touch(Some(pad)));
        }
    }

    /// 視窗被收回或失焦：手指的放開收不到，全部放開。
    fn release_touch(&mut self) {
        if let Some(t) = &mut self.touch {
            t.reset();
        }
        self.send_touch();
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
            if let Some(t) = self.touch.as_mut().filter(|_| !self.notice) {
                t.resize(size.width, size.height, window.scale_factor() as f32);
                t.draw(&mut buffer, size.width, size.height, s.touch.live);
                if s.touch.text != self.ime {
                    self.ime = s.touch.text;
                    match &self.soft_keyboard {
                        Some(f) => f(self.ime),
                        None => window.set_ime_allowed(self.ime),
                    }
                    eprintln!("軟鍵盤：{}", if self.ime { "叫出（輸入名字）" } else { "收起" });
                }
            }
        }
        let _ = buffer.present();
    }

    fn make_surface(&mut self, window: &Rc<Window>) -> Result<(), String> {
        let surface = Context::new(window.clone()).and_then(|c| Surface::new(&c, window.clone()));
        match surface {
            Ok(s) => {
                self.surface = Some(s);
                self.size = (0, 0);
                Ok(())
            }
            Err(e) => Err(format!("無法建立繪圖面：{e}")),
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        // Android 切回前景時視窗還在，只要重建繪圖面並恢復音訊串流；遊戲維持切走時的暫停。
        if let Some(window) = self.window.clone() {
            if std::mem::take(&mut self.audio_stopped) {
                if let Some(Err(e)) = self.audio.as_ref().map(|a| a.set_running(true)) {
                    eprintln!("{e}");
                }
                eprintln!("回到前景：恢復音訊串流，遊戲維持暫停");
            }
            if self.surface.is_none() {
                if let Err(e) = self.make_surface(&window) {
                    eprintln!("{e}");
                    event_loop.exit();
                    return;
                }
                window.request_redraw();
            }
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
        if let Err(e) = self.make_surface(&window) {
            eprintln!("{e}");
            event_loop.exit();
            return;
        }
        self.window = Some(window);
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        // 只有 Android 等平台會收到：原生視窗被收回，繪圖面跟著丟掉，並照失焦暫停。
        self.surface = None;
        if std::mem::take(&mut self.focused) {
            self.send(Input::FocusLost);
        }
        self.release_touch();
        self.release_pads();
        if let Some(a) = self.audio.as_ref().filter(|_| !self.audio_stopped) {
            if let Err(e) = a.set_running(false) {
                eprintln!("{e}");
            }
            self.audio_stopped = true;
            eprintln!("切到背景：遊戲暫停，音訊串流停止");
        }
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
                self.release_touch();
                self.release_pads();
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
            WindowEvent::Touch(t) if self.touch.is_some() && !self.notice => {
                let phase = match t.phase {
                    TouchPhase::Started => Phase::Start,
                    TouchPhase::Moved => Phase::Move,
                    TouchPhase::Ended | TouchPhase::Cancelled => Phase::End,
                };
                let fronts = self.touch.as_mut().map(|tc| tc.event(t.id, phase, t.location.x as f32, t.location.y as f32)).unwrap_or_default();
                for f in fronts {
                    self.send(Input::Front(f));
                }
                self.send_touch();
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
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

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, device_id: DeviceId, event: DeviceEvent) {
        let Some(e) = self.pads.as_mut().filter(|_| !self.notice) else { return };
        let id = input_device(device_id);
        let unknown = match event {
            DeviceEvent::Motion { axis, value } => e.pads.axis(id, axis, value as f32),
            DeviceEvent::Button { button, state } => e.pads.button(id, button, state == ElementState::Pressed),
            _ => return,
        };
        // 剛連上的手把還不在清單裡：馬上重查，讓它補進空位。
        if unknown {
            self.poll_pads();
        } else {
            self.send_pads();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(e) = &self.pads else { return };
        // 在背景時不查；回前景後第一次就查。
        if self.surface.is_none() {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        }
        if Instant::now() >= e.next {
            self.poll_pads();
        }
        if let Some(e) = &self.pads {
            event_loop.set_control_flow(ControlFlow::WaitUntil(e.next));
        }
    }
}

/// 原版資料找不到或不符時的說明。
fn original_notice(o: &Options, found: Option<&Path>, problems: &[Problem]) -> Vec<Line> {
    let mut lines = vec![Line::Title(format!("快打至尊 {}", version())), Line::Gap];
    match found {
        None => {
            lines.push(Line::Body(format!(
                "找不到原版遊戲資料。本程式不含原版遊戲，需要你自己的《快打至尊》原版檔案（SF.EXE、SF.COM 等 {} 個檔案；jsdos 檔是 ZIP 壓縮檔，先解開）。",
                original::count()
            )));
            lines.push(Line::Gap);
            lines.push(Line::Body("請把這些檔案放進下列任一個 original 資料夾，再重新啟動：".into()));
            lines.extend(o.original.iter().map(|d| Line::Detail(d.display().to_string())));
            if let Some(h) = &o.original_hint {
                lines.push(Line::Gap);
                lines.push(Line::Body(h.clone()));
            }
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
    lines.push(Line::Body(o.leave_hint.clone()));
    lines
}

/// 原版在計分畫面除法溢位、被 DOS 結束時的說明（規格 054）。實機 DOS 印出 Divide overflow 後回到提示符號。
fn divide_overflow_notice(leave: &str) -> Vec<Line> {
    vec![
        Line::Title("Divide overflow".into()),
        Line::Gap,
        Line::Body("原版在單打的計分畫面拆總分時除法溢位，MS-DOS 印出 Divide overflow 並結束了程式。".into()),
        Line::Body("總分超過 655359 時會發生，這是原版的行為，Rust 版照實機 DOS 結束遊戲。".into()),
        Line::Gap,
        Line::Body(leave.into()),
    ]
}

/// 核對原版目錄後啟動遊戲，或只開說明畫面；事件迴圈結束後回傳。
pub fn launch(event_loop: EventLoop<UserEvent>, mut o: Options) -> Outcome {
    let found = o.original.iter().find(|d| d.is_dir()).cloned();
    let problems = found.as_deref().map(original::check).unwrap_or_default();
    let Some(orig) = found.clone().filter(|_| problems.is_empty()) else {
        match &found {
            None => eprintln!("找不到原版目錄，找過：{:?}", o.original),
            Some(d) => eprintln!("原版目錄 {} 有 {} 個檔案不符，例如 {}", d.display(), problems.len(), problems[0]),
        }
        let lines = original_notice(&o, found.as_deref(), &problems);
        let slot = Arc::new(Mutex::new(FrameSlot { frame: notice::frame(&lines), fresh: true, ..FrameSlot::default() }));
        let (tx, _rx) = mpsc::channel();
        let mut app = App {
            window: None,
            surface: None,
            slot,
            inputs: tx,
            size: (0, 0),
            focused: false,
            notice: true,
            touch: None,
            touch_sent: None,
            ime: false,
            soft_keyboard: None,
            audio: None,
            audio_stopped: false,
            pads: None,
        };
        if let Err(e) = event_loop.run_app(&mut app) {
            eprintln!("視窗事件迴圈錯誤：{e}");
        }
        return Outcome::Notice;
    };
    eprintln!("快打至尊 {}；原版目錄 {}（{} 個檔案核對通過）", version(), orig.display(), original::count());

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
        match o.soundfont.clone().or_else(audio_out::find_soundfont) {
            Some(path) => audio_out::load_soundfont(path, out.rate, tx.clone()),
            None => eprintln!("找不到 SoundFont {}，音樂不發聲", audio_out::SOUNDFONT_NAME),
        }
    }
    // DOS 時間從主機時刻起算（UTC；只影響亂數初值與相對等待）。
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let tick_base = clock::ticks_since_midnight(seconds);
    let settings_path = o.save.join("settings.json");
    let (settings, problem) = Settings::load(&settings_path);
    let writable = problem.is_none();
    if let Some(e) = problem {
        eprintln!("設定檔讀不了，改用預設，本次變更不寫回：{e}");
    }
    // HD 素材：讀不了或與原檔不符時照常以原貌執行。
    let hd = o.hd.clone().and_then(|dir| match Assets::load(&dir, &orig) {
        Ok(a) => {
            eprintln!("HD 素材：{}（{} 個姿態、{} 景），F12 切換", dir.display(), a.poses.len(), a.backgrounds.len());
            let mut h = Hd::new(a);
            h.set_enabled(o.hd_on);
            // 畫圖交給合成執行緒，模擬執行緒不等它（規格 058）。
            h.paint_in_thread();
            Some(h)
        }
        Err(e) => {
            eprintln!("HD 素材不可用，只有原貌：{} {e}", dir.display());
            None
        }
    });
    let (pads, event_pads) = match o.gamepads.take() {
        Some(list) => {
            let info = Arc::new(Mutex::new(PadInfo::default()));
            let (commands, rx) = mpsc::channel();
            let e = EventPads { pads: DevicePads::default(), list, commands: rx, info: info.clone(), next: Instant::now(), failed: false };
            (PadLink { info, commands }, Some(e))
        }
        None => (pad::spawn(tx.clone()), None),
    };
    let stop_sound = sounds.clone();
    let save = o.save.clone();
    let training = o.training;
    let touch = o.touch;
    let perf_report = o.perf_report;
    let leave = o.leave_hint.clone();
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
        desktop.touch_ui = touch;
        desktop.hd = hd;
        desktop.perf_report = perf_report;
        let result = run(&orig, &save, &mut desktop);
        let notice = match &result {
            Ok(Halt::Exit(msg)) if msg == sf_machine::dos::DIVIDE_OVERFLOW => {
                // 實機 DOS 不關 driver；桌面版在程式結束時靜音。
                if let Some(tx) = &stop_sound {
                    let _ = tx.send(Sound::Shutdown);
                }
                Some(divide_overflow_notice(&leave))
            }
            _ => None,
        };
        let _ = done_tx.send(result);
        let _ = finished.send_event(UserEvent::Finished(notice));
    });

    let mut app = App {
        window: None,
        surface: None,
        slot,
        inputs: tx,
        size: (0, 0),
        focused: false,
        notice: false,
        touch: touch.then(Touch::default),
        touch_sent: None,
        ime: false,
        soft_keyboard: o.soft_keyboard.take(),
        audio,
        audio_stopped: false,
        pads: event_pads,
    };
    // 觸控一開始就是中立，第一次按下就生效。
    app.send_touch();
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("視窗事件迴圈錯誤：{e}");
    }
    app.send(Input::Quit);
    let audio = app.audio.take();
    drop(app);
    let result = done_rx.recv_timeout(Duration::from_secs(3)).ok();
    if let Some(a) = audio {
        if !a.close(Duration::from_secs(2)) {
            eprintln!("音訊裝置沒有在 2 秒內關閉，直接結束");
        }
    }
    Outcome::Game(result)
}
