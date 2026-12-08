//! VGA 掃描：把原版畫面記憶體與 DAC 換成 320×200 的 RGB 畫格。
//!
//! 顯示起點、列距與可見列數取自 [`sf_machine::vga::Vga::geometry`]（規格 014、015）。
//! 可見列數不足 200 時，下方顯示邊框色。畫面更新關閉（INT 10h AH=12h BL=36h）時整個畫面
//! 為黑色，依 VGA 序列器 01h 位元 5 的公開規格。

use std::sync::Arc;

use sf_machine::{Machine, VRAM_SEG};

use crate::hd::Picture;
use crate::text::{self, Overlay};

pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 200;

/// 一個畫格：每點 0x00RRGGBB。
#[derive(Clone)]
pub struct Frame {
    pub pixels: Vec<u32>,
    /// 邊框色（0x00RRGGBB）。
    pub border: u32,
    /// 顯示設定不是已驗證的 mode 13h 配置，改以位移 0 起 200 列顯示。
    pub fallback: bool,
    /// 前端疊加層（設定面板、暫停、提示）。不屬於遊戲畫面。
    pub overlay: Option<Arc<Overlay>>,
    /// HD 合成結果（規格 053 E），尺寸是畫格在視窗中的大小；不符或沒有時畫原貌。
    pub hd: Option<Arc<Picture>>,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { pixels: vec![0; WIDTH * HEIGHT], border: 0, fallback: false, overlay: None, hd: None }
    }
}

/// DAC 6 位元分量換 8 位元：高位補到低位，3Fh 對應 FFh。
fn expand(v: u8) -> u32 {
    let v = (v & 0x3F) as u32;
    v << 2 | v >> 4
}

/// DAC 第 `i` 色的 0x00RRGGBB。
pub fn colour(dac: &[u8; 768], i: u8) -> u32 {
    let p = i as usize * 3;
    expand(dac[p]) << 16 | expand(dac[p + 1]) << 8 | expand(dac[p + 2])
}

/// 前端暫停：每個分量減半。
pub fn dim(f: &mut Frame) {
    for p in f.pixels.iter_mut().chain(std::iter::once(&mut f.border)) {
        *p = (*p >> 1) & 0x7F7F7F;
    }
    if let Some(h) = &f.hd {
        f.hd = Some(Arc::new(h.dimmed()));
    }
}

/// 依目前的 VGA 狀態掃出一個畫格。
pub fn scanout(m: &Machine, out: &mut Frame) {
    let vga = &m.vga;
    if !vga.refresh_enabled {
        out.pixels.fill(0);
        out.border = 0;
        out.fallback = false;
        return;
    }
    let mut lut = [0u32; 256];
    for (i, c) in lut.iter_mut().enumerate() {
        *c = colour(&vga.dac, i as u8);
    }
    out.border = lut[vga.overscan as usize];
    let (start, pitch, height) = match vga.geometry() {
        Some(g) => {
            out.fallback = false;
            g
        }
        None => {
            out.fallback = true;
            (0, WIDTH as u16, HEIGHT as u16)
        }
    };
    let rows = (height as usize).min(HEIGHT);
    for y in 0..rows {
        let row = start.wrapping_add((y as u16).wrapping_mul(pitch));
        let line = &mut out.pixels[y * WIDTH..(y + 1) * WIDTH];
        for (x, px) in line.iter_mut().enumerate() {
            *px = lut[m.mem.r8(VRAM_SEG, row.wrapping_add(x as u16)) as usize];
        }
    }
    let border = out.border;
    out.pixels[rows * WIDTH..].fill(border);
}

