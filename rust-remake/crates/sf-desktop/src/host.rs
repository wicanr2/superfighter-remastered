//! 桌面 Host：依真實時間推進 BIOS tick 與垂直回掃，把鍵盤、滑鼠輸入交給遊戲，在回掃時送出畫面。
//!
//! 時間與輸入來自 [`Platform`]。視窗程式以實際時鐘與作業系統事件實作；測試以虛擬時鐘與
//! 預定輸入實作，結果可重現。
//!
//! - 同步點依 [`crate::sites`] 的分類等待。原版的計算時間在 Rust 版近乎 0，所以畫面與
//!   速度由這些等待決定（規格 051「速度模型」）。
//! - 掃描碼在同步點交給遊戲：INT 9 是遊戲的 1524Ch 時由它處理，是 BIOS 時放進本模組的
//!   BIOS 鍵盤緩衝。INT 9 是 BIOS 時，讀取時到達的鍵直接進緩衝，因為 BIOS 中斷隨時會跑。
//! - 滑鼠位置隨時更新；回呼事件在同步點交付。
//! - 遊戲連續讀取多次而不經過同步點時是在忙碌輪詢（例如排行榜等 30 秒），
//!   每次讀取讓出 1 ms。
//! - 音效請求在呼叫當下從記憶體取出曲子與 PCM，交給 [`Platform::sound`]（[`crate::sound`]）。
//!   遊戲讀到的裝置偵測結果仍是「沒有裝置」，與對拍環境相同，遊戲不等 PCM 播完。

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use sf_machine::{AudioRequest, DrawEvent, Event, Flow, Halt, Host, Machine, ReadKind, TrainingState, DATA_SEG};

use crate::bios_kbd::BiosKeyboard;
use crate::clock;
use crate::hd::screens::{thumb_at, Screen};
use crate::hd::Hd;
use sf_game::ds::{MOUSE_BUTTONS, SELECT_BOXES, SELECT_CURSOR, TOP_MODE};
use crate::keyboard::{Keyboard, Scan};
use crate::mouse::MouseState;
use crate::pad::{PadCommand, PadLink};
use crate::panel::{Effect, Panel};
use crate::router::{Pad, Router, View};
use crate::screen::{self, Frame};
use crate::settings::Settings;
use crate::sites::{self, Wait};
use crate::sound::{self, Pcm, Song, Sound};
use crate::text::{self, Overlay};

/// 宿主收到的輸入。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    KeyDown(Scan),
    KeyUp(Scan),
    /// 畫面像素座標，0–319、0–199。
    MouseMove { x: u16, y: u16 },
    /// 0 左鍵、1 右鍵。
    MouseButton { button: u8, down: bool },
    /// 指派給 `player`（0、1）的手把狀態；`None` 是斷線或取消指派。
    Pad { player: u8, state: Option<Pad> },
    /// 觸控按鈕換成的狀態，操作第 1 人（規格 056 A2）；`None` 是觸控關閉。
    Touch(Option<Pad>),
    /// 觸控層要前端做的事。
    Front(Front),
    /// 視窗失去焦點：放開所有按住的鍵與滑鼠鍵，並暫停（Go 版相同）。
    FocusLost,
    /// 關閉視窗。
    Quit,
}

/// 觸控層的前端動作（規格 056 A2），不經過按鍵。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Front {
    /// 暫停鈕：面板開著時關面板，否則切換暫停（同手把 Start）。
    Pause,
    /// 觸控選單打開（真）時暫停，關上（假）時回到打開前的狀態。
    Menu(bool),
    /// 切換練習模式（同 F9）。
    Training,
    /// 切換原貌／HD（同 F12）。
    Hd,
    /// 開關設定面板（同 F10）。
    Panel,
}

/// 給觸控層的遊戲狀態，改變時交給 [`Platform::touch_hint`]。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchHint {
    /// 觸控按鈕有作用：雙打的對戰中不採用觸控（[`Router::touch`]）。
    pub live: bool,
    /// 正在排行榜輸入名字（同步點 1774Bh），要叫出系統軟鍵盤。
    pub text: bool,
}

impl Default for TouchHint {
    fn default() -> Self {
        TouchHint { live: true, text: false }
    }
}

/// 時間、輸入與畫面輸出。
pub trait Platform {
    /// 從宿主啟動起的微秒數。
    fn now(&mut self) -> u64;
    /// 等到 `until`（微秒）或有輸入送達為止，回傳送達的輸入。`until` 不晚於現在時只取已到的輸入。
    fn wait(&mut self, until: u64) -> Vec<Input>;
    /// 送出一個畫格。
    fn present(&mut self, frame: &Frame);
    /// 交給音訊輸出。沒有音訊輸出時不做事。
    fn sound(&mut self, _s: Sound) {}
    /// 前端狀態文字（暫停、練習），視窗程式放在標題列。
    fn status(&mut self, _text: &str) {}
    /// 畫格在視窗中的大小（[`crate::screen::Placement::fit`]），HD 依此合成。
    fn picture_size(&mut self) -> (u32, u32) {
        (1280, 960)
    }
    /// 觸控層要知道的遊戲狀態改變了。
    fn touch_hint(&mut self, _hint: TouchHint) {}
}

