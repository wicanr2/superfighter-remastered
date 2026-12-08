//! 回合開場字樣（Go 版規格 013）與勝負字樣（規格 016）的 HD 字圖。
//!
//! - 開場：13570h 每格從畫面緩衝開頭的 96×15 暫存字圖取中央一段，非 0 的 byte 加 A0h 畫到
//!   緩衝 (112 + 來源欄, 56)。暫存字圖由 134E7h 建：回合中是 NAME.XBB 第 0Ch 張 ROUND 加
//!   0-9.XBB 的回合數字（欄 81），FIGHT 時換成第 0Dh 張 FIGHT !。
//! - 勝負：15E3Fh 送顯示之後，13963h 以 13685h 把 NAME.XBB 的字圖直接寫到 A000h：平手第 10h
//!   張 DRAW GAME，有電腦一方時第 0Eh／0Fh 張 YOU WIN／YOU LOSE，雙打是勝方名字加第 11h 張
//!   WIN。低四位為 0 的點不寫，其他點 OR A0h。
//!
//! 兩者都以原檔重組這次的實際寫入，逐點相同才換成 HD 字（與介面同一種金色描邊字），字拉伸到
//! 原字圖的矩形；開場只畫這一格展開到的橫向範圍。不相同就照原版點畫。

use std::path::Path;

use sf_machine::{linear, DrawEvent, Ink, Machine, DATA_SEG, VRAM_SEG};

use super::hud::{self, HudCache};
use super::image::over;

/// 開場字樣在畫面緩衝的位置（13570h：di = 4670h + 來源欄）。
pub const ROUND_AREA: (i32, i32, i32, i32) = (112, 56, 112 + ROUND_W as i32, 56 + ROUND_H as i32);
const ROUND_W: usize = 96;
const ROUND_H: usize = 15;
/// 暫存字圖：寬、高兩 byte 表頭加 96×15。
const ROUND_BYTES: usize = 2 + ROUND_W * ROUND_H;
/// 回合數字在暫存字圖的欄（134E7h：表頭後第 81 欄）。
const DIGIT_COLUMN: usize = 81;

#[derive(Clone, Debug)]
struct Glyph {
    /// 在 NAME.XBB 的位移（表頭所在）。
    entry: u16,
    w: usize,
    h: usize,
    px: Vec<u8>,
}

/// 玩家原檔的字樣來源。
#[derive(Clone, Debug)]
pub struct BannerArt {
    /// NAME.XBB 第 0–11h 張。
    names: Vec<Glyph>,
    /// 0-9.XBB：十個 14×15 數字。
    digits: Vec<u8>,
}

impl BannerArt {
    pub fn load(orig: &Path) -> Result<Self, String> {
        let name = super::assets::original(orig, "NAME.XBB", hud::source_sha("NAME.XBB"))?;
        let digits = super::assets::original(orig, "0-9.XBB", hud::source_sha("0-9.XBB"))?;
        if digits.len() != 2100 {
            return Err("回合數字來源尺寸錯誤".into());
        }
        let mut names = Vec::new();
        for i in 0..0x12 {
            let entry = u16::from_le_bytes([name[i * 2], name[i * 2 + 1]]);
            let at = entry as usize;
            let (w, h) = (*name.get(at).unwrap_or(&0) as usize, *name.get(at + 1).unwrap_or(&0) as usize);
            if w < 1 || h < 1 || at < 46 || at + 2 + w * h > name.len() {
                return Err("字樣字圖越界".into());
            }
            names.push(Glyph { entry, w, h, px: name[at + 2..at + 2 + w * h].to_vec() });
        }
        if (names[12].w, names[12].h, names[13].w, names[13].h) != (78, 15, ROUND_W, ROUND_H) {
            return Err("開場字圖尺寸錯誤".into());
        }
        Ok(BannerArt { names, digits })
    }

