//! HD 對戰介面（規格 010、011；Go 版 `internal/hd/hud.go`、`internal/desktop/hud.go`）。
//!
//! 原版 13FAAh 把 32 列的介面點陣（ds:0Ch + 1000h 段 8000h 起）以 OR A0h 疊到畫面第
//! `ds:1334h` 列。這個點陣由 BOARD.XBB、NAME.XBB（名字與勝場拇指）、0-9.XBB（計時）與
//! 生命條的空格（色號 13）組成。
//!
//! 核對：從 RAM 讀角色、計時、生命、勝場，以玩家原檔重組整張點陣，與實際點陣逐點相同才接受。
//! 顯示中的勝場數在 133F4h 重畫名字時才更新，這裡在 0 到實際勝場之間找能重組吻合的值。
//!
//! 呈現：生命條、計時、1P／2P、名字與勝場拇指範圍內的原版點不畫，改畫向量矩形、描邊字
//! （內嵌 Noto Sans CJK TC）與曲線拇指；顏色、版面與拇指路徑照 Go 版。範圍外的介面點照原版。

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use ab_glyph::{point, Font, Glyph, GlyphId, Outline, OutlineCurve, OutlinedGlyph, PxScale, PxScaleFactor, Rect};
use sf_machine::{DrawEvent, Ink, Machine, DATA_SEG};

use super::image::{blend, over, pack, resize, Rgba};

/// (檔名, SHA-256)。
const SOURCES: [(&str, &str); 4] = [
    ("BOARD.XBB", "a1b789d9187f77c70b28a5dfe782af258f6a84c6260ac4b20e55817e0c00b7ff"),
    ("NAME.XBB", "60c0bbe367e44ab9fda512df2ba93ad62d70147df90079d07ff15818f21bad82"),
    ("0-9.XBB", "07a3829bbb7ec794459e83d6f2776c31b00c10fcc7a256871cb5fc16ec295fc9"),
    ("BOARD.COL", "33e622fa0d23ed7875b4c33e16a7e2bcc0cda4d849a419bcbe185e1db5456e71"),
];

/// 原檔 `name` 應有的 SHA-256（必須是 `SOURCES` 中的一個）。
pub(super) fn source_sha(name: &str) -> &'static str {
    SOURCES.iter().find(|s| s.0 == name).map(|s| s.1).expect("介面來源清單沒有這個檔")
}

/// 原版名字字圖對應的文字（Go 版 `HUD.Select` 的標籤）。
pub(super) const NAMES: [&str; 11] =
    ["JAAN", "SARORKOV", "BULLET", "PHO HUANG", "FRANK", "ONIMALU", "LAN", "KING TAI CHI", "WIDOW", "JOKER", "INDIAN JOE"];

/// 介面點陣：320×32。
const BITMAP: usize = 320 * 32;

/// 矩形 `(x0, y0, x1, y1)`，介面點陣座標（y 0–31）。
pub type R = (i32, i32, i32, i32);

