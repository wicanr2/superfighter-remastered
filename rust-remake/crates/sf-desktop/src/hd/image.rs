//! HD 素材影像：PNG 解碼成預乘 alpha、裁切與縮放。

use std::io::Cursor;

/// 預乘 alpha 的影像，每點 0xAARRGGBB。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

impl Rgba {
    pub fn new(w: u32, h: u32) -> Self {
        Rgba { w, h, px: vec![0; w as usize * h as usize] }
    }

    pub fn at(&self, x: u32, y: u32) -> u32 {
        self.px[(y * self.w + x) as usize]
    }

    /// 矩形 `[x0, x1) × [y0, y1)` 的影本。
    pub fn crop(&self, x0: u32, y0: u32, x1: u32, y1: u32) -> Rgba {
        let mut out = Rgba::new(x1 - x0, y1 - y0);
        for y in y0..y1 {
            let src = &self.px[(y * self.w + x0) as usize..(y * self.w + x1) as usize];
            let row = ((y - y0) * out.w) as usize;
            out.px[row..row + src.len()].copy_from_slice(src);
        }
        out
    }
}

fn premultiply(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let m = |c: u8| (c as u32 * a as u32 + 127) / 255;
    (a as u32) << 24 | m(r) << 16 | m(g) << 8 | m(b)
}

/// 預乘 alpha 換回不預乘的 (r, g, b, a)。
pub fn unpremultiply(p: u32) -> [u8; 4] {
    let a = p >> 24;
    if a == 0 {
        return [0; 4];
    }
    let u = |c: u32| ((c * 255 + a / 2) / a).min(255) as u8;
    [u(p >> 16 & 0xFF), u(p >> 8 & 0xFF), u(p & 0xFF), a as u8]
}

pub fn pack(r: u8, g: u8, b: u8, a: u8) -> u32 {
    premultiply(r, g, b, a)
}

/// PNG 換預乘 alpha 影像。`max` 是寬、高的上限。
pub fn decode_png(bytes: &[u8], max: u32) -> Result<Rgba, String> {
    let limits = png::Limits { bytes: max as usize * max as usize * 4 + (1 << 20) };
    let mut d = png::Decoder::new_with_limits(Cursor::new(bytes), limits);
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut r = d.read_info().map_err(|e| format!("PNG 表頭：{e}"))?;
    let size = r.output_buffer_size().ok_or("PNG 太大")?;
    let mut buf = vec![0u8; size];
    let info = r.next_frame(&mut buf).map_err(|e| format!("PNG 解碼：{e}"))?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || w > max || h > max {
        return Err(format!("PNG 尺寸 {w}×{h} 超出範圍"));
    }
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err("PNG 調色盤未展開".into()),
    };
    let mut out = Rgba::new(w, h);
    for y in 0..h as usize {
        let line = &buf[y * info.line_size..y * info.line_size + w as usize * channels];
        for x in 0..w as usize {
            let p = &line[x * channels..(x + 1) * channels];
            out.px[y * w as usize + x] = match channels {
                1 => premultiply(p[0], p[0], p[0], 255),
                2 => premultiply(p[0], p[0], p[0], p[1]),
                3 => premultiply(p[0], p[1], p[2], 255),
                _ => premultiply(p[0], p[1], p[2], p[3]),
            };
        }
    }
    Ok(out)
}

/// 一個輸出點由哪些來源點以什麼權重組成。
struct Taps {
    start: Vec<u32>,
    weights: Vec<Vec<f32>>,
}

/// 三角濾波：放大時是雙線性，縮小時半徑隨倍率加寬，等於面積平均的平滑版。
fn taps(src: u32, dst: u32) -> Taps {
    let ratio = src as f32 / dst as f32;
    let radius = ratio.max(1.0);
    let mut start = Vec::with_capacity(dst as usize);
    let mut weights = Vec::with_capacity(dst as usize);
    for o in 0..dst {
        let c = (o as f32 + 0.5) * ratio - 0.5;
        let lo = ((c - radius).floor() as i64 + 1).max(0) as u32;
        let hi = ((c + radius).ceil() as i64 - 1).min(src as i64 - 1).max(lo as i64) as u32;
        let mut w: Vec<f32> = (lo..=hi).map(|i| (1.0 - (i as f32 - c).abs() / radius).max(0.0)).collect();
        let sum: f32 = w.iter().sum();
        if sum > 0.0 {
            w.iter_mut().for_each(|v| *v /= sum);
        } else {
            w = vec![1.0; 1];
        }
        start.push(lo);
        weights.push(w);
    }
    Taps { start, weights }
}

