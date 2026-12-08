//! 對拍比較域：解析 `rust-remake/re/compare-domain.txt`，計算與 Go 錄製器相同的雜湊。

use crate::hash::Fnv64;
use crate::Machine;

/// 比較域定義檔，與 Go 錄製器共用。
pub const DOMAIN_TEXT: &str = include_str!("../../../re/compare-domain.txt");

#[derive(Clone, Debug)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Domain {
    pub include: Vec<Span>,
    pub exclude: Vec<Span>,
}

impl Domain {
    pub fn parse(text: &str) -> Result<Domain, String> {
        let mut d = Domain { include: Vec::new(), exclude: Vec::new() };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("");
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.is_empty() {
                continue;
            }
            let num = |s: &str| u32::from_str_radix(s, 16).map_err(|e| format!("比較域位址 {s}：{e}"));
            let span = Span { lo: num(f[1])?, hi: num(f[2])?, name: f.get(3).unwrap_or(&"").to_string() };
            match f[0] {
                "include" => d.include.push(span),
                "exclude" => d.exclude.push(span),
                other => return Err(format!("比較域未知指令：{other}")),
            }
        }
        Ok(d)
    }

    pub fn standard() -> Domain {
        Domain::parse(DOMAIN_TEXT).expect("compare-domain.txt 格式")
    }

    /// 取出一個 include 區間，exclude 內以 0 代入。
    pub fn region(&self, m: &Machine, s: &Span) -> Vec<u8> {
        let mut out = m.mem.slice(s.lo, (s.hi - s.lo) as usize).to_vec();
        for e in &self.exclude {
            let lo = e.lo.max(s.lo);
            let hi = e.hi.min(s.hi);
            for a in lo..hi {
                out[(a - s.lo) as usize] = 0;
            }
        }
        out
    }

    /// 各 include 區間的雜湊、DAC 雜湊與顯示幾何，順序與 trace 的 S 行相同。
    pub fn snapshot(&self, m: &Machine) -> Snapshot {
        let regions = self
            .include
            .iter()
            .map(|s| {
                let mut h = Fnv64::default();
                h.write(&self.region(m, s));
                h.finish()
            })
            .collect();
        let mut h = Fnv64::default();
        h.write(&m.vga.dac);
        Snapshot { regions, dac: h.finish(), display: m.vga.display_bytes() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub regions: Vec<u64>,
    pub dac: u64,
    pub display: [u8; 8],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_domain_parses() {
        let d = Domain::standard();
        assert_eq!(d.include.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["program", "alloc", "vram"]);
        assert!(d.exclude.iter().any(|e| e.lo == 0x106B0 && e.hi == 0x10EB0));
    }
}