/// 音效請求的統計。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SoundStats {
    pub music: u64,
    pub samples: u64,
    /// 表頭不是 `Compact PCM File` 的 PCM 請求（仍照 driver 播放）。
    pub untagged: u64,
    /// 讀不出曲子或 PCM 的請求與原因。
    pub rejected: Vec<String>,
}

/// 垂直回掃脈衝長度：2 掃描線（800 點 ÷ 25.175 MHz × 2）。
const RETRACE_PULSE: u64 = 64;
/// 連續讀取超過這個次數而不經過同步點，就視為忙碌輪詢。
const SPIN_READS: u32 = 256;
/// 忙碌輪詢每次讓出的時間（微秒）。
const SPIN_YIELD: u64 = 1_000;

/// 同步點的經過次數與第一次、最後一次的時刻（微秒）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SiteStat {
    pub count: u64,
    pub first: u64,
    pub last: u64,
}

pub struct Desktop<P: Platform> {
    pub platform: P,
    waits: HashMap<u32, Wait>,
    bios: BiosKeyboard,
    keys: Keyboard,
    mouse: MouseState,
    /// 下一個同步點要交給遊戲的事件，依到達順序。
    pending: Vec<Event>,
    /// 宿主啟動時的 BIOS tick 計數（從午夜起）。
    tick_base: u64,
    frame: Frame,
    /// 最後送出畫面的回掃序號。
    presented: Option<u64>,
    reads_since_sync: u32,
    quit: bool,
    pub stats: BTreeMap<u32, SiteStat>,
    /// 要逐次記下時刻的同步點與記錄。
    pub watch: Option<u32>,
    pub watched: Vec<u64>,
    pub frames: u64,
    pub sounds: SoundStats,
    /// 鍵盤綁定、手把與快捷（規格 053 B）。
    pub router: Router,
    /// 前端暫停：遊戲停在同步點，BIOS tick 與回掃的時間也停住。
    paused: bool,
    /// 暫停開始的平台時刻，與累計暫停的時間（微秒）。遊戲看到的時間是平台時間減去累計。
    pause_started: u64,
    paused_total: u64,
    /// 這次 Esc 由前端處理，放開也不送給遊戲。
    esc_frontend: bool,
    /// 練習模式：前端的開關，與遊戲最後回報的狀態（規格 053 C）。
    training_want: bool,
    pub training: TrainingState,
    status: String,
    /// F10 設定面板（規格 053 A）。開著時前端暫停，按鍵只給面板。
    pub panel: Panel,
    /// 開面板前是否已暫停；關面板時回到原狀。
    paused_before_panel: bool,
    /// 觸控選單開著：值是開選單前是否已暫停。
    paused_before_menu: Option<bool>,
    /// 最後交給觸控層的狀態。
    touch_hint: TouchHint,
    /// 有觸控按鈕（Android）：暫停畫面改提示暫停鈕。
    pub touch_ui: bool,
    /// settings.json 的位置與可否寫回（讀檔失敗時本次變更只留在記憶體，Go 版相同）。
    settings_file: Option<(PathBuf, bool)>,
    /// 手把執行緒；沒有時面板顯示未指派。
    pub pads: Option<PadLink>,
    /// 提示文字與到期的平台時刻。
    notice: Option<(String, u64)>,
    /// 目前的疊加層與畫它時的內容。
    overlay: Option<Arc<Overlay>>,
    overlay_ui: Option<Ui>,
    /// HD 呈現（規格 053 E）；沒有素材時為 None。F12 切換原貌／HD。
    pub hd: Option<Hd>,
    /// 定時把對戰速度與 HD 合成耗時寫進 stderr（Android，規格 056 A4）。
    pub perf_report: bool,
    /// 上次寫紀錄的時刻、當時的對戰格數與 HD 統計。
    perf_last: Option<(std::time::Instant, u64, crate::hd::Stats, crate::hd::Stats, u64)>,
    /// 進入對戰迴圈每格開頭（15D9Fh）的次數。
    battle_frames: u64,
    /// 暫停中要重新掃描（切換了原貌／HD）。
    rescan: bool,
    /// 玩家的指標（原版畫面座標）。
    pointer: Option<(u16, u16)>,
    /// 最後送出的畫格是 HD 選角：原版收到的指標位置要換算（[`Self::original_pointer`]）。
    hd_selection: bool,
    /// 點了魔王縮圖後要選的角色（[`Self::select_step`]）。
    select_target: Option<u16>,
}

/// 疊加層的內容；相同就不重畫。
#[derive(Clone, PartialEq)]
enum Ui {
    None,
    Paused { notice: Option<String> },
    Panel { panel: Panel, settings: Settings, pads: [Option<String>; 2], notice: Option<String> },
}

/// 提示顯示的時間（微秒）。
const NOTICE_TIME: u64 = 3_000_000;