    /// 134E7h 建的暫存字圖。`round` 是回合欄位（ds:1318h，從 0 起）；None 表示 FIGHT !。
    fn round_source(&self, round: Option<u16>) -> Option<Vec<u8>> {
        let mut out = vec![0u8; ROUND_BYTES];
        out[0] = ROUND_W as u8;
        out[1] = ROUND_H as u8;
        let g = &self.names[if round.is_some() { 12 } else { 13 }];
        for r in 0..ROUND_H {
            out[2 + r * ROUND_W..2 + r * ROUND_W + g.w].copy_from_slice(&g.px[r * g.w..(r + 1) * g.w]);
        }
        if let Some(n) = round {
            let d = n as usize + 1;
            if d > 9 {
                return None;
            }
            for r in 0..ROUND_H {
                let at = d * 210 + r * 14;
                let to = 2 + r * ROUND_W + DIGIT_COLUMN;
                out[to..to + 14].copy_from_slice(&self.digits[at..at + 14]);
            }
        }
        Some(out)
    }
}

/// 換成 HD 字的字樣。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Banner {
    pub label: String,
    /// 原字圖的矩形（畫面座標 x0, y0, x1, y1）：HD 字拉伸到這裡。
    pub area: (i32, i32, i32, i32),
    /// 這次畫到的橫向範圍：開場字樣是開合的窗口，勝負字樣是整個矩形。
    pub window: (i32, i32),
}

impl Banner {
    /// 畫面位移 `off` 是否由 HD 字取代。
    pub fn replaced(&self, off: u16) -> bool {
        let (x, y) = ((off % 320) as i32, (off / 320) as i32);
        x >= self.window.0 && x < self.window.1 && y >= self.area.1 && y < self.area.3
    }
}

/// 13635h 的一次開場字樣（`DrawKind::RoundBanner`）。`back` 是畫面緩衝的線性位址，
/// `writes` 是這次寫到緩衝的點。
pub fn round(art: &BannerArt, e: &DrawEvent, phase: u16, back: u32, writes: &[(u16, u8)], m: &Machine) -> Result<Banner, String> {
    let r = &e.raster;
    let col = r.src.1.wrapping_sub(2) as usize;
    let n = r.count as usize;
    let fits = n > 0 && col + n <= ROUND_W && r.dst.1 as usize == 0x4670 + col;
    if linear(r.src.0, 0) != back || linear(r.dst.0, 0) != back || r.rows != ROUND_H as u32 || r.ink != Ink::Or(0xA0) || r.step != 1 || !fits || phase > 3 {
        return Err("開場字樣參數未對應，保留原貌".into());
    }
    let round = m.mem.r16(DATA_SEG, sf_game::load::ROUND_NUMBER);
    let (source, label) = if phase < 2 {
        (art.round_source(Some(round)), format!("ROUND {}", round + 1))
    } else {
        (art.round_source(None), "FIGHT !".to_string())
    };
    let source = source.ok_or("回合數超出字圖，保留原貌")?;
    if back as usize + ROUND_BYTES > sf_machine::memory::SIZE || m.mem.slice(back, ROUND_BYTES) != source.as_slice() {
        return Err("開場字樣來源未對應，保留原貌".into());
    }
    let (x0, y0) = (ROUND_AREA.0 as usize, ROUND_AREA.1 as usize);
    let mut want = Vec::new();
    for y in 0..ROUND_H {
        for x in col..col + n {
            let v = source[2 + y * ROUND_W + x];
            if v != 0 {
                want.push((((y0 + y) * 320 + x0 + x) as u16, v | 0xA0));
            }
        }
    }
    if want != writes {
        return Err("開場字樣寫入未對應，保留原貌".into());
    }
    Ok(Banner { label, area: ROUND_AREA, window: (ROUND_AREA.0 + col as i32, ROUND_AREA.0 + (col + n) as i32) })
}

