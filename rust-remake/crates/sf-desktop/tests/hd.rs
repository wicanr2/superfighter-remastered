//! HD 呈現的整合測試（規格 053 E）：從正常進入點經標題、雙打選角（兩名斬）進入對戰，
//! 對戰中以 F12 切換原貌／HD。需要原版（SF_ORIG）與 Go 版素材（`assets/hd`）；缺少就略過。
//!
//! - 切換不改遊戲：每個對戰格的記憶體與 DAC 雜湊、每個送出畫格的原貌像素，都與沒有 HD 的
//!   執行相同。
//! - HD 畫格：照原版畫的點（介面、影子……）在 HD 畫格中與原貌同色；背景與原貌放大不同。
//! - 缺件：角色圖集不在時，所有畫格退回原貌，原因寫明。
//! - 合成執行緒（規格 058）：顯示的 HD 畫格都是同步合成在較早某一格畫出的畫格。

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
/// 15CFDh：開場一格（回合字樣的開合）。
const OPENING: u32 = 0x15CFD;
/// 136AFh：收場一格（倒地、勝利姿態）。
const OUTRO: u32 = 0x136AF;
/// 13963h：回合結束時在畫面中央寫勝負字樣（直接寫 A000h）。
const ANNOUNCE: u32 = 0x13963;
const ENTER: Scan = Scan::new(0x1C);
const F12: Scan = Scan::new(0x58);

#[derive(Default)]
struct Record {
    /// 每個對戰格的記憶體與 DAC 雜湊。
    states: Vec<u64>,
    /// 每個送出畫格的原貌像素雜湊與 HD 畫格的雜湊（沒有 HD 為 None）。
    presents: Vec<(u64, Option<u64>)>,
    /// 對戰第 50 格等素材載完時已送出的畫格數。
    loaded_at: Option<usize>,
    /// HD 畫格的核對：照原版畫的點數、背景與原貌放大不同的比例（千分比）。
    checks: Vec<(u64, usize, u32)>,
    scenes: Vec<u8>,
    sprites: usize,
    /// 換成柔邊黑影的影子數（各核對畫格合計）。
    shadows: usize,
    /// 換成 HD 的介面疊圖數（各核對畫格合計）。
    huds: usize,
    /// 換成 HD 字的字樣：（核對編號, 字樣）。
    banners: Vec<(u64, Vec<String>)>,
    /// 含送顯示後直寫（勝負字樣）的 HD 畫格：（核對編號, 直寫點數）。
    posted: Vec<(u64, usize)>,
    /// 宣告勝負（13963h）時的同步點序號。
    announced: Option<u64>,
    /// 最後一次沿用上一格時不經事件改變的點：（點數, 第一點, 最後一點）。
    untracked: (usize, u16, u16),
    /// 對戰格中 HD 狀態文字的變化：（對戰格, 文字）。
    battle_reasons: Vec<(u64, String)>,
    /// 開場格（15CFDh）中 HD 狀態文字的變化：（開場格, 文字）。
    opening_reasons: Vec<(u64, String)>,
    /// 收場格（136AFh）中 HD 狀態文字的變化。
    outro_reasons: Vec<(u64, String)>,
    /// 第一個對戰格時兩人的角色。
    characters: Option<(u8, u8)>,
    /// HD 畫格中出現過的角色本體：（玩家, 角色）。
    bodies: std::collections::BTreeSet<(u8, u8)>,
    /// HD 畫格中出現過的額外圖（飛行物、光效）：（角色, 圖號, 色盤組）。
    extras: std::collections::BTreeSet<(u8, u8, u8)>,
    /// 額外圖與用第二色盤的本體，連同核對編號。
    marked: Vec<(u64, sf_desktop::hd::ShownSprite)>,
    /// HD 畫格中出現過的勝利圖檔姿態：（角色, 圖號）。
    victory_poses: std::collections::BTreeSet<(u8, u8)>,
    /// 宣告之後 HD 狀態文字的變化。
    reasons: Vec<String>,
    /// HD 狀態文字的每次變化：（同步點序號, 同步點, 文字）。
    reason_log: Vec<(u64, u32, String)>,
    /// 認出整張畫面的同步點：（同步點序號, 同步點, HD 狀態文字, 送出的畫格有沒有 HD, 畫面）。
    screens: Vec<(u64, u32, String, bool, sf_desktop::hd::screens::Screen)>,
    /// HD 整張畫面與原貌放大不同的比例（千分比），依畫面種類。
    screen_differ: Vec<(String, u32)>,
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
    /// 宣告勝負之後再跑幾個同步點就停（0 表示不因此停）。
    after_announce: u64,
    /// 全部同步點的序號。
    total: u64,
    rec: Record,
    /// 對戰中每幾格核對一次。
    every: u64,
    /// 截圖檔名的前綴。
    tag: String,
    /// 標題與選角時等 HD 素材載入，並記錄每個同步點的整張畫面辨識結果。
    wait_screens: bool,
    /// 走到這個同步點的第幾次就停（不限對戰格數時用）。
    stop_site: Option<(u32, u64)>,
    /// 核對 HD 畫格與同一格的原貌。合成執行緒顯示的 HD 畫格比這一格早，不核對。
    checking: bool,
}

fn picture_hash(p: &sf_desktop::hd::Picture) -> u64 {
    let mut h = Fnv64::default();
    h.write(&p.w.to_le_bytes());
    h.write(&p.h.to_le_bytes());
    for q in &p.px {
        h.write(&q.to_le_bytes());
    }
    h.finish()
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
        if !self.checking {
            return;
        }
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
        // 第一張含勝負字樣的 HD 畫格也存。
        let first_post = n > 100_000 && hd.posted() > 0 && self.rec.posted.is_empty();
        // 第一張含勝利姿態的 HD 畫格也存。
        let first_victory = self.rec.victory_poses.is_empty() && hd.sprites().iter().any(|s| s.victory);
        let shot = [100, 150, 300, 200_020, 200_040, 200_060].contains(&n) || first_post || first_victory;
        if let (Some(work), true) = (std::env::var_os("SF_WORK"), shot) {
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
                let f = std::fs::File::create(dir.join(format!("{}-{n:03}-{name}.png", self.tag))).unwrap();
                let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
                e.set_color(png::ColorType::Rgb);
                e.set_depth(png::BitDepth::Eight);
                e.write_header().unwrap().write_image_data(&data).unwrap();
            }
        }
        self.rec.scenes.push(scene);
        let sprites = hd.sprites();
        self.rec.sprites += sprites.len();
        for s in &sprites {
            if s.body {
                self.rec.bodies.insert((s.side, s.character));
            } else {
                self.rec.extras.insert((s.character, s.slot, s.bank));
            }
            if !s.body || s.bank == 1 {
                self.rec.marked.push((n, *s));
            }
            if s.victory {
                self.rec.victory_poses.insert((s.character, s.slot));
            }
        }
        self.rec.shadows += hd.shadows();
        self.rec.huds += hd.huds().len();
        let banners = hd.banners();
        if !banners.is_empty() {
            self.rec.banners.push((n, banners));
        }
        if hd.posted() > 0 {
            self.rec.posted.push((n, hd.posted()));
        }
    }
}

