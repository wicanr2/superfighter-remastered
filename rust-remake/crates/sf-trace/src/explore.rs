//! 探索：以 dosgolem 錄到某一回合開頭的 trace 取得對戰中的完整狀態，之後在 Rust 端從快照
//! 試打，挑出贏得了電腦的按鍵，寫成 `sf-rust-input/1` 腳本。選出的腳本仍要由 dosgolem 錄製、
//! [`crate::replay`] 對拍，才算證據；這裡的結果只用來挑輸入。
//!
//! trace 用完之後的環境讀取以 dosgolem 的環境回答：沒有音效卡（PCM 不忙）、滑鼠不動、
//! 遊戲埠 FFh。BIOS tick 用下面的模型推算：
//!
//! - 每到 `wait_tick` 同步點（1A2A1h、1A373h、10BC5h、10BD0h）加 1，這些點是 tick 剛改變；
//! - 每格結尾的 1006Dh 等 tick 不等於 ds:22h（該格開頭記下的 tick），所以到這裡時 tick 仍等於
//!   ds:22h 就加 1。
//!
//! dosgolem 以指令數排程計時器（每 636,085 道指令一個 tick），對戰一格的計算不到一個 tick，
//! 所以格內兩條規則就夠。回合之間的轉場有超過一個 tick 的計算，這裡不推算；搜尋只在一個回合
//! 之內進行，下一回合要先用 dosgolem 錄到開頭。前段 trace 裡模型與實際讀值的差異記在
//! [`Driver::tick_misses`]，供檢查模型。

use std::collections::BTreeMap;
use std::path::Path;

use sf_game::{audio, launcher::SfCom, Game};
use sf_machine::{Event, Flow, Halt, Host, Machine, ReadKind, DATA_SEG};

use crate::{Rec, Trace};

/// 對戰每格開頭的同步點，按鍵腳本以它計格（跨回合累計）。
pub const FRAME_SITE: u32 = 0x15D9F;
/// 每格結尾等 tick 改變。
const FRAME_WAIT: u32 = 0x1006D;
/// 每格開頭記下的 tick（ds:22h）。
const FRAME_TICK: u16 = 0x22;
/// `wait_tick`：tick 剛改變之後。
const TICK_SITES: [u32; 4] = [0x1A2A1, 0x1A373, 0x10BC5, 0x10BD0];

/// 按鍵腳本（`sf-rust-input/1`）的一列：第 `hit` 次到同步點 `site` 之後送出掃描碼。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Action {
    pub site: u32,
    pub hit: u32,
    pub code: u8,
}

/// 解析 `sf-rust-input/1`：每列 `SITE N down|up SCAN`，`#` 起為註解。
pub fn parse_input(text: &str) -> Result<Vec<Action>, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("sf-rust-input/1") {
        return Err("第一列不是 sf-rust-input/1".into());
    }
    let mut out = Vec::new();
    for (n, line) in lines.enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        let bad = || format!("第 {} 列：{line}", n + 2);
        if f.len() != 4 {
            return Err(bad());
        }
        let site = u32::from_str_radix(f[0], 16).map_err(|_| bad())?;
        let hit = f[1].parse().map_err(|_| bad())?;
        let scan = u8::from_str_radix(f[3], 16).map_err(|_| bad())?;
        let code = match f[2] {
            "down" => scan,
            "up" => scan | 0x80,
            _ => return Err(bad()),
        };
        out.push(Action { site, hit, code });
    }
    Ok(out)
}

/// 一列腳本的文字。
pub fn format_action(a: &Action) -> String {
    let dir = if a.code & 0x80 != 0 { "up  " } else { "down" };
    format!("{:05X} {} {} {:02X}", a.site, a.hit, dir, a.code & 0x7F)
}

/// BIOS tick 模型。
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    pub tick: u16,
}

impl Clock {
    fn on_sync(&mut self, site: u32, m: &Machine) {
        if TICK_SITES.contains(&site) || (site == FRAME_WAIT && self.tick == m.mem.r16(DATA_SEG, FRAME_TICK)) {
            self.tick = self.tick.wrapping_add(1);
        }
    }

    /// 對戰中的環境讀取。
    fn read(&self, site: u32, kind: ReadKind) -> Flow<[u16; 4]> {
        match kind {
            ReadKind::BiosTick => Ok([self.tick, 0, 0, 0]),
            ReadKind::MouseState | ReadKind::PcmBusy => Ok([0; 4]),
            ReadKind::GamePort => Ok([0xFF, 0, 0, 0]),
            _ => Err(Halt::Mismatch(format!("探索模式不提供 {site:05X} 的 {}", kind.name()))),
        }
    }
}

