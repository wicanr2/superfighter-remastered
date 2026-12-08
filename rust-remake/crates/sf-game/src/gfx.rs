//! 畫面與色盤：整屏複製、DAC 漸變、RLE 圖檔解碼。

use crate::{ds, Game};
use sf_machine::{linear, Flow, DATA_SEG, VRAM_SEG};

/// 1013Ah：把 ds:0Ch 段的 64 KiB 畫面緩衝複製到 A000h（rep movsw 8000h 次）。
pub fn copy_screen(g: &mut Game) {
    let src = g.ds16(ds::SCREEN_BUF_SEG);
    g.m.mem.movsw(VRAM_SEG, 0, src, 0, 0x8000);
}

/// 1A34Ch：DAC 256 色全部寫 0。
pub fn dac_black(g: &mut Game) {
    g.out8(0x3C8, 0);
    for _ in 0..0x300 {
        g.out8(0x3C9, 0);
    }
}

/// 1012Ch：以 ds:48h 的色盤做漸變，`direction` 為 0 淡入、非 0 淡出。
pub fn fade(g: &mut Game, direction: u8) -> Flow<()> {
    fade_palette(g, direction, DATA_SEG, ds::PALETTE, ds::FADE_PALETTE)
}

/// 1A35Eh：色盤漸變 22 步（cl = 0, 3, …, 63）。
///
/// 每步先等 BIOS tick 改變（同步點 1A373h），再算 256 色：亮度
/// `l = (30r + 59g + 11b) / 100`（0 時取 1）。淡入時門檻 `t = 3Fh - cl`，
/// 亮度不到門檻的色為黑，否則各分量乘 `(l - t) / l`；淡出時門檻 `t = cl`，
/// 亮度不超過門檻為黑。結果寫到 `es:di`，等垂直回掃（同步點 1A3E9h）後送 DAC。
/// 來源 `ds:si` 與緩衝 `es:di` 都在遊戲資料段。
pub fn fade_palette(g: &mut Game, direction: u8, seg: u16, src: u16, dst: u16) -> Flow<()> {
    let mut step: u8 = 0;
    loop {
        g.sync(0x1A373)?;
        let mut si = src;
        let mut di = dst;
        for _ in 0..256 {
            let r = g.m.mem.r8(seg, si) as u16;
            let gr = g.m.mem.r8(seg, si.wrapping_add(1)) as u16;
            let b = g.m.mem.r8(seg, si.wrapping_add(2)) as u16;
            let sum = r * 0x1E + gr * 0x3B + b * 0x0B;
            let mut luma = (sum / 100) as u8;
            if luma == 0 {
                luma = 1;
            }
            let scale = if direction == 0 {
                let threshold = 0x3F_u8.wrapping_sub(step);
                if luma < threshold {
                    0
                } else {
                    luma.wrapping_sub(threshold)
                }
            } else if luma > step {
                luma - step
            } else {
                0
            };
            for _ in 0..3 {
                let c = g.m.mem.r8(seg, si) as u16;
                si = si.wrapping_add(1);
                let v = (c * scale as u16) / luma as u16;
                g.m.mem.w8(seg, di, v as u8);
                di = di.wrapping_add(1);
            }
        }
        g.sync(0x1A3E9)?;
        g.out8(0x3C8, 0);
        for i in 0..0x300u16 {
            let v = g.m.mem.r8(seg, dst.wrapping_add(i));
            g.out8(0x3C9, v);
        }
        step = step.wrapping_add(3);
        if step >= 0x40 {
            return Ok(());
        }
    }
}

/// 1A292h：等 `count` 次 BIOS tick 改變（`loop`，count 為 0 時 65536 次）。
/// IDA 把這 18 byte 併入資料項 byte_1A13E 的尾端。
pub fn wait_ticks(g: &mut Game, count: u16) -> Flow<()> {
    let n = if count == 0 { 0x10000 } else { count as u32 };
    for _ in 0..n {
        g.sync(0x1A2A1)?;
    }
    Ok(())
}

/// 1A2A4h：RLE 圖檔解碼。
///
/// 來源 `src_seg:si`，長度 `len`（終點 = si + len）。跳過 4 byte 標頭；旗標 1 時先把 768 byte
/// 色盤複製到 `pal_seg:pal_off`。接著一個跳脫值，之後每個 byte 若不是跳脫值就直接輸出，
/// 是跳脫值則讀「次數、值」輸出一段。輸出寫到 `out_seg:out_off`，位移超過 280h（有號比較）
/// 時減 280h、段加 28h，讓位移保持在小範圍。
pub fn decode_rle(g: &mut Game, src_seg: u16, si: u16, len: u16, pal_seg: u16, pal_off: u16, out_seg: u16, out_off: u16) {
    let end = len.wrapping_add(si);
    let mut si = si.wrapping_add(4);
    let next = |g: &mut Game, si: &mut u16| {
        let v = g.m.mem.r8(src_seg, *si);
        *si = si.wrapping_add(1);
        v
    };
    if next(g, &mut si) == 1 {
        g.m.mem.movsw(pal_seg, pal_off, src_seg, si, 0x180);
        si = si.wrapping_add(0x300);
    }
    let escape = next(g, &mut si);
    let (mut es, mut di) = (out_seg, out_off);
    loop {
        // 1A2BDh
        if (di as i16) > 0x280 {
            di = di.wrapping_sub(0x280);
            es = es.wrapping_add(0x28);
        }
        let v = next(g, &mut si);
        if v != escape {
            g.m.mem.w8(es, di, v);
            di = di.wrapping_add(1);
            if si < end {
                continue;
            }
            if (si as i16) >= (end as i16) {
                return;
            }
            // 無號不小於、有號小於：落到 1A2DAh 的連續段處理。
        }
        // 1A2DAh
        let count = next(g, &mut si);
        let value = next(g, &mut si);
        di = g.m.mem.stosb(es, di, value, count as u16);
        if si >= end {
            return;
        }
    }
}

/// 102A0h：把 ds:0Ch 緩衝開頭的 285×94 區塊以色號 0 為透明，畫到 A000:7812h（第 96 列第 18 行）。
pub fn draw_title_overlay(g: &mut Game) {
    let src = g.ds16(ds::SCREEN_BUF_SEG);
    let mut si: u16 = 0;
    let mut di: u16 = 0x7812;
    for _ in 0..0x5E {
        for _ in 0..0x11D {
            let v = g.m.mem.r8(src, si);
            si = si.wrapping_add(1);
            if v != 0 {
                g.m.mem.w8(VRAM_SEG, di, v);
            }
            di = di.wrapping_add(1);
        }
        di = di.wrapping_add(0x23);
    }
}

/// 線性位址，供測試與除錯。
pub fn screen_buffer_linear(g: &Game) -> u32 {
    linear(g.ds16(ds::SCREEN_BUF_SEG), 0)
}
