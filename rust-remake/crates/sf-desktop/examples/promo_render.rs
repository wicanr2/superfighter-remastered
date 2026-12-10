//! 推廣片的離線算繪（規格 057）。以虛擬時鐘從正常進入點執行桌面 Host（同 tests/hd.rs），
//! 依同步點計數注入普通按鍵；送出的畫格以 60 fps 取樣交給 ffmpeg，音效命令離線以混音器演奏成 WAV。
//! 畫面、HD 合成與混音都走正式程式碼；這是離線算繪，不是螢幕錄影。
//!
//! 用法：promo_render <原版目錄> <輸入腳本> <輸出目錄> [選項]
//!   --hd <素材目錄>            開 HD（同視窗程式按 F12）
//!   --soundfont <sf2>          演奏聲音，寫 audio.wav（48 kHz 立體聲 16 位元，從虛擬時間 0 起）
//!   --segments <json>          要輸出的時間窗：[{"name","start_us","end_us","layout":"hd"|"split"}]
//!   --stop <同步點:次數:秒>     第 N 次到同步點後再跑這麼多虛擬秒就停
//!   --limit <秒>               虛擬時間上限（預設 600）
//!   --bot                      第一回合由按鍵機器人操作兩名玩家（見 [`Bot`]）
//! 一律寫 marks.json：同步點的出現時刻、送出畫格數、HD 補合成次數。
//!
//! 輸入腳本（`sf-promo-input/1`）每行：`同步點(16 進位) 次數 down|up 掃描碼(16 進位)`，`#` 起為註解。
//! 送出畫格時素材還在背景載入（原因含「載入中」「縮放中」），會等載完以同一個機器狀態重新合成，
//! 這一格改用 HD；次數記在 marks.json 的 `recomposed`。

use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sf_desktop::audio_out::read_soundfont;
use sf_desktop::hd::assets::Assets;
use sf_desktop::hd::Hd;
use sf_desktop::keyboard::Scan;
use sf_desktop::screen::{Frame, HEIGHT, WIDTH};
use sf_desktop::sound::{Mixer, Sound, Synth};
use sf_desktop::{run, Desktop, Input, Platform};
use sf_machine::{AudioRequest, DrawEvent, Event, Flow, Halt, Host, Machine, ReadKind, TrainingState};

const FPS: u64 = 60;
const RATE: u32 = 48_000;
/// HD 畫格大小（視窗程式的預設，[`Platform::picture_size`]）。
const HD_W: usize = 1280;
const HD_H: usize = 960;
/// 記錄出現時刻的同步點：標題選單、選角、開場、對戰、宣告勝負、收場、結果報紙、接關。
const WATCH: [u32; 8] = [0x102D5, 0x1110B, 0x15CFD, 0x15D9F, 0x13963, 0x136AF, 0x16323, 0x163DC];

#[derive(Deserialize)]
struct SegmentSpec {
    name: String,
    start_us: u64,
    end_us: u64,
    layout: String,
}

/// 一個輸出時間窗：第 k 格的時刻是 start + k / 60 秒，畫面是這時刻之前最後送出的畫格。
struct Segment {
    name: String,
    start: u64,
    end: u64,
    split: bool,
    k: u64,
    child: Child,
    stdin: Option<ChildStdin>,
    hd_frames: u64,
    original_frames: u64,
}

impl Segment {
    fn time(&self, k: u64) -> u64 {
        self.start + k * 1_000_000 / FPS
    }

    fn total(&self) -> u64 {
        (self.end - self.start) * FPS / 1_000_000
    }
}

/// 虛擬時鐘的 Platform：時間只在等待時前進；送出的畫格先保留，下一次送出時才輸出到各時間窗。
#[derive(Default)]
struct Capture {
    now: u64,
    pending: Option<Frame>,
    segments: Vec<Segment>,
    sounds: Vec<(u64, Sound)>,
    presents: u64,
    buf: Vec<u8>,
}

/// 0x00RRGGBB 的點依序寫成 bgr0。
fn put(buf: &mut Vec<u8>, px: u32) {
    buf.extend_from_slice(&px.to_le_bytes());
}

/// 原貌畫格放大到 `w × h`（最近鄰，同視窗程式的原貌呈現）。
fn original_at(f: &Frame, x: usize, y: usize, w: usize, h: usize) -> u32 {
    f.pixels[(y * HEIGHT / h) * WIDTH + x * WIDTH / w]
}