/// 對戰某一格開頭（[`FRAME_SITE`] 同步點、按鍵送出之前）的完整狀態。
#[derive(Clone)]
pub struct Snapshot {
    pub m: Machine,
    pub audio: audio::Driver,
    pub launcher: SfCom,
    pub clock: Clock,
    /// 已經過的 [`FRAME_SITE`] 次數；恢復後第一次同步是第 `frame + 1` 次。
    pub frame: u32,
    /// 通關輔助（規格 055），取自 trace。
    pub assist: sf_game::assist::Assist,
}

impl Snapshot {
    pub fn ds16(&self, off: u16) -> u16 {
        self.m.mem.r16(DATA_SEG, off)
    }

    pub fn ds8(&self, off: u16) -> u8 {
        self.m.mem.r8(DATA_SEG, off)
    }
}

/// 照 trace 走到最後一筆同步點（必須是 [`FRAME_SITE`]）停下，不比對雜湊。
pub struct Driver {
    records: Vec<Rec>,
    pos: usize,
    clock: Clock,
    frames: u32,
    stop_frame: u32,
    /// 前段裡模型預測與實際 BIOS tick 不同的讀取：(讀取點, 預測, 實際)。
    pub tick_misses: Vec<(u32, u16, u16)>,
    pub tick_reads: u32,
}

impl Driver {
    pub fn new(trace: &Trace) -> Result<Driver, String> {
        let is_frame = |r: &Rec| matches!(r, Rec::Sync { site, .. } if *site == FRAME_SITE);
        match trace.records.iter().rev().find(|r| matches!(r, Rec::Sync { .. })) {
            Some(r) if is_frame(r) => {}
            _ => return Err(format!("trace 最後一個同步點不是 {FRAME_SITE:05X}")),
        }
        Ok(Driver {
            records: trace.records.clone(),
            pos: 0,
            clock: Clock::default(),
            frames: 0,
            stop_frame: trace.records.iter().filter(|r| is_frame(r)).count() as u32,
            tick_misses: Vec::new(),
            tick_reads: 0,
        })
    }
}

impl Host for Driver {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.clock.on_sync(site, m);
        if site == FRAME_SITE {
            self.frames += 1;
            if self.frames == self.stop_frame {
                return Err(Halt::TraceEnd);
            }
        }
        match self.records.get(self.pos) {
            Some(Rec::Sync { site: want, .. }) if *want == site => self.pos += 1,
            _ => return Err(Halt::Mismatch(format!("前段第 {} 筆不是同步點 {site:05X}", self.pos))),
        }
        let mut events = Vec::new();
        loop {
            match self.records.get(self.pos) {
                Some(Rec::Key { scancode, .. }) => events.push(Event::Scancode(*scancode)),
                Some(Rec::Mouse { mask, .. }) => events.push(Event::Mouse(*mask)),
                _ => break,
            }
            self.pos += 1;
        }
        Ok(events)
    }

    fn read(&mut self, site: u32, kind: ReadKind, _m: &Machine) -> Flow<[u16; 4]> {
        match self.records.get(self.pos) {
            Some(Rec::Read { site: want, kind: k, values, .. }) if *want == site && k == kind.name() => {
                let mut out = [0u16; 4];
                for (i, v) in values.iter().take(4).enumerate() {
                    out[i] = *v;
                }
                if kind == ReadKind::BiosTick {
                    self.tick_reads += 1;
                    if self.clock.tick != out[0] {
                        self.tick_misses.push((site, self.clock.tick, out[0]));
                    }
                    self.clock.tick = out[0];
                }
                self.pos += 1;
                Ok(out)
            }
            _ => Err(Halt::Mismatch(format!("前段第 {} 筆不是讀取 {site:05X} {}", self.pos, kind.name()))),
        }
    }

    // 前段的 BIOS 按鍵由 trace 的讀取紀錄提供。
    fn bios_key(&mut self, _code: u8) {}
}

