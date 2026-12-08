//! HD 呈現的整合測試（規格 053 E）：從正常進入點經標題、雙打選角（兩名斬）進入對戰，
//! 對戰中以 F12 切換原貌／HD。需要原版（SF_ORIG）與 Go 版素材（`assets/hd`）；缺少就略過。
//!
//! - 切換不改遊戲：每個對戰格的記憶體與 DAC 雜湊、每個送出畫格的原貌像素，都與沒有 HD 的
//!   執行相同。
//! - HD 畫格：照原版畫的點（介面、影子……）在 HD 畫格中與原貌同色；背景與原貌放大不同。
//! - 缺件：角色圖集不在時，所有畫格退回原貌，原因寫明。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sf_desktop::hd::assets::{background_defs, Assets};
use sf_desktop::hd::Hd;
use sf_desktop::keyboard::Scan;
use sf_desktop::screen::Frame;
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{run, Desktop, Input};
use sf_machine::hash::Fnv64;
use sf_machine::{AudioRequest, DrawEvent, Event, Flow, Halt, Host, Machine, ReadKind};

const BATTLE: u32 = 0x15D9F;
const ENTER: Scan = Scan::new(0x1C);
const F12: Scan = Scan::new(0x58);

#[derive(Default)]
struct Record {
    /// 每個對戰格的記憶體與 DAC 雜湊。
    states: Vec<u64>,
    /// 每個送出畫格的原貌像素雜湊與有沒有 HD。
    presents: Vec<(u64, bool)>,
    /// HD 畫格的核對：照原版畫的點數、背景與原貌放大不同的比例（千分比）。
    checks: Vec<(u64, usize, u32)>,
    scenes: Vec<u8>,
    sprites: usize,
    /// HD 最後的狀態文字。
    reason: String,
}

struct Scripted {
    d: Desktop<VirtualPlatform>,
    script: Vec<(u32, u64, Input)>,
    counts: HashMap<u32, u64>,
    stop_at: u64,
    /// 在這些對戰格等 HD 素材載入與縮放完成（虛擬時鐘比載入快得多）。
    wait_at: &'static [u64],
    rec: Record,
}

fn frame_hash(f: &Frame) -> u64 {
    let mut h = Fnv64::default();
    for p in &f.pixels {
        h.write(&p.to_le_bytes());
    }
    h.write(&f.border.to_le_bytes());
    h.finish()
}

impl Scripted {
    /// 最後送出的畫格有 HD 時，核對照原版畫的點與背景。
    fn check(&mut self, n: u64) {
        let (Some(hd), Some(frame)) = (self.d.hd.as_ref(), self.d.platform.last.as_ref()) else { return };
        let Some(pic) = frame.hd.as_ref() else { return };
        let Some((scene, start, height)) = hd.shown() else { return };
        let (w, h) = (pic.w as i32, pic.h as i32);
        let mut points = 0;
        for (off, _) in hd.written() {
            let (bx, by) = ((off % 320) as i32, (off / 320) as i32);
            if by < start || by >= start + height {
                continue;
            }
            let y = by - start;
            let want = frame.pixels[(y * 320 + bx) as usize];
            for oy in (y * h).div_euclid(200)..((y + 1) * h).div_euclid(200).min(h) {
                for ox in (bx * w).div_euclid(320)..((bx + 1) * w).div_euclid(320) {
                    let got = pic.px[(oy * w + ox) as usize];
                    assert_eq!(got, want, "第 {n} 格：緩衝 ({bx}, {by}) 的原版點在 HD 畫格 ({ox}, {oy}) 是 {got:06X}，原貌 {want:06X}");
                }
            }
            points += 1;
        }
        let mut differ = 0u64;
        for oy in 0..h {
            for ox in 0..w {
                let o = frame.pixels[((oy * 200 / h) * 320 + ox * 320 / w) as usize];
                differ += (pic.px[(oy * w + ox) as usize] != o) as u64;
            }
        }
        self.rec.checks.push((n, points, (differ * 1000 / (w * h) as u64) as u32));
        // 同一格的原貌放大與 HD 存到 SF_WORK/hd-shots（只在本機工作區，不進版控）。
        if let (Some(work), true) = (std::env::var_os("SF_WORK"), [100, 150, 300].contains(&n)) {
            let dir = Path::new(&work).join("hd-shots");
            std::fs::create_dir_all(&dir).unwrap();
            let mut original = Vec::with_capacity((w * h * 3) as usize);
            let mut hd_rgb = Vec::with_capacity((w * h * 3) as usize);
            for oy in 0..h {
                for ox in 0..w {
                    let o = frame.pixels[((oy * 200 / h) * 320 + ox * 320 / w) as usize];
                    original.extend_from_slice(&[(o >> 16) as u8, (o >> 8) as u8, o as u8]);
                    let p = pic.px[(oy * w + ox) as usize];
                    hd_rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
                }
            }
            for (name, data) in [("original", original), ("hd", hd_rgb)] {
                let f = std::fs::File::create(dir.join(format!("battle-{n:03}-{name}.png"))).unwrap();
                let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
                e.set_color(png::ColorType::Rgb);
                e.set_depth(png::BitDepth::Eight);
                e.write_header().unwrap().write_image_data(&data).unwrap();
            }
        }
        self.rec.scenes.push(scene);
        self.rec.sprites += hd.sprites().len();
    }
}

