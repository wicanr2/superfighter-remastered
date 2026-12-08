//! F10 設定面板的整合測試（規格 053 A）：從正常進入點經標題、雙打選角進入對戰，對戰中開面板、
//! 換到鍵盤頁把第 1 人「右」重綁成 L，Esc 關閉；檢查面板的按鍵沒有進遊戲、面板開著時按住的鍵
//! 關閉後不生效、新鍵生效而舊鍵失效，以及設定原子寫回後可讀回。需要原版（SF_ORIG）；缺少就略過。
//!
//! 對戰中的輸入依同步點計數注入；面板裡的按鍵在前端暫停期間依虛擬時刻送達。

use std::collections::HashMap;
use std::path::PathBuf;

use sf_desktop::keyboard::Scan;
use sf_desktop::settings::Settings;
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{run, Desktop, Input};
use sf_machine::{AudioRequest, Event, Flow, Halt, Host, Machine, ReadKind, DATA_SEG};

const S: u64 = 1_000_000;
const BATTLE: u32 = 0x15D9F;
const ENTER: Scan = Scan::new(0x1C);
const D: Scan = Scan::new(0x20);
const L: Scan = Scan::new(0x26);

/// 依同步點計數注入輸入的外層 Host；每格記下 P1 的 x（ds:133Eh）與原版暫停位元（ds:3EF1h）。
struct Scripted {
    d: Desktop<VirtualPlatform>,
    script: Vec<(u32, u64, Input)>,
    counts: HashMap<u32, u64>,
    frames: Vec<(i16, u8, u8)>,
    stop_at: u64,
}

impl Host for Scripted {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let n = {
            let c = self.counts.entry(site).or_insert(0);
            *c += 1;
            *c
        };
        if site == BATTLE {
            self.frames.push((m.mem.r16(DATA_SEG, 0x133E) as i16, m.mem.r8(DATA_SEG, 0x3EF1), m.mem.r8(DATA_SEG, 0x3EBB)));
            if n >= self.stop_at {
                return Err(Halt::Quit);
            }
        }
        for &(s, k, i) in &self.script {
            if s == site && k == n {
                self.d.send(i, m);
            }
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
}

fn tap(script: &mut Vec<(u32, u64, Input)>, site: u32, n: u64, key: Scan) {
    script.push((site, n, Input::KeyDown(key)));
    script.push((site, n + 2, Input::KeyUp(key)));
}

#[test]
fn rebind_in_panel_and_reload() {
    let Some(orig) = std::env::var("SF_ORIG").ok().map(PathBuf::from) else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let save = std::env::temp_dir().join("sf-desktop-panel");
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();
    let path = save.join("settings.json");

    let mut script = Vec::new();
    // 標題 → 雙打 → 兩人都選斬（同 controls.rs）。
    tap(&mut script, 0x102D5, 10, Scan::new(0x4D));
    script.push((0x102D5, 20, Input::KeyDown(ENTER)));
    script.push((0x1110B, 1, Input::KeyUp(ENTER)));
    tap(&mut script, 0x1110B, 5, ENTER);
    script.push((0x1110B, 10, Input::KeyDown(ENTER)));
    script.push((BATTLE, 1, Input::KeyUp(ENTER)));
    // 第 40 格開面板。
    script.push((BATTLE, 40, Input::KeyDown(Scan::new(0x44))));
    // 關面板時 L 還按著：第 60 格放開，第 62 格再按才算數，第 80 格放開。
    script.push((BATTLE, 60, Input::KeyUp(L)));
    script.push((BATTLE, 62, Input::KeyDown(L)));
    script.push((BATTLE, 80, Input::KeyUp(L)));
    // 舊的右鍵 D 已解除綁定。
    script.push((BATTLE, 90, Input::KeyDown(D)));
    script.push((BATTLE, 110, Input::KeyUp(D)));

    // 面板內（前端暫停中）：F8 換到鍵盤頁，↓ 四次到第 1 人「右」，Enter 重綁，按 L；
    // 再按住 L 時按 Esc 關閉。
    let mut panel = vec![Input::KeyUp(Scan::new(0x44)), Input::KeyDown(Scan::new(0x42)), Input::KeyUp(Scan::new(0x42))];
    for _ in 0..4 {
        panel.push(Input::KeyDown(Scan::ext(0x50)));
        panel.push(Input::KeyUp(Scan::ext(0x50)));
    }
    panel.extend([Input::KeyDown(ENTER), Input::KeyUp(ENTER), Input::KeyDown(L), Input::KeyUp(L), Input::KeyDown(L)]);
    let mut timed: Vec<(u64, Input)> = panel.into_iter().enumerate().map(|(i, x)| (10_000 * S + i as u64 * 50_000, x)).collect();
    let close = 10_001 * S;
    timed.push((close, Input::KeyDown(Scan::new(0x01))));
    timed.push((close, Input::KeyUp(Scan::new(0x01))));

    let mut d = Desktop::new(VirtualPlatform::new(timed), 0);
    d.set_settings_file(path.clone(), true);
    let mut host = Scripted { d, script, counts: HashMap::new(), frames: Vec::new(), stop_at: 120 };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "沒有走到第 120 格");
    // 第 n 格（1 起）的 P1 x 與輸入（ds:3EBBh，1 = 右）。
    let x = |n: usize| host.frames[n - 1].0;
    let input = |n: usize| host.frames[n - 1].2;

    assert!(!host.d.panel.open && !host.d.paused(), "面板沒有關閉或沒有恢復");
    // 面板的按鍵（Enter 是第 2 人的拳、Esc 是原版的暫停）沒有進遊戲。
    assert!(host.frames.iter().all(|f| f.1 & 4 == 0), "原版暫停被觸發");
    // 關面板時 L 已按著：放開、再按下之前不生效。
    assert!((2..=62).all(|n| input(n) == 0), "面板中按住的 L 在關閉後就生效");
    // 重新按下的 L 是新的右鍵（第 62 格按下，下一格起生效；第 80 格放開）。
    assert!((63..=80).all(|n| input(n) == 1), "L 沒有成為右鍵");
    assert!(x(80) > x(62) + 40, "P1 沒有往右走：{} → {}", x(62), x(80));
    // D 不再是右鍵。
    assert!((81..=120).all(|n| input(n) == 0), "放開 L 後仍有輸入，或舊的右鍵 D 仍有作用");

    // 設定原子寫回：只有 settings.json，沒有留下暫存檔；讀回後第 1 人「右」是 L。
    let leftovers: Vec<String> = std::fs::read_dir(&save)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .filter(|n| n.starts_with(".settings-"))
        .collect();
    assert!(leftovers.is_empty(), "留下暫存檔 {leftovers:?}");
    let (s, problem) = Settings::load(&path);
    assert_eq!(problem, None);
    assert_eq!(s.keyboard[0][4], "L");
    assert_eq!(&s, host.d.router.settings());
}