/// 送顯示之後 13685h 直寫 A000h 的一張字圖（`DrawKind::Glyph`）。`vram` 是這次寫到 A000h 的點。
pub fn victory(art: &BannerArt, e: &DrawEvent, bank: u16, entry: u16, vram: &[(u16, u8)], m: &Machine) -> Result<Banner, String> {
    let slot = art.names.iter().position(|g| g.entry == entry).ok_or("勝負字圖未對應，保留原貌")?;
    let label = match slot {
        0..=10 => hud::NAMES[slot],
        0x0E => "YOU WIN",
        0x0F => "YOU LOSE",
        0x10 => "DRAW GAME",
        0x11 => "WIN",
        _ => return Err("勝負字圖未對應，保留原貌".into()),
    };
    let g = &art.names[slot];
    // 段 `bank` 放的是 NAME.XBB：表頭與點陣都要與原檔相同。
    let at = linear(bank, entry);
    if at as usize + 2 + g.w * g.h > sf_machine::memory::SIZE {
        return Err("勝負字圖來源越界，保留原貌".into());
    }
    let bytes = m.mem.slice(at, 2 + g.w * g.h);
    if bytes[0] as usize != g.w || bytes[1] as usize != g.h || bytes[2..] != g.px[..] {
        return Err("勝負字圖來源未對應，保留原貌".into());
    }
    let r = &e.raster;
    let (x, y) = ((r.dst.1 % 320) as usize, (r.dst.1 / 320) as usize);
    let shape = r.src == (bank, entry.wrapping_add(2)) && r.count as usize == g.w && r.rows as usize == g.h && r.step == 1;
    if r.dst.0 != VRAM_SEG || r.ink != Ink::Glyph(0xA0) || !shape || x + g.w > 320 || (y + g.h) * 320 > 0x10000 {
        return Err("勝負字圖參數未對應，保留原貌".into());
    }
    let mut want = Vec::new();
    for yy in 0..g.h {
        for xx in 0..g.w {
            let v = g.px[yy * g.w + xx];
            if v & 0x0F != 0 {
                want.push((((y + yy) * 320 + x + xx) as u16, v | 0xA0));
            }
        }
    }
    if want != vram {
        return Err("勝負字圖寫入未對應，保留原貌".into());
    }
    let (x, y) = (x as i32, y as i32);
    Ok(Banner { label: label.to_string(), area: (x, y, x + g.w as i32, y + g.h as i32), window: (x, x + g.w as i32) })
}

/// 把字樣畫成 HD：字拉伸到原字圖的矩形，只畫窗口內。`map_x`、`map_y` 把畫面座標換成輸出座標。
pub fn paint(
    b: &Banner,
    cache: &mut HudCache,
    px: &mut [u32],
    w: i32,
    visible: i32,
    map_x: impl Fn(i32) -> i32,
    map_y: impl Fn(i32) -> i32,
) {
    let (x0, y0, x1, y1) = (map_x(b.area.0), map_y(b.area.1), map_x(b.area.2), map_y(b.area.3));
    let (bw, bh) = (x1 - x0, y1 - y0);
    if bw <= 0 || bh <= 0 {
        return;
    }
    let art = cache.get(&b.label, bw as u32, bh as u32);
    let (c0, c1) = (map_x(b.window.0).max(x0).max(0), map_x(b.window.1).min(x1).min(w));
    for y in y0.max(0)..y1.min(visible) {
        for x in c0..c1 {
            let at = (y * w + x) as usize;
            px[at] = over(px[at], art.px[((y - y0) * bw + (x - x0)) as usize]) & 0xFF_FFFF;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaced_follows_window() {
        let b = Banner { label: "ROUND 1".into(), area: ROUND_AREA, window: (150, 170) };
        assert!(b.replaced(56 * 320 + 150));
        assert!(b.replaced(70 * 320 + 169));
        assert!(!b.replaced(56 * 320 + 149));
        assert!(!b.replaced(56 * 320 + 170));
        assert!(!b.replaced(71 * 320 + 160));
        assert!(!b.replaced(55 * 320 + 160));
    }

    #[test]
    fn paint_stays_inside_window() {
        let b = Banner { label: "FIGHT !".into(), area: ROUND_AREA, window: (150, 170) };
        let (w, h) = (640i32, 400i32);
        let mut px = vec![0x123456u32; (w * h) as usize];
        let mut cache = HudCache::default();
        paint(&b, &mut cache, &mut px, w, h, |x| x * 2, |y| y * 2);
        for y in 0..h {
            for x in 0..w {
                let inside = (300..340).contains(&x) && (112..142).contains(&y);
                if !inside {
                    assert_eq!(px[(y * w + x) as usize], 0x123456, "({x}, {y}) 在窗口外");
                }
            }
        }
        assert!(px.iter().any(|&p| p != 0x123456), "窗口內沒有字");
    }
}