impl Host for Scripted {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let n = {
            let c = self.counts.entry(site).or_insert(0);
            *c += 1;
            *c
        };
        if site == BATTLE {
            let mut h = Fnv64::default();
            h.write(m.mem.slice(0, sf_machine::memory::SIZE));
            h.write(&m.vga.dac);
            self.rec.states.push(h.finish());
            if self.wait_at.contains(&n) {
                if let Some(hd) = self.d.hd.as_mut() {
                    assert!(hd.wait_loaded(std::time::Duration::from_secs(120)), "HD 素材 120 秒內沒有載完");
                }
            }
            if n % 10 == 0 {
                self.check(n);
            }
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

    fn draw_event(&mut self, e: &DrawEvent, m: &Machine) {
        self.d.draw_event(e, m)
    }
}

fn tap(script: &mut Vec<(u32, u64, Input)>, site: u32, n: u64, key: Scan) {
    script.push((site, n, Input::KeyDown(key)));
    script.push((site, n + 2, Input::KeyUp(key)));
}

/// 標題 → 雙打 → 兩人都選斬（同 tests/panel.rs），對戰中兩人走近、出拳。
fn base_script() -> Vec<(u32, u64, Input)> {
    let mut script = Vec::new();
    tap(&mut script, 0x102D5, 10, Scan::new(0x4D));
    script.push((0x102D5, 20, Input::KeyDown(ENTER)));
    script.push((0x1110B, 1, Input::KeyUp(ENTER)));
    tap(&mut script, 0x1110B, 5, ENTER);
    script.push((0x1110B, 10, Input::KeyDown(ENTER)));
    script.push((BATTLE, 1, Input::KeyUp(ENTER)));
    // P1：D 右走、Tab 出拳；P2：數字鍵盤 4 左走、Enter 出拳。
    script.push((BATTLE, 20, Input::KeyDown(Scan::new(0x20))));
    script.push((BATTLE, 90, Input::KeyUp(Scan::new(0x20))));
    script.push((BATTLE, 30, Input::KeyDown(Scan::new(0x4B))));
    script.push((BATTLE, 100, Input::KeyUp(Scan::new(0x4B))));
    for k in 0..8 {
        tap(&mut script, BATTLE, 110 + k * 25, Scan::new(0x0F));
        tap(&mut script, BATTLE, 120 + k * 25, ENTER);
    }
    script
}

fn play(name: &str, hd: Option<Hd>, extra: &[(u32, u64, Input)], stop_at: u64) -> Option<Record> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    let save = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();
    let mut script = base_script();
    script.extend_from_slice(extra);
    let mut platform = VirtualPlatform::new(Vec::new());
    let hashes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = hashes.clone();
    platform.on_present = Some(Box::new(move |_, f: &Frame| sink.borrow_mut().push((frame_hash(f), f.hd.is_some()))));
    let mut d = Desktop::new(platform, 0);
    d.hd = hd;
    let mut host = Scripted { d, script, counts: HashMap::new(), stop_at, wait_at: &[40, 45, 50], rec: Record::default() };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "{name}：沒有走到第 {stop_at} 格");
    let mut rec = host.rec;
    rec.presents = hashes.borrow().clone();
    if let Some(hd) = host.d.hd.as_ref() {
        rec.reason = hd.reason.clone();
        let s = hd.stats;
        if s.paints > 0 {
            eprintln!(
                "{name}：HD 重畫 {} 次（1280×960），平均 {} µs，最長 {} µs，超過 14.3 ms 的 {} 次；最後狀態：{}",
                s.paints,
                s.total_us / s.paints,
                s.max_us,
                s.slow,
                hd.reason
            );
        } else {
            eprintln!("{name}：沒有 HD 畫格；最後狀態：{}", hd.reason);
        }
    }
    Some(rec)
}