#[derive(Clone, Debug)]
struct Glyph8 {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

/// 玩家原檔的介面來源。
#[derive(Clone, Debug)]
pub struct HudArt {
    board: Vec<u8>,
    digits: Vec<u8>,
    /// NAME.XBB 前 12 項：0–10 是角色名字，11 是勝場拇指。
    names: Vec<Glyph8>,
    /// BOARD.COL 前 16 色（6 位元），即色號 A0h–AFh 應有的 DAC。
    pub palette: [u8; 48],
    /// BOARD.XBB 中 1P、2P 字樣的範圍。
    players: [R; 2],
}

impl HudArt {
    pub fn load(orig: &Path) -> Result<Self, String> {
        let mut files = HashMap::new();
        for (name, sha) in SOURCES {
            files.insert(name, super::assets::original(orig, name, sha)?);
        }
        let (board, digits, col) = (files["BOARD.XBB"].clone(), files["0-9.XBB"].clone(), &files["BOARD.COL"]);
        if board.len() != BITMAP || digits.len() != 2100 || col.len() != 768 || col[..48].iter().any(|&v| v > 63) {
            return Err("介面來源尺寸錯誤".into());
        }
        let mut players = [(i32::MAX, i32::MAX, i32::MIN, i32::MIN); 2];
        for (i, &v) in board.iter().enumerate() {
            let (x, y) = ((i % 320) as i32, (i / 320) as i32);
            let p = match x {
                _ if v == 0 => continue,
                0..=17 => 0,
                302.. => 1,
                _ => continue,
            };
            let r = &mut players[p];
            *r = (r.0.min(x), r.1.min(y), r.2.max(x + 1), r.3.max(y + 1));
        }
        let name = &files["NAME.XBB"];
        let mut names = Vec::new();
        for i in 0..12 {
            let at = u16::from_le_bytes([name[i * 2], name[i * 2 + 1]]) as usize;
            let (w, h) = (*name.get(at).unwrap_or(&0) as usize, *name.get(at + 1).unwrap_or(&0) as usize);
            if w < 1 || h < 1 || at < 46 || at + 2 + w * h > name.len() {
                return Err("介面字圖越界".into());
            }
            names.push(Glyph8 { w, h, px: name[at + 2..at + 2 + w * h].to_vec() });
        }
        let mut palette = [0u8; 48];
        palette.copy_from_slice(&col[..48]);
        Ok(HudArt { board, digits, names, palette, players })
    }

    /// 由狀態重組的介面點陣（Go 版 `HUD.Reference`）。
    fn reference(&self, s: &HudState) -> Option<Vec<u8>> {
        let mut out = self.board.clone();
        let mut draw = |px: &[u8], w: usize, h: usize, x: i32, y: i32| -> bool {
            if px.len() != w * h || x < 0 || x as usize + w > 320 || y < 0 || y as usize + h > 32 {
                return false;
            }
            for row in 0..h {
                let at = (y as usize + row) * 320 + x as usize;
                out[at..at + w].copy_from_slice(&px[row * w..(row + 1) * w]);
            }
            true
        };
        for p in 0..2 {
            let g = &self.names[s.characters[p] as usize];
            let x = if p == 0 { 18 } else { 302 - g.w as i32 };
            if !draw(&g.px, g.w, g.h, x, 21) {
                return None;
            }
            let g = &self.names[11];
            for ordinal in 1..=s.display[p] as i32 {
                let x = if p == 0 { 6 + ordinal * 12 } else { 304 - ordinal * 12 };
                if !draw(&g.px, g.w, g.h, x, 0) {
                    return None;
                }
            }
        }
        for (p, digit) in [s.timer / 10, s.timer % 10].into_iter().enumerate() {
            let d = digit as usize;
            if !draw(&self.digits[d * 210..(d + 1) * 210], 14, 15, 145 + p as i32 * 16, 9) {
                return None;
            }
        }
        for y in 13..19 {
            for x in 19..143 - s.health[0] as i32 {
                out[y * 320 + x as usize] = 13;
            }
            for x in 177 + s.health[1] as i32..301 {
                out[y * 320 + x as usize] = 13;
            }
        }
        Some(out)
    }