/// 存原貌放大與 HD 兩張 PNG 到 SF_WORK/hd-shots（只在本機工作區，不進版控）。
fn save_pair(tag: &str, label: &str, frame: &Frame, pic: &sf_desktop::hd::Picture) {
    let Some(work) = std::env::var_os("SF_WORK") else { return };
    let dir = Path::new(&work).join("hd-shots");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (pic.w as usize, pic.h as usize);
    let mut original = Vec::with_capacity(w * h * 3);
    let mut hd_rgb = Vec::with_capacity(w * h * 3);
    for oy in 0..h {
        for ox in 0..w {
            let o = frame.pixels[(oy * 200 / h) * 320 + ox * 320 / w];
            original.extend_from_slice(&[(o >> 16) as u8, (o >> 8) as u8, o as u8]);
            let p = pic.px[oy * w + ox];
            hd_rgb.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        }
    }
    for (name, data) in [("original", original), ("hd", hd_rgb)] {
        let f = std::fs::File::create(dir.join(format!("{tag}-{label}-{name}.png"))).unwrap();
        let mut e = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&data).unwrap();
    }
}

impl Scripted {
    /// 標題與選角：素材載入中就等載完（虛擬時鐘比載入快得多）；記錄認出的畫面。每種畫面
    /// 第一張 HD 畫格量與原貌放大不同的比例並存圖。
    fn screen_frame(&mut self, site: u32) {
        let Some(hd) = self.d.hd.as_mut() else { return };
        if hd.reason.contains("載入中") || hd.reason.contains("縮放中") {
            assert!(hd.wait_loaded(std::time::Duration::from_secs(120)), "畫面 HD 素材 120 秒內沒有載完");
        }
        let Some(frame) = self.d.platform.last.as_ref() else { return };
        let Some(s) = hd.screen() else { return };
        self.rec.screens.push((self.total, site, hd.reason.clone(), frame.hd.is_some(), s.clone()));
        let Some(pic) = frame.hd.as_ref() else { return };
        let label = match s {
            sf_desktop::hd::screens::Screen::Result(r) if r.continued.is_some() => "continue".to_string(),
            _ => format!("{:?}", s.kind()).to_lowercase(),
        };
        if self.rec.screen_differ.iter().any(|d| d.0 == label) {
            return;
        }
        let (w, h) = (pic.w as usize, pic.h as usize);
        let mut differ = 0usize;
        for oy in 0..h {
            for ox in 0..w {
                differ += (pic.px[oy * w + ox] != frame.pixels[(oy * 200 / h) * 320 + ox * 320 / w]) as usize;
            }
        }
        self.rec.screen_differ.push((label.clone(), (differ * 1000 / (w * h)) as u32));
        save_pair(&self.tag, &label, frame, pic);
    }
}