/// 畫一格：`hd` 版面是 1280×960（HD 或原貌放大）；`split` 版面是 1280×480，左原貌、右 HD 縮半。
/// 回傳這格有沒有用到 HD。
fn paint(frame: Option<&Frame>, split: bool, buf: &mut Vec<u8>) -> bool {
    buf.clear();
    let Some(f) = frame else {
        let n = if split { HD_W * HD_H / 2 } else { HD_W * HD_H };
        buf.resize(n * 4, 0);
        return false;
    };
    let hd = f.hd.as_ref().filter(|p| p.w as usize == HD_W && p.h as usize == HD_H);
    if !split {
        match hd {
            Some(p) => p.px.iter().for_each(|&v| put(buf, v)),
            None => (0..HD_H).for_each(|y| (0..HD_W).for_each(|x| put(buf, original_at(f, x, y, HD_W, HD_H)))),
        }
        return hd.is_some();
    }
    let (w, h) = (HD_W / 2, HD_H / 2);
    for y in 0..h {
        for x in 0..w {
            put(buf, original_at(f, x, y, w, h));
        }
        for x in 0..w {
            let v = match hd {
                Some(p) => {
                    let at = |dx: usize, dy: usize| p.px[(2 * y + dy) * HD_W + 2 * x + dx];
                    let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
                    let ch = |s: u32| (((a >> s) & 0xFF) + ((b >> s) & 0xFF) + ((c >> s) & 0xFF) + ((d >> s) & 0xFF) + 2) / 4;
                    (ch(16) << 16) | (ch(8) << 8) | ch(0)
                }
                None => original_at(f, x, y, w, h),
            };
            put(buf, v);
        }
    }
    hd.is_some()
}

impl Capture {
    /// 各時間窗中時刻早於 `t` 的格，以目前保留的畫格輸出。
    fn flush(&mut self, t: u64) {
        let Capture { pending, segments, buf, .. } = self;
        for s in segments.iter_mut() {
            while s.k < s.total() && s.time(s.k) < t {
                if paint(pending.as_ref(), s.split, buf) {
                    s.hd_frames += 1;
                } else {
                    s.original_frames += 1;
                }
                if let Some(stdin) = s.stdin.as_mut() {
                    if let Err(e) = stdin.write_all(buf) {
                        eprintln!("{}：寫入 ffmpeg 失敗：{e}", s.name);
                        s.stdin = None;
                    }
                }
                s.k += 1;
            }
        }
    }
}

impl Platform for Capture {
    fn now(&mut self) -> u64 {
        self.now
    }

    fn wait(&mut self, until: u64) -> Vec<Input> {
        self.now = self.now.max(until);
        Vec::new()
    }

    fn present(&mut self, frame: &Frame) {
        self.presents += 1;
        let t = self.now;
        self.flush(t);
        self.pending = Some(frame.clone());
    }

    fn sound(&mut self, s: Sound) {
        self.sounds.push((self.now, s));
    }
}

#[derive(Serialize, Default)]
struct SiteMarks {
    count: u64,
    first_us: u64,
    last_us: u64,
    /// 第一次與每次隔 0.4 秒以上再出現：（次數, 微秒）。
    entries: Vec<(u64, u64)>,
}

#[derive(Serialize)]
struct SegmentReceipt {
    name: String,
    start_us: u64,
    end_us: u64,
    layout: String,
    frames: u64,
    hd_frames: u64,
    original_frames: u64,
    ffmpeg_status: Option<i32>,
}

#[derive(Serialize)]
struct Marks {
    end_us: u64,
    presents: u64,
    recomposed: u64,
    /// 送出時素材仍在載入、等候後仍合成不出 HD 的次數與原因：（微秒, 原因）。
    recompose_failed: Vec<(u64, String)>,
    /// 啟動前以桌面版清單核對通過的原版檔案數。
    original_files: usize,
    fighters: Option<(u16, u16)>,
    /// 對戰每 9 格與宣告勝負時兩人的狀態：（同步點, 次數, 微秒, [P1 生命, P2 生命, P1 X, P2 X, P1 動作路徑, P2 動作路徑]），
    /// 位址 ds:169Ch、169Eh、133Eh、1340h、16EAh、16EBh。
    health: Vec<(String, u64, u64, [u16; 6])>,
    sites: BTreeMap<String, SiteMarks>,
    segments: Vec<SegmentReceipt>,
    sounds: usize,
    audio_samples: Option<u64>,
    audio_peak: Option<f32>,
}

