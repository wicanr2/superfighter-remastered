//! 第二期的輸入路由（規格 053 B，依 Go 版 v.1.0.3 的 `internal/desktop/game.go` 與
//! `internal/gamecore/core.go`）。
//!
//! 輸出是原版此刻應該看到按住的鍵（掃描碼第 1 組），宿主的鍵盤模型再換成按下、放開碼。
//!
//! - 玩家操作的對戰中（INT 9 是遊戲的 1524Ch，ds:18h 為 0 或 1）：兩名玩家的鍵盤綁定與手把換成原版十個動作的掃描碼
//!   （規格 004），快捷鍵換成斬的招式序列。沒有綁定的鍵不送。
//! - 對戰外：實體鍵照原樣送（選單、輸入名字要用到整個鍵盤），手把的方向當方向鍵、
//!   South 鍵當 Enter。
//! - 鍵盤與每支手把在暫停、練習切換之後要先回到全放開，才重新生效（Go 版的 armed）。
//! - 快捷進行中，該玩家的手動輸入不送；手動輸入改變或任一方倒地時取消快捷。
//! - 觸控按鈕（Android，規格 056 A2）是第三個來源，和手把同樣換成 [`Pad`]，固定給第 1 人；雙打的對戰中不採用
//!   （雙打只支援兩支手把）。

use sf_machine::{Machine, DATA_SEG};

use crate::keyboard::Scan;
use crate::settings::{key_scans, Settings, KEYBOARD_SCANS};

/// 宿主讀到的遊戲狀態。對戰外只有 `battle` 有意義。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// 玩家操作的對戰：INT 9 是遊戲自己的處理常式（1522Ah 安裝、15370h 還原），而且 ds:18h
    /// 是 0 或 1。展示對戰（ds:18h=4）時 1524Ch 把任何鍵當中止，所以照原樣轉送。
    pub battle: bool,
    /// ds:1Ah，15D9Fh 每格加一。
    pub counter: u16,
    /// ds:18h：0 單打（P2 是電腦）、1 雙打，其他值（展示等）兩方都不是玩家。
    pub mode: u16,
    /// ds:12ACh、12AEh：角色編號，0 是斬。
    pub fighters: [u16; 2],
    /// ds:16B4h、16B5h：0 面向右、FFh 面向左。
    pub facing: [u8; 2],
    /// ds:169Ah、169Bh：倒地旗標，位元 7 時取消快捷（Go 版相同）。
    pub knocked: [u8; 2],
}

impl View {
    pub fn read(m: &Machine) -> View {
        let r8 = |off| m.mem.r8(DATA_SEG, off);
        let r16 = |off| m.mem.r16(DATA_SEG, off);
        View {
            battle: m.int9.is_some() && r16(0x18) <= 1,
            counter: r16(0x1A),
            mode: r16(0x18),
            fighters: [r16(0x12AC), r16(0x12AE)],
            facing: [r8(0x16B4), r8(0x16B5)],
            knocked: [r8(0x169A), r8(0x169B)],
        }
    }
}

/// 一支手把此刻的狀態，由手把執行緒換算好。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pad {
    /// 八方向：-1、0、1，`dy` 向下為正。
    pub dx: i8,
    pub dy: i8,
    /// West 鍵：對戰中是拳。
    pub punch: bool,
    /// South 鍵：對戰中是腳，對戰外是 Enter。
    pub kick: bool,
    /// R1、R2、L1、L2。
    pub quick: [bool; 4],
    pub start: bool,
    /// 搖桿回到中央而且沒有任何鍵按著。
    pub neutral: bool,
}

/// 手把與觸控的來源數：0、1 是兩名玩家的手把，[`TOUCH`] 是觸控按鈕。
const SOURCES: usize = 3;
/// 觸控按鈕的來源編號，操作第 1 人。
const TOUCH: usize = 2;