    /// 換成 HD 的範圍（Go 版 `HUD.Layout`）。
    fn layout(&self, s: &HudState) -> Layout {
        let n = [&self.names[s.characters[0] as usize], &self.names[s.characters[1] as usize]];
        let mut markers = [Vec::new(), Vec::new()];
        let thumb = &self.names[11];
        for (p, list) in markers.iter_mut().enumerate() {
            for ordinal in 1..=s.display[p] as i32 {
                let x = if p == 0 { 6 + ordinal * 12 } else { 304 - ordinal * 12 };
                list.push((x, 0, x + thumb.w as i32, thumb.h as i32));
            }
        }
        Layout {
            names: [(18, 21, 18 + n[0].w as i32, 32), (302 - n[1].w as i32, 21, 302, 32)],
            players: self.players,
            bars: [(18, 12, 143, 20), (177, 12, 302, 20)],
            interior: [(19, 13, 143, 19), (177, 13, 301, 19)],
            timer: (145, 9, 175, 24),
            markers,
        }
    }
}

/// 13FAAh 當下的介面狀態。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudState {
    /// 介面疊到的畫面緩衝列（ds:1334h）。
    pub rows: i32,
    pub timer: u16,
    pub health: [u16; 2],
    pub pending: [u16; 2],
    pub wins: [u16; 2],
    /// 點陣中顯示的勝場數。
    pub display: [u16; 2],
    pub characters: [u16; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub names: [R; 2],
    pub players: [R; 2],
    pub bars: [R; 2],
    pub interior: [R; 2],
    pub timer: R,
    pub markers: [Vec<R>; 2],
}

impl Layout {
    /// 換成 HD 的全部矩形。
    pub fn rects(&self) -> Vec<R> {
        let mut out = vec![self.timer];
        for p in 0..2 {
            out.extend([self.names[p], self.players[p], self.bars[p]]);
            out.extend(self.markers[p].iter().copied());
        }
        out
    }
}

fn inside(r: &R, x: i32, y: i32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

/// 已核對的一次介面疊圖。
#[derive(Clone, Debug)]
pub struct HudItem {
    pub state: HudState,
    pub layout: Layout,
    /// 換成 HD 的範圍以外的介面點：（畫面緩衝位移, 值），照原版畫。
    pub kept: Vec<(u16, u8)>,
}

impl HudItem {
    /// 畫面緩衝位移是否落在換成 HD 的範圍內。
    pub fn replaced(&self, off: u16) -> bool {
        let (x, y) = ((off % 320) as i32, (off / 320) as i32 - self.state.rows);
        self.layout.rects().iter().any(|r| inside(r, x, y))
    }
}

/// 以原檔核對一次 13FAAh 介面疊圖；`writes` 是實際寫到畫面緩衝的點。
pub fn resolve(art: &HudArt, e: &DrawEvent, writes: &[(u16, u8)], m: &Machine) -> Result<HudItem, String> {
    use sf_game::{battle, combat, ds};
    let word = |off: u16| m.mem.r16(DATA_SEG, off);
    let rows = m.mem.r8(DATA_SEG, sf_game::draw::SCROLL_Y) as i32;
    let r = &e.raster;
    if r.src.1 != 0x8000 || r.count as usize != BITMAP || r.rows != 1 || r.ink != Ink::Or(0xA0) || r.step != 1 {
        return Err("介面繪製參數未對應，保留原貌".into());
    }
    if r.dst.1 as i32 != rows * 320 || rows + 32 > 200 {
        return Err("介面位置未對應，保留原貌".into());
    }
    let mut s = HudState {
        rows,
        timer: word(battle::ROUND_TIMER),
        health: [word(battle::HEALTH_P1), word(battle::HEALTH_P2)],
        pending: [word(combat::PENDING), word(combat::PENDING + 2)],
        wins: [word(ds::ROUND_WINS_P1), word(ds::ROUND_WINS_P2)],
        display: [0, 0],
        characters: [word(ds::FIGHTER_P1), word(ds::FIGHTER_P2)],
    };
    if s.timer > 99 {
        return Err("介面欄位未對應，保留原貌".into());
    }
    for p in 0..2 {
        if s.characters[p] > 10 || s.health[p] > 124 || s.pending[p] > s.health[p] || s.wins[p] > 2 {
            return Err("介面欄位未對應，保留原貌".into());
        }
    }
    let bitmap = m.mem.slice(sf_machine::linear(r.src.0, r.src.1), BITMAP);
    let matches = |want: &[u8]| {
        bitmap.iter().zip(want).all(|(&v, &x)| (v <= 15 || v == 0xAD || v == 0xAE) && v & 15 == x && (v == 0) == (x == 0))
    };
    let mut found = false;
    'search: for d0 in 0..=s.wins[0] {
        for d1 in 0..=s.wins[1] {
            s.display = [d0, d1];
            if art.reference(&s).is_some_and(|want| matches(&want)) {
                found = true;
                break 'search;
            }
        }
    }
    if !found {
        return Err("原版介面來源未重組吻合，保留原貌".into());
    }
    let layout = art.layout(&s);
    let mut item = HudItem { state: s, layout, kept: Vec::new() };
    item.kept = writes.iter().copied().filter(|&(off, _)| !item.replaced(off)).collect();
    Ok(item)
}

/// 介面文字（Go 版 `hudLabel`）：字身 64 點，深紫描邊（八個方向）加金色字，四周留 3 點。
pub fn label(value: &str) -> Rgba {
    let f = crate::text::font();
    let scale: PxScale = crate::text::scale(64.0);
    let sf = ab_glyph::Font::as_scaled(f, scale);
    let mut glyphs = Vec::new();
    let mut pen = 0.0f32;
    let mut prev = None;
    for c in value.chars() {
        let id = f.glyph_id(c);
        if let Some(p) = prev {
            pen += ab_glyph::ScaleFont::kern(&sf, p, id);
        }
        if let Some(o) = f.outline_glyph(id.with_scale_and_position(scale, point(pen, 0.0))) {
            glyphs.push(o);
        }
        pen += ab_glyph::ScaleFont::h_advance(&sf, id);
        prev = Some(id);
    }
    let Some(first) = glyphs.first() else { return Rgba::new(1, 1) };
    let mut b = first.px_bounds();
    for g in &glyphs {
        let r = g.px_bounds();
        b.min.x = b.min.x.min(r.min.x);
        b.min.y = b.min.y.min(r.min.y);
        b.max.x = b.max.x.max(r.max.x);
        b.max.y = b.max.y.max(r.max.y);
    }
    let (w, h) = ((b.max.x - b.min.x) as i32 + 6, (b.max.y - b.min.y) as i32 + 6);
    let mut out = Rgba::new(w as u32, h as u32);
    let mut ink = |dx: i32, dy: i32, rgb: (u8, u8, u8)| {
        for g in &glyphs {
            let r = g.px_bounds();
            let (ox, oy) = ((r.min.x - b.min.x) as i32 + 3 + dx, (r.min.y - b.min.y) as i32 + 3 + dy);
            g.draw(|x, y, cov| {
                let (px, py) = (ox + x as i32, oy + y as i32);
                if px >= 0 && py >= 0 && px < w && py < h {
                    let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let at = (py * w + px) as usize;
                    out.px[at] = blend(out.px[at], pack(rgb.0, rgb.1, rgb.2, a));
                }
            });
        }
    };
    for (dx, dy) in [(-2, 0), (2, 0), (0, -2), (0, 2), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
        ink(dx, dy, (35, 25, 59));
    }
    ink(0, 0, (255, 209, 68));
    out
}

/// 以 ab_glyph 的點陣化填一組封閉多邊形或曲線（像素座標，y 向下），回傳每點覆蓋率。
fn fill(curves: &[OutlineCurve], w: u32, h: u32) -> Vec<f32> {
    // ab_glyph 的輪廓是 y 向上：把 (x, y) 換成 (x, h - y)，框為 (0, h)–(w, 0)。
    let flip = |p: ab_glyph::Point| point(p.x, h as f32 - p.y);
    let curves = curves
        .iter()
        .map(|c| match *c {
            OutlineCurve::Line(a, b) => OutlineCurve::Line(flip(a), flip(b)),
            OutlineCurve::Quad(a, b, c) => OutlineCurve::Quad(flip(a), flip(b), flip(c)),
            OutlineCurve::Cubic(a, b, c, d) => OutlineCurve::Cubic(flip(a), flip(b), flip(c), flip(d)),
        })
        .collect();
    let outline = Outline { bounds: Rect { min: point(0.0, h as f32), max: point(w as f32, 0.0) }, curves };
    let glyph = Glyph { id: GlyphId(0), scale: PxScale::from(1.0), position: point(0.0, 0.0) };
    let g = OutlinedGlyph::new(glyph, outline, PxScaleFactor { horizontal: 1.0, vertical: 1.0 });
    let mut out = vec![0f32; (w * h) as usize];
    g.draw(|x, y, c| {
        if x < w && y < h {
            out[(y * w + x) as usize] = c.min(1.0);
        }
    });
    out
}

/// 折線：每段一個寬 `width` 的四邊形，頂點補八邊形，全部同一繞向。
fn stroke(points: &[(f32, f32)], width: f32) -> Vec<OutlineCurve> {
    let r = width / 2.0;
    let mut out = Vec::new();
    let mut poly = |v: &[(f32, f32)]| {
        let area: f32 = (0..v.len()).map(|i| {
            let (a, b) = (v[i], v[(i + 1) % v.len()]);
            a.0 * b.1 - b.0 * a.1
        }).sum();
        let mut v = v.to_vec();
        if area < 0.0 {
            v.reverse();
        }
        for i in 0..v.len() {
            let (a, b) = (v[i], v[(i + 1) % v.len()]);
            out.push(OutlineCurve::Line(point(a.0, a.1), point(b.0, b.1)));
        }
    };
    for s in points.windows(2) {
        let (a, b) = (s[0], s[1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt();
        if len == 0.0 {
            continue;
        }
        let (nx, ny) = (-dy / len * r, dx / len * r);
        poly(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)]);
    }
    for &(x, y) in points {
        let v: Vec<(f32, f32)> = (0..8)
            .map(|k| {
                let t = k as f32 * std::f32::consts::FRAC_PI_4;
                (x + r * t.cos(), y + r * t.sin())
            })
            .collect();
        poly(&v);
    }
    out
}

/// 路徑：`MoveTo`、`LineTo`、`QuadTo`（Go 版 vector.Path 的子集）。
enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Quad(f32, f32, f32, f32),
    Close,
}

