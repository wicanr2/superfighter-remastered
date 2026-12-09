//! 讀 dosgolem 產生的原版 trace（`sf-rust-trace/1`），驅動 `sf-game` 並在每個同步點比對。
//!
//! trace 是逐行文字：
//!
//! | 行 | 意義 |
//! |---|---|
//! | `I <線性> <hex>` | 進入點時比較域內、映像以外的非零初值 |
//! | `S <序號> <site> <what> <指令數> <各區雜湊…> <DAC 雜湊> <顯示>` | 同步點 |
//! | `R <序號> <site> <kind> <值…>` | 環境讀取，值為十六進位 |
//! | `K <序號> <掃描碼> <bios\|int9>` | 前一個同步點快照之後送達的按鍵，十六進位，放開碼 bit 7 為 1；末欄是原版當時 INT 9 的擁有者 |
//! | `M <序號> <事件遮罩> <x> <y>` | 前一個同步點快照之後的滑鼠事件：INT 33h 事件遮罩（十六進位，位置沒變的移動為 0）與事件後的游標座標（十進位像素） |
//! | `END <指令數> <原因>` | 錄製結束 |
//!
//! 格式與比較域定義見 `docs/spec/051-rust-native-core.md` 與 `rust-remake/re/`。

use std::collections::VecDeque;
use std::path::Path;

pub mod explore;

