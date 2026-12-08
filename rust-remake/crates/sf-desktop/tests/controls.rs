//! 第二期輸入路由的整合測試（規格 053 B）：從正常進入點經標題、雙打選角進入對戰，以快捷鍵
//! 出斬的招式，檢查原版的動作路徑；再驗前端暫停不推進遊戲時間、也不觸發原版的暫停。
//! 需要原版（SF_ORIG）；缺少就略過。
//!
//! 輸入依同步點計數注入（與對拍的 `sf-rust-input/1` 腳本同義），所以結果與虛擬時鐘的細節無關。

use std::collections::HashMap;
use std::path::PathBuf;

use sf_desktop::keyboard::Scan;
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{run, Desktop, Input};
use sf_machine::{AudioRequest, Event, Flow, Halt, Host, Machine, ReadKind, DATA_SEG};

const S: u64 = 1_000_000;
const BATTLE: u32 = 0x15D9F;
const ESC: Scan = Scan::new(0x01);

/// 依同步點計數注入輸入的外層 Host；每格記下兩人的動作路徑（ds:16EAh、16EBh）與 ds:3EF1h。
struct Scripted {
    d: Desktop<VirtualPlatform>,
    script: Vec<(u32, u64, Input)>,
    counts: HashMap<u32, u64>,
    frames: Vec<(u8, u8, u8)>,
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
            self.frames.push((m.mem.r8(DATA_SEG, 0x16EA), m.mem.r8(DATA_SEG, 0x16EB), m.mem.r8(DATA_SEG, 0x3EF1)));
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

/// 第 `from` 格（1 起）之後 `within` 格內，`pick` 取出的路徑是否出現 `want`。
fn reached(frames: &[(u8, u8, u8)], from: usize, within: usize, pick: impl Fn(&(u8, u8, u8)) -> u8, want: u8) -> bool {
    frames.iter().skip(from).take(within).any(|f| pick(f) == want)
}

#[test]
fn quick_moves_and_frontend_pause_in_versus() {
    let Some(orig) = std::env::var("SF_ORIG").ok().map(PathBuf::from) else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let save = std::env::temp_dir().join("sf-desktop-controls");
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();

    let mut script = Vec::new();
    // 標題選單按右進雙打、Enter 進選角（同 select-versus-v1）。
    tap(&mut script, 0x102D5, 10, Scan::new(0x4D));
    script.push((0x102D5, 20, Input::KeyDown(Scan::new(0x1C))));
    script.push((0x1110B, 1, Input::KeyUp(Scan::new(0x1C))));
    // P1 游標在 0（斬）直接選；P2 游標停在 P1 選的位置，也直接選。選角在 P2 按下後就結束，
    // 放開在對戰第 1 格送：對戰中 Enter 是 P2 的拳，按著不放時鍵盤不會回到全放開。
    tap(&mut script, 0x1110B, 5, Scan::new(0x1C));
    script.push((0x1110B, 10, Input::KeyDown(Scan::new(0x1C))));
    script.push((BATTLE, 1, Input::KeyUp(Scan::new(0x1C))));
    // 對戰：P1 快捷 1（數字 1，天雷斬），P2 快捷 2（數字 8，旋風腿），P1 快捷 3（數字 3，鐵頭功）。
    tap(&mut script, BATTLE, 40, Scan::new(0x02));
    tap(&mut script, BATTLE, 80, Scan::new(0x09));
    tap(&mut script, BATTLE, 120, Scan::new(0x04));
    // 第 160 格按 Esc：前端暫停；虛擬時間 10000 秒時再按一次繼續。
    script.push((BATTLE, 160, Input::KeyDown(ESC)));
    let platform = VirtualPlatform::new(vec![(10_000 * S, Input::KeyDown(ESC)), (10_000 * S + 80_000, Input::KeyUp(ESC))]);
    let mut d = Desktop::new(platform, 0);
    d.watch = Some(BATTLE);
    let mut host = Scripted { d, script, counts: HashMap::new(), frames: Vec::new(), stop_at: 200 };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "沒有走到第 200 格");
    let f = &host.frames;

    // 規格 004：天雷斬 24h、旋風腿 23h、鐵頭功 22h（兩人相同）。
    assert!(reached(f, 40, 20, |x| x.0, 0x24), "P1 天雷斬沒有進路徑 24h");
    assert!(reached(f, 80, 20, |x| x.1, 0x23), "P2 旋風腿沒有進路徑 23h");
    assert!(reached(f, 120, 30, |x| x.0, 0x22), "P1 鐵頭功沒有進路徑 22h");
    // 前端暫停不送 Esc：原版的暫停位元（ds:3EF1h 位元 2）一直沒有設起。
    assert!(f.iter().all(|x| x.2 & 4 == 0), "原版暫停被觸發");
    // 暫停的一萬秒不算進遊戲時間：相鄰兩格的間隔都在一秒內。
    let t = &host.d.watched;
    assert_eq!(t.len(), 199);
    let gap = t.windows(2).map(|w| w[1] - w[0]).max().unwrap();
    assert!(gap < S, "最大間隔 {gap} µs");
    assert!(!host.d.paused());
}
