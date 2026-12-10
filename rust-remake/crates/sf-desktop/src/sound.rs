//! 原版音樂與 PCM 的發聲模型（規格 050、051 R5）。
//!
//! 遊戲經呼叫層發出 [`AudioRequest`](sf_machine::AudioRequest)，桌面 Host 在請求當下從記憶體
//! 取出曲子與 PCM（[`Song::read`]、[`Pcm::read`]），以 [`Sound`] 交給音訊執行緒的 [`Mixer`]。
//! 曲子以 SoundFont 合成；PCM 依 seg001 三個裝置函式（199A8h、19C14h、19EF6h）共同的播放
//! 控制發聲。位址都是 IDA 線性位址。
//!
//! 硬體時序依公開規格近似（規格 050）：PCM 為 8000 Hz 四位元線性取樣，線性內插到輸出取樣率；
//! 不重現 PC 喇叭的一位元輸出或 PIT 量化。

use std::collections::VecDeque;
use std::sync::Arc;

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use sf_machine::{linear, Machine};

/// 1 MiB 位址空間。
const MEMORY_END: usize = 0x10_0000;
/// 曲子長度上限。SF000.MUS 各段都小於 64 KiB；超過視為來源錯誤。
const SONG_MAX: usize = 0x4_0000;
/// 1981Eh 與 19873h 都以 1F40h 呼叫裝置函式。
pub const PCM_RATE: u32 = 8000;

/// 曲子：標準 MIDI 檔的 division（每四分音符 tick 數）與各軌的事件 bytes。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Song {
    pub division: u16,
    pub tracks: Vec<Vec<u8>>,
}

fn be16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

impl Song {
    /// 從 `seg:off` 讀出標準 MIDI 檔（MThd 與各 MTrk）。
    pub fn read(m: &Machine, seg: u16, off: u16) -> Result<Song, String> {
        let start = linear(seg, off) as usize;
        let len = (MEMORY_END - start).min(SONG_MAX);
        Song::parse(m.mem.slice(start as u32, len))
    }

    /// 解析標準 MIDI 檔。只接受以 tick 計的 division；格式或長度不合時回傳原因。
    pub fn parse(b: &[u8]) -> Result<Song, String> {
        if b.len() < 14 || &b[0..4] != b"MThd" {
            return Err("沒有 MThd 表頭".into());
        }
        let head = be32(&b[4..8]) as usize;
        if head < 6 || 8 + head > b.len() {
            return Err(format!("MThd 長度 {head} 不合"));
        }
        let count = be16(&b[10..12]) as usize;
        let division = be16(&b[12..14]);
        if division == 0 || division & 0x8000 != 0 {
            return Err(format!("不支援的 division {division:04X}h"));
        }
        if count == 0 || count > 64 {
            return Err(format!("軌數 {count} 不合"));
        }
        let mut pos = 8 + head;
        let mut tracks = Vec::with_capacity(count);
        for i in 0..count {
            if pos + 8 > b.len() || &b[pos..pos + 4] != b"MTrk" {
                return Err(format!("第 {i} 軌沒有 MTrk"));
            }
            let len = be32(&b[pos + 4..pos + 8]) as usize;
            if pos + 8 + len > b.len() {
                return Err(format!("第 {i} 軌長度 {len} 超出範圍"));
            }
            tracks.push(b[pos + 8..pos + 8 + len].to_vec());
            pos += 8 + len;
        }
        Ok(Song { division, tracks })
    }
}

/// Compact PCM 記錄：32 byte 表頭，+1Bh 的字是資料長度，資料從 +20h 起。
/// 每 byte 兩個四位元取樣，高半在前（198F2h–1990Dh 取高半、198DDh–198ECh 取低半左移 4 位）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcm {
    /// +20h 起的資料。
    pub data: Arc<[u8]>,
    /// 表頭是否為 `Compact PCM File` 加 1Ah。driver 不檢查，這裡只供診斷。
    pub tagged: bool,
}