/// 來源操作的玩家。
fn owner(source: usize) -> usize {
    if source == TOUCH { 0 } else { source }
}

/// 鍵盤 14 欄與原版十個動作的對應：方向的欄位編號。
const UP_LEFT: usize = 0;
const UP: usize = 1;
const UP_RIGHT: usize = 2;
const LEFT: usize = 3;
const RIGHT: usize = 4;
const DOWN_LEFT: usize = 5;
const DOWN: usize = 6;
const DOWN_RIGHT: usize = 7;
const PUNCH: usize = 8;
const KICK: usize = 9;

/// (dx, dy) 對應的方向欄位。
fn direction(dx: i8, dy: i8) -> Option<usize> {
    Some(match (dx.signum(), dy.signum()) {
        (-1, -1) => UP_LEFT,
        (0, -1) => UP,
        (1, -1) => UP_RIGHT,
        (-1, 0) => LEFT,
        (1, 0) => RIGHT,
        (-1, 1) => DOWN_LEFT,
        (0, 1) => DOWN,
        (1, 1) => DOWN_RIGHT,
        _ => return None,
    })
}

/// 快捷招式的一段：同時按住的原版掃描碼與持續格數。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Phase {
    keys: Vec<u8>,
    frames: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Job {
    phases: Vec<Phase>,
    /// 目前段落；開始前是 `None`，第一個格邊界才按下第一段。
    index: Option<usize>,
    remaining: u32,
    keys: Vec<u8>,
}

/// 斬的四招（規格 004 已驗：每段的格數是 15D9Fh 的輪詢次數）。`facing` 為 FFh 時左右對調。
fn jaan_phases(player: usize, facing: u8, mv: i64) -> Option<Vec<Phase>> {
    let s = |a: usize| KEYBOARD_SCANS[player][a];
    let (mut f, mut df, d, mut db, mut b, u, p, k) =
        (s(RIGHT), s(DOWN_RIGHT), s(DOWN), s(DOWN_LEFT), s(LEFT), s(UP), s(PUNCH), s(KICK));
    if facing == 0xFF {
        std::mem::swap(&mut f, &mut b);
        std::mem::swap(&mut df, &mut db);
    }
    let ph = |keys: &[u8], frames| Phase { keys: keys.to_vec(), frames };
    Some(match mv {
        // 天雷斬：前、前下、下＋拳。
        1 => vec![ph(&[f], 1), ph(&[df], 1), ph(&[d, p], 1)],
        // 旋風腿：下、後下、後＋腳。
        2 => vec![ph(&[d], 1), ph(&[db], 1), ph(&[b, k], 1)],
        // 鐵頭功：下十二格、上＋腳。十二是已驗的充分條件，不是原版最短蓄力。
        3 => vec![ph(&[d], 12), ph(&[u, k], 1)],
        // 過肩摔：前＋拳，須近身；不自動走近。
        4 => vec![ph(&[f, p], 1)],
        _ => return None,
    })
}

pub struct Router {
    settings: Settings,
    /// 每名玩家 14 欄生效的實體鍵。
    bindings: [Vec<Vec<Scan>>; 2],
    /// 實體鍵盤目前按住的鍵，依按下順序。
    physical: Vec<Scan>,
    keyboard_armed: bool,
    keyboard_quick: [[bool; 4]; 2],
    /// 依來源（[`SOURCES`]）。
    pads: [Option<Pad>; SOURCES],
    pad_armed: [bool; SOURCES],
    pad_quick: [[bool; 4]; SOURCES],
    pad_start: [bool; SOURCES],
    jobs: [Option<Job>; 2],
    /// 上次的手動輸入（原版掃描碼，排序過），用來偵測改變。
    manual: [Vec<u8>; 2],
    /// 本次對戰經過的格數與最後看到的 ds:1Ah。
    frames: u32,
    counter: Option<u16>,
    /// 最近一次快捷的結果或拒絕原因，給前端顯示。
    pub notice: Option<String>,
}

