//! 讀 dosgolem 產生的原版 trace（`sf-rust-trace/1`），驅動 `sf-game` 並在每個同步點比對。
//!
//! trace 是逐行文字：
//!
//! | 行 | 意義 |
//! |---|---|
//! | `I <線性> <hex>` | 進入點時比較域內、映像以外的非零初值 |
//! | `S <序號> <site> <what> <指令數> <各區雜湊…> <DAC 雜湊> <顯示>` | 同步點 |
//! | `R <序號> <site> <kind> <值…>` | 環境讀取，值為十六進位 |
//! | `K <序號> <掃描碼>` | 在下一個同步點交付的按鍵 |
//! | `END <指令數> <原因>` | 錄製結束 |
//!
//! 格式與比較域定義見 `docs/spec/051-rust-native-core.md` 與 `rust-remake/re/`。

use std::path::Path;

use sf_game::Game;
use sf_machine::domain::{Domain, Snapshot};
use sf_machine::{Event, Flow, Halt, Host, Machine, ReadKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rec {
    Sync { seq: u32, site: u32, what: String, step: u64, snap: Snapshot },
    Read { seq: u32, site: u32, kind: String, values: Vec<u16> },
    Key { seq: u32, scancode: u8 },
}

#[derive(Clone, Debug, Default)]
pub struct Trace {
    pub meta: Vec<(String, String)>,
    pub initial: Vec<(u32, Vec<u8>)>,
    pub records: Vec<Rec>,
    pub end: Option<(u64, String)>,
}

fn hex16(s: &str) -> Result<u16, String> {
    u16::from_str_radix(s, 16).map_err(|e| format!("{s}：{e}"))
}

fn hex32(s: &str) -> Result<u32, String> {
    u32::from_str_radix(s, 16).map_err(|e| format!("{s}：{e}"))
}

fn hex64(s: &str) -> Result<u64, String> {
    u64::from_str_radix(s, 16).map_err(|e| format!("{s}：{e}"))
}

fn hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err(format!("hex 長度為奇數：{s}"));
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string())).collect()
}

impl Trace {
    pub fn parse(text: &str, regions: usize) -> Result<Trace, String> {
        let mut t = Trace::default();
        let mut lines = text.lines();
        if lines.next() != Some("sf-rust-trace/1") {
            return Err("不是 sf-rust-trace/1".into());
        }
        for (n, line) in lines.enumerate() {
            let f: Vec<&str> = line.split_whitespace().collect();
            let bad = |why: &str| format!("trace 第 {} 行：{why}", n + 2);
            match f.first().copied() {
                None => continue,
                Some("meta") => t.meta.push((f[1].to_string(), f.get(2).unwrap_or(&"").to_string())),
                Some("I") => t.initial.push((hex32(f[1])?, hex_bytes(f[2])?)),
                Some("S") => {
                    if f.len() != 5 + regions + 2 {
                        return Err(bad("同步點欄位數與比較域不符"));
                    }
                    let regions_h = f[5..5 + regions].iter().map(|s| hex64(s)).collect::<Result<_, _>>()?;
                    let disp = hex_bytes(f[5 + regions + 1])?;
                    let display: [u8; 8] = disp.try_into().map_err(|_| bad("顯示欄位長度"))?;
                    t.records.push(Rec::Sync {
                        seq: f[1].parse().map_err(|_| bad("序號"))?,
                        site: hex32(f[2])?,
                        what: f[3].to_string(),
                        step: f[4].parse().map_err(|_| bad("指令數"))?,
                        snap: Snapshot { regions: regions_h, dac: hex64(f[5 + regions])?, display },
                    });
                }
                Some("R") => t.records.push(Rec::Read {
                    seq: f[1].parse().map_err(|_| bad("序號"))?,
                    site: hex32(f[2])?,
                    kind: f[3].to_string(),
                    values: f[4..].iter().map(|s| hex16(s)).collect::<Result<_, _>>()?,
                }),
                Some("K") => t.records.push(Rec::Key {
                    seq: f[1].parse().map_err(|_| bad("序號"))?,
                    scancode: u8::from_str_radix(f[2], 16).map_err(|_| bad("掃描碼"))?,
                }),
                Some("END") => t.end = Some((f[1].parse().map_err(|_| bad("指令數"))?, f[2..].join(" "))),
                Some(other) => return Err(bad(&format!("未知記錄 {other}"))),
            }
        }
        Ok(t)
    }
}