/// 路徑拆成折線（二次曲線各切 12 段）；每個 Move 開一條。
fn flatten(path: &[Seg]) -> Vec<Vec<(f32, f32)>> {
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    for s in path {
        match *s {
            Seg::Move(x, y) => out.push(vec![(x, y)]),
            Seg::Line(x, y) => out.last_mut().unwrap().push((x, y)),
            Seg::Quad(cx, cy, x, y) => {
                let line = out.last_mut().unwrap();
                let (x0, y0) = *line.last().unwrap();
                for k in 1..=12 {
                    let t = k as f32 / 12.0;
                    let u = 1.0 - t;
                    line.push((u * u * x0 + 2.0 * u * t * cx + t * t * x, u * u * y0 + 2.0 * u * t * cy + t * t * y));
                }
            }
            Seg::Close => {
                let line = out.last_mut().unwrap();
                let first = line[0];
                line.push(first);
            }
        }
    }
    out
}

fn layer(out: &mut Rgba, coverage: &[f32], rgb: (u8, u8, u8)) {
    for (p, &c) in out.px.iter_mut().zip(coverage) {
        if c > 0.0 {
            *p = blend(*p, pack(rgb.0, rgb.1, rgb.2, (c * 255.0).round() as u8));
        }
    }
}

/// 勝場拇指（Go 版 `hudWinTexture`）：120×144，金色手、深棕描邊、袖口、指縫與高光。
pub fn thumb() -> Rgba {
    use Seg::*;
    let (w, h) = (120, 144);
    let hand = [
        Move(12.0, 133.2),
        Line(12.0, 62.4),
        Quad(12.0, 54.0, 24.0, 54.0),
        Line(40.8, 54.0),
        Quad(46.8, 51.6, 51.6, 39.6),
        Line(61.2, 9.6),
        Quad(64.8, 2.4, 73.2, 6.0),
        Quad(80.4, 9.6, 79.2, 20.4),
        Line(75.6, 46.8),
        Line(98.4, 46.8),
        Quad(112.8, 46.8, 112.8, 58.8),
        Quad(112.8, 66.0, 106.8, 69.6),
        Quad(115.2, 73.2, 112.8, 82.8),
        Quad(112.8, 88.8, 108.0, 92.4),
        Quad(114.0, 98.4, 109.2, 108.0),
        Quad(108.0, 114.0, 102.0, 116.4),
        Quad(105.6, 126.0, 96.0, 130.8),
        Line(68.4, 136.8),
        Line(21.6, 136.8),
        Quad(12.0, 136.8, 12.0, 133.2),
        Close,
    ];
    let lines = |path: &[Seg]| -> Vec<OutlineCurve> {
        let mut out = Vec::new();
        for l in flatten(path) {
            for s in l.windows(2) {
                out.push(OutlineCurve::Line(point(s[0].0, s[0].1), point(s[1].0, s[1].1)));
            }
        }
        out
    };
    let strokes = |path: &[Seg], width: f32| -> Vec<OutlineCurve> {
        flatten(path).iter().flat_map(|l| stroke(l, width)).collect()
    };
    let mut out = Rgba::new(w, h);
    layer(&mut out, &fill(&lines(&hand), w, h), (255, 209, 68));
    layer(&mut out, &fill(&strokes(&hand, 5.4), w, h), (77, 43, 39));
    let cuff = [Move(17.0, 61.0), Line(35.0, 61.0), Line(35.0, 130.0), Line(17.0, 130.0), Close];
    layer(&mut out, &fill(&lines(&cuff), w, h), (222, 159, 29));
    let fingers = [
        Move(50.0, 68.0),
        Quad(77.0, 62.0, 106.0, 70.0),
        Move(50.0, 89.0),
        Quad(78.0, 82.0, 107.0, 92.0),
        Move(50.0, 110.0),
        Quad(77.0, 105.0, 101.0, 116.0),
    ];
    layer(&mut out, &fill(&strokes(&fingers, 3.6), w, h), (143, 77, 35));
    let highlight = [Move(58.0, 39.0), Line(65.0, 15.0), Move(44.0, 60.0), Quad(62.0, 54.0, 86.0, 54.0)];
    layer(&mut out, &fill(&strokes(&highlight, 4.0), w, h), (255, 245, 174));
    out
}