use sf_game::Game;
use sf_machine::domain::{Domain, Snapshot};
use sf_machine::{DrawEvent, Event, Flow, Halt, Host, Machine, Painter, ReadKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rec {
    Sync { seq: u32, site: u32, what: String, step: u64, snap: Snapshot },
    Read { seq: u32, site: u32, kind: String, values: Vec<u16> },
    /// `bios` 為真表示原版當時 INT 9 仍是 BIOS。
    Key { seq: u32, scancode: u8, bios: bool },
    Mouse { seq: u32, mask: u16, x: u16, y: u16 },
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
    /// `meta assist`：錄製時的通關輔助設定（規格 055）。沒有這行時全部關閉。
    pub fn assist(&self) -> Result<sf_game::assist::Assist, String> {
        let spec = self.meta.iter().find(|(k, _)| k == "assist").map_or("", |(_, v)| v.as_str());
        sf_game::assist::Assist::parse(spec)
    }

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
                    bios: match f.get(3).copied() {
                        Some("bios") => true,
                        Some("int9") => false,
                        _ => return Err(bad("按鍵目標")),
                    },
                }),
                Some("M") => t.records.push(Rec::Mouse {
                    seq: f[1].parse().map_err(|_| bad("序號"))?,
                    mask: hex16(f.get(2).ok_or_else(|| bad("欄位數"))?)?,
                    x: f.get(3).and_then(|v| v.parse().ok()).ok_or_else(|| bad("x"))?,
                    y: f.get(4).and_then(|v| v.parse().ok()).ok_or_else(|| bad("y"))?,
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
    /// 交給遊戲的 K 記錄數。
    pub keys_delivered: u32,
    /// 交給遊戲的 M 記錄數。
    pub mouse_delivered: u32,
    /// 其中送到 BIOS（INT 9 未被遊戲接管）的數目。
    pub bios_keys: u32,
    /// 原版送到 BIOS、Rust 尚未交給 [`Host::bios_key`] 的按鍵。
    bios_pending: VecDeque<u8>,
    /// Rust 交付按鍵的對象與原版不同時的說明，下一次同步或讀取時回報。
    route_error: Option<String>,
    /// 指定序號的同步點存下 Rust 端的完整比較域，供與 Go 端 dump 逐 byte 比較。
    pub dump_at: Option<u32>,
    pub dumped: Vec<(String, Vec<u8>)>,
    /// 依繪製事件重組畫面，送顯示時與實際畫面緩衝逐點比較（規格 053 D）。
    pub painter: Painter,
    draw_error: Option<String>,
}

impl Replay {
    pub fn new(trace: Trace, domain: Domain) -> Replay {
        Replay {
            trace,
            domain,
            pos: 0,
            syncs_matched: 0,
            reads_served: 0,
            keys_delivered: 0,
            mouse_delivered: 0,
            bios_keys: 0,
            bios_pending: VecDeque::new(),
            route_error: None,
            dump_at: None,
            dumped: Vec::new(),
            painter: Painter::default(),
            draw_error: None,
        }
    }

    fn describe(&self) -> String {
        match self.trace.records.get(self.pos) {
            Some(Rec::Sync { seq, site, what, .. }) => format!("trace 下一筆是 #{seq} 同步點 {site:05X} {what}"),
            Some(Rec::Read { seq, site, kind, .. }) => format!("trace 下一筆是 #{seq} 讀取 {site:05X} {kind}"),
            Some(Rec::Key { seq, .. }) => format!("trace 下一筆是 #{seq} 按鍵"),
            Some(Rec::Mouse { seq, .. }) => format!("trace 下一筆是 #{seq} 滑鼠事件"),
            None => "trace 已無記錄".into(),
        }
    }

    fn at_end(&self) -> bool {
        self.pos >= self.trace.records.len()
    }

    /// 繪製事件的重組是否與實際記憶體相符。
    fn check_draw(&mut self, m: &Machine) -> Flow<()> {
        let e = self.draw_error.take().map_or_else(|| self.painter.settle(m), Err);
        e.map_err(|e| Halt::Mismatch(format!("繪製事件：{e}")))
    }

    /// 上一個同步點送出的按鍵是否都交給了原版當時的 INT 9 擁有者。
    fn check_route(&mut self) -> Flow<()> {
        if let Some(e) = self.route_error.take() {
            return Err(Halt::Mismatch(e));
        }
        if !self.bios_pending.is_empty() {
            return Err(Halt::Mismatch(format!(
                "原版當時 INT 9 是 BIOS，Rust 沒有把 {:02X?} 交給 BIOS",
                self.bios_pending
            )));
        }
        Ok(())
    }
}

impl Host for Replay {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.check_draw(m)?;
        self.check_route()?;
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
        // 錄製器在快照之後注入按鍵或滑鼠事件，原版的 INT 9 或滑鼠回呼在執行同步點那條指令
        // 之前跑完。
        let mut events = Vec::new();
        loop {
            match self.trace.records.get(self.pos) {
                Some(Rec::Key { scancode, bios, .. }) => {
                    events.push(Event::Scancode(*scancode));
                    if *bios {
                        self.bios_pending.push_back(*scancode);
                    }
                    self.keys_delivered += 1;
                }
                Some(Rec::Mouse { mask, .. }) => {
                    events.push(Event::Mouse(*mask));
                    self.mouse_delivered += 1;
                }
                _ => break,
            }
            self.pos += 1;
        }
        if self.at_end() {
            return Err(Halt::TraceEnd);
        }
        Ok(events)
    }

    fn bios_key(&mut self, code: u8) {
        // BIOS 緩衝的內容由之後的 key_buffer／key_read 讀取記錄提供，這裡只核對路由。
        match self.bios_pending.pop_front() {
            Some(want) if want == code => self.bios_keys += 1,
            _ => {
                self.route_error = Some(format!("Rust 把 {code:02X} 交給 BIOS，原版當時 INT 9 已由遊戲接管"));
            }
        }
    }

    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        self.check_draw(m)?;
        self.check_route()?;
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

    fn draw_event(&mut self, e: &DrawEvent, m: &Machine) {
        if self.draw_error.is_none() {
            if let Err(err) = self.painter.event(e, m) {
                self.draw_error = Some(err);
            }
        }
    }
}