impl Router {
    pub fn new(settings: Settings) -> Self {
        let mut r = Router {
            settings: Settings::default(),
            bindings: [Vec::new(), Vec::new()],
            physical: Vec::new(),
            keyboard_armed: false,
            keyboard_quick: [[false; 4]; 2],
            pads: [None; SOURCES],
            pad_armed: [false; SOURCES],
            pad_quick: [[false; 4]; SOURCES],
            pad_start: [false; SOURCES],
            jobs: [None, None],
            manual: [Vec::new(), Vec::new()],
            frames: 0,
            counter: None,
            notice: None,
        };
        r.set_settings(settings);
        r
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn set_settings(&mut self, s: Settings) {
        for p in 0..2 {
            self.bindings[p] = s.keyboard[p].iter().map(|name| key_scans(name)).collect();
        }
        self.settings = s;
        self.disarm();
    }

    /// 實體鍵按下或放開（前端保留鍵不經過這裡）。
    pub fn key(&mut self, key: Scan, down: bool) {
        let held = self.physical.iter().position(|&k| k == key);
        match (down, held) {
            (true, None) => self.physical.push(key),
            (false, Some(i)) => {
                self.physical.remove(i);
            }
            _ => {}
        }
    }

    /// 失去焦點：之後收不到放開，當作全部放開。
    pub fn focus_lost(&mut self) {
        self.physical.clear();
        self.disarm();
    }

    /// 手把狀態；`None` 表示該玩家沒有手把（斷線或沒指派）。回傳真表示這次按下了 Start，
    /// 由宿主切換暫停。
    pub fn pad(&mut self, player: usize, state: Option<Pad>) -> bool {
        self.source(player.min(1), state)
    }

    /// 觸控按鈕的狀態；`None` 表示觸控關閉。暫停由觸控層另外送，`start` 不看。
    pub fn touch(&mut self, state: Option<Pad>) {
        self.source(TOUCH, state.map(|p| Pad { start: false, ..p }));
    }

    fn source(&mut self, s: usize, state: Option<Pad>) -> bool {
        let Some(pad) = state else {
            if self.pads[s].take().is_some() {
                self.jobs[owner(s)] = None;
            }
            self.pad_armed[s] = false;
            self.pad_quick[s] = [false; 4];
            self.pad_start[s] = false;
            return false;
        };
        let start = pad.start && !self.pad_start[s] && self.pad_armed[s];
        self.pad_start[s] = pad.start;
        if pad.neutral {
            self.pad_armed[s] = true;
        }
        self.pads[s] = Some(pad);
        start
    }

    /// 暫停、練習切換、重綁之後：取消快捷，按住中的鍵要先全放開才再生效。手把與觸控此刻已在中立的
    /// 照常生效：它們只在狀態改變時送來，已放開的不會再送一次中立。
    pub fn disarm(&mut self) {
        self.keyboard_armed = false;
        self.keyboard_quick = [[false; 4]; 2];
        self.pad_armed = self.pads.map(|p| p.is_some_and(|p| p.neutral));
        self.pad_quick = [[false; 4]; SOURCES];
        self.jobs = [None, None];
    }

    pub fn quick_active(&self, player: usize) -> bool {
        self.jobs[player].is_some()
    }

    /// 15D9Fh 的同步點：ds:1Ah 變了就是新的一格，推進快捷。
    pub fn frame(&mut self, v: &View) {
        if !v.battle || self.counter == Some(v.counter) {
            return;
        }
        self.counter = Some(v.counter);
        self.frames += 1;
        let knocked = (v.knocked[0] | v.knocked[1]) & 0x80 != 0;
        for slot in &mut self.jobs {
            let Some(job) = slot else { continue };
            if knocked {
                *slot = None;
                continue;
            }
            job.remaining = job.remaining.saturating_sub(1);
            if job.remaining > 0 {
                continue;
            }
            let next = job.index.map_or(0, |i| i + 1);
            match job.phases.get(next) {
                Some(ph) => {
                    job.index = Some(next);
                    job.keys = ph.keys.clone();
                    job.remaining = ph.frames;
                }
                None => *slot = None,
            }
        }
    }

    /// 依目前輸入與遊戲狀態算出原版應看到按住的鍵。對戰中依掃描碼排序，對戰外依按下順序。
    pub fn held(&mut self, v: &View) -> Vec<Scan> {
        if !v.battle {
            self.frames = 0;
            self.counter = None;
            self.jobs = [None, None];
            self.manual = [Vec::new(), Vec::new()];
            let mut out = self.physical.clone();
            for pad in self.pads.iter().zip(self.pad_armed).filter_map(|(p, armed)| p.filter(|_| armed)) {
                let arrows = [(pad.dy < 0, 0x48), (pad.dy > 0, 0x50), (pad.dx < 0, 0x4B), (pad.dx > 0, 0x4D)];
                for (on, code) in arrows {
                    if on {
                        out.push(Scan::ext(code));
                    }
                }
                if pad.kick {
                    out.push(Scan::new(0x1C));
                }
            }
            dedup_keep_order(&mut out);
            return out;
        }

        // 鍵盤：14 欄各自是否按著。
        let mut down = [[false; 14]; 2];
        for p in 0..2 {
            for (a, keys) in self.bindings[p].iter().enumerate() {
                down[p][a] = keys.iter().any(|k| self.physical.contains(k));
            }
        }
        if down.iter().flatten().all(|d| !d) {
            self.keyboard_armed = true;
        }
        let mut rising: [Vec<usize>; 2] = [Vec::new(), Vec::new()];
        let mut manual: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
        for p in 0..2 {
            if self.keyboard_armed {
                for a in 0..10 {
                    if down[p][a] {
                        manual[p].push(KEYBOARD_SCANS[p][a]);
                    }
                }
            }
            for i in 0..4 {
                let d = down[p][10 + i];
                if self.keyboard_armed && d && !self.keyboard_quick[p][i] {
                    rising[p].push(i);
                }
                self.keyboard_quick[p][i] = d;
            }
            for s in (0..SOURCES).filter(|&s| owner(s) == p) {
                let Some(pad) = self.pads[s] else { continue };
                // 雙打的對戰中觸控不採用；快捷鍵的狀態仍記下，之後不會誤判成新按下。
                if !self.pad_armed[s] || (s == TOUCH && v.mode == 1) {
                    self.pad_quick[s] = pad.quick;
                    continue;
                }
                if let Some(a) = direction(pad.dx, pad.dy) {
                    manual[p].push(KEYBOARD_SCANS[p][a]);
                }
                if pad.punch {
                    manual[p].push(KEYBOARD_SCANS[p][PUNCH]);
                }
                if pad.kick {
                    manual[p].push(KEYBOARD_SCANS[p][KICK]);
                }
                for i in 0..4 {
                    if pad.quick[i] && !self.pad_quick[s][i] {
                        rising[p].push(i);
                    }
                    self.pad_quick[s][i] = pad.quick[i];
                }
            }
            manual[p].sort_unstable();
            manual[p].dedup();
            if manual[p] != self.manual[p] {
                self.jobs[p] = None;
            }
        }
        self.manual = manual;
        for (p, slots) in rising.iter().enumerate() {
            for &slot in slots {
                self.quick(p, slot, v);
            }
        }

        let mut out: Vec<u8> = Vec::new();
        for p in 0..2 {
            match &self.jobs[p] {
                Some(job) => out.extend(&job.keys),
                None => out.extend(&self.manual[p]),
            }
        }
        out.sort_unstable();
        out.dedup();
        out.into_iter().map(Scan::new).collect()
    }

    /// 快捷鍵按下（Go 版 `Core.Quick` 的條件）。
    fn quick(&mut self, player: usize, slot: usize, v: &View) {
        let fighter = v.fighters[player] as usize;
        let mv = self.settings.quick_move(player, fighter, slot);
        if mv == 0 {
            return;
        }
        let result = if self.frames == 0 {
            Err("尚未進入可操作對戰")
        } else if v.mode > 1 || (v.mode == 0 && player == 1) {
            Err("此玩家目前由電腦控制")
        } else if fighter != 0 {
            Err("此角色快捷尚未驗證")
        } else if v.facing[player] != 0 && v.facing[player] != 0xFF {
            Err("角色朝向未知")
        } else {
            jaan_phases(player, v.facing[player], mv).ok_or("此招式尚未驗證")
        };
        match result {
            Ok(phases) => {
                self.jobs[player] = Some(Job { phases, index: None, remaining: 0, keys: Vec::new() });
                let name = crate::settings::CATALOG[fighter].moves[mv as usize - 1];
                self.notice = Some(format!("第 {} 人：{name}", player + 1));
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
    }
}

fn dedup_keep_order(v: &mut Vec<Scan>) {
    let mut seen = Vec::with_capacity(v.len());
    v.retain(|k| {
        if seen.contains(k) {
            false
        } else {
            seen.push(*k);
            true
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battle() -> View {
        View { battle: true, counter: 0, mode: 1, fighters: [0, 0], facing: [0, 0xFF], knocked: [0, 0] }
    }

    fn codes(v: &[Scan]) -> Vec<u8> {
        v.iter().map(|s| s.code).collect()
    }

    /// 推進一格並回傳按住的鍵。
    fn step(r: &mut Router, v: &mut View) -> Vec<u8> {
        v.counter = v.counter.wrapping_add(1);
        r.frame(v);
        codes(&r.held(v))
    }

    #[test]
    fn outside_battle_passes_keys_through() {
        let mut r = Router::new(Settings::default());
        let v = View::default();
        r.key(Scan::new(0x1F), true);
        r.key(Scan::ext(0x48), true);
        assert_eq!(r.held(&v), vec![Scan::new(0x1F), Scan::ext(0x48)]);
        r.pad(0, Some(Pad { neutral: true, ..Pad::default() }));
        r.pad(0, Some(Pad { dx: 1, kick: true, ..Pad::default() }));
        assert_eq!(r.held(&v), vec![Scan::new(0x1F), Scan::ext(0x48), Scan::ext(0x4D), Scan::new(0x1C)]);
    }

    #[test]
    fn battle_uses_bindings_and_keeps_sources_apart() {
        let mut s = Settings::default();
        s.bind_key(0, RIGHT, "L").unwrap();
        let mut r = Router::new(s);
        let v = battle();
        assert!(r.held(&v).is_empty());
        // 未綁定的鍵（D 已改成 L）與 Esc 以外的其他鍵不送。
        for k in [Scan::new(0x26), Scan::new(0x4B), Scan::new(0x20), Scan::new(0x39)] {
            r.key(k, true);
        }
        assert_eq!(codes(&r.held(&v)), vec![0x20, 0x4B]);
        // 手把與鍵盤都按著右：放開鍵盤的右，手把的右仍按著。
        r.pad(0, Some(Pad { neutral: true, ..Pad::default() }));
        r.pad(0, Some(Pad { dx: 1, ..Pad::default() }));
        r.key(Scan::new(0x26), false);
        assert_eq!(codes(&r.held(&v)), vec![0x20, 0x4B]);
        r.pad(0, Some(Pad { neutral: true, ..Pad::default() }));
        assert_eq!(codes(&r.held(&v)), vec![0x4B]);
    }

    #[test]
    fn disarmed_keys_wait_for_release() {
        let mut r = Router::new(Settings::default());
        let v = battle();
        r.held(&v);
        r.key(Scan::new(0x0F), true);
        assert_eq!(codes(&r.held(&v)), vec![0x0F]);
        r.disarm();
        assert!(r.held(&v).is_empty());
        r.key(Scan::new(0x0F), false);
        r.held(&v);
        r.key(Scan::new(0x0F), true);
        assert_eq!(codes(&r.held(&v)), vec![0x0F]);
    }

    #[test]
    fn quick_moves_follow_verified_phases() {
        let mut r = Router::new(Settings::default());
        let mut v = battle();
        step(&mut r, &mut v);
        // P1 面向右按快捷 1（天雷斬）：下一格起右、右下、下＋拳，各一格。
        r.key(Scan::new(0x02), true);
        assert!(r.held(&v).is_empty());
        assert_eq!(step(&mut r, &mut v), vec![0x20]);
        assert_eq!(step(&mut r, &mut v), vec![0x2E]);
        assert_eq!(step(&mut r, &mut v), vec![0x0F, 0x2D]);
        assert_eq!(step(&mut r, &mut v), Vec::<u8>::new());
        assert!(!r.quick_active(0));
        assert_eq!(r.notice.as_deref(), Some("第 1 人：天雷斬"));
        // 同一格沒有新的 ds:1Ah 不推進。
        r.key(Scan::new(0x02), false);
        r.held(&v);
        // P2 面向左按快捷 2（旋風腿）：下、後下（面向左是右下）、後＋腳。
        r.key(Scan::new(0x09), true);
        r.held(&v);
        assert_eq!(step(&mut r, &mut v), vec![0x50]);
        assert_eq!(step(&mut r, &mut v), vec![0x51]);
        assert_eq!(step(&mut r, &mut v), vec![0x36, 0x4D]);
        assert_eq!(step(&mut r, &mut v), Vec::<u8>::new());
        // 鐵頭功：下十二格再上＋腳。
        r.key(Scan::new(0x09), false);
        r.key(Scan::new(0x04), true);
        r.held(&v);
        for _ in 0..12 {
            assert_eq!(step(&mut r, &mut v), vec![0x2D]);
        }
        assert_eq!(step(&mut r, &mut v), vec![0x11, 0x2A]);
        assert_eq!(step(&mut r, &mut v), Vec::<u8>::new());
    }

    #[test]
    fn quick_moves_cancel_and_refuse() {
        let mut r = Router::new(Settings::default());
        let mut v = battle();
        r.held(&v);
        // 對戰還沒經過一格。
        r.key(Scan::new(0x02), true);
        r.held(&v);
        assert!(!r.quick_active(0));
        assert_eq!(r.notice.as_deref(), Some("尚未進入可操作對戰"));
        r.key(Scan::new(0x02), false);
        r.held(&v);
        step(&mut r, &mut v);
        // 手動輸入改變時取消。
        r.key(Scan::new(0x02), true);
        r.held(&v);
        assert_eq!(step(&mut r, &mut v), vec![0x20]);
        r.key(Scan::new(0x1E), true);
        assert_eq!(codes(&r.held(&v)), vec![0x1E]);
        assert!(!r.quick_active(0));
        r.key(Scan::new(0x1E), false);
        r.key(Scan::new(0x02), false);
        r.held(&v);
        // 倒地時取消。
        r.key(Scan::new(0x02), true);
        r.held(&v);
        step(&mut r, &mut v);
        v.knocked[1] = 0x80;
        assert_eq!(step(&mut r, &mut v), Vec::<u8>::new());
        v.knocked[1] = 0;
        r.key(Scan::new(0x02), false);
        r.held(&v);
        // 單打時 P2 是電腦；斬以外的角色未驗證。
        v.mode = 0;
        r.key(Scan::new(0x08), true);
        r.held(&v);
        assert_eq!(r.notice.as_deref(), Some("此玩家目前由電腦控制"));
        v.fighters[0] = 3;
        r.key(Scan::new(0x02), true);
        r.held(&v);
        assert_eq!(r.notice.as_deref(), Some("此角色快捷尚未驗證"));
        assert!(!r.quick_active(0) && !r.quick_active(1));
    }

    #[test]
    fn pad_shoulders_and_start() {
        let mut r = Router::new(Settings::default());
        let mut v = battle();
        step(&mut r, &mut v);
        // 沒回到中立前不生效。
        assert!(!r.pad(1, Some(Pad { start: true, ..Pad::default() })));
        assert!(!r.pad(1, Some(Pad { neutral: true, ..Pad::default() })));
        assert!(r.pad(1, Some(Pad { start: true, ..Pad::default() })));
        r.pad(1, Some(Pad { neutral: true, ..Pad::default() }));
        r.pad(1, Some(Pad { quick: [false, false, false, true], ..Pad::default() }));
        r.held(&v);
        // L2 是第 4 格：過肩摔，面向左的前是左。
        assert_eq!(step(&mut r, &mut v), vec![0x1C, 0x4B]);
        r.pad(1, None);
        assert!(!r.quick_active(1));
        assert_eq!(step(&mut r, &mut v), Vec::<u8>::new());
    }

    #[test]
    fn touch_drives_player_one_except_in_versus() {
        let mut r = Router::new(Settings::default());
        let mut v = battle();
        v.mode = 0;
        step(&mut r, &mut v);
        // 沒回到中立前不生效；Start 不看（暫停由觸控層另外送）。
        r.touch(Some(Pad { dx: 1, start: true, ..Pad::default() }));
        assert!(r.held(&v).is_empty());
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        r.touch(Some(Pad { dx: 1, punch: true, ..Pad::default() }));
        assert_eq!(codes(&r.held(&v)), vec![0x0F, 0x20]);
        // 觸控與 P1 手把各自按住：放開觸控，手把的左仍按著。
        r.pad(0, Some(Pad { neutral: true, ..Pad::default() }));
        r.pad(0, Some(Pad { dx: -1, ..Pad::default() }));
        assert_eq!(codes(&r.held(&v)), vec![0x0F, 0x1E, 0x20]);
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        assert_eq!(codes(&r.held(&v)), vec![0x1E]);
        r.pad(0, Some(Pad { neutral: true, ..Pad::default() }));
        // 觸控快捷 1：天雷斬。
        r.touch(Some(Pad { quick: [true, false, false, false], ..Pad::default() }));
        r.held(&v);
        assert_eq!(step(&mut r, &mut v), vec![0x20]);
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        r.touch(None);
        assert!(!r.quick_active(0));
        // 雙打的對戰中觸控不採用，按住的快捷鍵之後也不算新按下。
        v.mode = 1;
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        r.touch(Some(Pad { dx: 1, kick: true, quick: [true, false, false, false], ..Pad::default() }));
        assert!(r.held(&v).is_empty());
        v.mode = 0;
        assert_eq!(codes(&r.held(&v)), vec![0x20, 0x2A]);
        assert!(!r.quick_active(0));
    }

    #[test]
    fn touch_outside_battle_is_arrows_and_enter() {
        let mut r = Router::new(Settings::default());
        let v = View { mode: 1, ..View::default() };
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        r.touch(Some(Pad { dy: 1, kick: true, ..Pad::default() }));
        assert_eq!(r.held(&v), vec![Scan::ext(0x50), Scan::new(0x1C)]);
        r.disarm();
        assert!(r.held(&v).is_empty());
        // 已放開時解除待命：下一次按下照常生效。
        r.touch(Some(Pad { neutral: true, ..Pad::default() }));
        r.disarm();
        r.touch(Some(Pad { kick: true, ..Pad::default() }));
        assert_eq!(r.held(&v), vec![Scan::new(0x1C)]);
    }
}