/// Esc：前端暫停中按下就繼續；玩家操作的對戰中按下就暫停；其他時候交給原版（選角離開、設定選單）。
const ESC: Scan = Scan::new(0x01);
/// F10：開關設定面板。
const F10: Scan = Scan::new(0x44);
/// 前端保留、不送給遊戲的鍵：F9（練習）、F10（設定）、F12（原貌／HD）。F11 由視窗程式處理。
const RESERVED: [Scan; 3] = [Scan::new(0x43), Scan::new(0x44), Scan::new(0x58)];
/// F12：切換原貌／HD（Go 版 F12 是研究用擷取，本版沒有擷取）。
const F12: Scan = Scan::new(0x58);
/// F9：切換練習模式。
const F9: Scan = Scan::new(0x43);
/// 111D6h：選角讀 BIOS 鍵盤緩衝（點魔王縮圖後在這裡送鍵）。
const SELECT_KEYS: u32 = 0x111D6;
/// 15D9Fh：對戰每格一次的同步點，快捷在這裡推進。
const BATTLE_FRAME: u32 = 0x15D9F;
/// 排行榜輸入名字的迴圈（hiscore::enter_name），每讀一次鍵經過一次。
const NAME_ENTRY: u32 = 0x1774B;

impl<P: Platform> Desktop<P> {
    /// `tick_base` 是啟動時從午夜起的 BIOS tick 數（[`clock::ticks_since_midnight`]）。
    pub fn new(platform: P, tick_base: u64) -> Self {
        Desktop {
            platform,
            waits: sites::table(),
            bios: BiosKeyboard::new(),
            keys: Keyboard::default(),
            mouse: MouseState::default(),
            pending: Vec::new(),
            tick_base,
            frame: Frame::default(),
            presented: None,
            reads_since_sync: 0,
            quit: false,
            stats: BTreeMap::new(),
            watch: None,
            watched: Vec::new(),
            frames: 0,
            sounds: SoundStats::default(),
            router: Router::new(Settings::default()),
            paused: false,
            pause_started: 0,
            paused_total: 0,
            esc_frontend: false,
            training_want: false,
            training: TrainingState::default(),
            status: String::new(),
            panel: Panel::default(),
            paused_before_panel: false,
            paused_before_menu: None,
            touch_hint: TouchHint::default(),
            touch_ui: false,
            settings_file: None,
            pads: None,
            notice: None,
            overlay: None,
            overlay_ui: None,
            hd: None,
            perf_report: false,
            perf_last: None,
            battle_frames: 0,
            rescan: false,
            pointer: None,
            hd_selection: false,
            select_target: None,
        }
    }

    /// 設定檔的位置。`writable` 為假時（讀檔失敗）變更不寫回，避免覆蓋使用者的檔案。
    pub fn set_settings_file(&mut self, path: PathBuf, writable: bool) {
        self.settings_file = Some((path, writable));
    }

    fn show_notice(&mut self, text: String) {
        self.notice = Some((text, self.platform.now() + NOTICE_TIME));
        self.update_status();
    }

    /// 目前有效的提示；過期就清掉。
    fn current_notice(&mut self) -> Option<String> {
        if self.notice.as_ref().is_some_and(|(_, until)| self.platform.now() >= *until) {
            self.notice = None;
        }
        self.notice.as_ref().map(|(t, _)| t.clone())
    }

    fn toggle_panel(&mut self, m: &Machine, direct: bool) {
        if self.panel.open {
            self.close_panel(m, direct);
            return;
        }
        self.paused_before_panel = self.paused;
        let v = View::read(m);
        self.panel.open(v.battle.then_some(v.fighters));
        self.set_paused(true, m, direct);
    }

    fn close_panel(&mut self, m: &Machine, direct: bool) {
        self.panel.close();
        if !self.paused_before_panel {
            self.set_paused(false, m, direct);
        }
    }

    /// 觸控層的前端動作。
    fn front(&mut self, f: Front, m: &Machine, direct: bool) {
        match f {
            Front::Pause => {
                if self.panel.open {
                    self.close_panel(m, direct);
                } else {
                    let on = !self.paused;
                    self.set_paused(on, m, direct);
                }
            }
            Front::Menu(true) => {
                if self.paused_before_menu.is_none() {
                    self.paused_before_menu = Some(self.paused);
                    self.set_paused(true, m, direct);
                }
            }
            Front::Menu(false) => {
                if let Some(before) = self.paused_before_menu.take() {
                    if !before && !self.panel.open {
                        self.set_paused(false, m, direct);
                    }
                }
            }
            Front::Training => self.toggle_training(),
            Front::Hd => self.toggle_hd(),
            Front::Panel => self.toggle_panel(m, direct),
        }
    }

    fn save_settings(&mut self, s: Settings) {
        let notice = match &self.settings_file {
            Some((path, true)) => match s.save(path) {
                Ok(()) => "兩名玩家的鍵盤與各角色四格設定已保存。".to_string(),
                Err(e) => format!("設定保存失敗：{e}"),
            },
            Some((_, false)) => "原設定有錯誤，本次變更僅保留在記憶體。".to_string(),
            None => "設定已套用（沒有設定檔位置，不保存）。".to_string(),
        };
        self.router.set_settings(s);
        self.show_notice(notice);
    }

    fn panel_effects(&mut self, effects: Vec<Effect>, m: &Machine, direct: bool) {
        for e in effects {
            match e {
                Effect::Close => self.close_panel(m, direct),
                Effect::Save(s) => self.save_settings(s),
                Effect::CyclePad { player, delta } => match &self.pads {
                    Some(p) => {
                        let _ = p.commands.send(PadCommand::Cycle { player, delta });
                    }
                    None => self.show_notice("沒有可用的手把。".into()),
                },
                Effect::Notice(n) => self.show_notice(n),
            }
        }
    }