/// 對戰的按鍵機器人：第一回合中每個對戰格讀兩人的 X 與動作路徑，依距離決定走近、拳腳或快捷招，
/// 只送玩家的一般按鍵（同 settings.rs 的預設綁定）。結果只取決於遊戲狀態與格數，可重現。
#[derive(Default)]
struct Bot {
    held: [Vec<(u8, u64)>; 2],
    next: [u64; 2],
    step: [u64; 2],
    done: bool,
}

/// 兩名玩家的鍵：右、左、拳、腳、快捷 1–4。
const BOT_KEYS: [[u8; 8]; 2] = [[0x20, 0x1E, 0x0F, 0x2A, 0x02, 0x03, 0x04, 0x05], [0x4D, 0x4B, 0x1C, 0x36, 0x08, 0x09, 0x0A, 0x0B]];

impl Bot {
    /// 第 `n` 個對戰格要送的輸入。
    fn frame(&mut self, n: u64, m: &Machine) -> Vec<Input> {
        let mut out = Vec::new();
        for p in 0..2 {
            self.held[p].retain(|&(k, t)| {
                let due = t <= n || self.done;
                if due {
                    out.push(Input::KeyUp(Scan::new(k)));
                }
                !due
            });
        }
        if self.done {
            return out;
        }
        let r = |off| m.mem.r16(sf_machine::DATA_SEG, off) as i16 as i32;
        let x = [r(0x133E), r(0x1340)];
        let path = [m.mem.r8(sf_machine::DATA_SEG, 0x16EA), m.mem.r8(sf_machine::DATA_SEG, 0x16EB)];
        for p in 0..2 {
            let start = if p == 0 { 12 } else { 22 };
            if n < start || n < self.next[p] || path[p] != 0 || !self.held[p].is_empty() {
                continue;
            }
            let d = (x[1 - p] - x[p]).abs();
            let toward = if x[1 - p] > x[p] { 0 } else { 1 };
            let k = &BOT_KEYS[p];
            self.step[p] += 1;
            let s = self.step[p];
            // （鍵, 按住格數, 放開後再等的格數）
            let (keys, hold, wait): (Vec<u8>, u64, u64) = if d > 110 {
                if s % 3 == 0 { (vec![k[4 + (s as usize / 3) % 4]], 2, 30) } else { (vec![k[toward]], 8, 1) }
            } else if d > 45 {
                match s % 4 {
                    0 => (vec![k[4 + (s as usize / 4) % 4]], 2, 30),
                    1 | 3 => (vec![k[toward]], 5, 1),
                    _ => (vec![k[3]], 2, 8),
                }
            } else {
                match s % 6 {
                    0 => (vec![k[4 + (s as usize / 6) % 4]], 2, 30),
                    1 | 3 => (vec![k[2]], 2, 6),
                    2 | 4 => (vec![k[3]], 2, 6),
                    _ => (vec![k[1 - toward]], 4, 4),
                }
            };
            for &key in &keys {
                out.push(Input::KeyDown(Scan::new(key)));
                self.held[p].push((key, n + hold));
            }
            self.next[p] = n + hold + wait;
        }
        out
    }
}

/// 依同步點計數注入輸入、記下出現時刻，並在素材載入中時補合成 HD 的外層 Host。
struct Scripted {
    d: Desktop<Capture>,
    script: HashMap<(u32, u64), Vec<Input>>,
    counts: HashMap<u32, u64>,
    sites: BTreeMap<u32, SiteMarks>,
    stop: Option<(u32, u64, u64)>,
    stop_at: Option<u64>,
    limit: u64,
    recomposed: u64,
    recompose_failed: Vec<(u64, String)>,
    fighters: Option<(u16, u16)>,
    health: Vec<(String, u64, u64, [u16; 6])>,
    bot: Option<Bot>,
}