const PCM_TAG: &[u8] = b"Compact PCM File\x1a";

impl Pcm {
    /// 從 `seg:off` 讀出 PCM 記錄。driver 不檢查表頭，照長度播放；這裡也一樣。
    pub fn read(m: &Machine, seg: u16, off: u16) -> Result<Pcm, String> {
        let start = linear(seg, off) as usize;
        if start + 0x20 > MEMORY_END {
            return Err(format!("{seg:04X}:{off:04X} 的表頭超出記憶體"));
        }
        let head = m.mem.slice(start as u32, 0x20);
        let len = u16::from_le_bytes([head[0x1B], head[0x1C]]) as usize;
        if start + 0x20 + len > MEMORY_END {
            return Err(format!("{seg:04X}:{off:04X} 的資料長度 {len} 超出記憶體"));
        }
        Ok(Pcm {
            data: m.mem.slice(start as u32 + 0x20, len).into(),
            tagged: &head[..PCM_TAG.len()] == PCM_TAG,
        })
    }
}

/// 背景執行緒以 SoundFont 建好的合成器。建立時要配置各聲部與效果的緩衝（測試機實測 2–6 ms），
/// 不在音訊回呼內做。
pub struct Synth {
    synth: Box<Synthesizer>,
    rate: u32,
}

impl Synth {
    /// 以輸出取樣率建立合成器。
    pub fn new(font: &Arc<SoundFont>, rate: u32) -> Result<Self, String> {
        let settings = SynthesizerSettings::new(rate as i32);
        let synth = Synthesizer::new(font, &settings).map_err(|e| format!("SoundFont 無法建立合成器：{e:?}"))?;
        Ok(Synth { synth: Box::new(synth), rate })
    }
}

impl std::fmt::Debug for Synth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Synth({} Hz)", self.rate)
    }
}

/// 交給音訊執行緒的命令。
#[derive(Debug)]
pub enum Sound {
    /// 1839Eh 的音樂裝置設定：低位元組 1–6 為開（183CEh–183D8h）。
    Midi(bool),
    /// 197CEh 的數位音效設定：非 0 為開（197D6h）。
    Digital(bool),
    Music(Song),
    StopMusic,
    Sample { pcm: Pcm, control: u16, repeats: u16 },
    /// 184ADh：關閉 driver。
    Shutdown,
    /// 背景執行緒建好的合成器。
    Synth(Synth),
    /// 前端暫停：輸出靜音，曲子與語音停在原處，繼續後接著播。
    Pause(bool),
}

/// 音樂裝置設定換成開關：183D1h `xor ah, ah`，大於 6 視為 0。
pub fn midi_enabled(requested: u16) -> bool {
    matches!(requested & 0xFF, 1..=6)
}

// ---------------------------------------------------------------------------
// 序列器
// ---------------------------------------------------------------------------

struct Track {
    data: Vec<u8>,
    pos: usize,
    status: u8,
    /// 距下一個事件還有幾個 tick。
    wait: u32,
    alive: bool,
}

impl Track {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn varlen(&mut self) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            v = v << 7 | (b & 0x7F) as u32;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn skip(&mut self, n: u32) -> Option<()> {
        let end = self.pos.checked_add(n as usize)?;
        (end <= self.data.len()).then(|| self.pos = end)
    }
}

/// 一個事件的結果。
enum Step {
    Done,
    /// FF 2F（軌結束）：driver 在 18949h–1895Ch 把這一軌的讀取位置還原到軌首，各軌各自循環。
    Loop,
}

/// 依標準 MIDI 檔的時間演奏一首曲子，把通道訊息交給合成器。
pub struct Sequencer {
    tracks: Vec<Track>,
    division: u32,
    /// 每四分音符微秒數，FF 51 改變；預設 120 BPM。
    tempo: u32,
    frac: f64,
    started: bool,
}