/// 依 trace 交付環境值並比對同步點的 [`Host`]。
pub struct Replay {
    pub trace: Trace,
    pub domain: Domain,
    pos: usize,
    pub syncs_matched: u32,
    pub reads_served: u32,
    /// 指定序號的同步點存下 Rust 端的完整比較域，供與 Go 端 dump 逐 byte 比較。
    pub dump_at: Option<u32>,
    pub dumped: Vec<(String, Vec<u8>)>,
}

impl Replay {
    pub fn new(trace: Trace, domain: Domain) -> Replay {
        Replay { trace, domain, pos: 0, syncs_matched: 0, reads_served: 0, dump_at: None, dumped: Vec::new() }
    }

    fn describe(&self) -> String {
        match self.trace.records.get(self.pos) {
            Some(Rec::Sync { seq, site, what, .. }) => format!("trace 下一筆是 #{seq} 同步點 {site:05X} {what}"),
            Some(Rec::Read { seq, site, kind, .. }) => format!("trace 下一筆是 #{seq} 讀取 {site:05X} {kind}"),
            Some(Rec::Key { seq, .. }) => format!("trace 下一筆是 #{seq} 按鍵"),
            None => "trace 已無記錄".into(),
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.trace.records.len()
    }
}

impl Host for Replay {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        let mut events = Vec::new();
        while let Some(Rec::Key { scancode, .. }) = self.trace.records.get(self.pos) {
            events.push(Event::Scancode(*scancode));
            self.pos += 1;
        }
        let Some(Rec::Sync { seq, site: want, what, snap, .. }) = self.trace.records.get(self.pos).cloned() else {
            return Err(Halt::Mismatch(format!("Rust 到同步點 {site:05X}；{}", self.describe())));
        };
        if want != site {
            return Err(Halt::Mismatch(format!("Rust 到同步點 {site:05X}；{}", self.describe())));
        }
        let ours = self.domain.snapshot(m);
        if self.dump_at == Some(seq) {
            for s in self.domain.include.clone() {
                self.dumped.push((s.name.clone(), self.domain.region(m, &s)));
            }
            self.dumped.push(("dac".into(), m.vga.dac.to_vec()));
        }
        if ours != snap {
            let mut diff = Vec::new();
            for (i, s) in self.domain.include.iter().enumerate() {
                if ours.regions[i] != snap.regions[i] {
                    diff.push(s.name.clone());
                }
            }
            if ours.dac != snap.dac {
                diff.push("dac".into());
            }
            if ours.display != snap.display {
                diff.push(format!("display ours {:02x?} oracle {:02x?}", ours.display, snap.display));
            }
            return Err(Halt::Mismatch(format!("#{seq} 同步點 {site:05X} {what} 比較域不同：{}", diff.join("、"))));
        }
        self.pos += 1;
        self.syncs_matched += 1;
        if self.at_end() {
            return Err(Halt::TraceEnd);
        }
        Ok(events)
    }

    fn read(&mut self, site: u32, kind: ReadKind, _m: &Machine) -> Flow<[u16; 4]> {
        match self.trace.records.get(self.pos) {
            Some(Rec::Read { site: want, kind: k, values, .. }) if *want == site && k == kind.name() => {
                let mut out = [0u16; 4];
                for (i, v) in values.iter().take(4).enumerate() {
                    out[i] = *v;
                }
                self.pos += 1;
                self.reads_served += 1;
                Ok(out)
            }
            _ => Err(Halt::Mismatch(format!("Rust 讀取 {site:05X} {}；{}", kind.name(), self.describe()))),
        }
    }
}

/// 重播結果。
pub struct Report {
    pub halt: Halt,
    pub syncs_matched: u32,
    pub reads_served: u32,
    pub records: usize,
    pub dumped: Vec<(String, Vec<u8>)>,
}

/// 從進入點以 trace 重播。`write_dir` 是遊戲寫檔的可寫目錄。
pub fn replay(orig: &Path, write_dir: &Path, trace: Trace, dump_at: Option<u32>) -> Result<Report, String> {
    let mut m = Machine::new(orig, write_dir)?;
    let launcher = sf_game::launcher::SfCom::load(orig)?;
    for (lin, bytes) in &trace.initial {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let records = trace.records.len();
    let mut host = Replay::new(trace, Domain::standard());
    host.dump_at = dump_at;
    let halt = {
        let mut g = Game::new(m, &mut host, launcher);
        match sf_game::boot::start(&mut g) {
            Ok(()) => Halt::Exit("start 正常返回".into()),
            Err(h) => h,
        }
    };
    Ok(Report { halt, syncs_matched: host.syncs_matched, reads_served: host.reads_served, records, dumped: host.dumped })
}