    fn ui(&mut self) -> Ui {
        let notice = self.current_notice();
        if self.panel.open {
            let pads = self.pads.as_ref().and_then(|p| p.info.lock().ok().map(|i| i.assigned.clone())).unwrap_or_default();
            Ui::Panel { panel: self.panel.clone(), settings: self.router.settings().clone(), pads, notice }
        } else if self.paused {
            Ui::Paused { notice }
        } else {
            Ui::None
        }
    }

    /// 依目前的面板、暫停與提示更新畫格的疊加層。回傳疊加層是否改變。
    fn decorate(&mut self) -> bool {
        self.update_status();
        let ui = self.ui();
        let changed = self.overlay_ui.as_ref() != Some(&ui);
        if changed {
            self.overlay = match &ui {
                Ui::None => None,
                Ui::Paused { notice } => {
                    let mut o = Overlay::default();
                    o.rect(260, 290, 440, 120, 0xE010_141C);
                    o.frame(260, 290, 440, 120, 2, 0xFFFF_D45A);
                    o.text_centered(260.0, 700.0, 304.0, 34.0, "暫停中", 0xFFFF_FFFF);
                    let hint = if self.touch_ui { "再按暫停鈕、Esc 或手把 Start 繼續" } else { "Esc 或手把 Start 繼續；F10 設定" };
                    o.text_centered(260.0, 700.0, 360.0, 18.0, hint, 0xFFB0_B8C8);
                    if let Some(n) = notice {
                        o.rect(0, (text::H - 44) as i32, text::W as i32, 44, 0xC000_0000);
                        o.text(24.0, (text::H - 38) as f32, 20.0, n, 0xFFFF_D45A);
                    }
                    Some(Arc::new(o))
                }
                Ui::Panel { panel, settings, pads, notice } => {
                    let mut o = Overlay::default();
                    panel.draw(&mut o, settings, pads, notice.as_deref());
                    Some(Arc::new(o))
                }
            };
            self.overlay_ui = Some(ui);
        }
        self.frame.overlay = self.overlay.clone();
        changed
    }

    /// 0040:006Ch 的 BIOS tick 計數。
    fn ticks(&self, now: u64) -> u64 {
        (self.tick_base + clock::ticks_at(now)) % clock::TICKS_PER_DAY
    }

    /// 掃描碼：`direct` 且 INT 9 是 BIOS 時直接進緩衝，否則等下一個同步點。
    fn scancodes(&mut self, bytes: &[u8], m: &Machine, direct: bool) {
        for &b in bytes {
            if direct && m.int9.is_none() {
                self.bios.scancode(b);
            } else {
                self.pending.push(Event::Scancode(b));
            }
        }
    }

    fn mouse_event(&mut self, mask: u16) {
        if mask == 0 {
            return;
        }
        // 回呼在執行時才讀位置，連續的滑鼠事件合併成一次。
        if let Some(Event::Mouse(prev)) = self.pending.last_mut() {
            *prev |= mask;
        } else {
            self.pending.push(Event::Mouse(mask));
        }
    }

