//! 以虛擬時鐘從正常進入點執行桌面 Host：速度模型、標題選單鍵盤操作與正常離開。
//! 需要原版（SF_ORIG）；缺少就略過。

use std::path::{Path, PathBuf};

use sf_desktop::keyboard::Scan;
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{clock, run, Desktop, Input};
use sf_machine::Halt;

const S: u64 = 1_000_000;

fn orig() -> Option<PathBuf> {
    std::env::var("SF_ORIG").ok().map(PathBuf::from)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-desktop-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tap(script: &mut Vec<(u64, Input)>, at: u64, key: Scan) {
    script.push((at, Input::KeyDown(key)));
    script.push((at + 80_000, Input::KeyUp(key)));
}

/// 原版目錄每個檔案的內容。
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap()))
        .collect();
    out.sort();
    out
}

/// 標題閒置後進入展示對戰：對戰每格等一個 BIOS tick，速度等於 18.2065 Hz。
#[test]
fn idle_title_demo_runs_at_bios_tick_rate() {
    let Some(orig) = orig() else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let before = snapshot(&orig);
    let platform = VirtualPlatform::new(vec![(90 * S, Input::Quit)]);
    let mut d = Desktop::new(platform, 0);
    d.watch = Some(0x15D9F);
    let halt = run(&orig, &scratch("demo"), &mut d).expect("載入");
    assert_eq!(halt, Halt::Quit);
    let title = d.stats.get(&0x102CA).expect("沒有到標題選單");
    let frames = d.stats.get(&0x15D9F).expect("沒有進入展示對戰");
    eprintln!("標題 {:.2} s；對戰 {} 格，{:.2}–{:.2} s；畫面 {} 次", title.first as f64 / S as f64, frames.count,
        frames.first as f64 / S as f64, frames.last as f64 / S as f64, d.frames);
    assert!(frames.count > 100);
    // 相鄰兩格的開頭隔一個 BIOS tick；回合之間的開場與收場另有等待，間隔較長。
    let gaps: Vec<u64> = d.watched.windows(2).map(|w| clock::ticks_at(w[1]) - clock::ticks_at(w[0])).collect();
    let one = gaps.iter().filter(|&&g| g == 1).count();
    eprintln!("間隔一個 tick 的有 {one} / {}；其餘 {:?}", gaps.len(), gaps.iter().filter(|&&g| g != 1).collect::<Vec<_>>());
    assert!(!gaps.contains(&0), "同一個 tick 內跑了兩格");
    assert!(one * 10 >= gaps.len() * 9, "間隔一個 tick 的格數不到九成");
    // 畫面以約 70 Hz 送出。
    let expect = clock::retraces_at(90 * S);
    assert!(d.frames + 2 >= expect && d.frames <= expect + 1, "畫面 {} 次，預期約 {expect}", d.frames);
    assert_eq!(before, snapshot(&orig), "原版目錄被改寫");
}

/// 標題選單以左鍵從第 0 項循環到第 3 項（離開），按 Enter 正常結束。
#[test]
fn title_quit_with_keyboard() {
    let Some(orig) = orig() else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    // 先量出標題選單出現的時刻；同樣的輸入下虛擬時鐘的結果固定。
    let mut d = Desktop::new(VirtualPlatform::new(vec![(30 * S, Input::Quit)]), 0);
    assert_eq!(run(&orig, &scratch("quit-probe"), &mut d).expect("載入"), Halt::Quit);
    let t = d.stats.get(&0x102CA).expect("沒有到標題選單").first;

    let mut script = Vec::new();
    tap(&mut script, t + S, Scan::ext(0x4B)); // 灰色左鍵
    tap(&mut script, t + 2 * S, Scan::new(0x1C));
    script.push((t + 20 * S, Input::Quit));
    let mut d = Desktop::new(VirtualPlatform::new(script), 0);
    let halt = run(&orig, &scratch("quit"), &mut d).expect("載入");
    assert!(matches!(halt, Halt::Exit(_)), "停在 {halt:?}");
    assert!(d.stats.contains_key(&0x10847), "沒有經過離開路徑");
    assert!(!d.stats.contains_key(&0x15D16), "誤入對戰");
}