impl Host for Scripted {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let n = {
            let c = self.counts.entry(site).or_insert(0);
            *c += 1;
            *c
        };
        self.total += 1;
        if let Some(hd) = self.d.hd.as_ref() {
            if self.rec.reason_log.last().map(|r| &r.2) != Some(&hd.reason) {
                self.rec.reason_log.push((self.total, site, hd.reason.clone()));
            }
        }
        if self.wait_screens {
            self.screen_frame(site);
        }
        if site == ANNOUNCE && self.rec.announced.is_none() {
            self.rec.announced = Some(self.total);
        }
        if let Some(a) = self.rec.announced {
            // 宣告之後不再有對戰格：每個同步點核對最後送出的畫格，序號從 100000 起。
            if self.total > a && site != BATTLE {
                self.check(100_000 + self.total - a);
                if let Some(hd) = self.d.hd.as_ref() {
                    if self.rec.reasons.last() != Some(&hd.reason) {
                        self.rec.reasons.push(hd.reason.clone());
                    }
                }
            }
            if self.after_announce > 0 && self.total >= a + self.after_announce {
                return Err(Halt::Quit);
            }
        }
        if site == OPENING {
            if n <= 8 {
                if let Some(hd) = self.d.hd.as_mut() {
                    assert!(hd.wait_loaded(std::time::Duration::from_secs(120)), "HD 素材 120 秒內沒有載完");
                }
            }
            if let Some(hd) = self.d.hd.as_ref() {
                if self.rec.opening_reasons.last().map(|r| &r.1) != Some(&hd.reason) {
                    self.rec.opening_reasons.push((n, hd.reason.clone()));
                }
            }
            // 開場每格等一次回掃，這時送出的是上一格：核對編號從 200000 起。
            self.check(200_000 + n);
        }
        if site == OUTRO {
            if let Some(hd) = self.d.hd.as_ref() {
                if self.rec.outro_reasons.last().map(|r| &r.1) != Some(&hd.reason) {
                    self.rec.outro_reasons.push((n, hd.reason.clone()));
                }
            }
            // 收場（倒地、勝利姿態）同樣每格一次回掃：核對編號從 300000 起。
            self.check(300_000 + n);
        }
        if site == BATTLE {
            if n == 1 {
                let r = |off| m.mem.r16(sf_machine::DATA_SEG, off) as u8;
                self.rec.characters = Some((r(sf_game::ds::FIGHTER_P1), r(sf_game::ds::FIGHTER_P2)));
            }
            let mut h = Fnv64::default();
            h.write(m.mem.slice(0, sf_machine::memory::SIZE));
            h.write(&m.vga.dac);
            self.rec.states.push(h.finish());
            if self.wait_at.contains(&n) {
                if let Some(hd) = self.d.hd.as_mut() {
                    assert!(hd.wait_loaded(std::time::Duration::from_secs(120)), "HD 素材 120 秒內沒有載完");
                }
            }
            if n == 50 {
                self.rec.loaded_at = Some(self.d.platform.presents as usize);
            }
            if let Some(hd) = self.d.hd.as_ref() {
                if self.rec.battle_reasons.last().map(|r| &r.1) != Some(&hd.reason) {
                    self.rec.battle_reasons.push((n, hd.reason.clone()));
                }
            }
            if n % self.every == 0 {
                self.check(n);
            }
            if n >= self.stop_at {
                return Err(Halt::Quit);
            }
        }
        if self.stop_site.is_some_and(|(s, k)| s == site && n >= k) {
            return Err(Halt::Quit);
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

fn play(name: &str, hd: Option<Hd>, extra: &[(u32, u64, Input)], stop_at: u64, after_announce: u64) -> Option<Record> {
    let mut script = base_script();
    script.extend_from_slice(extra);
    play_script(name, hd, script, stop_at, after_announce, 10)
}

/// 照 `script` 從進入點跑到第 `stop_at` 個對戰格，或宣告勝負後再 `after_announce` 個同步點；
/// 對戰中每 `every` 格核對一次 HD 畫格。
fn play_script(
    name: &str,
    hd: Option<Hd>,
    script: Vec<(u32, u64, Input)>,
    stop_at: u64,
    after_announce: u64,
    every: u64,
) -> Option<Record> {
    run_script(name, hd, script, stop_at, after_announce, every, None)
}

/// 同 [`play_script`]，另可停在 `stop_site`（同步點, 第幾次）。
#[allow(clippy::too_many_arguments)]
fn run_script(
    name: &str,
    hd: Option<Hd>,
    script: Vec<(u32, u64, Input)>,
    stop_at: u64,
    after_announce: u64,
    every: u64,
    stop_site: Option<(u32, u64)>,
) -> Option<Record> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    let save = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();
    let mut platform = VirtualPlatform::new(Vec::new());
    // SF_HD_PICTURE=寬x高：改變 HD 合成的畫格大小，量大螢幕的重畫耗時（規格 053 E）。
    platform.picture = std::env::var("SF_HD_PICTURE").ok().and_then(|v| {
        let (w, h) = v.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    let picture = platform.picture.unwrap_or((1280, 960));
    let hashes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = hashes.clone();
    platform.on_present = Some(Box::new(move |_, f: &Frame| sink.borrow_mut().push((frame_hash(f), f.hd.as_deref().map(picture_hash)))));
    let checking = !hd.as_ref().is_some_and(|h| h.threaded());
    let mut d = Desktop::new(platform, 0);
    d.hd = hd;
    let mut host = Scripted { d, script, counts: HashMap::new(), stop_at, wait_at: &[40, 45, 50], after_announce, total: 0, rec: Record::default(), tag: name.to_string(), every, wait_screens: name.contains("screens"), stop_site, checking };
    let halt = run(&orig, &save, &mut host).expect("載入");
    assert_eq!(halt, Halt::Quit, "{name}：沒有走到第 {stop_at} 格");
    let mut rec = host.rec;
    rec.presents = hashes.borrow().clone();
    if let Some(hd) = host.d.hd.as_ref() {
        rec.reason = hd.reason.clone();
        rec.untracked = hd.untracked;
        let s = hd.stats;
        if s.paints > 0 {
            eprintln!(
                "{name}：HD 重畫 {} 次（{}×{}），平均 {} µs，最長 {} µs，超過 14.3 ms 的 {} 次；最後狀態：{}",
                s.paints,
                picture.0,
                picture.1,
                s.total_us / s.paints,
                s.max_us,
                s.slow,
                hd.reason
            );
        } else {
            eprintln!("{name}：沒有 HD 畫格；最後狀態：{}", hd.reason);
        }
        let c = hd.calls;
        if c.paints > 0 {
            eprintln!(
                "{name}：模擬執行緒上合成呼叫 {} 次（{}），平均 {} µs，最長 {} µs，超過 14.3 ms 的 {} 次；略過 {} 份",
                c.paints,
                if hd.threaded() { "合成執行緒" } else { "同步合成" },
                c.total_us / c.paints,
                c.max_us,
                c.slow,
                hd.skipped()
            );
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
    let Some(base) = play("sf-desktop-hd-base", None, &[], 360, 0) else {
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
    let rec = play("sf-desktop-hd-toggle", Some(hd), &extra, 360, 0).unwrap();

    assert_eq!(rec.states.len(), base.states.len());
    for (i, (a, b)) in rec.states.iter().zip(&base.states).enumerate() {
        assert_eq!(a, b, "第 {} 個對戰格的遊戲狀態與沒有 HD 時不同", i + 1);
    }
    let original: Vec<u64> = rec.presents.iter().map(|p| p.0).collect();
    let want: Vec<u64> = base.presents.iter().map(|p| p.0).collect();
    assert_eq!(original, want, "原貌畫格與沒有 HD 時不同");

    let hd_frames = rec.presents.iter().filter(|p| p.1.is_some()).count();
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
    eprintln!("對戰中的 HD 狀態：{:?}", rec.battle_reasons);
    assert!(hd_frames > 100, "HD 畫格太少：{hd_frames}");
    assert!(rec.checks.len() >= 15, "核對的 HD 畫格太少：{}", rec.checks.len());
    // 第 200–230 格切回原貌：這段核對不到 HD。
    assert!(rec.checks.iter().all(|c| !(201..230).contains(&c.0)), "切回原貌後仍有 HD 畫格");
    assert!(rec.checks.iter().any(|c| c.0 > 240), "再開 HD 後沒有 HD 畫格");
    assert!(rec.checks.iter().all(|c| c.2 > 300), "HD 畫格與原貌放大太接近");
    assert!(rec.sprites >= rec.checks.len() * 2, "HD 角色圖太少");
    assert_eq!(rec.shadows, rec.checks.len() * 2, "每個 HD 畫格兩人的影子都應換成柔邊黑影");
    assert_eq!(rec.huds, rec.checks.len(), "每個 HD 畫格的介面都應換成 HD");
}

/// 合成執行緒（規格 058）：同一個切換腳本以同步合成與合成執行緒各跑一次。兩者的遊戲狀態與原貌
/// 畫格都與沒有 HD 時相同。合成執行緒顯示的 HD 畫格，都與同步合成在較早某一格畫出的畫格逐點相同，
/// 且那一格到這一格之間同步合成沒有退回原貌的畫格。
///
/// 素材在載入執行緒以實際時間載入，兩次執行載完的畫格可能差幾格：先載完的一方會畫出另一方還在
/// 載入、沒有畫的畫格。所以從對戰第 50 格（等素材載完）之後，合成執行緒第一次顯示同步合成畫過的
/// 畫格開始核對，之後每一格都要符合；之前追趕的格數另列，不得超過 30 格。
#[test]
fn thread_painting_shows_finished_frames() {
    let Some(base) = play("sf-desktop-hd-thread-base", None, &[], 360, 0) else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let dir = assets_dir();
    let (Some(mut inline), Some(mut threaded)) = (load(&dir), load(&dir)) else {
        eprintln!("略過：缺 HD 素材");
        return;
    };
    inline.set_enabled(false);
    threaded.set_enabled(false);
    threaded.paint_in_thread();
    // 第 30 格開 HD，第 200 格切回原貌，第 230 格再開（同切換測試）。
    let mut extra = Vec::new();
    for n in [30, 200, 230] {
        tap(&mut extra, BATTLE, n, F12);
    }
    let a = play("sf-desktop-hd-thread-inline", Some(inline), &extra, 360, 0).unwrap();
    let b = play("sf-desktop-hd-thread", Some(threaded), &extra, 360, 0).unwrap();
    let want: Vec<u64> = base.presents.iter().map(|p| p.0).collect();
    for (rec, label) in [(&a, "同步合成"), (&b, "合成執行緒")] {
        assert_eq!(rec.states.len(), base.states.len(), "{label}：對戰格數與沒有 HD 時不同");
        if let Some(k) = rec.states.iter().zip(&base.states).position(|(x, y)| x != y) {
            panic!("{label}：第 {} 個對戰格的遊戲狀態與沒有 HD 時不同", k + 1);
        }
        let got: Vec<u64> = rec.presents.iter().map(|p| p.0).collect();
        assert!(got == want, "{label}：原貌畫格與沒有 HD 時不同");
    }
    let loaded = a.loaded_at.max(b.loaded_at).expect("沒有走到對戰第 50 格");
    let seen = |i: usize, ph: u64| (0..i).rev().map(|j| a.presents[j].1).take_while(|p| p.is_some()).any(|p| p == Some(ph));
    let from = (loaded..b.presents.len())
        .find(|&i| a.presents[i].1.is_some() && b.presents[i].1.is_some_and(|ph| seen(i, ph)))
        .expect("合成執行緒沒有顯示同步合成畫過的畫格");
    let catch_up = b.presents[loaded..from].iter().filter(|p| p.1.is_some()).count();
    eprintln!("素材載完（第 {loaded} 格）後，合成執行緒先顯示 {catch_up} 格同步合成沒有畫的畫格，第 {from} 格起核對");
    assert!(catch_up <= 30, "合成執行緒追趕太久：{catch_up} 格");
    let mut lags = Vec::new();
    let mut distinct = std::collections::HashSet::new();
    for i in from..b.presents.len() {
        let Some(ph) = b.presents[i].1 else { continue };
        assert!(a.presents[i].1.is_some(), "第 {i} 個畫格：同步合成退回原貌，合成執行緒仍顯示 HD");
        let mut j = i;
        let lag = loop {
            assert!(j > 0, "第 {i} 個畫格的 HD 不是同步合成畫過的畫格");
            j -= 1;
            match a.presents[j].1 {
                Some(q) if q == ph => break i - j,
                Some(_) => {}
                None => {
                    // 失敗時列出前後的畫格：同步合成／合成執行緒有沒有 HD，與這一格的 HD 是否相同。
                    let id = |o: Option<u64>| o.map_or("-".to_string(), |h| format!("{:04x}", h & 0xFFFF));
                    for k in i.saturating_sub(30)..(i + 10).min(b.presents.len()) {
                        let first = b.presents[k].1.and_then(|h| a.presents.iter().position(|p| p.1 == Some(h)));
                        eprintln!("  {k}：同步 {} 合成執行緒 {}（同步合成第一次出現在 {first:?}）", id(a.presents[k].1), id(b.presents[k].1));
                    }
                    eprintln!("  同步合成的對戰中狀態：{:?}", a.battle_reasons);
                    eprintln!("  合成執行緒的對戰中狀態：{:?}", b.battle_reasons);
                    panic!("第 {i} 個畫格的 HD 不是同步合成在最近一次退回原貌之後畫過的畫格（往回在第 {j} 格遇到原貌）")
                }
            }
        };
        lags.push(lag);
        distinct.insert(ph);
    }
    let inline_hd = a.presents[from..].iter().filter(|p| p.1.is_some()).count();
    lags.sort_unstable();
    eprintln!(
        "素材載完後送出 {} 格：同步合成 HD {inline_hd} 格；合成執行緒 HD {} 格（{} 張不同），比同步合成晚 {:?}–{:?} 格，中位數 {:?}",
        b.presents.len() - from,
        lags.len(),
        distinct.len(),
        lags.first(),
        lags.last(),
        lags.get(lags.len() / 2)
    );
    assert!(lags.len() > 100, "合成執行緒的 HD 畫格太少：{}", lags.len());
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
    let base = play("sf-desktop-hd-missing-base", None, &[], 120, 0).unwrap();
    let rec = play("sf-desktop-hd-missing", Some(hd), &[], 120, 0).unwrap();
    assert_eq!(rec.states, base.states, "缺件時遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>()
    );
    assert!(rec.presents.iter().all(|p| p.1.is_none()), "缺件時仍有 HD 畫格");
    assert!(rec.checks.is_empty());
    assert!(rec.reason.contains("角色無法載入"), "退回原因：{}", rec.reason);
}

/// 打到回合結束：P1 持續出拳，P2 出完基本腳本後不動。15E3Fh 重畫名字與介面後送顯示、
/// 13963h 把勝負字樣直接寫到 A000h；這些畫格仍是 HD，字樣與介面的點與原貌同色，
/// 遊戲狀態與原貌畫格都與沒有 HD 的執行相同。
#[test]
fn round_end_announcement_stays_hd() {
    let Some(mut hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    };
    hd.set_enabled(true);
    let mut extra = Vec::new();
    for k in 0..600 {
        tap(&mut extra, BATTLE, 320 + k * 12, Scan::new(0x0F));
    }
    let base = play("sf-desktop-hd-round-base", None, &extra, 8000, 300).unwrap();
    let rec = play("sf-desktop-hd-round", Some(hd), &extra, 8000, 300).unwrap();
    let a = base.announced.expect("8000 個對戰格內沒有分出勝負");
    assert_eq!(rec.announced, Some(a));
    assert_eq!(rec.states.len(), base.states.len());
    assert!(rec.states == base.states, "遊戲狀態與沒有 HD 時不同");
    assert!(
        rec.presents.iter().map(|p| p.0).eq(base.presents.iter().map(|p| p.0)),
        "原貌畫格與沒有 HD 時不同"
    );
    let after: Vec<_> = rec.checks.iter().filter(|c| (100_000..200_000).contains(&c.0)).collect();
    let opening: Vec<_> = rec.checks.iter().filter(|c| c.0 > 200_000).collect();
    let labels = |range: std::ops::Range<u64>| {
        rec.banners.iter().filter(|b| range.contains(&b.0)).flat_map(|b| b.1.iter().cloned()).collect::<std::collections::BTreeSet<_>>()
    };
    eprintln!(
        "開場核對 {} 個 HD 畫格（第一格 {:?}），HD 字樣 {:?}；宣告後 HD 字樣 {:?}",
        opening.len(),
        opening.first().map(|c| c.0 - 200_000),
        labels(200_000..300_000),
        labels(100_000..200_000)
    );
    eprintln!(
        "對戰 {} 格後在第 {a} 個同步點宣告勝負；之後核對 {} 個 HD 畫格，含字樣 {} 個（直寫點 {:?}）",
        rec.states.len(),
        after.len(),
        rec.posted.len(),
        rec.posted.iter().map(|p| p.1).collect::<std::collections::BTreeSet<_>>()
    );
    eprintln!("宣告後的 HD 狀態：{:?}；不經事件改變的點 {:?}", rec.reasons, rec.untracked);
    eprintln!("開場的 HD 狀態：{:?}", rec.opening_reasons);
    assert!(!after.is_empty(), "宣告勝負後沒有 HD 畫格");
    assert!(!rec.posted.is_empty(), "宣告勝負後的 HD 畫格沒有字樣");
    assert!(after.iter().all(|c| c.2 > 300), "宣告後的 HD 畫格：{after:?}");
    // 勝負字樣是直寫 A000h 的點，核對過字圖與寫入後改畫 HD 字。
    assert!(rec.posted.iter().all(|p| p.1 > 100));
    assert!(labels(100_000..200_000).contains("DRAW GAME"), "宣告後沒有 HD 的 DRAW GAME");
    // 開場：素材載完後每格都是 HD，ROUND 1 的展開、收合與 FIGHT ! 都換成 HD 字。
    assert!(opening.len() >= 55, "開場的 HD 畫格太少：{}", opening.len());
    assert!(opening.iter().all(|c| c.2 > 300), "開場 HD 畫格與原貌放大太接近");
    let seen = labels(200_000..300_000);
    assert!(seen.contains("ROUND 1") && seen.contains("FIGHT !"), "開場字樣：{seen:?}");
}

/// 標題 → 雙打 → P1 選 `a`、P2 選 `b`。選角游標從 0 起，右鍵加一、10 之後回 0；P2 的游標從
/// P1 選定的格開始。選角每輪等 2 tick，按下與放開相隔兩輪，不觸發自動重複。
fn select_script(a: u8, b: u8) -> Vec<(u32, u64, Input)> {
    const SELECT: u32 = 0x1110B;
    let right = Scan::new(0x4D);
    let mut s = Vec::new();
    tap(&mut s, 0x102D5, 10, right);
    s.push((0x102D5, 20, Input::KeyDown(ENTER)));
    s.push((SELECT, 1, Input::KeyUp(ENTER)));
    let mut n = 3;
    for _ in 0..a {
        tap(&mut s, SELECT, n, right);
        n += 4;
    }
    tap(&mut s, SELECT, n, ENTER);
    n += 6;
    for _ in 0..(b + 11 - a) % 11 {
        tap(&mut s, SELECT, n, right);
        n += 4;
    }
    s.push((SELECT, n, Input::KeyDown(ENTER)));
    s.push((BATTLE, 1, Input::KeyUp(ENTER)));
    s
}

/// 每名角色各當一次 P1：P1 按住 D 往前走，交替按 Tab（拳）與左 Shift（腳），P2 不動，打到
/// 第一回合分出勝負。核對每個 HD 畫格（原版點同色、與原貌放大不同），記錄換成 HD 的角色本體、
/// 勝利姿態與第二色盤的額外圖。
#[test]
fn every_character_pair_samples() {
    if load(&assets_dir()).is_none() {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    }
    let only: Option<u8> = std::env::var("SF_HD_PAIR").ok().and_then(|v| v.parse().ok());
    let mut fallbacks = Vec::new();
    for a in 0..11u8 {
        if only.is_some_and(|o| o != a) {
            continue;
        }
        let b = (a + 1) % 11;
        let mut hd = load(&assets_dir()).unwrap();
        hd.set_enabled(true);
        let mut script = select_script(a, b);
        script.push((BATTLE, 20, Input::KeyDown(Scan::new(0x20))));
        for k in 0..400 {
            let key = if k % 2 == 0 { Scan::new(0x0F) } else { Scan::new(0x2A) };
            tap(&mut script, BATTLE, 40 + k * 10, key);
        }
        let name = format!("sf-desktop-hd-pair-{a:02}-{b:02}");
        let rec = play_script(&name, Some(hd), script, 4000, 120, 10).unwrap();
        let second: std::collections::BTreeSet<_> = rec.extras.iter().filter(|e| e.2 == 1).collect();
        let victory: std::collections::BTreeSet<_> = rec.victory_poses.iter().map(|v| v.0).collect();
        let labels: std::collections::BTreeSet<_> = rec.banners.iter().flat_map(|b| b.1.iter().cloned()).collect();
        eprintln!(
            "{a} 對 {b}：角色 {:?}，對戰 {} 格，HD 核對 {} 格（收場 {}），本體 {:?}，勝利姿態 {} 張（角色 {victory:?}），額外圖 {} 種（第二色盤 {second:?}），字樣 {labels:?}",
            rec.characters,
            rec.states.len(),
            rec.checks.len(),
            rec.checks.iter().filter(|c| c.0 > 300_000).count(),
            rec.bodies,
            rec.victory_poses.len(),
            rec.extras.len(),
        );
        eprintln!("  對戰的 HD 狀態：{:?}", rec.battle_reasons);
        eprintln!("  收場的 HD 狀態：{:?}", rec.outro_reasons);
        // 第一個 HD 畫格之後仍送出原貌的畫格數。
        let first = rec.presents.iter().position(|p| p.1.is_some()).expect("沒有 HD 畫格");
        let fallback = rec.presents[first..].iter().filter(|p| p.1.is_none()).count();
        eprintln!("  第一個 HD 畫格之後送出 {} 格，原貌 {fallback} 格", rec.presents.len() - first);
        // HD 開始後只在回合間的色盤漸變（1A35Eh，規格 006 的淡入淡出色盤）退回原貌。
        let start = rec.reason_log.iter().position(|r| r.2 == "HD 背景與角色").expect("沒有 HD 狀態");
        let later: std::collections::BTreeSet<_> = rec.reason_log[start..].iter().map(|r| (r.1, r.2.as_str())).collect();
        assert!(
            later.iter().all(|r| r.1 == "HD 背景與角色" || (r.0 == 0x1A3E9 && r.1 == "介面色盤轉換中，保留原貌")),
            "{a} 對 {b}：HD 開始後的狀態 {later:X?}"
        );
        assert_eq!(rec.characters, Some((a, b)), "選角結果不符");
        assert!(rec.announced.is_some(), "{a} 對 {b}：4000 格內沒有分出勝負");
        assert!(rec.checks.iter().all(|c| c.2 > 300), "{a} 對 {b}：HD 畫格與原貌放大太接近");
        assert!(rec.bodies.contains(&(0, a)) && rec.bodies.contains(&(1, b)), "{a} 對 {b}：本體沒有都換成 HD");
        assert_eq!(victory, [a].into(), "{a} 對 {b}：勝利姿態應只有 P1");
        assert!(rec.checks.iter().filter(|c| c.0 > 300_000).count() >= 5, "{a} 對 {b}：收場的 HD 畫格太少");
        assert!(labels.contains("WIN"), "{a} 對 {b}：勝負字樣 {labels:?}");
        fallbacks.push((a, fallback));
    }
    eprintln!("各組 HD 之後的原貌畫格：{fallbacks:?}");
}

/// P1 一招的按鍵階段：（按住的鍵, 格數）。鍵：x 下、c 右下、z 左下、d 右、a 左、Tab 拳、
/// 左 Shift 腳（P1 在左、面向右）。
type Phases = &'static [(&'static [u8], u64)];

/// 從對戰第 `start` 格起依序按住各階段的鍵；回傳結束的格。同一格先放開上一階段再按下一階段。
fn moves(script: &mut Vec<(u32, u64, Input)>, start: u64, phases: Phases) -> u64 {
    let mut f = start;
    for &(keys, frames) in phases {
        for &k in keys {
            script.push((BATTLE, f, Input::KeyDown(Scan::new(k))));
        }
        for &k in keys {
            script.push((BATTLE, f + frames, Input::KeyUp(Scan::new(k))));
        }
        f += frames;
    }
    f
}

const X: u8 = 0x2D;
const C: u8 = 0x2E;
const Z: u8 = 0x2C;
const D: u8 = 0x20;
const A: u8 = 0x1E;
const TAB: u8 = 0x0F;
const SHIFT: u8 = 0x2A;
/// 往後蓄 24 格再往前加拳。
const CHARGE_PUNCH: Phases = &[(&[A], 24), (&[D, TAB], 2)];
/// 下、右下、右加拳。
const QCF_PUNCH: Phases = &[(&[X], 1), (&[C], 1), (&[D, TAB], 2)];

/// 特殊招式的光效（規格 039、042–045）：P1 依 Go 版原生煙霧測試的按鍵階段出招，P2 是不動的
/// 法蘭克。每個對戰格核對 HD 畫格，記錄每招之後 150 格內換成 HD 的額外圖與第二色盤本體。
#[test]
fn special_move_effects_sample() {
    if load(&assets_dir()).is_none() {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    }
    // （角色, 招式名, 按鍵, 預期的（角色, 圖號, 色盤組, 是否本體）任一）。圖號來自 Go 版的煙霧測試。
    #[rustfmt::skip]
    let cases: &[(u8, &[(&str, Phases, &[(u8, u8, u8, bool)])])] = &[
        (3, &[
            ("鳳凰 青色衝刺", &[(&[A], 24), (&[D, TAB, SHIFT], 2)], &[(3, 15, 1, false), (3, 39, 1, false), (3, 48, 1, true), (4, 54, 1, true)]),
            ("鳳凰 金弧", &[(&[A], 1), (&[Z], 1), (&[X, SHIFT], 2)], &[(3, 56, 1, false)]),
        ]),
        (5, &[("鬼丸 蓄力武器", CHARGE_PUNCH, &[(5, 35, 0, false)])]),
        (6, &[("嵐 金波", CHARGE_PUNCH, &[(6, 9, 1, false), (6, 11, 1, false), (6, 12, 1, false), (6, 20, 1, false), (6, 26, 1, false), (6, 57, 1, false), (6, 58, 1, false)])]),
        (7, &[
            ("金太極 金彈", QCF_PUNCH, &[(7, 49, 1, false), (7, 50, 1, false), (7, 51, 1, false), (7, 52, 1, false), (7, 53, 1, false), (7, 54, 1, false)]),
            ("金太極 青刀", CHARGE_PUNCH, &[(7, 37, 1, false)]),
            ("金太極 青拳", &[(&[X], 1), (&[Z], 1), (&[A, TAB], 2)], &[(7, 6, 1, false), (7, 55, 1, false), (7, 56, 1, false)]),
        ]),
        (9, &[
            ("小丑 青彈", QCF_PUNCH, &[(9, 14, 1, false), (9, 19, 1, false), (9, 49, 1, false), (9, 60, 1, false), (9, 61, 1, false)]),
            ("小丑 青環", &[(&[X], 1), (&[C], 1), (&[D, TAB, SHIFT], 2)], &[(9, 57, 1, false), (9, 58, 1, false), (9, 59, 1, false)]),
        ]),
        (10, &[("印第安喬 橘波", CHARGE_PUNCH, &[(10, 41, 1, false), (10, 42, 1, false), (10, 43, 1, false)])]),
    ];
    let mut missing = Vec::new();
    for &(a, actions) in cases {
        let mut hd = load(&assets_dir()).unwrap();
        hd.set_enabled(true);
        let mut script = select_script(a, 4);
        let mut windows = Vec::new();
        for (i, &(label, phases, want)) in actions.iter().enumerate() {
            let start = 20 + i as u64 * 150;
            moves(&mut script, start, phases);
            windows.push((label, start, want));
        }
        let end = 20 + actions.len() as u64 * 150;
        let name = format!("sf-desktop-hd-effects-{a:02}");
        let rec = play_script(&name, Some(hd), script, end, 0, 1).unwrap();
        assert_eq!(rec.characters, Some((a, 4)), "選角結果不符");
        assert!(rec.announced.is_none(), "{a}：抽樣期間分出勝負");
        assert!(rec.checks.iter().all(|c| c.2 > 300), "{a}：HD 畫格與原貌放大太接近");
        for (label, start, want) in windows {
            let seen: std::collections::BTreeSet<_> = rec
                .marked
                .iter()
                .filter(|m| (start..start + 150).contains(&m.0))
                .map(|m| (m.1.character, m.1.slot, m.1.bank, m.1.body))
                .collect();
            let hit: Vec<_> = want.iter().filter(|w| seen.contains(w)).collect();
            eprintln!("{label}：HD {seen:?}；預期命中 {hit:?}");
            if hit.is_empty() {
                missing.push(label);
            }
        }
        let first = rec.presents.iter().position(|p| p.1.is_some()).expect("沒有 HD 畫格");
        let fallback = rec.presents[first..].iter().filter(|p| p.1.is_none()).count();
        eprintln!("  對戰的 HD 狀態：{:?}；第一個 HD 畫格之後原貌 {fallback} 格", rec.battle_reasons);
        // 已知缺件：印第安喬橘波出招時本體以第二色盤畫圖 0，不符合由主色盤原稿換色的條件
        // （Go 版 addSecondaryMainPose），整格退回原貌。
        let start = rec.reason_log.iter().position(|r| r.2 == "HD 背景與角色").expect("沒有 HD 狀態");
        for r in &rec.reason_log[start..] {
            assert!(
                r.2 == "HD 背景與角色" || r.2 == "此動作的 HD 素材尚未完成（角色 10、圖 0、色盤組 1），保留原貌",
                "{a}：HD 開始後退回原貌：{r:X?}"
            );
        }
    }
    assert!(missing.is_empty(), "這些招式的光效沒有換成 HD：{missing:?}");
}

/// 標題與選角換成 HD（規格 046、047、049）：從正常進入點開 HD，標題選雙打，P1 右移九格選小丑、
/// P2 再右移一格選印第安喬（游標經過第 8–10 格，原版的多餘框線畫在畫面上），進入對戰。標題中
/// 以 F12 切回原貌再切回 HD。原貌畫格與遊戲狀態都與沒有 HD 的執行相同；標題與選角兩種畫面
/// 都有 HD 畫格，選角認出的游標與肖像跟著按鍵走。
#[test]
fn title_and_selection_screens_hd() {
    let Some(hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    };
    if !assets_dir().join("screens.json").is_file() {
        eprintln!("略過：缺畫面 HD 素材");
        return;
    }
    let script = select_script(9, 10);
    let base = play_script("sf-desktop-hd-screens-base", None, script.clone(), 5, 0, 10).unwrap();
    let mut toggled = script;
    for n in [14, 17] {
        tap(&mut toggled, 0x102D5, n, F12);
    }
    let rec = play_script("sf-desktop-hd-screens", Some(hd), toggled, 5, 0, 10).unwrap();
    assert_eq!(rec.states, base.states, "開 HD 時對戰的遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        "開 HD 時原貌畫格不同"
    );
    assert_eq!(rec.characters, Some((9, 10)), "選角結果不符");

    use sf_desktop::hd::screens::Screen;
    let mut reasons: Vec<(u32, &str, bool)> = Vec::new();
    for s in &rec.screens {
        if reasons.last().map(|r| (r.0, r.1)) != Some((s.1, s.2.as_str())) {
            reasons.push((s.1, s.2.as_str(), s.3));
        }
    }
    eprintln!("整張畫面的 HD 狀態變化：{reasons:X?}");
    eprintln!("與原貌放大不同（‰）：{:?}", rec.screen_differ);
    let titles = rec.screens.iter().filter(|s| matches!(s.4, Screen::Title(_))).count();
    let title_hd = rec.screens.iter().filter(|s| matches!(s.4, Screen::Title(_)) && s.3).count();
    let picks: std::collections::BTreeSet<_> = rec
        .screens
        .iter()
        .filter_map(|s| match &s.4 {
            Screen::Selection(x) if s.3 => Some((x.player, x.cursor, x.portraits)),
            _ => None,
        })
        .collect();
    eprintln!("標題 {titles} 格（HD {title_hd}）；選角 HD 的（玩家, 游標, 肖像）：{picks:?}");
    assert!(title_hd > 0, "標題沒有 HD 畫格");
    let off = rec.reason_log.iter().position(|r| r.2 == "原貌").expect("F12 沒有切回原貌");
    let back = rec.reason_log[off..].iter().position(|r| r.2 == "HD 標題").expect("F12 再切回 HD 後標題沒有 HD");
    assert!(rec.reason_log[..off].iter().any(|r| r.2 == "HD 標題"), "切回原貌前標題沒有 HD");
    eprintln!("F12：第 {} 個同步點切回原貌，{} 個同步點後標題再換成 HD", rec.reason_log[off].0, rec.reason_log[off + back].0 - rec.reason_log[off].0);
    for c in 0..=9u8 {
        assert!(picks.iter().any(|p| p.0 == 0 && p.1 == c as usize && p.2[0] == Some(c)), "P1 游標在 {c} 時沒有 HD 選角畫格");
    }
    assert!(picks.contains(&(1, 10, [Some(9), Some(10)])), "P2 選印第安喬時沒有 HD 選角畫格");
    assert!(rec.screen_differ.iter().all(|d| d.1 > 300), "HD 畫面與原貌放大太接近：{:?}", rec.screen_differ);
}

/// 結果報紙的等待迴圈（16323h，每 tick 一次）與接關選單的回掃（163DCh）。
const RESULT_WAIT: u32 = 0x16323;
const CONTINUE_MENU: u32 = 0x163DC;

/// 認出的結果畫面：（送出的畫格有沒有 HD, 狀態）。
fn results(rec: &Record) -> Vec<(bool, sf_desktop::hd::screens::ResultState)> {
    rec.screens
        .iter()
        .filter_map(|s| match &s.4 {
            sf_desktop::hd::screens::Screen::Result(r) => Some((s.3, r.clone())),
            _ => None,
        })
        .collect()
}

/// 結果報紙換成 HD（規格 048、049）：雙打鳳凰對法蘭克，P1 按住往前走、交替出拳與踢腳，打完
/// 整場（兩回合）。報紙等待中有 HD 畫格，認出的兩側角色、勝方與國旗跟原版一致；原貌畫格與
/// 遊戲狀態都與沒有 HD 的執行相同。
#[test]
fn result_newspaper_hd() {
    let Some(hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    };
    if !assets_dir().join("screens.json").is_file() {
        eprintln!("略過：缺畫面 HD 素材");
        return;
    }
    let mut script = select_script(3, 4);
    script.push((BATTLE, 20, Input::KeyDown(Scan::new(0x20))));
    for k in 0..600 {
        let key = if k % 2 == 0 { Scan::new(0x0F) } else { Scan::new(0x2A) };
        tap(&mut script, BATTLE, 40 + k * 10, key);
    }
    // 第二回合宣告勝負後放開全部鍵，報紙等待時不會因自動重複的按鍵提早結束。
    for key in [0x20, 0x0F, 0x2A] {
        script.push((ANNOUNCE, 2, Input::KeyUp(Scan::new(key))));
    }
    let stop = Some((RESULT_WAIT, 40));
    let base = run_script("sf-desktop-hd-result-base", None, script.clone(), u64::MAX, 0, 10, stop).unwrap();
    let rec = run_script("sf-desktop-hd-result-screens", Some(hd), script, u64::MAX, 0, 10, stop).unwrap();
    assert_eq!(rec.states, base.states, "開 HD 時對戰的遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        "開 HD 時原貌畫格不同"
    );
    let found = results(&rec);
    let shown: std::collections::BTreeSet<_> = found.iter().filter(|r| r.0).map(|r| format!("{:?}", r.1)).collect();
    eprintln!("結果畫面 {} 格（HD {}）：{shown:?}", found.len(), found.iter().filter(|r| r.0).count());
    eprintln!("與原貌放大不同（‰）：{:?}", rec.screen_differ);
    assert!(found.iter().any(|r| r.0), "結果報紙沒有 HD 畫格");
    for (_, r) in &found {
        assert_eq!((r.characters, r.winner, r.continued.is_none()), ([3, 4], 0, true), "認出的結果不符：{r:?}");
    }
    assert!(rec.screen_differ.iter().any(|d| d.0 == "result" && d.1 > 300), "HD 報紙與原貌放大太接近：{:?}", rec.screen_differ);
}

/// 接關選單換成 HD（規格 048、049）：單打選斬後不按戰鬥鍵，電腦打完兩回合；報紙之後的
/// 「再戰／放棄」選單有 HD 畫格，按右鍵後認出的選項跟著換；原貌畫格與遊戲狀態都與沒有 HD
/// 的執行相同。
#[test]
fn continue_menu_hd() {
    let Some(hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    };
    if !assets_dir().join("screens.json").is_file() {
        eprintln!("略過：缺畫面 HD 素材");
        return;
    }
    let mut script = Vec::new();
    script.push((0x102D5, 20, Input::KeyDown(ENTER)));
    script.push((0x1110B, 1, Input::KeyUp(ENTER)));
    tap(&mut script, 0x1110B, 5, ENTER);
    tap(&mut script, CONTINUE_MENU, 20, Scan::new(0x4D));
    let stop = Some((CONTINUE_MENU, 60));
    let base = run_script("sf-desktop-hd-continue-base", None, script.clone(), u64::MAX, 0, 10, stop).unwrap();
    let rec = run_script("sf-desktop-hd-continue-screens", Some(hd), script, u64::MAX, 0, 10, stop).unwrap();
    assert_eq!(rec.states, base.states, "開 HD 時對戰的遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        "開 HD 時原貌畫格不同"
    );
    let found = results(&rec);
    let menu: Vec<_> = found.iter().filter_map(|r| r.1.continued.as_ref().map(|c| (r.0, c.selected))).collect();
    let picks: std::collections::BTreeSet<_> = menu.iter().filter(|m| m.0).map(|m| m.1).collect();
    eprintln!(
        "結果畫面 {} 格，其中接關 {} 格（HD {}），HD 選項 {picks:?}；角色 {:?}",
        found.len(),
        menu.len(),
        menu.iter().filter(|m| m.0).count(),
        found.first().map(|r| (r.1.characters, r.1.winner))
    );
    eprintln!("與原貌放大不同（‰）：{:?}", rec.screen_differ);
    assert!(found.iter().any(|r| r.0 && r.1.continued.is_none()), "接關前的報紙沒有 HD 畫格");
    assert_eq!(picks, [0, 1].into(), "接關選單的兩個選項沒有都換成 HD");
    for (_, r) in &found {
        assert_eq!((r.characters[0], r.winner), (0, 1), "單打輸了：左側是斬、右側勝：{r:?}");
    }
    assert!(rec.screen_differ.iter().any(|d| d.0 == "continue" && d.1 > 300), "HD 接關與原貌放大太接近：{:?}", rec.screen_differ);
}

/// HD 選角的縮圖點選（規格 053 E、規格 025）：HD 縮圖與原版格框不在同一處。雙打時 P1 點鳳凰
/// （3 號）縮圖的上半部，那裡在原版沒有格框；P2 點小丑（9 號）縮圖，原版沒有魔王格框，而且
/// 那一點在原版落在第 3 格內。照原樣交給原版時 P1 選不到、P2 會選到 3 號；換算後應選到 3 與 9。
#[test]
fn selection_thumbnails_click() {
    let Some(hd) = load(&assets_dir()) else {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    };
    if !assets_dir().join("screens.json").is_file() {
        eprintln!("略過：缺畫面 HD 素材");
        return;
    }
    const SELECT: u32 = 0x1110B;
    let mut script = Vec::new();
    tap(&mut script, 0x102D5, 10, Scan::new(0x4D));
    script.push((0x102D5, 20, Input::KeyDown(ENTER)));
    script.push((SELECT, 1, Input::KeyUp(ENTER)));
    let click = |s: &mut Vec<(u32, u64, Input)>, n: u64, x: u16, y: u16| {
        s.push((SELECT, n, Input::MouseMove { x, y }));
        s.push((SELECT, n + 2, Input::MouseButton { button: 0, down: true }));
        s.push((SELECT, n + 4, Input::MouseButton { button: 0, down: false }));
    };
    // 鳳凰縮圖在 (127, 127) 起 33×33；第 130 列在原版格框（第 150–182 列）之上。
    click(&mut script, 10, 127 + 16, 130);
    // 小丑縮圖在 (143, 164) 起；(153, 175) 在原版第 3 格（x 127–158）內。
    click(&mut script, 30, 153, 175);
    let rec = run_script("sf-desktop-hd-selection-thumbs-screens", Some(hd), script, 3, 0, 1, None).unwrap();
    let selection: Vec<_> = rec.screens.iter().filter(|s| s.4.kind() == sf_desktop::hd::screens::ScreenKind::Selection).collect();
    let shown = selection.iter().filter(|s| s.3).count();
    eprintln!("選角畫面 {} 個同步點，HD {shown}；角色 {:?}", selection.len(), rec.characters);
    if rec.characters != Some((3, 9)) {
        for s in &selection {
            if let sf_desktop::hd::screens::Screen::Selection(v) = &s.4 {
                eprintln!("  {} {:05X} hd={} 玩家 {} 游標 {} 肖像 {:?}", s.0, s.1, s.3, v.player, v.cursor, v.portraits);
            }
        }
        for r in &rec.reason_log {
            eprintln!("  理由 {} {:05X} {}", r.0, r.1, r.2);
        }
    }
    assert!(shown > 0, "選角沒有 HD 畫格");
    assert_eq!(rec.characters, Some((3, 9)), "點縮圖選到的角色不對");
}

/// 畫面美術缺件（規格 049 的整組退回）：清單完整、只放標題人物，缺標題字標。標題整張退回
/// 原貌並寫明原因；原貌畫格與遊戲狀態都與沒有 HD 的執行相同。
#[test]
fn missing_screen_art_falls_back() {
    let src = assets_dir();
    if std::env::var("SF_ORIG").is_err() || !src.join("characters/manifest.json").is_file() || !src.join("screens.json").is_file() {
        eprintln!("略過：缺 SF_ORIG 或 HD 素材");
        return;
    }
    let dir = std::env::temp_dir().join("sf-desktop-hd-missing-screen-assets");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("characters")).unwrap();
    std::fs::copy(src.join("characters/manifest.json"), dir.join("characters/manifest.json")).unwrap();
    std::fs::copy(src.join("screens.json"), dir.join("screens.json")).unwrap();
    let list: serde_json::Value = serde_json::from_slice(&std::fs::read(src.join("screens.json")).unwrap()).unwrap();
    let person = list["images"].as_array().unwrap().iter().find(|i| i["key"] == "title-person").unwrap()["file"].as_str().unwrap().to_string();
    let to = dir.join(&person);
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(src.join(&person), to).unwrap();
    let hd = load(&dir).unwrap();
    let script = select_script(0, 0);
    let base = play_script("sf-desktop-hd-missing-screen-base", None, script.clone(), 5, 0, 10).unwrap();
    let rec = play_script("sf-desktop-hd-missing-screens", Some(hd), script, 5, 0, 10).unwrap();
    assert_eq!(rec.states, base.states, "缺件時遊戲狀態不同");
    assert_eq!(
        rec.presents.iter().map(|p| p.0).collect::<Vec<_>>(),
        base.presents.iter().map(|p| p.0).collect::<Vec<_>>()
    );
    let titles: Vec<_> = rec.screens.iter().filter(|s| matches!(s.4, sf_desktop::hd::screens::Screen::Title(_))).collect();
    assert!(!titles.is_empty(), "沒有認出標題");
    assert!(titles.iter().all(|s| !s.3), "缺標題字標時標題仍有 HD 畫格");
    let reasons: std::collections::BTreeSet<_> = titles.iter().map(|s| s.2.as_str()).collect();
    eprintln!("缺件時標題的狀態：{reasons:?}");
    assert!(reasons.iter().any(|r| r.contains("無法載入") && r.contains("title-logo")), "退回原因：{reasons:?}");
}