impl Scripted {
    fn after_sync(&mut self, before: u64, m: &Machine) {
        if self.d.platform.presents == before {
            return;
        }
        let Some(hd) = self.d.hd.as_mut() else { return };
        let fallback = self.d.platform.pending.as_ref().is_some_and(|f| f.hd.is_none());
        if !hd.enabled || !fallback || !(hd.reason.contains("載入中") || hd.reason.contains("縮放中")) {
            return;
        }
        // 載完素材後合成時才排縮放，所以重複「等候、合成」直到不再是載入或縮放中。
        let mut picture = None;
        for _ in 0..5 {
            if !hd.wait_loaded(Duration::from_secs(300)) {
                eprintln!("HD 素材 300 秒內沒有載完：{}", hd.reason);
            }
            picture = hd.compose(m, HD_W as u32, HD_H as u32);
            if picture.is_some() || !(hd.reason.contains("載入中") || hd.reason.contains("縮放中")) {
                break;
            }
        }
        match picture {
            Some(p) => {
                if let Some(f) = self.d.platform.pending.as_mut() {
                    f.hd = Some(p);
                }
                self.recomposed += 1;
            }
            None => {
                self.recompose_failed.push((self.d.platform.now, hd.reason.clone()));
            }
        }
    }
}

impl Host for Scripted {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let n = {
            let c = self.counts.entry(site).or_insert(0);
            *c += 1;
            *c
        };
        let now = self.d.platform.now;
        if WATCH.contains(&site) {
            let s = self.sites.entry(site).or_default();
            if s.count == 0 || now.saturating_sub(s.last_us) > 400_000 {
                s.entries.push((n, now));
            }
            if s.count == 0 {
                s.first_us = now;
            }
            s.count = n;
            s.last_us = now;
        }
        if (site == 0x15D9F && n % 9 == 0) || site == 0x13963 {
            let r = |off| m.mem.r16(sf_machine::DATA_SEG, off);
            let b = |off| m.mem.r8(sf_machine::DATA_SEG, off) as u16;
            self.health.push((format!("{site:X}"), n, now, [r(0x169C), r(0x169E), r(0x133E), r(0x1340), b(0x16EA), b(0x16EB)]));
        }
        if site == 0x15D9F && self.fighters.is_none() {
            let r = |off| m.mem.r16(sf_machine::DATA_SEG, off);
            self.fighters = Some((r(sf_game::ds::FIGHTER_P1), r(sf_game::ds::FIGHTER_P2)));
        }
        if let Some((s, k, secs)) = self.stop {
            if s == site && n == k && self.stop_at.is_none() {
                self.stop_at = Some(now + secs * 1_000_000);
            }
        }
        if self.stop_at.is_some_and(|t| now >= t) || now >= self.limit {
            return Err(Halt::Quit);
        }
        if let Some(bot) = self.bot.as_mut() {
            if site == 0x13963 {
                bot.done = true;
            }
            if site == 0x15D9F || (site == 0x13963 && n == 1) {
                for i in bot.frame(n, m) {
                    self.d.send(i, m);
                }
            }
        }
        if let Some(inputs) = self.script.get(&(site, n)).cloned() {
            for i in inputs {
                self.d.send(i, m);
            }
        }
        let before = self.d.platform.presents;
        let r = self.d.sync(site, m);
        self.after_sync(before, m);
        r
    }

    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        let before = self.d.platform.presents;
        let r = self.d.read(site, kind, m);
        self.after_sync(before, m);
        r
    }

    fn bios_key(&mut self, code: u8) {
        self.d.bios_key(code)
    }

    fn audio(&mut self, req: AudioRequest, m: &Machine) {
        self.d.audio(req, m)
    }

    fn training(&mut self, state: &TrainingState) {
        self.d.training(state)
    }

    fn draw_event(&mut self, e: &DrawEvent, m: &Machine) {
        self.d.draw_event(e, m)
    }
}

fn parse_script(text: &str) -> Result<HashMap<(u32, u64), Vec<Input>>, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("sf-promo-input/1") {
        return Err("輸入腳本第一行必須是 sf-promo-input/1".into());
    }
    let mut out: HashMap<(u32, u64), Vec<Input>> = HashMap::new();
    for (i, line) in lines.enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        let bad = || format!("第 {} 行格式錯誤：{line}", i + 2);
        if f.len() != 4 {
            return Err(bad());
        }
        let site = u32::from_str_radix(f[0], 16).map_err(|_| bad())?;
        let n: u64 = f[1].parse().map_err(|_| bad())?;
        let code = u8::from_str_radix(f[3], 16).map_err(|_| bad())?;
        let scan = Scan::new(code);
        let input = match f[2] {
            "down" => Input::KeyDown(scan),
            "up" => Input::KeyUp(scan),
            _ => return Err(bad()),
        };
        out.entry((site, n)).or_default().push(input);
    }
    Ok(out)
}