fn assets_dir() -> PathBuf {
    std::env::var_os("SF_HD")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/hd"))
}

fn load(dir: &Path) -> Option<Hd> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    if !dir.join("characters/manifest.json").is_file() {
        return None;
    }
    Some(Hd::new(Assets::load(dir, &orig).expect("HD 素材核對")))
}

#[test]
fn toggle_keeps_game_and_matches_original_writes() {
    let Some(base) = play("sf-desktop-hd-base", None, &[], 360) else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let Some(mut hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 HD 素材");
        return;
    };
    hd.set_enabled(false);
    // 第 30 格開 HD，第 200 格切回原貌，第 230 格再開。
    let mut extra = Vec::new();
    for n in [30, 200, 230] {
        tap(&mut extra, BATTLE, n, F12);
    }
    let rec = play("sf-desktop-hd-toggle", Some(hd), &extra, 360).unwrap();

    assert_eq!(rec.states.len(), base.states.len());
    for (i, (a, b)) in rec.states.iter().zip(&base.states).enumerate() {
        assert_eq!(a, b, "第 {} 個對戰格的遊戲狀態與沒有 HD 時不同", i + 1);
    }
    let original: Vec<u64> = rec.presents.iter().map(|p| p.0).collect();
    let want: Vec<u64> = base.presents.iter().map(|p| p.0).collect();
    assert_eq!(original, want, "原貌畫格與沒有 HD 時不同");

    let hd_frames = rec.presents.iter().filter(|p| p.1).count();
    eprintln!(
        "送出 {} 個畫格，HD {hd_frames} 個；核對 {} 格，場景 {:?}，HD 角色圖 {} 張",
        rec.presents.len(),
        rec.checks.len(),
        rec.scenes.iter().collect::<std::collections::BTreeSet<_>>(),
        rec.sprites
    );
    for (n, points, differ) in &rec.checks {
        eprintln!("  第 {n} 格：原版點 {points}，與原貌放大不同 {differ}‰");
    }
    assert!(hd_frames > 100, "HD 畫格太少：{hd_frames}");
    assert!(rec.checks.len() >= 15, "核對的 HD 畫格太少：{}", rec.checks.len());
    // 第 200–230 格切回原貌：這段核對不到 HD。
    assert!(rec.checks.iter().all(|c| !(201..230).contains(&c.0)), "切回原貌後仍有 HD 畫格");
    assert!(rec.checks.iter().any(|c| c.0 > 240), "再開 HD 後沒有 HD 畫格");
    assert!(rec.checks.iter().all(|c| c.1 > 1000), "照原版畫的點（介面）太少");
    assert!(rec.checks.iter().all(|c| c.2 > 300), "HD 畫格與原貌放大太接近");
    assert!(rec.sprites >= rec.checks.len() * 2, "HD 角色圖太少");
}

#[test]
fn missing_character_art_falls_back() {
    let src = assets_dir();
    if std::env::var("SF_ORIG").is_err() || !src.join("characters/manifest.json").is_file() {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    }
    // 只放清單與背景圖，不放角色圖集。
    let dir = std::env::temp_dir().join("sf-desktop-hd-missing-assets");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("characters")).unwrap();
    std::fs::copy(src.join("characters/manifest.json"), dir.join("characters/manifest.json")).unwrap();
    for d in background_defs().unwrap() {
        let to = dir.join(&d.image_file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(src.join(&d.image_file), to).unwrap();
    }
    let hd = load(&dir).unwrap();
    let base = play("sf-desktop-hd-missing-base", None, &[], 120).unwrap();
    let rec = play("sf-desktop-hd-missing", Some(hd), &[], 120).unwrap();
    assert_eq!(rec.states, base.states, "缺件時遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>()
    );
    assert!(rec.presents.iter().all(|p| !p.1), "缺件時仍有 HD 畫格");
    assert!(rec.checks.is_empty());
    assert!(rec.reason.contains("角色無法載入"), "退回原因：{}", rec.reason);
}