impl Sequencer {
    pub fn new(song: Song) -> Self {
        let tracks = song
            .tracks
            .into_iter()
            .map(|data| {
                let mut t = Track { data, pos: 0, status: 0, wait: 0, alive: true };
                match t.varlen() {
                    Some(d) => t.wait = d,
                    None => t.alive = false,
                }
                t
            })
            .collect();
        Sequencer { tracks, division: song.division as u32, tempo: 500_000, frac: 0.0, started: false }
    }

    /// 推進 `frames` 個輸出取樣（取樣率 `rate`），依序把到期的通道訊息（狀態、資料 1、資料 2）交給 `out`。
    pub fn advance(&mut self, frames: usize, rate: u32, out: &mut impl FnMut(u8, u8, u8)) {
        if !self.started {
            self.started = true;
            self.fire(out);
        }
        self.frac += frames as f64 * self.division as f64 * 1e6 / (self.tempo as f64 * rate as f64);
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            for t in self.tracks.iter_mut().filter(|t| t.alive) {
                t.wait -= 1;
            }
            self.fire(out);
        }
    }

    pub fn alive(&self) -> bool {
        self.tracks.iter().any(|t| t.alive)
    }

    /// 執行這個 tick 到期的事件。之後每條活著的軌都有正的 `wait`。
    fn fire(&mut self, out: &mut impl FnMut(u8, u8, u8)) {
        for i in 0..self.tracks.len() {
            let mut loops = 0;
            while self.tracks[i].alive && self.tracks[i].wait == 0 {
                let step = self.event(i, out);
                let t = &mut self.tracks[i];
                match step {
                    Some(Step::Loop) => {
                        // 一個 tick 內循環兩次表示整軌沒有時間長度，停掉以免卡住。
                        loops += 1;
                        if loops > 1 {
                            t.alive = false;
                            break;
                        }
                        t.pos = 0;
                        t.status = 0;
                    }
                    Some(Step::Done) => {}
                    None => {
                        t.alive = false;
                        break;
                    }
                }
                match t.varlen() {
                    Some(d) => t.wait = d,
                    None => t.alive = false,
                }
            }
        }
    }

    fn event(&mut self, i: usize, out: &mut impl FnMut(u8, u8, u8)) -> Option<Step> {
        let t = &mut self.tracks[i];
        let first = t.byte()?;
        let (status, d1) = if first & 0x80 != 0 {
            (first, None)
        } else if t.status != 0 {
            (t.status, Some(first))
        } else {
            return None;
        };
        match status {
            0x80..=0xEF => {
                t.status = status;
                let d1 = match d1 {
                    Some(d) => d,
                    None => t.byte()?,
                };
                let d2 = if matches!(status & 0xF0, 0xC0 | 0xD0) { 0 } else { t.byte()? };
                out(status, d1, d2);
                Some(Step::Done)
            }
            0xF0 | 0xF7 => {
                t.status = 0;
                let n = t.varlen()?;
                t.skip(n)?;
                Some(Step::Done)
            }
            0xFF => {
                let kind = t.byte()?;
                let n = t.varlen()?;
                if kind == 0x2F {
                    return Some(Step::Loop);
                }
                if kind == 0x51 && n == 3 && t.pos + 3 <= t.data.len() {
                    let b = &t.data[t.pos..t.pos + 3];
                    let tempo = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
                    if tempo != 0 {
                        self.tempo = tempo;
                    }
                }
                let t = &mut self.tracks[i];
                t.skip(n)?;
                Some(Step::Done)
            }
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// PCM
// ---------------------------------------------------------------------------

struct Playing {
    data: Arc<[u8]>,
    /// 這一輪從第幾 byte 開始：第一輪從 +21h（199FBh `inc cx`），之後從 +20h（19951h）。
    start: usize,
    /// 這一輪的第幾個取樣（8000 Hz）與小數部分。
    pos: usize,
    frac: f64,
    /// 還要播幾輪；0 表示不停循環（19959h：cx 為 0 時不遞減）。
    left: u32,
    control: u16,
}

impl Playing {
    fn new(pcm: &Pcm, control: u16, repeats: u16) -> Self {
        // 19961h 只遞減低位元組：cx 非 0 而低位元組為 0 時播 256 輪。
        let left = match (repeats, repeats & 0xFF) {
            (0, _) => 0,
            (_, 0) => 256,
            (_, n) => n as u32,
        };
        Playing { data: pcm.data.clone(), start: 1, pos: 0, frac: 0.0, left, control }
    }

    /// 這一輪的取樣數：讀取位置小於 +20h + 長度 − 1 時才播（198FAh），每 byte 兩個取樣。
    fn pass_len(&self) -> usize {
        2 * self.data.len().saturating_sub(1).saturating_sub(self.start)
    }

    fn sample(&self, k: usize) -> f32 {
        let b = self.data[self.start + k / 2];
        let n = if k % 2 == 0 { b >> 4 } else { b & 0x0F };
        (n as f32 - 7.5) / 8.0
    }

    /// 產生一個輸出取樣；播完時回傳 `None`。
    fn next(&mut self, step: f64) -> Option<f32> {
        // 19A0Fh：長度為 0 時不啟動，立即清掉播放中旗標。
        if self.data.is_empty() {
            return None;
        }
        loop {
            let len = self.pass_len();
            if self.pos < len {
                let a = self.sample(self.pos);
                let b = if self.pos + 1 < len { self.sample(self.pos + 1) } else { a };
                let v = a + (b - a) * self.frac as f32;
                self.frac += step;
                while self.frac >= 1.0 {
                    self.frac -= 1.0;
                    self.pos += 1;
                }
                return Some(v);
            }
            // 一輪結束：位置回到 +20h。
            self.pos = 0;
            self.start = 0;
            if self.left == 0 {
                if self.pass_len() == 0 {
                    return Some(0.0);
                }
                continue;
            }
            self.left -= 1;
            if self.left == 0 {
                return None;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 混音
// ---------------------------------------------------------------------------

/// 合成器每次演奏的取樣數，也是 MIDI 事件的時間解析度。
const BLOCK: usize = 64;
/// 控制 1 排隊的上限。原版在這裡讓遊戲等前一段播完；桌面版不讓遊戲等，改為排隊。
const QUEUE_MAX: usize = 8;
/// 軟膝限幅的起點。音樂乘增益後峰值約 0.62、PCM 為 0.5，兩者同時接近峰值時和會超過 1。
const KNEE: f32 = 0.9;

/// 兩路相加後的限幅：絕對值不超過 KNEE 時原樣輸出；超過的部分以 tanh 收斂，在一般範圍內不到滿刻度，
/// 取代原本截到 ±1 的硬削波。
fn limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh()).copysign(x)
    }
}

/// 音訊執行緒的發聲狀態。
pub struct Mixer {
    rate: u32,
    synth: Option<Box<Synthesizer>>,
    seq: Option<Sequencer>,
    /// 合成器還沒載入時收到的曲子，載入後從頭演奏。
    waiting: Option<Song>,
    music_on: bool,
    digital_on: bool,
    voice: Option<Playing>,
    queue: VecDeque<(Pcm, u16, u16)>,
    left: Vec<f32>,
    right: Vec<f32>,
    paused: bool,
    pub music_gain: f32,
    pub voice_gain: f32,
}

impl Mixer {
    pub fn new(rate: u32) -> Self {
        Mixer {
            rate,
            synth: None,
            seq: None,
            waiting: None,
            music_on: false,
            digital_on: false,
            voice: None,
            queue: VecDeque::new(),
            left: vec![0.0; BLOCK],
            right: vec![0.0; BLOCK],
            music_gain: 0.6,
            voice_gain: 0.5,
            paused: false,
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn voice_playing(&self) -> bool {
        self.voice.is_some()
    }

    pub fn music_playing(&self) -> bool {
        self.seq.is_some() || self.waiting.is_some()
    }

    pub fn command(&mut self, s: Sound) {
        match s {
            Sound::Pause(on) => self.paused = on,
            Sound::Midi(on) => {
                self.music_on = on;
                if !on {
                    self.stop_music();
                }
            }
            Sound::Digital(on) => {
                self.digital_on = on;
                if !on {
                    self.voice = None;
                    self.queue.clear();
                }
            }
            Sound::Music(song) => {
                self.stop_music();
                if !self.music_on {
                    return;
                }
                match self.synth.as_mut() {
                    Some(synth) => {
                        synth.reset();
                        self.seq = Some(Sequencer::new(song));
                    }
                    None => self.waiting = Some(song),
                }
            }
            Sound::StopMusic => self.stop_music(),
            Sound::Sample { pcm, control, repeats } => self.sample(pcm, control, repeats),
            Sound::Shutdown => {
                self.stop_music();
                self.voice = None;
                self.queue.clear();
            }
            Sound::Synth(s) => {
                if s.rate != self.rate {
                    eprintln!("合成器取樣率 {} Hz 與輸出 {} Hz 不同，音樂不發聲", s.rate, self.rate);
                    return;
                }
                self.synth = Some(s.synth);
                if let Some(song) = self.waiting.take() {
                    self.seq = Some(Sequencer::new(song));
                }
            }
        }
    }

    fn stop_music(&mut self) {
        self.seq = None;
        self.waiting = None;
        if let Some(synth) = self.synth.as_mut() {
            synth.note_off_all(false);
        }
    }

    /// 199AEh–199D5h 的播放控制，三個裝置函式相同：
    /// - 3：停掉目前的再播；
    /// - 目前在播的控制是 3（cs:byte_1979Fh）時，其他控制都不播；
    /// - 1：不停目前的，等它播完再播（198C3h 忙等），桌面版改為排隊；
    /// - 4：正在播（cs:word_1979Ch 低位元組非 0）就不播；
    /// - 其他（0、2）：停掉目前的再播。2 另在 19AA9h 等播完，桌面版不讓遊戲等。
    fn sample(&mut self, pcm: Pcm, control: u16, repeats: u16) {
        if !self.digital_on {
            return;
        }
        if control != 3 {
            if self.voice.as_ref().is_some_and(|v| v.control == 3) {
                return;
            }
            if control == 1 && self.voice.is_some() {
                if self.queue.len() < QUEUE_MAX {
                    self.queue.push_back((pcm, control, repeats));
                }
                return;
            }
            if control == 4 && self.voice.is_some() {
                return;
            }
        }
        self.queue.clear();
        self.voice = Some(Playing::new(&pcm, control, repeats));
    }

    fn next_voice(&mut self, step: f64) -> f32 {
        loop {
            let Some(v) = self.voice.as_mut() else { return 0.0 };
            if let Some(x) = v.next(step) {
                return x;
            }
            self.voice = self.queue.pop_front().map(|(p, c, r)| Playing::new(&p, c, r));
        }
    }

    /// 演奏立體聲交錯取樣（左、右、左、右……）。
    pub fn render(&mut self, out: &mut [f32]) {
        if self.paused {
            out.fill(0.0);
            return;
        }
        let step = PCM_RATE as f64 / self.rate as f64;
        for chunk in out.chunks_mut(BLOCK * 2) {
            let n = chunk.len() / 2;
            let (l, r) = (&mut self.left[..n], &mut self.right[..n]);
            match self.synth.as_mut() {
                Some(synth) => {
                    if let Some(seq) = self.seq.as_mut() {
                        seq.advance(n, self.rate, &mut |s, d1, d2| {
                            synth.process_midi_message((s & 0x0F) as i32, (s & 0xF0) as i32, d1 as i32, d2 as i32)
                        });
                    }
                    synth.render(l, r);
                }
                None => {
                    l.fill(0.0);
                    r.fill(0.0);
                }
            }
            for i in 0..n {
                let v = self.next_voice(step) * self.voice_gain;
                chunk[2 * i] = limit(self.left[i] * self.music_gain + v);
                chunk[2 * i + 1] = limit(self.right[i] * self.music_gain + v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_passes_quiet_samples_and_stays_below_full_scale() {
        for x in [-0.9f32, -0.62, -0.5, 0.0, 0.3, 0.86, 0.9] {
            assert_eq!(limit(x), x);
        }
        // 音樂峰值 1.04 乘 0.6 再加 PCM 0.5 約 1.12；1.3 以內轉成 16 位元都不到 32767。
        let mut prev = limit(KNEE);
        for i in 1..=60 {
            let x = KNEE + i as f32 * 0.01;
            let y = limit(x);
            assert!(y > prev && y < 1.0, "{x} -> {y}");
            assert_eq!(limit(-x), -y);
            if x <= 1.3 {
                assert!(y * 32768.0 < 32767.0, "{x} -> {y}");
            }
            prev = y;
        }
    }

    fn smf(division: u16, tracks: &[&[u8]]) -> Vec<u8> {
        let mut b = b"MThd\0\0\0\x06\0\x01".to_vec();
        b.extend((tracks.len() as u16).to_be_bytes());
        b.extend(division.to_be_bytes());
        for t in tracks {
            b.extend(b"MTrk");
            b.extend((t.len() as u32).to_be_bytes());
            b.extend(*t);
        }
        b
    }

    #[test]
    fn song_parse_and_reject() {
        let b = smf(96, &[&[0, 0xFF, 0x2F, 0]]);
        let s = Song::parse(&b).unwrap();
        assert_eq!(s.division, 96);
        assert_eq!(s.tracks, vec![vec![0, 0xFF, 0x2F, 0]]);
        assert!(Song::parse(&b[..b.len() - 1]).is_err());
        assert!(Song::parse(b"RIFF\0\0\0\x06\0\0\0\x01\0\x60").is_err());
    }

    /// 以 tick 為單位推進：division 1、tempo 1 秒、取樣率 1 → 每個取樣一個 tick。
    fn run(seq: &mut Sequencer, ticks: usize) -> Vec<(usize, u8, u8, u8)> {
        seq.tempo = 1_000_000;
        let mut got = vec![];
        for tick in 0..ticks {
            seq.advance(if tick == 0 { 0 } else { 1 }, 1, &mut |s, a, b| got.push((tick, s, a, b)));
        }
        got
    }

    #[test]
    fn sequencer_running_status_and_per_track_loop() {
        // 軌 0：tick 0 按下 60，tick 2 以 running status 按下 62，tick 3 結束 → 回到軌首。
        let t0: &[u8] = &[0, 0x90, 60, 100, 2, 62, 100, 1, 0xFF, 0x2F, 0];
        // 軌 1：tick 1 換音色，tick 5 結束。
        let t1: &[u8] = &[1, 0xC1, 5, 4, 0xFF, 0x2F, 0];
        let song = Song { division: 1, tracks: vec![t0.to_vec(), t1.to_vec()] };
        let mut seq = Sequencer::new(song);
        let got = run(&mut seq, 8);
        assert_eq!(
            got,
            vec![
                (0, 0x90, 60, 100),
                (1, 0xC1, 5, 0),
                (2, 0x90, 62, 100),
                (3, 0x90, 60, 100), // 軌 0 在 tick 3 結束並立即從頭來（delta 0）
                (5, 0x90, 62, 100),
                (6, 0x90, 60, 100),
                (6, 0xC1, 5, 0), // 軌 1 在 tick 5 結束，從頭再等 1 tick
            ]
        );
    }

    #[test]
    fn sequencer_tempo_and_empty_loop() {
        // FF 51 把 tempo 改成每四分音符 2 秒；整軌沒有時間長度時停掉而不卡住。
        let t0: &[u8] = &[0, 0xFF, 0x51, 3, 0x1E, 0x84, 0x80, 0, 0xFF, 0x2F, 0];
        let mut seq = Sequencer::new(Song { division: 1, tracks: vec![t0.to_vec()] });
        let mut n = 0;
        seq.advance(0, 1, &mut |_, _, _| n += 1);
        assert_eq!(seq.tempo, 2_000_000);
        assert!(!seq.alive());
    }

    fn pcm(bytes: &[u8]) -> Pcm {
        Pcm { data: bytes.into(), tagged: true }
    }

    fn drain(p: &mut Playing) -> Vec<f32> {
        let mut v = vec![];
        while let Some(x) = p.next(1.0) {
            v.push(x);
            assert!(v.len() < 1000);
        }
        v
    }

    #[test]
    fn pcm_passes_follow_driver_pointers() {
        // 資料 4 byte：第一輪播 +21h、+22h（長度 − 2），之後每輪 +20h 起 3 byte。
        let p = pcm(&[0x00, 0xF0, 0x8F, 0x11]);
        let once = drain(&mut Playing::new(&p, 0, 1));
        assert_eq!(once, vec![0.9375, -0.9375, 0.0625, 0.9375]);
        let twice = drain(&mut Playing::new(&p, 0, 2));
        assert_eq!(twice.len(), 4 + 6);
        assert_eq!(twice[4..6], [-0.9375, -0.9375]);
        // cx 低位元組為 0 時播 256 輪。
        assert_eq!(Playing::new(&p, 0, 0x100).left, 256);
    }

    #[test]
    fn control_semantics() {
        let mut m = Mixer::new(PCM_RATE);
        m.command(Sound::Digital(true));
        let a = pcm(&[0; 10]);
        let b = pcm(&[0x88; 10]);
        m.command(Sound::Sample { pcm: a.clone(), control: 0, repeats: 0 });
        // 4：正在播就不播。
        m.command(Sound::Sample { pcm: b.clone(), control: 4, repeats: 1 });
        assert_eq!(m.voice.as_ref().unwrap().data, a.data);
        // 1：排隊。
        m.command(Sound::Sample { pcm: b.clone(), control: 1, repeats: 1 });
        assert_eq!(m.queue.len(), 1);
        // 3：停掉目前的，清掉排隊；之後非 3 的都不播。
        m.command(Sound::Sample { pcm: b.clone(), control: 3, repeats: 1 });
        assert_eq!(m.voice.as_ref().unwrap().control, 3);
        assert!(m.queue.is_empty());
        m.command(Sound::Sample { pcm: a.clone(), control: 0, repeats: 1 });
        assert_eq!(m.voice.as_ref().unwrap().data, b.data);
        // 播完後換排隊的下一段。
        let mut out = vec![0.0; 2 * 40];
        m.render(&mut out);
        assert!(!m.voice_playing());
        // 數位音效設定為 0 時不播。
        m.command(Sound::Digital(false));
        m.command(Sound::Sample { pcm: a, control: 0, repeats: 1 });
        assert!(!m.voice_playing());
    }

    #[test]
    fn pause_holds_the_voice() {
        let mut m = Mixer::new(PCM_RATE);
        m.command(Sound::Digital(true));
        m.command(Sound::Sample { pcm: pcm(&[0xFF; 10]), control: 0, repeats: 1 });
        m.command(Sound::Pause(true));
        let mut out = vec![1.0; 2 * 40];
        m.render(&mut out);
        assert!(out.iter().all(|&x| x == 0.0));
        assert!(m.voice_playing());
        m.command(Sound::Pause(false));
        m.render(&mut out);
        assert!(out.iter().any(|&x| x != 0.0));
        assert!(!m.voice_playing());
    }

    #[test]
    fn midi_setting() {
        assert!(!midi_enabled(0));
        assert!(midi_enabled(0x0303));
        assert!(!midi_enabled(7));
    }
}