fn ffmpeg(path: &Path, w: usize, h: usize) -> Result<Child, String> {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr0", "-s"])
        .arg(format!("{w}x{h}"))
        .args(["-framerate", "60", "-i", "-", "-c:v", "libx264", "-preset", "veryfast", "-crf", "8", "-pix_fmt", "yuv444p"])
        .args(["-threads", "2"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("無法啟動 ffmpeg：{e}"))
}

/// 依時刻把音效命令交給混音器，演奏 0 到 `end_us`；回傳取樣數與峰值。
fn write_audio(path: &Path, font: &Path, sounds: Vec<(u64, Sound)>, end_us: u64) -> Result<(u64, f32), String> {
    let font = read_soundfont(font)?;
    let mut mixer = Mixer::new(RATE);
    mixer.command(Sound::Synth(Synth::new(&font, RATE)?));
    let total = end_us * RATE as u64 / 1_000_000;
    let mut data: Vec<u8> = Vec::with_capacity(total as usize * 4);
    let mut peak = 0f32;
    let mut buf = vec![0f32; 2048];
    let mut emit = |mixer: &mut Mixer, mut n: u64, data: &mut Vec<u8>| {
        while n > 0 {
            let c = n.min(1024) as usize;
            mixer.render(&mut buf[..2 * c]);
            for &v in &buf[..2 * c] {
                peak = peak.max(v.abs());
                data.extend_from_slice(&((v * 32767.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
            }
            n -= c as u64;
        }
    };
    let mut pos = 0u64;
    for (t, s) in sounds {
        let at = (t * RATE as u64 / 1_000_000).min(total);
        if at > pos {
            emit(&mut mixer, at - pos, &mut data);
            pos = at;
        }
        mixer.command(s);
    }
    emit(&mut mixer, total - pos, &mut data);
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).map_err(|e| format!("寫不出 {}：{e}", path.display()))?;
    Ok((total, peak))
}

fn main() -> ExitCode {
    match real_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(1)
        }
    }
}

fn real_main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pos = Vec::new();
    let mut opts: HashMap<&str, String> = HashMap::new();
    let mut bot = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--bot" => bot = true,
            "--hd" | "--soundfont" | "--segments" | "--stop" | "--limit" => {
                let v = it.next().ok_or(format!("{a} 缺少值"))?;
                opts.insert(a.as_str(), v.clone());
            }
            s if s.starts_with("--") => return Err(format!("不認得的選項：{s}")),
            _ => pos.push(a.clone()),
        }
    }
    let [orig, script, out] = pos.as_slice() else {
        return Err("用法：promo_render <原版目錄> <輸入腳本> <輸出目錄> [--hd 目錄] [--soundfont sf2] [--segments json] [--stop 同步點:次數:秒] [--limit 秒]".into());
    };
    let (orig, out) = (PathBuf::from(orig), PathBuf::from(out));
    std::fs::create_dir_all(&out).map_err(|e| format!("無法建立 {}：{e}", out.display()))?;
    let problems = sf_desktop::original::check(&orig);
    if !problems.is_empty() {
        return Err(format!("原版目錄有 {} 個檔案不符，例如 {}", problems.len(), problems[0]));
    }
    let text = std::fs::read_to_string(script).map_err(|e| format!("讀不到 {script}：{e}"))?;
    let script = parse_script(&text)?;
    let stop = match opts.get("--stop") {
        Some(s) => {
            let f: Vec<&str> = s.split(':').collect();
            let bad = || format!("--stop 格式是 同步點:次數:秒：{s}");
            if f.len() != 3 {
                return Err(bad());
            }
            Some((
                u32::from_str_radix(f[0], 16).map_err(|_| bad())?,
                f[1].parse().map_err(|_| bad())?,
                f[2].parse().map_err(|_| bad())?,
            ))
        }
        None => None,
    };
    let limit: u64 = opts.get("--limit").map(|v| v.parse().map_err(|_| "--limit 要是秒數".to_string())).transpose()?.unwrap_or(600);

    let mut capture = Capture::default();
    let specs: Vec<SegmentSpec> = match opts.get("--segments") {
        Some(p) => serde_json::from_str(&std::fs::read_to_string(p).map_err(|e| format!("讀不到 {p}：{e}"))?)
            .map_err(|e| format!("{p}：{e}"))?,
        None => Vec::new(),
    };
    for s in specs {
        let split = match s.layout.as_str() {
            "hd" => false,
            "split" => true,
            other => return Err(format!("{}：不認得的版面 {other}", s.name)),
        };
        if s.end_us <= s.start_us {
            return Err(format!("{}：時間窗是空的", s.name));
        }
        let (w, h) = if split { (HD_W, HD_H / 2) } else { (HD_W, HD_H) };
        let mut child = ffmpeg(&out.join(format!("seg-{}.mp4", s.name)), w, h)?;
        let stdin = child.stdin.take();
        capture.segments.push(Segment {
            name: s.name,
            start: s.start_us,
            end: s.end_us,
            split,
            k: 0,
            child,
            stdin,
            hd_frames: 0,
            original_frames: 0,
        });
    }

    let mut d = Desktop::new(capture, 0);
    if let Some(dir) = opts.get("--hd") {
        let mut hd = Hd::new(Assets::load(Path::new(dir), &orig)?);
        hd.set_enabled(true);
        d.hd = Some(hd);
    }
    let save = out.join("save");
    std::fs::create_dir_all(&save).map_err(|e| format!("無法建立 {}：{e}", save.display()))?;
    let mut host = Scripted {
        d,
        script,
        counts: HashMap::new(),
        sites: BTreeMap::new(),
        stop,
        stop_at: None,
        limit: limit * 1_000_000,
        recomposed: 0,
        recompose_failed: Vec::new(),
        fighters: None,
        health: Vec::new(),
        bot: bot.then(Bot::default),
    };
    let halt = run(&orig, &save, &mut host)?;
    let end = host.d.platform.now;
    eprintln!("停在虛擬時間 {:.3} 秒（{halt:?}）；送出 {} 格，補合成 {} 格", end as f64 / 1e6, host.d.platform.presents, host.recomposed);

    // 收尾：各時間窗補到結尾，關閉 ffmpeg 的輸入並等它寫完。
    let flush_to = host.d.platform.segments.iter().map(|s| s.end).max().unwrap_or(0).max(end);
    host.d.platform.flush(flush_to);
    let mut receipts = Vec::new();
    for mut s in std::mem::take(&mut host.d.platform.segments) {
        drop(s.stdin.take());
        let status = s.child.wait().map_err(|e| format!("{}：等不到 ffmpeg：{e}", s.name))?;
        if s.k < s.total() || !status.success() {
            return Err(format!("{}：只輸出 {}／{} 格，ffmpeg {status}", s.name, s.k, s.total()));
        }
        eprintln!("{}：{} 格，HD {}、原貌 {}", s.name, s.k, s.hd_frames, s.original_frames);
        receipts.push(SegmentReceipt {
            name: s.name,
            start_us: s.start,
            end_us: s.end,
            layout: if s.split { "split".into() } else { "hd".into() },
            frames: s.k,
            hd_frames: s.hd_frames,
            original_frames: s.original_frames,
            ffmpeg_status: status.code(),
        });
    }
    let sounds = std::mem::take(&mut host.d.platform.sounds);
    let sound_count = sounds.len();
    let (samples, peak) = match opts.get("--soundfont") {
        Some(font) => {
            let (n, p) = write_audio(&out.join("audio.wav"), Path::new(font), sounds, flush_to)?;
            (Some(n), Some(p))
        }
        None => (None, None),
    };
    let marks = Marks {
        end_us: end,
        presents: host.d.platform.presents,
        recomposed: host.recomposed,
        recompose_failed: host.recompose_failed,
        original_files: sf_desktop::original::count(),
        fighters: host.fighters,
        health: host.health,
        sites: host.sites.into_iter().map(|(k, v)| (format!("{k:X}"), v)).collect(),
        segments: receipts,
        sounds: sound_count,
        audio_samples: samples,
        audio_peak: peak,
    };
    let json = serde_json::to_string_pretty(&marks).map_err(|e| e.to_string())?;
    std::fs::write(out.join("marks.json"), json + "\n").map_err(|e| format!("寫不出 marks.json：{e}"))?;
    Ok(())
}
