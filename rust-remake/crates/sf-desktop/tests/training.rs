//! 練習模式的整合測試（規格 053 C）：從正常進入點進對戰，以 F9 開關練習。雙打時兩人走近互毆，
//! 傷害被擋下、血量與計時不變，關閉後恢復扣血；單打時電腦的輸入在練習中保持中立，關閉後恢復。
//! 作法同 Go 版 `internal/gamecore/training_test.go`。需要原版（SF_ORIG）；缺少就略過。

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use sf_desktop::keyboard::Scan;
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{run, Desktop, Input};
use sf_machine::{AudioRequest, Event, Flow, Halt, Host, Machine, ReadKind, TrainingState, DATA_SEG};

const BATTLE: u32 = 0x15D9F;
const F9: u8 = 0x43;

#[derive(Clone, Copy, Debug, Default)]
struct Snap {
    health: [u16; 2],
    pending: [u16; 2],
    timer: u16,
    /// 角色 x（ds:133Eh、1340h），有號數：被摔到場邊外時是負的。
    x: [i16; 2],
    /// 這格的輸入（ds:3EBBh、3EBCh）。
    held: [u8; 2],
    training: TrainingState,
}

fn snap(m: &Machine, training: TrainingState) -> Snap {
    let w = |o: u16| m.mem.r16(DATA_SEG, o);
    Snap {
        health: [w(0x169C), w(0x169E)],
        pending: [w(0x16A0), w(0x16A2)],
        timer: w(0x2F26),
        x: [w(0x133E) as i16, w(0x1340) as i16],
        held: [m.mem.r8(DATA_SEG, 0x3EBB), m.mem.r8(DATA_SEG, 0x3EBC)],
        training,
    }
}

/// 對戰前照固定腳本注入；對戰中每格由 `plan` 依當下狀態決定要按住的鍵。
struct Driver<F: FnMut(u64, &Snap) -> BTreeSet<u8>> {
    d: Desktop<VirtualPlatform>,
    script: Vec<(u32, u64, Input)>,
    counts: HashMap<u32, u64>,
    plan: F,
    held: BTreeSet<u8>,
    frames: Vec<Snap>,
    reports: Vec<TrainingState>,
    stop_at: u64,
}

impl<F: FnMut(u64, &Snap) -> BTreeSet<u8>> Host for Driver<F> {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let n = {
            let c = self.counts.entry(site).or_insert(0);
            *c += 1;
            *c
        };
        for &(s, k, i) in &self.script {
            if s == site && k == n {
                self.d.send(i, m);
            }
        }
        if site == BATTLE {
            let s = snap(m, self.d.training);
            self.frames.push(s);
            if n >= self.stop_at {
                return Err(Halt::Quit);
            }
            let want = (self.plan)(n, &s);
            for &k in self.held.difference(&want) {
                self.d.send(Input::KeyUp(Scan::new(k)), m);
            }
            for &k in want.difference(&self.held) {
                self.d.send(Input::KeyDown(Scan::new(k)), m);
            }
            self.held = want;
        }
        self.d.sync(site, m)
    }

    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        self.d.read(site, kind, m)
    }

    fn bios_key(&mut self, code: u8) {
        self.d.bios_key(code)
    }

    fn audio(&mut self, req: AudioRequest, m: &Machine) {
        self.d.audio(req, m)
    }

    fn training(&mut self, state: &TrainingState) {
        self.reports.push(*state);
        self.d.training(state);
    }
}

fn tap(script: &mut Vec<(u32, u64, Input)>, site: u32, n: u64, key: u8) {
    script.push((site, n, Input::KeyDown(Scan::new(key))));
    script.push((site, n + 2, Input::KeyUp(Scan::new(key))));
}

fn setup(name: &str) -> Option<(PathBuf, PathBuf)> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    let save = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();
    Some((orig, save))
}

/// 一名玩家的攻擊段：走近到 x 相距 44 以內（最多 140 格），出拳 40 格，放開 30 格。
#[derive(Clone, Copy)]
enum Step {
    Walk(u64),
    Punch(u64),
    Rest(u64),
}

struct Attacks {
    queue: Vec<(usize, Step)>,
}

impl Attacks {
    fn new(players: &[usize], cycles: usize) -> Self {
        let mut queue = Vec::new();
        for &p in players {
            for _ in 0..cycles {
                queue.push((p, Step::Walk(0)));
            }
        }
        queue.reverse();
        Attacks { queue }
    }

    fn done(&self) -> bool {
        self.queue.is_empty()
    }

    /// 這格要按住的鍵（P1：A 1Eh、D 20h、Tab 0Fh；P2：數字鍵盤 4、6，Enter）。
    fn keys(&mut self, s: &Snap) -> BTreeSet<u8> {
        let Some(&(p, step)) = self.queue.last() else { return BTreeSet::new() };
        let gap = s.x[0].abs_diff(s.x[1]);
        let next = match step {
            Step::Walk(n) if gap <= 44 || n >= 140 => Step::Punch(0),
            Step::Walk(n) => Step::Walk(n + 1),
            Step::Punch(n) if n >= 40 => Step::Rest(0),
            Step::Punch(n) => Step::Punch(n + 1),
            Step::Rest(n) if n >= 30 => {
                self.queue.pop();
                return BTreeSet::new();
            }
            Step::Rest(n) => Step::Rest(n + 1),
        };
        self.queue.last_mut().unwrap().1 = next;
        let key = match (next, p) {
            (Step::Walk(_), 0) => if s.x[0] < s.x[1] { 0x20 } else { 0x1E },
            (Step::Walk(_), _) => if s.x[1] > s.x[0] { 0x4B } else { 0x4D },
            (Step::Punch(_), 0) => 0x0F,
            (Step::Punch(_), _) => 0x1C,
            (Step::Rest(_), _) => return BTreeSet::new(),
        };
        BTreeSet::from([key])
    }
}

