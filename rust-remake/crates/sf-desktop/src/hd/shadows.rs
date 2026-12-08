//! 柔邊陰影（規格 012；Go 版 `internal/hd/shadows.go`、`internal/desktop/shadows.go`）。
//!
//! 原版 14167h 把 SHADOW.XLP（59×9 的棋盤點）以 OR A0h 畫在畫面緩衝第 178 列。HD 不畫這些點，
//! 改在輸出解析度畫以這個 59×9 方框為界的橢圓柔邊黑影：最濃 alpha 128，兩人重疊取較濃者，
//! 左右照原版裁切。公式與 Go 版相同。
//!
//! 接受條件：
//! - ds:1346h 的影子圖與玩家原檔 SHADOW.XLP（SHA-256 固定）逐 byte 相同；
//! - 實際寫入等於由這張圖、鏡頭與 x 推得的寫入；
//! - 合成時色號 A7h 的 DAC 等於 BOARD.COL 第 7 色（Go 版同樣核對）。

use sf_machine::{DrawEvent, Ink, Machine, DATA_SEG};

pub const SOURCE_SHA256: &str = "a25f777105cc86468c91111152e8ef10dd4911d9b150e3c1a1020e21b7590bf1";
pub const BOARD_COL_SHA256: &str = "33e622fa0d23ed7875b4c33e16a7e2bcc0cda4d849a419bcbe185e1db5456e71";
/// 影子畫在畫面緩衝的這一列（DE80h ÷ 320）。
pub const ROW: i32 = 178;
const WIDTH: usize = 59;
const ROWS: usize = 9;

/// 玩家原檔的影子圖與影子色。
#[derive(Clone, Debug)]
pub struct ShadowArt {
    /// SHADOW.XLP 全檔（2 byte 表頭加 59×9 點）。
    pub xlp: Vec<u8>,
    /// BOARD.COL 第 7 色（6 位元），即色號 A7h 應有的 DAC。
    pub colour: [u8; 3],
}

impl ShadowArt {
    pub fn new(xlp: Vec<u8>, board_col: &[u8]) -> Result<Self, String> {
        if xlp.len() != 2 + WIDTH * ROWS || xlp[0] as usize != WIDTH || xlp[1] as usize != ROWS {
            return Err("SHADOW.XLP 表頭不符".into());
        }
        if board_col.len() < 24 {
            return Err("BOARD.COL 太短".into());
        }
        Ok(ShadowArt { xlp, colour: [board_col[21], board_col[22], board_col[23]] })
    }
}

/// 一個人的影子：未裁切時左緣的畫面 x，與可見的欄 `[x0, x1)`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShadowItem {
    pub side: u8,
    pub left: i32,
    pub clip: (i32, i32),
}

/// 以原檔核對一次影子繪製；`writes` 是這次實際寫到畫面緩衝的（位移, 值）。
pub fn resolve(
    art: &ShadowArt,
    e: &DrawEvent,
    side: u8,
    x: u16,
    camera: u16,
    writes: &[(u16, u8)],
    m: &Machine,
) -> Result<ShadowItem, String> {
    let shadow = sf_game::draw::SHADOW;
    let memory = m.mem.slice(sf_machine::linear(DATA_SEG, shadow), art.xlp.len());
    if memory != art.xlp.as_slice() {
        return Err("影子圖與原檔不符，保留原貌".into());
    }
    let r = &e.raster;
    let bl = r.src.1.wrapping_sub(shadow + 2) as usize;
    let x0 = r.dst.1 as i32 - ROW * 320;
    let n = r.count as usize;
    if r.src.0 != DATA_SEG || r.ink != Ink::Or(0xA0) || r.step != 1 || r.rows as usize != ROWS || bl >= WIDTH {
        return Err("影子繪製參數未對應，保留原貌".into());
    }
    if !(0..320).contains(&x0) || bl + n > WIDTH || x0 + n as i32 > 320 {
        return Err("影子裁切未對應，保留原貌".into());
    }
    let left = x.wrapping_sub(camera) as i16 as i32;
    if left != x0 - bl as i32 {
        return Err("影子位置與鏡頭未對應，保留原貌".into());
    }
    let mut want = Vec::new();
    for row in 0..ROWS {
        for c in 0..n {
            let v = art.xlp[2 + row * WIDTH + bl + c];
            if v != 0 {
                want.push(((ROW * 320 + x0) as u16 + (row * 320 + c) as u16, v | 0xA0));
            }
        }
    }
    if want != writes {
        return Err("影子寫入與原檔推得的不同，保留原貌".into());
    }
    Ok(ShadowItem { side, left, clip: (x0, x0 + n as i32) })
}

/// 輸出畫格中影子帶的 alpha（0–128），一列 `w` 點、共 `rows` 列，第 0 列是輸出的 `top`。
/// `map_x` 把畫面 x 換成輸出 x；`to_buffer_y` 把輸出列中心換成畫面緩衝列（浮點）。
pub fn alpha(
    items: &[&ShadowItem],
    w: u32,
    top: i32,
    rows: i32,
    map_x: impl Fn(i32) -> i32,
    to_buffer_y: impl Fn(f32) -> f32,
) -> Vec<u8> {
    let sx = w as f32 / 320.0;
    let mut out = vec![0u8; (w as i32 * rows.max(0)) as usize];
    for i in items {
        let (x0, x1) = (map_x(i.clip.0).max(0), map_x(i.clip.1).min(w as i32));
        for y in 0..rows {
            let by = to_buffer_y((top + y) as f32 + 0.5);
            let v = (by - ROW as f32 - 4.5) / 4.5;
            for x in x0..x1 {
                let u = ((x as f32 + 0.5) / sx - i.left as f32 - 29.5) / 29.5;
                let strength = ((1.0 - u * u - v * v) * 3.0).clamp(0.0, 1.0);
                let a = (128.0 * strength).round() as u8;
                let at = (y * w as i32 + x) as usize;
                out[at] = out[at].max(a);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ellipse_peaks_in_the_middle_and_fades_at_the_box() {
        let item = ShadowItem { side: 0, left: 100, clip: (100, 159) };
        // 輸出 320×200（一點一點）：中心 (129.5, 182.5) 最濃，方框角落為 0。
        let a = alpha(&[&item], 320, ROW, 9, |x| x, |y| y);
        let at = |x: usize, y: usize| a[y * 320 + x];
        assert_eq!(at(129, 4), 128);
        assert_eq!(at(100, 0), 0);
        assert_eq!(at(158, 8), 0);
        assert_eq!(at(99, 4), 0, "裁切外沒有影子");
        assert!(at(110, 4) > 0 && at(110, 4) <= 128);
    }

    #[test]
    fn overlap_takes_the_darker() {
        let a = ShadowItem { side: 0, left: 100, clip: (100, 159) };
        let b = ShadowItem { side: 1, left: 120, clip: (120, 179) };
        let both = alpha(&[&a, &b], 320, ROW, 9, |x| x, |y| y);
        let one = alpha(&[&a], 320, ROW, 9, |x| x, |y| y);
        let two = alpha(&[&b], 320, ROW, 9, |x| x, |y| y);
        for i in 0..both.len() {
            assert_eq!(both[i], one[i].max(two[i]));
        }
    }

    #[test]
    fn clip_limits_columns() {
        let item = ShadowItem { side: 0, left: -20, clip: (0, 39) };
        let a = alpha(&[&item], 320, ROW, 9, |x| x, |y| y);
        assert!(a[4 * 320 + 9] > 0, "中心在畫面 9.5");
        assert_eq!(a[4 * 320 + 39], 0);
    }
}
