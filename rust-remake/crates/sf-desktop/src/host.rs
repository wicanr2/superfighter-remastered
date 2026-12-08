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

use sf_machine::{AudioRequest, Event, Flow, Halt, Host, Machine, ReadKind, DATA_SEG};

use crate::bios_kbd::BiosKeyboard;
use crate::clock;
use crate::keyboard::{Keyboard, Scan};
use crate::mouse::MouseState;
use crate::screen::{self, Frame};
use crate::sites::{self, Wait};
use crate::sound::{self, Pcm, Song, Sound};

/// 宿主收到的輸入。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    KeyDown(Scan),
    KeyUp(Scan),
    /// 畫面像素座標，0–319、0–199。
    MouseMove { x: u16, y: u16 },
    /// 0 左鍵、1 右鍵。
    MouseButton { button: u8, down: bool },
    /// 視窗失去焦點：放開所有按住的鍵與滑鼠鍵。
    FocusLost,
    /// 關閉視窗。
    Quit,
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
}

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
        }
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

    fn input(&mut self, input: Input, now: u64, m: &Machine, direct: bool) {
        let mut bytes = Vec::new();
        match input {
            Input::KeyDown(k) => self.keys.down(k, now, &mut bytes),
            Input::KeyUp(k) => self.keys.up(k, &mut bytes),
            Input::MouseMove { x, y } => {
                let mask = self.mouse.move_to(x, y, &m.mouse);
                self.mouse_event(mask);
            }
            Input::MouseButton { button, down } => {
                let mask = self.mouse.button(button, down);
                self.mouse_event(mask);
            }
            Input::FocusLost => {
                self.keys.release_all(&mut bytes);
                for b in 0..2 {
                    let mask = self.mouse.button(b, false);
                    self.mouse_event(mask);
                }
            }
            Input::Quit => self.quit = true,
        }
        self.scancodes(&bytes, m, direct);
    }

    /// 推進到 `until`：送出到期的自動重複、在每次回掃送出畫面、收下輸入。
    /// `until` 不晚於現在時只收下已到的輸入。
    fn pump(&mut self, until: u64, m: &Machine, direct: bool) -> Flow<()> {
        loop {
            let now = self.platform.now();
            let mut bytes = Vec::new();
            self.keys.due(now, &mut bytes);
            self.scancodes(&bytes, m, direct);
            let r = clock::retraces_at(now);
            if self.presented != Some(r) {
                self.presented = Some(r);
                screen::scanout(m, &mut self.frame);
                self.platform.present(&self.frame);
                self.frames += 1;
            }
            let mut next = until.min(clock::retrace_time(r + 1));
            if let Some(t) = self.keys.next_due() {
                next = next.min(t);
            }
            for i in self.platform.wait(next.max(now)) {
                self.input(i, now, m, direct);
            }
            if self.quit {
                return Err(Halt::Quit);
            }
            if self.platform.now() >= until {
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
        }
    }
}

impl<P: Platform> Host for Desktop<P> {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.reads_since_sync = 0;
        let now = self.platform.now();
        let until = self.sync_until(site, now, m);
        self.pump(until, m, false)?;
        let at = self.platform.now();
        let s = self.stats.entry(site).or_insert(SiteStat { count: 0, first: at, last: at });
        s.count += 1;
        s.last = at;
        if self.watch == Some(site) {
            self.watched.push(at);
        }
        Ok(std::mem::take(&mut self.pending))
    }

    fn read(&mut self, _site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        self.reads_since_sync = self.reads_since_sync.saturating_add(1);
        let now = self.platform.now();
        let until = if self.reads_since_sync > SPIN_READS { now + SPIN_YIELD } else { now };
        self.pump(until, m, true)?;
        let now = self.platform.now();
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
                let now = self.platform.now();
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