/// 重播結果。
pub struct Report {
    pub halt: Halt,
    pub syncs_matched: u32,
    pub reads_served: u32,
    pub keys_delivered: u32,
    pub mouse_delivered: u32,
    pub bios_keys: u32,
    pub records: usize,
    pub dumped: Vec<(String, Vec<u8>)>,
    /// 繪製事件數、送顯示次數、核對實際顯示範圍的次數與兩種可見範圍核對過的點數。
    pub draw_events: u64,
    pub presents: u64,
    pub screens: u64,
    pub pixels_checked: u64,
}

/// 原版在最後一個同步點之後結束程式（例如除法溢位由 DOS 的預設處理結束，規格 054）時，
/// trace 的 `END` 是 dosgolem 的離開錯誤，末尾是以 Go `%q` 引起的整段主控台輸出。
/// Rust 以 [`Halt::Exit`] 結束、記錄已全部用完，且結束訊息正是主控台的結尾，才算同一個結束。
/// 結束碼不比：[`Halt::Exit`] 不帶結束碼。
fn same_exit(why: &str, msg: &str) -> bool {
    // Rust 的 `{:?}` 與 Go 的 `%q` 對可列印 ASCII 與 \r、\n 的寫法相同。
    let quoted = format!("{msg:?}");
    !msg.is_empty() && why.starts_with("error: 程式呼叫 int 21h AH=4Ch 離開") && why.ends_with(&quoted[1..])
}

/// 從進入點以 trace 重播。`write_dir` 是遊戲寫檔的可寫目錄。
pub fn replay(orig: &Path, write_dir: &Path, trace: Trace, dump_at: Option<u32>) -> Result<Report, String> {
    // 原版從未改過的檔案起跑；寫入層留有上次寫回的檔案（例如 FIGHT.CFG 的排行榜）會改變讀到的內容。
    if let Ok(mut entries) = std::fs::read_dir(write_dir) {
        if entries.next().is_some() {
            return Err(format!("寫入目錄 {} 不是空的", write_dir.display()));
        }
    }
    let mut m = Machine::new(orig, write_dir)?;
    let launcher = sf_game::launcher::SfCom::load(orig)?;
    for (lin, bytes) in &trace.initial {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let records = trace.records.len();
    let assist = trace.assist()?;
    let mut host = Replay::new(trace, Domain::standard());
    host.dump_at = dump_at;
    let halt = {
        let mut g = Game::new(m, &mut host, launcher);
        g.assist = assist;
        match sf_game::boot::start(&mut g) {
            Ok(()) => Halt::Exit("start 正常返回".into()),
            Err(h) => h,
        }
    };
    let halt = match halt {
        Halt::Exit(msg) if host.at_end() && host.trace.end.as_ref().is_some_and(|(_, why)| same_exit(why, &msg)) => {
            Halt::TraceEnd
        }
        h => h,
    };
    Ok(Report {
        halt,
        syncs_matched: host.syncs_matched,
        reads_served: host.reads_served,
        keys_delivered: host.keys_delivered,
        mouse_delivered: host.mouse_delivered,
        bios_keys: host.bios_keys,
        records,
        dumped: host.dumped,
        draw_events: host.painter.events,
        presents: host.painter.presents,
        screens: host.painter.screens,
        pixels_checked: host.painter.checked,
    })
}

#[cfg(test)]
mod tests {
    use super::same_exit;

    #[test]
    fn exit_matches_console_tail() {
        let why = r#"error: 程式呼叫 int 21h AH=4Ch 離開，回傳碼 0，主控台 "\n\rMagic Key\r\nDivide overflow\r\n""#;
        assert!(same_exit(why, "\r\nDivide overflow\r\n"));
        assert!(!same_exit(why, "Divide overflow"));
        assert!(!same_exit(why, ""));
        assert!(!same_exit(r#"stop-at 15D9F:2 "\r\nDivide overflow\r\n""#, "\r\nDivide overflow\r\n"));
    }
}