/// 從進入點照 trace 走到它最後一格的開頭，回傳該處的快照與走過的 [`Driver`]。
pub fn snapshot_at_end(orig: &Path, write_dir: &Path, trace: &Trace) -> Result<(Snapshot, Driver), String> {
    if let Ok(mut entries) = std::fs::read_dir(write_dir) {
        if entries.next().is_some() {
            return Err(format!("寫入目錄 {} 不是空的", write_dir.display()));
        }
    }
    let mut m = Machine::new(orig, write_dir)?;
    let launcher = SfCom::load(orig)?;
    for (lin, bytes) in &trace.initial {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let assist = trace.assist()?;
    let mut host = Driver::new(trace)?;
    let (m, audio, launcher, halt) = {
        let mut g = Game::new(m, &mut host, launcher);
        g.assist = assist;
        let halt = match sf_game::boot::start(&mut g) {
            Ok(()) => Halt::Exit("start 正常返回".into()),
            Err(h) => h,
        };
        let Game { m, audio, launcher, .. } = g;
        (m, audio, launcher, halt)
    };
    if halt != Halt::TraceEnd {
        return Err(format!("沒有走到 trace 最後一格：{halt:?}"));
    }
    let snap = Snapshot { m, audio, launcher, clock: host.clock, frame: host.stop_frame - 1, assist };
    Ok((snap, host))
}

/// 格 → 該格開頭送出的掃描碼。
pub type Plan = BTreeMap<u32, Vec<u8>>;

/// 從快照起跑對戰的宿主：按鍵依格送出，到第 `until` 格開頭停下。
struct Sim<'p> {
    clock: Clock,
    frame: u32,
    until: u32,
    plan: &'p Plan,
}

impl Host for Sim<'_> {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.clock.on_sync(site, m);
        if site != FRAME_SITE {
            return Ok(Vec::new());
        }
        self.frame += 1;
        if self.frame >= self.until {
            return Err(Halt::TraceEnd);
        }
        Ok(self.plan.get(&self.frame).map(|c| c.iter().map(|&k| Event::Scancode(k)).collect()).unwrap_or_default())
    }

    fn read(&mut self, site: u32, kind: ReadKind, _m: &Machine) -> Flow<[u16; 4]> {
        self.clock.read(site, kind)
    }

    fn bios_key(&mut self, _code: u8) {}
}

/// 試打一段的結果。
pub enum Outcome {
    /// 走到第 `until` 格開頭；附該處快照。
    Reached(Snapshot),
    /// 回合在這之前結束（時間到或有人倒地）；附結束時的機器狀態與最後一格。
    RoundOver(Machine, u32),
    /// 其他停止（展示中止、未翻譯、模型不提供的讀取）。
    Stopped(Halt),
}

/// 從快照照 `plan` 跑到第 `until` 格開頭。
pub fn simulate(s: &Snapshot, plan: &Plan, until: u32) -> Outcome {
    let mut host = Sim { clock: s.clock, frame: s.frame, until, plan };
    let (r, m, audio, launcher) = {
        let mut g = Game::new(s.m.clone(), &mut host, s.launcher.clone());
        g.audio = s.audio.clone();
        g.assist = s.assist;
        let r = sf_game::battle::fight(&mut g);
        let Game { m, audio, launcher, .. } = g;
        (r, m, audio, launcher)
    };
    match r {
        Err(Halt::TraceEnd) => Outcome::Reached(Snapshot { m, audio, launcher, clock: host.clock, frame: host.frame - 1, assist: s.assist }),
        Ok(true) => Outcome::RoundOver(m, host.frame),
        Ok(false) => Outcome::Stopped(Halt::Exit("展示中止".into())),
        Err(h) => Outcome::Stopped(h),
    }
}

/// 照整份 trace 走到底，只為檢查 BIOS tick 模型；回傳 (讀取次數, 不符的讀取)。
pub fn check_clock(orig: &Path, write_dir: &Path, trace: &Trace) -> Result<(u32, Vec<(u32, u16, u16)>), String> {
    let _ = std::fs::remove_dir_all(write_dir);
    let mut m = Machine::new(orig, write_dir)?;
    let launcher = SfCom::load(orig)?;
    for (lin, bytes) in &trace.initial {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let mut host = Driver {
        records: trace.records.clone(),
        pos: 0,
        clock: Clock::default(),
        frames: 0,
        stop_frame: u32::MAX,
        tick_misses: Vec::new(),
        tick_reads: 0,
    };
    {
        let mut g = Game::new(m, &mut host, launcher);
        g.assist = trace.assist()?;
        let _ = sf_game::boot::start(&mut g);
    }
    Ok((host.tick_reads, host.tick_misses))
}