/// 介面文字與拇指的原尺寸圖、縮到輸出大小的圖。
#[derive(Default)]
pub struct HudCache {
    labels: HashMap<String, Arc<Rgba>>,
    thumb: Option<Arc<Rgba>>,
    scaled: HashMap<(String, u32, u32), Arc<Rgba>>,
}

impl HudCache {
    pub(super) fn get(&mut self, key: &str, w: u32, h: u32) -> Arc<Rgba> {
        let k = (key.to_string(), w, h);
        if let Some(a) = self.scaled.get(&k) {
            return a.clone();
        }
        let base = if key == "\u{1F44D}" {
            self.thumb.get_or_insert_with(|| Arc::new(thumb())).clone()
        } else {
            self.labels.entry(key.to_string()).or_insert_with(|| Arc::new(label(key))).clone()
        };
        let a = Arc::new(resize(&base, w, h));
        if self.scaled.len() > 256 {
            self.scaled.clear();
        }
        self.scaled.insert(k, a.clone());
        a
    }
}

/// 把一個介面疊圖的 HD 部分畫到 `px`（`w` 寬，前 `visible` 列有畫面）。`map_x`、`map_y` 把
/// 畫面緩衝座標換成輸出座標。範圍外的原版點由呼叫端另畫。
pub fn paint(
    item: &HudItem,
    cache: &mut HudCache,
    px: &mut [u32],
    w: i32,
    visible: i32,
    map_x: impl Fn(i32) -> i32,
    map_y: impl Fn(i32) -> i32,
) {
    let s = &item.state;
    let l = &item.layout;
    let phys = |r: R| (map_x(r.0), map_y(r.1 + s.rows), map_x(r.2), map_y(r.3 + s.rows));
    let fill_rect = |px: &mut [u32], r: (i32, i32, i32, i32), rgb: (u8, u8, u8)| {
        let c = (rgb.0 as u32) << 16 | (rgb.1 as u32) << 8 | rgb.2 as u32;
        for y in r.1.max(0)..r.3.min(visible) {
            for x in r.0.max(0)..r.2.min(w) {
                px[(y * w + x) as usize] = c;
            }
        }
    };
    let image = |px: &mut [u32], cache: &mut HudCache, r: (i32, i32, i32, i32), key: &str| {
        let (bw, bh) = (r.2 - r.0, r.3 - r.1);
        if bw <= 0 || bh <= 0 {
            return;
        }
        let art = cache.get(key, bw as u32, bh as u32);
        for y in 0..bh {
            let oy = r.1 + y;
            if oy < 0 || oy >= visible {
                continue;
            }
            for x in 0..bw {
                let ox = r.0 + x;
                if ox < 0 || ox >= w {
                    continue;
                }
                let at = (oy * w + ox) as usize;
                px[at] = over(px[at], art.px[(y * bw + x) as usize]) & 0xFF_FFFF;
            }
        }
    };
    for p in 0..2 {
        fill_rect(px, phys(l.bars[p]), (255, 245, 199));
        let mut inner = phys(l.interior[p]);
        fill_rect(px, inner, (119, 37, 58));
        let remaining = ((inner.2 - inner.0) as f32 * s.health[p] as f32 / 124.0) as i32;
        if p == 0 {
            inner.0 = inner.2 - remaining;
        } else {
            inner.2 = inner.0 + remaining;
        }
        if inner.2 > inner.0 && inner.3 > inner.1 {
            fill_rect(px, inner, (255, 212, 38));
            let dy = inner.3 - inner.1;
            fill_rect(px, (inner.0, inner.1, inner.2, inner.1 + (dy / 3).max(1)), (255, 245, 126));
            fill_rect(px, (inner.0, inner.3 - (dy / 4).max(1), inner.2, inner.3), (222, 159, 29));
        }
        image(px, cache, phys(l.players[p]), &format!("{}P", p + 1));
        image(px, cache, phys(l.names[p]), NAMES[s.characters[p] as usize]);
        for &m in &l.markers[p] {
            image(px, cache, phys(m), "\u{1F44D}");
        }
    }
    image(px, cache, phys(l.timer), &format!("{:02}", s.timer));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_has_gold_fill_and_dark_outline() {
        let l = label("90");
        assert!(l.w > 40 && l.h > 40, "{}×{}", l.w, l.h);
        let px: Vec<[u8; 4]> = l.px.iter().map(|&p| super::super::image::unpremultiply(p)).collect();
        assert!(px.iter().any(|p| p[3] == 255 && p[..3] == [255, 209, 68]), "有金色字");
        assert!(px.iter().any(|p| p[3] == 255 && p[..3] == [35, 25, 59]), "有深紫描邊");
        assert_eq!(px[0][3], 0, "角落透明");
    }

    #[test]
    fn thumb_is_opaque_inside_and_clear_outside() {
        let t = thumb();
        let at = |x: u32, y: u32| super::super::image::unpremultiply(t.px[(y * t.w + x) as usize]);
        assert_eq!(at(2, 2)[3], 0);
        assert_eq!(at(90, 100)[..], [255, 209, 68, 255], "手掌內是金色");
        assert_eq!(at(25, 100)[..], [222, 159, 29, 255], "袖口");
        assert!(at(12, 100)[3] == 255 && at(12, 100)[0] < 120, "左緣是深棕描邊");
    }

    #[test]
    fn stroke_polygons_share_one_winding() {
        // 兩段反向的線各自的四邊形，疊起來的覆蓋不能互相抵銷。
        let c = fill(&stroke(&[(10.0, 10.0), (30.0, 10.0), (10.0, 10.0)], 4.0), 40, 20);
        assert!(c[10 * 40 + 20] >= 0.99);
    }
}