/// 畫格在視窗中的位置：保持 4:3（mode 13h 的像素高寬比 1.2）置中，外圍是邊框色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Placement {
    pub fn fit(win_w: u32, win_h: u32) -> Self {
        let (w, h) = if win_w as u64 * 3 >= win_h as u64 * 4 {
            ((win_h as u64 * 4 / 3) as u32, win_h)
        } else {
            (win_w, (win_w as u64 * 3 / 4) as u32)
        };
        Placement { x: (win_w - w) / 2, y: (win_h - h) / 2, w: w.max(1), h: h.max(1) }
    }

    /// 視窗座標換畫格像素，夾在畫面內。
    pub fn to_frame(&self, wx: f64, wy: f64) -> (u16, u16) {
        let fx = ((wx - self.x as f64) * WIDTH as f64 / self.w as f64).floor();
        let fy = ((wy - self.y as f64) * HEIGHT as f64 / self.h as f64).floor();
        (fx.clamp(0.0, (WIDTH - 1) as f64) as u16, fy.clamp(0.0, (HEIGHT - 1) as f64) as u16)
    }
}

/// 以最近點縮放把畫格畫進 `dst`（寬 `win_w`、每點 0x00RRGGBB）。
pub fn blit(frame: &Frame, dst: &mut [u32], win_w: u32, win_h: u32) {
    let p = Placement::fit(win_w, win_h);
    dst.fill(frame.border);
    match &frame.hd {
        Some(hd) if (hd.w, hd.h) == (p.w, p.h) => {
            for y in 0..p.h as usize {
                let row = (p.y as usize + y) * win_w as usize + p.x as usize;
                dst[row..row + p.w as usize].copy_from_slice(&hd.px[y * p.w as usize..(y + 1) * p.w as usize]);
            }
        }
        _ => {
            let xs: Vec<usize> = (0..p.w).map(|x| (x as u64 * WIDTH as u64 / p.w as u64) as usize).collect();
            for y in 0..p.h {
                let sy = (y as u64 * HEIGHT as u64 / p.h as u64) as usize;
                let src = &frame.pixels[sy * WIDTH..(sy + 1) * WIDTH];
                let row = ((p.y + y) * win_w + p.x) as usize;
                for (d, &sx) in dst[row..row + p.w as usize].iter_mut().zip(&xs) {
                    *d = src[sx];
                }
            }
        }
    }
    if let Some(o) = &frame.overlay {
        let oxs: Vec<usize> = (0..p.w).map(|x| (x as u64 * text::W as u64 / p.w as u64) as usize).collect();
        for y in 0..p.h {
            let oy = (y as u64 * text::H as u64 / p.h as u64) as usize;
            let src = &o.pixels[oy * text::W..(oy + 1) * text::W];
            let row = ((p.y + y) * win_w + p.x) as usize;
            for (d, &ox) in dst[row..row + p.w as usize].iter_mut().zip(&oxs) {
                let s = src[ox];
                if s >> 24 != 0 {
                    *d = text::over(*d | 0xFF00_0000, s, s >> 24) & 0xFF_FFFF;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dac_expansion() {
        assert_eq!(expand(0), 0);
        assert_eq!(expand(0x3F), 0xFF);
        assert_eq!(expand(0x20), 0x82);
        let mut dac = [0u8; 768];
        dac[3] = 0x3F;
        dac[4] = 0x15;
        dac[5] = 0x2A;
        assert_eq!(colour(&dac, 1), 0xFF55AA);
    }

    #[test]
    fn placement_keeps_four_by_three() {
        assert_eq!(Placement::fit(960, 720), Placement { x: 0, y: 0, w: 960, h: 720 });
        assert_eq!(Placement::fit(1920, 1080), Placement { x: 240, y: 0, w: 1440, h: 1080 });
        assert_eq!(Placement::fit(800, 1000), Placement { x: 0, y: 200, w: 800, h: 600 });
        let p = Placement::fit(960, 720);
        assert_eq!(p.to_frame(0.0, 0.0), (0, 0));
        assert_eq!(p.to_frame(959.9, 719.9), (319, 199));
        assert_eq!(p.to_frame(-5.0, 2000.0), (0, 199));
        let mut f = Frame::default();
        f.pixels[0] = 7;
        f.border = 9;
        let mut dst = vec![0u32; 1920 * 1080];
        blit(&f, &mut dst, 1920, 1080);
        assert_eq!((dst[0], dst[240], dst[244], dst[245]), (9, 7, 7, 0));
    }
}