#[test]
fn versus_blocks_damage_and_resumes_after_off() {
    let Some((orig, save)) = setup("sf-desktop-training-versus") else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let mut script = Vec::new();
    // 標題按右進雙打，兩人都選斬（同 tests/controls.rs）。
    tap(&mut script, 0x102D5, 10, 0x4D);
    script.push((0x102D5, 20, Input::KeyDown(Scan::new(0x1C))));
    script.push((0x1110B, 1, Input::KeyUp(Scan::new(0x1C))));
    tap(&mut script, 0x1110B, 5, 0x1C);
    script.push((0x1110B, 10, Input::KeyDown(Scan::new(0x1C))));
    script.push((BATTLE, 1, Input::KeyUp(Scan::new(0x1C))));
    // 第 5 格開練習。
    tap(&mut script, BATTLE, 5, F9);

    let mut on = Attacks::new(&[0, 1], 2);
    let mut off = Attacks::new(&[0], 2);
    let mut off_at = None;
    let plan = |n: u64, s: &Snap| -> BTreeSet<u8> {
        if n < 10 {
            return BTreeSet::new();
        }
        if !on.done() {
            return on.keys(s);
        }
        // 兩人都攻擊過：按 F9 關閉，再由 P1 攻擊。
        match off_at {
            None => {
                off_at = Some(n);
                BTreeSet::from([F9])
            }
            Some(k) if n < k + 4 => BTreeSet::new(),
            Some(_) => off.keys(s),
        }
    };
    let d = Desktop::new(VirtualPlatform::new(Vec::new()), 0);
    let mut host =
        Driver { d, script, counts: HashMap::new(), plan, held: BTreeSet::new(), frames: Vec::new(), reports: Vec::new(), stop_at: 1600 };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "沒有走到第 1600 格");
    let f = &host.frames;

    let start = f.iter().position(|s| s.training.active).expect("練習沒有啟用");
    assert!(start <= 8, "第 {start} 格才啟用");
    let frozen = f[start].training.timer;
    assert!((1..=99).contains(&frozen));
    let stop = f.iter().rposition(|s| s.training.active).unwrap();
    for (i, s) in f[start..=stop].iter().enumerate() {
        assert_eq!((s.health, s.pending), ([124, 124], [0, 0]), "第 {} 格", start + i);
        assert_eq!(s.timer, frozen, "第 {} 格計時", start + i);
    }
    let t = f[stop].training;
    if t.blocked.contains(&0) {
        for (i, s) in f.iter().enumerate().take(stop + 1).step_by(3) {
            eprintln!("{i} x={:?} held={:02X?} blocked={:?}", s.x, s.held, s.training.blocked);
        }
    }
    assert!(t.blocked[0] > 0 && t.blocked[1] > 0, "兩側都要有被擋下的傷害：{:?}", t.blocked);
    assert!(t.modified);
    // 關閉後恢復扣血：P2 被 P1 打到。
    let last = f.last().unwrap();
    assert!(!last.training.requested && !last.training.active && last.training.modified);
    assert!(f[stop + 1..].iter().any(|s| s.health[1] < 124 || s.pending[1] > 0), "關閉後沒有恢復扣血");
    assert_eq!(host.d.training, last.training);
    assert!(host.reports.iter().any(|r| r.requested && !r.active), "沒有回報等待狀態");
}

#[test]
fn single_keeps_cpu_neutral() {
    let Some((orig, save)) = setup("sf-desktop-training-single") else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let mut script = Vec::new();
    // 標題第一項單打，P1 選斬，電腦代選對手（同 select-single-v1，不按右）。
    script.push((0x102D5, 10, Input::KeyDown(Scan::new(0x1C))));
    script.push((0x1110B, 1, Input::KeyUp(Scan::new(0x1C))));
    tap(&mut script, 0x1110B, 10, 0x1C);
    tap(&mut script, BATTLE, 5, F9);
    // 第 300 格關閉。
    tap(&mut script, BATTLE, 300, F9);
    let plan = |_: u64, _: &Snap| BTreeSet::new();
    let d = Desktop::new(VirtualPlatform::new(Vec::new()), 0);
    let mut host =
        Driver { d, script, counts: HashMap::new(), plan, held: BTreeSet::new(), frames: Vec::new(), reports: Vec::new(), stop_at: 700 };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "沒有走到第 700 格");
    let f = &host.frames;

    let start = f.iter().position(|s| s.training.active).expect("練習沒有啟用");
    assert!(start <= 8, "第 {start} 格才啟用");
    let stop = f.iter().rposition(|s| s.training.active).unwrap();
    assert!(stop >= 290, "練習在第 {stop} 格就停了");
    // 輸入在讀取後才記下：啟用那格的電腦輸入可能是啟用前算的，從下一格起看。
    for (i, s) in f[start + 1..=stop].iter().enumerate() {
        assert_eq!(s.held[1], 0, "第 {} 格電腦有輸入", start + 1 + i);
        assert_eq!((s.health, s.pending), ([124, 124], [0, 0]), "第 {} 格", start + 1 + i);
        assert_eq!(s.timer, f[start].training.timer);
    }
    // 關閉後電腦恢復操作。
    assert!(f[stop + 1..].iter().any(|s| s.held[1] != 0), "關閉後電腦沒有輸入");
}