/// 縮放到 `dw × dh`（預乘 alpha 下運算，邊緣不會發黑）。
pub fn resize(src: &Rgba, dw: u32, dh: u32) -> Rgba {
    let (dw, dh) = (dw.max(1), dh.max(1));
    let tx = taps(src.w, dw);
    let ty = taps(src.h, dh);
    // 先橫向：src.h 列 × dw 欄，每點 4 個 f32。
    let mut mid = vec![[0f32; 4]; (src.h * dw) as usize];
    for y in 0..src.h {
        let row = &src.px[(y * src.w) as usize..((y + 1) * src.w) as usize];
        for x in 0..dw as usize {
            let mut acc = [0f32; 4];
            for (k, w) in tx.weights[x].iter().enumerate() {
                let p = row[tx.start[x] as usize + k];
                acc[0] += w * (p >> 24) as f32;
                acc[1] += w * (p >> 16 & 0xFF) as f32;
                acc[2] += w * (p >> 8 & 0xFF) as f32;
                acc[3] += w * (p & 0xFF) as f32;
            }
            mid[(y * dw) as usize + x] = acc;
        }
    }
    let mut out = Rgba::new(dw, dh);
    for y in 0..dh as usize {
        for x in 0..dw as usize {
            let mut acc = [0f32; 4];
            for (k, w) in ty.weights[y].iter().enumerate() {
                let p = mid[(ty.start[y] as usize + k) * dw as usize + x];
                for c in 0..4 {
                    acc[c] += w * p[c];
                }
            }
            let q = |v: f32| v.round().clamp(0.0, 255.0) as u32;
            let a = q(acc[0]);
            let ch = |v: f32| q(v).min(a);
            out.px[y * dw as usize + x] = a << 24 | ch(acc[1]) << 16 | ch(acc[2]) << 8 | ch(acc[3]);
        }
    }
    out
}

/// 預乘 alpha 的來源疊到預乘 alpha 的目的地（含 alpha，src-over）。
#[inline]
pub fn blend(dst: u32, src: u32) -> u32 {
    let inv = 255 - (src >> 24);
    let mix = |shift: u32| ((src >> shift & 0xFF) + ((dst >> shift & 0xFF) * inv + 127) / 255).min(255) << shift;
    mix(24) | mix(16) | mix(8) | mix(0)
}

/// 預乘 alpha 的來源疊到不透明的目的地（0x00RRGGBB）。
#[inline]
pub fn over(dst: u32, src: u32) -> u32 {
    let a = src >> 24;
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return src & 0xFF_FFFF;
    }
    let inv = 255 - a;
    let mix = |s: u32, d: u32| (s + (d * inv + 127) / 255).min(255);
    mix(src >> 16 & 0xFF, dst >> 16 & 0xFF) << 16 | mix(src >> 8 & 0xFF, dst >> 8 & 0xFF) << 8 | mix(src & 0xFF, dst & 0xFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_round_trip() {
        assert_eq!(pack(255, 0, 0, 255), 0xFFFF_0000);
        assert_eq!(pack(255, 255, 255, 0), 0);
        assert_eq!(unpremultiply(pack(200, 100, 50, 128)), [199, 100, 50, 128]);
    }

    #[test]
    fn resize_keeps_flat_colour_and_alpha_edges() {
        let mut src = Rgba::new(8, 8);
        src.px.iter_mut().for_each(|p| *p = pack(10, 20, 30, 255));
        let up = resize(&src, 13, 5);
        assert!(up.px.iter().all(|&p| p == pack(10, 20, 30, 255)));
        // 半透明邊緣：左半不透明紅、右半透明，縮小後中間是半透明紅，不帶黑邊。
        let mut half = Rgba::new(4, 1);
        half.px[0] = pack(255, 0, 0, 255);
        half.px[1] = pack(255, 0, 0, 255);
        let down = resize(&half, 2, 1);
        let [r, g, b, a] = unpremultiply(down.px[0]);
        assert_eq!((r, g, b), (255, 0, 0));
        assert!(a > 128);
        assert_eq!(unpremultiply(down.px[1])[0..3], [255, 0, 0][..], "透明處只剩紅色的少量覆蓋");
    }

    #[test]
    fn over_blends() {
        assert_eq!(over(0x0000FF, pack(255, 0, 0, 255)), 0xFF0000);
        assert_eq!(over(0x0000FF, 0), 0x0000FF);
        assert_eq!(over(0x000000, pack(255, 255, 255, 128)), 0x808080);
    }

    #[test]
    fn crop_copies_rows() {
        let mut src = Rgba::new(3, 2);
        src.px = vec![1, 2, 3, 4, 5, 6];
        assert_eq!(src.crop(1, 0, 3, 2).px, vec![2, 3, 5, 6]);
    }
}