    /// 遊戲看到的時間（微秒）：平台時間減去暫停的時間。暫停中停在暫停的那一刻。
    fn clock(&mut self) -> u64 {
        let real = if self.paused { self.pause_started } else { self.platform.now() };
        real - self.paused_total
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    /// 前端暫停或繼續。暫停時放開遊戲看到的按鍵（Go 版 `Core.Pause` 相同）；繼續時鍵盤與手把
    /// 要先回到全放開才再生效。
    fn set_paused(&mut self, on: bool, m: &Machine, direct: bool) {
        if on == self.paused {
            return;
        }
        let now = self.clock();
        if on {
            let mut bytes = Vec::new();
            self.keys.set(&[], now, &mut bytes);
            self.scancodes(&bytes, m, direct);
            for b in 0..2 {
                let mask = self.mouse.button(b, false);
                self.mouse_event(mask);
            }
            self.pause_started = self.platform.now();
        } else {
            self.paused_total += self.platform.now() - self.pause_started;
            self.router.disarm();
        }
        self.paused = on;
        self.platform.sound(Sound::Pause(on));
        self.update_status();
    }

    /// 掃出原貌畫格；有 HD 時另依視窗大小合成（原貌畫格照舊保留，切換不影響遊戲）。
    fn scanout(&mut self, m: &Machine) {
        screen::scanout(m, &mut self.frame);
        self.frame.hd = match self.hd.as_mut() {
            Some(hd) if hd.enabled && m.vga.refresh_enabled => {
                let (w, h) = self.platform.picture_size();
                hd.compose(m, w, h)
            }
            // 畫面更新關閉：這一格不顯示 HD，合成執行緒之前的工作作廢（規格 058）。
            Some(hd) => {
                hd.discard();
                None
            }
            None => None,
        };
        if self.perf_report {
            self.report_perf();
        }
        // 這一格是 HD 時依畫面決定；沒合成出 HD 的過渡畫格（換肖像、淡出、素材載入中）沿用上一格。
        let selection = match self.hd.as_ref() {
            Some(hd) if hd.enabled => self.frame.hd.as_ref().map(|_| matches!(hd.shown_screen(), Some(Screen::Selection(_)))),
            _ => Some(false),
        };
        if let Some(selection) = selection.filter(|&s| s != self.hd_selection) {
            self.hd_selection = selection;
            if !selection {
                self.select_target = None;
            }
            // 指標沒動，原版收到的位置隨畫面重新換算。
            if let Some((x, y)) = self.pointer {
                let (ox, oy) = self.original_pointer(x, y, m);
                let mask = self.mouse.move_to(ox, oy, &m.mouse);
                self.mouse_event(mask);
            }
        }
    }

    /// 每 20 秒（實際時間）寫一次這段時間的對戰格數與 HD 合成耗時（只算實際重畫，不含快取命中）。
    /// 對戰迴圈每格等 BIOS tick 改變（規格 051「速度模型」），原版速度下每秒約 18.2 格；
    /// 同步合成在等待期間進行，太慢時格數會少於這個值。合成執行緒（規格 058）另記模擬執行緒上
    /// 每次合成呼叫的耗時與略過的工作數。這段時間沒有對戰格也沒有重畫就不寫。
    fn report_perf(&mut self) {
        let now = std::time::Instant::now();
        let (stats, calls, skipped) = self.hd.as_ref().map(|hd| (hd.stats, hd.calls, hd.skipped())).unwrap_or_default();
        let Some((at, frames, before, calls_before, skipped_before)) = self.perf_last else {
            self.perf_last = Some((now, self.battle_frames, stats, calls, skipped));
            return;
        };
        let secs = now.duration_since(at).as_secs_f64();
        if secs < 20.0 {
            return;
        }
        let n = self.battle_frames - frames;
        let paints = stats.paints - before.paints;
        if n > 0 || paints > 0 {
            let mut line = format!("{secs:.1} 秒內對戰 {n} 格，每秒 {:.1} 格（BIOS tick 每秒 18.2）", n as f64 / secs);
            if paints > 0 {
                let (w, h) = self.platform.picture_size();
                line += &format!(
                    "；HD 合成 {paints} 次（畫格 {w}×{h}），平均 {:.1} ms，超過 14.3 ms 的 {} 次，至今最長 {:.1} ms",
                    (stats.total_us - before.total_us) as f64 / paints as f64 / 1000.0,
                    stats.slow - before.slow,
                    stats.max_us as f64 / 1000.0
                );
            }
            let n_calls = calls.paints - calls_before.paints;
            if n_calls > 0 {
                line += &format!(
                    "；模擬執行緒上每次合成呼叫平均 {:.2} ms，至今最長 {:.1} ms",
                    (calls.total_us - calls_before.total_us) as f64 / n_calls as f64 / 1000.0,
                    calls.max_us as f64 / 1000.0
                );
            }
            if skipped > skipped_before {
                line += &format!("；合成執行緒略過 {} 份", skipped - skipped_before);
            }
            eprintln!("{line}");
        }
        self.perf_last = Some((now, self.battle_frames, stats, calls, skipped));
    }

    /// HD 選角時原版收到的指標位置。HD 縮圖與原版格框不在同一處（[`thumb_at`]）：指在第
    /// 0–7 名的縮圖上時，換成原版同一格內的相對位置；其他會落進原版格框的位置移到格框之外。
    /// 原版的跟隨與點選照舊，魔王的縮圖另由 [`Self::select_step`] 以方向鍵選。
    /// 其他畫面照原樣。格框取自 ds:12D7h（110E0h 的 8 格，x0、y0、x1、y1）。
    fn original_pointer(&self, x: u16, y: u16, m: &Machine) -> (u16, u16) {
        if !self.hd_selection {
            return (x, y);
        }
        let boxes: Vec<[u16; 4]> = (0..8u16)
            .map(|i| {
                let b = SELECT_BOXES + i * 8;
                [0, 2, 4, 6].map(|o| m.mem.r16(DATA_SEG, b + o))
            })
            .collect();
        // 10DF6h 的判斷：x0 ≤ x < x1、y0 ≤ y < y1。
        let inside = |b: &[u16; 4], x: u16, y: u16| b[0] <= x && b[1] <= y && b[2] > x && b[3] > y;
        if let Some((c, tx, ty)) = thumb_at(x, y) {
            let b = boxes.get(c).copied().unwrap_or_default();
            if b[2] > b[0] && b[3] > b[1] {
                return ((b[0] + (x - tx)).min(b[2] - 1), (b[1] + (y - ty)).min(b[3] - 1));
            }
        }
        if !boxes.iter().any(|b| inside(b, x, y)) {
            return (x, y);
        }
        let below = boxes.iter().map(|b| b[3]).max().unwrap_or(0);
        if below < 200 && !boxes.iter().any(|b| inside(b, x, below)) {
            return (x, below);
        }
        (x, boxes.iter().map(|b| b[1]).min().unwrap_or(0).saturating_sub(1))
    }

    /// 111D6h（選角讀鍵盤緩衝）：點了 HD 縮圖時，緩衝空著就送一次右鍵，游標到了再送 Enter。
    /// 只經原版的輸入輪詢定位，不直接寫角色（Go 版 `ChooseCharacter`）；原版的右鍵在 0–10 間
    /// 循環，左鍵到不了魔王。不是單打或雙打、游標超出範圍時取消。
    ///
    /// HD 選角的點擊不交給原版：原版以方向鍵移游標時（11273h、112BEh 起的重畫）收起滑鼠游標，之後
    /// 10DF6h 把 INT 33h 的按鍵狀態（左鍵為 1）原樣當格號傳回，這時點擊就選了 1 號。
    /// 原版還記著按鍵（ds:1Eh 非 0）時也先不送。
    fn select_step(&mut self, m: &Machine) {
        let Some(target) = self.select_target else { return };
        if !self.bios.is_empty() || m.int9.is_some() || self.mouse.buttons != 0 || m.mem.r16(DATA_SEG, MOUSE_BUTTONS) != 0 {
            return;
        }
        let cursor = m.mem.r16(DATA_SEG, SELECT_CURSOR);
        if m.mem.r16(DATA_SEG, TOP_MODE) > 1 || cursor > 10 {
            self.select_target = None;
            return;
        }
        let codes: &[u8] = if cursor != target {
            &[0xE0, 0x4D, 0xE0, 0xCD]
        } else {
            self.select_target = None;
            &[0x1C, 0x9C]
        };
        for &b in codes {
            self.bios.scancode(b);
        }
    }

    /// F12：切換原貌／HD。只改呈現；遊戲狀態、亂數與設定都不動。
    fn toggle_hd(&mut self) {
        let Some(hd) = self.hd.as_mut() else {
            self.show_notice("沒有 HD 素材，維持原貌".into());
            return;
        };
        hd.set_enabled(!hd.enabled);
        let text = if hd.enabled { "HD 呈現（F12 切回原貌）" } else { "原貌呈現（F12 切換 HD）" };
        // 暫停中立即重畫；否則等下一次回掃（不多送畫格）。
        self.rescan = self.paused;
        self.show_notice(text.into());
    }

    /// F9：只送開關給遊戲，遊戲在下一個可操作回合才啟用（Go 版相同）。按住的輸入要先全放開。
    fn toggle_training(&mut self) {
        self.training_want = !self.training_want;
        self.pending.push(Event::Training(self.training_want));
        self.router.disarm();
        self.show_notice(if self.training_want {
            "練習已開啟：雙方滿血、停止倒數、電腦中立。F9 可關閉。".into()
        } else {
            "練習已關閉：恢復扣血、倒數及電腦操作。".into()
        });
    }

    /// 設定練習模式的開關（命令列 `--training`）。與目前相同時不做事。
    pub fn set_training(&mut self, on: bool) {
        if on != self.training_want {
            self.toggle_training();
        }
    }

    /// 暫停、練習與提示的狀態文字，有變化才交給平台。對戰中的提示只放在這裡，不蓋住畫面。
    fn update_status(&mut self) {
        let notice = self.current_notice();
        let t = &self.training;
        let mut parts = Vec::new();
        if self.paused {
            parts.push("暫停".to_string());
        }
        if t.requested && t.active {
            parts.push("練習中：雙方鎖血、停止倒數、電腦中立（F9 關閉）".to_string());
        } else if t.requested {
            parts.push(format!("練習：{}", t.reason));
        } else if t.modified {
            parts.push("本次執行曾開啟練習".to_string());
        }
        parts.extend(notice);
        let base = format!("快打至尊 {}", crate::version());
        let text = if parts.is_empty() { base } else { format!("{base}（{}）", parts.join("；")) };
        if text != self.status {
            self.platform.status(&text);
            self.status = text;
        }
    }

    /// 直接交一個輸入，在下一個同步點生效。測試以同步點計數驅動輸入時用。
    pub fn send(&mut self, input: Input, m: &Machine) {
        let now = self.clock();
        self.input(input, now, m, false);
    }

    /// 依路由的結果更新遊戲看到的按住狀態。
    fn apply(&mut self, now: u64, m: &Machine, direct: bool) {
        let want = self.router.held(&View::read(m));
        let mut bytes = Vec::new();
        self.keys.set(&want, now, &mut bytes);
        self.scancodes(&bytes, m, direct);
        if let Some(n) = self.router.notice.take() {
            self.show_notice(n);
        }
    }

    fn input(&mut self, input: Input, now: u64, m: &Machine, direct: bool) {
        // 玩家自己按了鍵或切走視窗：點魔王縮圖排的選角取消。
        if matches!(input, Input::KeyDown(_) | Input::FocusLost) {
            self.select_target = None;
        }
        match input {
            Input::KeyDown(F10) => self.toggle_panel(m, direct),
            // 面板開著：按鍵只給面板（路由仍記下實體鍵的按住狀態，關面板後要先全放開）。
            Input::KeyDown(k) | Input::KeyUp(k) if self.panel.open => {
                let down = matches!(input, Input::KeyDown(_));
                if RESERVED.contains(&k) {
                    if k == F9 && down {
                        self.toggle_training();
                    }
                    if k == F12 && down {
                        self.toggle_hd();
                    }
                    return;
                }
                self.router.key(k, down);
                let effects = self.panel.key(k, down, self.router.settings());
                self.panel_effects(effects, m, direct);
            }
            Input::KeyDown(ESC) if self.paused || View::read(m).battle => {
                self.esc_frontend = true;
                let on = !self.paused;
                self.set_paused(on, m, direct);
            }
            Input::KeyUp(ESC) if self.esc_frontend => self.esc_frontend = false,
            Input::KeyDown(F9) => self.toggle_training(),
            Input::KeyDown(F12) => self.toggle_hd(),
            Input::KeyDown(k) | Input::KeyUp(k) if RESERVED.contains(&k) => {}
            Input::KeyDown(k) => self.router.key(k, true),
            Input::KeyUp(k) => self.router.key(k, false),
            Input::MouseMove { x, y } => {
                self.pointer = Some((x, y));
                if let Some(hd) = self.hd.as_mut() {
                    hd.pointer = Some((x, y));
                }
                let (ox, oy) = self.original_pointer(x, y, m);
                let mask = self.mouse.move_to(ox, oy, &m.mouse);
                self.mouse_event(mask);
            }
            // 暫停中滑鼠鍵不送（Go 版相同）。
            Input::MouseButton { .. } if self.paused => {}
            // HD 選角：按下不交給原版，左鍵放開時選指標下的縮圖（select_step）。原版只收到
            // 放開，讓 HD 選角之前按下的鍵不會一直按著。
            Input::MouseButton { button, down } if self.hd_selection => {
                if button == 0 && !down {
                    if let Some((c, _, _)) = self.pointer.and_then(|(x, y)| thumb_at(x, y)) {
                        self.select_target = Some(c as u16);
                    }
                }
                if !down {
                    let mask = self.mouse.button(button, false);
                    self.mouse_event(mask);
                }
            }
            Input::MouseButton { button, down } => {
                let mask = self.mouse.button(button, down);
                self.mouse_event(mask);
            }
            Input::Pad { player, state } => {
                // Start：面板開著時關面板，否則切換暫停。
                if self.router.pad(player as usize, state) {
                    if self.panel.open {
                        self.close_panel(m, direct);
                    } else {
                        let on = !self.paused;
                        self.set_paused(on, m, direct);
                    }
                }
            }
            Input::Touch(state) => self.router.touch(state),
            Input::Front(f) => self.front(f, m, direct),
            Input::FocusLost => {
                self.router.focus_lost();
                if let Some(Effect::Notice(n)) = self.panel.focus_lost() {
                    self.show_notice(n);
                }
                self.set_paused(true, m, direct);
            }
            Input::Quit => self.quit = true,
        }
        if !self.paused {
            self.apply(now, m, direct);
        }
    }

    /// 暫停中：畫面停在暫停的那一刻並變暗，只收輸入，直到繼續或關閉。
    fn hold(&mut self, m: &Machine, direct: bool) -> Flow<()> {
        self.scanout(m);
        screen::dim(&mut self.frame);
        self.decorate();
        self.platform.present(&self.frame);
        while self.paused {
            let now = self.clock();
            // 合成執行緒還在畫暫停這一格的 HD 時，畫好就重送（規格 058）。
            let waiting = self.hd.as_ref().is_some_and(|hd| hd.waiting());
            let until = self.platform.now() + if waiting { 15_000 } else { 100_000 };
            for i in self.platform.wait(until) {
                self.input(i, now, m, direct);
            }
            if self.quit {
                return Err(Halt::Quit);
            }
            // 面板、提示、手把名稱或原貌／HD 變了就重送。
            let rescan = std::mem::take(&mut self.rescan) || waiting;
            if rescan && self.paused {
                self.scanout(m);
                screen::dim(&mut self.frame);
            }
            if self.paused && (self.decorate() || rescan) {
                self.platform.present(&self.frame);
            }
        }
        // 繼續後在下一次回掃重送畫面。
        self.presented = None;
        Ok(())
    }

    /// 推進到 `until`（遊戲時間）：送出到期的自動重複、在每次回掃送出畫面、收下輸入。
    /// `until` 不晚於現在時只收下已到的輸入。
    fn pump(&mut self, until: u64, m: &Machine, direct: bool) -> Flow<()> {
        loop {
            if self.paused {
                self.hold(m, direct)?;
            }
            let now = self.clock();
            let mut bytes = Vec::new();
            self.keys.due(now, &mut bytes);
            self.scancodes(&bytes, m, direct);
            let r = clock::retraces_at(now);
            if self.presented != Some(r) {
                self.presented = Some(r);
                self.scanout(m);
                self.decorate();
                self.platform.present(&self.frame);
                self.frames += 1;
            }
            let mut next = until.min(clock::retrace_time(r + 1));
            if let Some(t) = self.keys.next_due() {
                next = next.min(t);
            }
            for i in self.platform.wait(next.max(now) + self.paused_total) {
                self.input(i, now, m, direct);
            }
            if self.quit {
                return Err(Halt::Quit);
            }
            if !self.paused && self.clock() >= until {
                return Ok(());
            }
        }
    }

    fn sync_until(&mut self, site: u32, now: u64, m: &Machine) -> u64 {
        match self.waits.get(&site).copied().unwrap_or(Wait::None) {
            Wait::None => now,
            Wait::Retrace => {
                let n = clock::retraces_at(now);
                if now < clock::retrace_time(n) + RETRACE_PULSE {
                    now
                } else {
                    clock::retrace_time(n + 1)
                }
            }
            Wait::Tick => clock::tick_time(clock::ticks_at(now) + 1),
            Wait::FrameTick => {
                if self.ticks(now) as u16 != m.mem.r16(DATA_SEG, sf_game::ds::DELAY_COUNT) {
                    now
                } else {
                    clock::tick_time(clock::ticks_at(now) + 1)
                }
            }
            Wait::Spin => now + SPIN_YIELD,
            Wait::Frame => clock::retrace_time(clock::retraces_at(now) + 1),
        }
    }
}

impl<P: Platform> Host for Desktop<P> {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.reads_since_sync = 0;
        let now = self.clock();
        if site == BATTLE_FRAME {
            self.battle_frames += 1;
            self.router.frame(&View::read(m));
            self.select_target = None;
        }
        if self.touch_ui {
            let v = View::read(m);
            let hint = TouchHint { live: !(v.battle && v.mode == 1), text: site == NAME_ENTRY };
            if hint != self.touch_hint {
                self.touch_hint = hint;
                self.platform.touch_hint(hint);
            }
        }
        if !self.paused {
            self.apply(now, m, false);
        }
        let until = self.sync_until(site, now, m);
        self.pump(until, m, false)?;
        let at = self.clock();
        let s = self.stats.entry(site).or_insert(SiteStat { count: 0, first: at, last: at });
        s.count += 1;
        s.last = at;
        if self.watch == Some(site) {
            self.watched.push(at);
        }
        Ok(std::mem::take(&mut self.pending))
    }

    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        self.reads_since_sync = self.reads_since_sync.saturating_add(1);
        let now = self.clock();
        let until = if self.reads_since_sync > SPIN_READS { now + SPIN_YIELD } else { now };
        self.pump(until, m, true)?;
        if site == SELECT_KEYS && matches!(kind, ReadKind::KeyBuffer) {
            self.select_step(m);
        }
        let now = self.clock();
        Ok(match kind {
            ReadKind::BiosTick => [self.ticks(now) as u16, 0, 0, 0],
            ReadKind::MouseReset => {
                self.mouse.reset();
                [0xFFFF, 2, 0, 0]
            }
            ReadKind::MouseState => {
                let [b, x, y] = self.mouse.read(&m.mouse);
                [b, x, y, 0]
            }
            ReadKind::KeyBuffer => {
                let [h, t] = self.bios.pointers();
                [h, t, 0, 0]
            }
            ReadKind::KeyRead => loop {
                // INT 16h AH=00h 在緩衝空時等待。
                if let Some(v) = self.bios.pop() {
                    break [v, 0, 0, 0];
                }
                let now = self.clock();
                self.pump(now + 10_000, m, true)?;
            },
            // 偵測回報沒有裝置，與對拍環境相同：遊戲走對拍過的分支，也不等 PCM 播完。
            // 聲音由 [`Host::audio`] 的請求另外發出。
            ReadKind::PcmBusy | ReadKind::SoundMidi | ReadKind::SoundDigital => [0; 4],
            ReadKind::DosTime => {
                let [cx, dx] = clock::dos_time(self.ticks(now));
                [cx, dx, 0, 0]
            }
            // 沒有搖桿：四軸一直在計時，按鈕都沒按。
            ReadKind::GamePort => [0xFF, 0, 0, 0],
        })
    }

    fn bios_key(&mut self, code: u8) {
        self.bios.scancode(code);
    }

    fn draw_event(&mut self, e: &DrawEvent, m: &Machine) {
        if let Some(hd) = self.hd.as_mut() {
            hd.event(e, m);
        }
    }

    fn training(&mut self, state: &TrainingState) {
        self.training = *state;
        self.update_status();
    }

    fn audio(&mut self, req: AudioRequest, m: &Machine) {
        let s = match req {
            AudioRequest::InitMidi { requested } => Sound::Midi(sound::midi_enabled(requested)),
            AudioRequest::InitDigital { requested } => Sound::Digital(requested != 0),
            AudioRequest::PlayMusic { seg, off } => match Song::read(m, seg, off) {
                Ok(song) => {
                    self.sounds.music += 1;
                    Sound::Music(song)
                }
                Err(e) => {
                    self.sounds.rejected.push(format!("曲子 {seg:04X}:{off:04X}：{e}"));
                    return;
                }
            },
            AudioRequest::StopMusic => Sound::StopMusic,
            AudioRequest::PlaySample { seg, off, control, repeats } => match Pcm::read(m, seg, off) {
                Ok(pcm) => {
                    self.sounds.samples += 1;
                    self.sounds.untagged += !pcm.tagged as u64;
                    Sound::Sample { pcm, control, repeats }
                }
                Err(e) => {
                    self.sounds.rejected.push(format!("PCM {seg:04X}:{off:04X}：{e}"));
                    return;
                }
            },
            AudioRequest::Shutdown => Sound::Shutdown,
        };
        self.platform.sound(s);
    }
}
