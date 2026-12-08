//! 前端疊加層：設定面板、暫停與提示文字畫在 960×720 的透明畫布上，視窗程式縮放後疊在畫面上
//! （[`crate::screen::blit`]）。疊加層不寫回遊戲畫面，也不影響遊戲狀態。
//!
//! 字型是 Noto Sans CJK TC Regular（SIL OFL 1.1），與 Go 版同一個檔案；來源、commit 與
//! SHA-256 見 `internal/desktop/assets/source.json`，授權全文在同目錄的 `OFL.txt`。

use std::sync::OnceLock;

use ab_glyph::{point, Font, FontRef, PxScale, ScaleFont};

static FONT_BYTES: &[u8] = include_bytes!("../../../../internal/desktop/assets/NotoSansCJKtc-Regular.otf");

pub(crate) fn font() -> &'static FontRef<'static> {
    static FONT: OnceLock<FontRef<'static>> = OnceLock::new();
    FONT.get_or_init(|| FontRef::try_from_slice(FONT_BYTES).expect("內嵌字型無法解析"))
}

/// 字身（em）為 `size` 點的縮放。ab_glyph 的 `PxScale` 是行高（上伸到下伸），Noto CJK 的行高約 1.45 em。
pub(crate) fn scale(size: f32) -> PxScale {
    let f = font();
    PxScale::from(size * f.height_unscaled() / f.units_per_em().unwrap_or(1000.0))
}

/// 疊加層的大小：遊戲畫面以 4:3 顯示時的 3 倍。
pub const W: usize = 960;
pub const H: usize = 720;

/// 每點 0xAARRGGBB（不預乘）。全透明的點不改變底下的畫面。
#[derive(Clone, PartialEq, Eq)]
pub struct Overlay {
    pub pixels: Vec<u32>,
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay { pixels: vec![0; W * H] }
    }
}

/// `src` 以 `alpha`（0–255）疊到 `dst` 上。
pub fn over(dst: u32, src: u32, alpha: u32) -> u32 {
    if alpha == 0 {
        return dst;
    }
    let da = dst >> 24;
    let out_a = alpha + da * (255 - alpha) / 255;
    if out_a == 0 {
        return 0;
    }
    let mut out = out_a << 24;
    for shift in [16, 8, 0] {
        let s = (src >> shift) & 0xFF;
        let d = (dst >> shift) & 0xFF;
        let c = (s * alpha * 255 + d * da * (255 - alpha)) / (out_a * 255);
        out |= c.min(255) << shift;
    }
    out
}

impl Overlay {
    fn blend(&mut self, x: i32, y: i32, argb: u32, coverage: f32) {
        if x < 0 || y < 0 || x as usize >= W || y as usize >= H {
            return;
        }
        let a = ((argb >> 24) as f32 * coverage.clamp(0.0, 1.0)).round() as u32;
        let p = &mut self.pixels[y as usize * W + x as usize];
        *p = over(*p, argb, a);
    }

    /// 以 `argb` 疊一個矩形。
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, argb: u32) {
        for yy in y.max(0)..(y + h).min(H as i32) {
            for xx in x.max(0)..(x + w).min(W as i32) {
                self.blend(xx, yy, argb, 1.0);
            }
        }
    }

    /// 矩形外框，粗 `t`。
    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, argb: u32) {
        self.rect(x, y, w, t, argb);
        self.rect(x, y + h - t, w, t, argb);
        self.rect(x, y + t, t, h - 2 * t, argb);
        self.rect(x + w - t, y + t, t, h - 2 * t, argb);
    }

    /// 一行文字，左上角在 (`x`, `top`)，字高 `size` 點。回傳寬度。
    pub fn text(&mut self, x: f32, top: f32, size: f32, s: &str, argb: u32) -> f32 {
        let f = font();
        let scale = scale(size);
        let sf = f.as_scaled(scale);
        let baseline = top + sf.ascent();
        let mut pen = x;
        let mut prev = None;
        for c in s.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                pen += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(scale, point(pen.round(), baseline.round()));
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| self.blend(b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32, argb, cov));
            }
            pen += sf.h_advance(id);
            prev = Some(id);
        }
        pen - x
    }

    /// 文字置中在 `x0`–`x1` 之間。
    pub fn text_centered(&mut self, x0: f32, x1: f32, top: f32, size: f32, s: &str, argb: u32) {
        let w = text_width(size, s);
        self.text(x0 + ((x1 - x0) - w) / 2.0, top, size, s, argb);
    }
}

/// 一行文字的寬度。
pub fn text_width(size: f32, s: &str) -> f32 {
    let f = font();
    let sf = f.as_scaled(scale(size));
    let mut w = 0.0;
    let mut prev = None;
    for c in s.chars() {
        let id = f.glyph_id(c);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id);
        prev = Some(id);
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_has_the_texts_we_draw() {
        let f = font();
        for c in "控制與快捷設定第人手把鍵盤組態未綁定暫停練習中天雷斬旋風腿鐵頭功過肩摔＋左右上下拳腳ABC0123／（）：；".chars() {
            assert_ne!(f.glyph_id(c).0, 0, "缺字：{c}");
        }
    }

    #[test]
    fn text_draws_inside_its_box() {
        let mut o = Overlay::default();
        let w = o.text(100.0, 50.0, 24.0, "暫停中", 0xFFFFFFFF);
        assert!((60.0..90.0).contains(&w), "寬 {w}");
        let mut lit = 0;
        for y in 0..H {
            for x in 0..W {
                if o.pixels[y * W + x] >> 24 != 0 {
                    lit += 1;
                    assert!((98..100 + w as usize + 2).contains(&x) && (50..50 + 36).contains(&y), "({x},{y})");
                }
            }
        }
        assert!(lit > 200);
    }

    #[test]
    fn blending() {
        assert_eq!(over(0, 0xFF123456, 255), 0xFF123456);
        assert_eq!(over(0xFF000000, 0xFFFFFFFF, 0), 0xFF000000);
        let half = over(0xFF000000, 0xFFFFFFFF, 128);
        assert_eq!(half >> 24, 0xFF);
        assert!((126..=130).contains(&(half & 0xFF)));
        // 透明底：顏色取來源，透明度取來源。
        assert_eq!(over(0, 0xFF808080, 64), 0x40808080);
    }
}
