//! 單打中玩家贏下回合後的計分畫面（13A40h）：剩餘時間與血量換成獎分，逐次 100 分加到
//! 總分（ds:24h，32 位元），按拳或腳鍵一次加完。
//!
//! 語意除註明外都是〔強推論〕。

use crate::{draw, ds, gfx, input, load, Game};
use sf_machine::{DrawKind, Flow, Ink, Raster, DATA_SEG};

/// 13A40h 兩個 64 KiB 緩衝間的整段複製（movsw 8000h 次），送繪製事件後複製。
fn copy_buffer(g: &mut Game, dst: u16, src: u16) {
    let r = Raster {
        src: (src, 0),
        src_skip: 0,
        src_seg_step: 0,
        dst: (dst, 0),
        dst_row: 0,
        dst_seg_step: 0,
        step: 1,
        count: 0x10000,
        rows: 1,
        ink: Ink::Copy,
    };
    g.draw(DrawKind::BufferCopy, r);
    g.m.mem.movsw(dst, 0, src, 0, 0x8000);
}

/// 總分（ds:24h 低字、26h 高字）。單打開始時 106B8h 清 0。
pub const SCORE: u16 = 0x0024;
/// 本回合的獎分（ds:6h 低字、8h 高字），與招式比對借用的暫存同位置。
const BONUS: u16 = 0x0006;
/// 6 位數字暫存（ds:3ECDh 起，個位在前；前導 0 為 FFh），借用 P1 的方向歷史。
const DIGITS: u16 = 0x3ECD;

fn get32(g: &Game, off: u16) -> u32 {
    g.ds16(off) as u32 | (g.ds16(off + 2) as u32) << 16
}

fn set32(g: &mut Game, off: u16, v: u32) {
    g.set_ds16(off, v as u16);
    g.set_ds16(off + 2, (v >> 16) as u16);
}

/// 13A40h。
pub fn tally(g: &mut Game) -> Flow<()> {
    gfx::wait_ticks(g, 0x1B)?;
    draw::present(g)?;
    dim_palette(g)?;
    let bank = g.ds16(load::BANK_P1);
    let back = g.ds16(ds::LOAD_BUF_SEG);
    for (bx, di) in [(0x2Au16, 0x43D0u16), (0x24, 0x6090), (0x26, 0x7490), (0x28, 0x9010)] {
        let si = g.m.mem.r16(bank, bx);
        draw::glyph(g, bank, si, back, di, 0xA0);
    }
    let time = g.ds16(crate::battle::ROUND_TIMER) as u32 * 100;
    set32(g, BONUS, time);
    split_digits(g, time)?;
    draw_number(g, back, 0x60E8);
    let health = g.ds16(crate::battle::HEALTH_P1) as u32 * 100;
    let bonus = get32(g, BONUS).wrapping_add(health);
    set32(g, BONUS, bonus);
    // 13ADDh：拆的是暫存器裡的血量獎分，不是相加後的總和。
    split_digits(g, health)?;
    draw_number(g, back, 0x74E8);
    let screen = g.ds16(ds::SCREEN_BUF_SEG);
    copy_buffer(g, screen, back);
    show_totals(g)?;
    draw::present(g)?;
    gfx::wait_ticks(g, 0x12)?;
    loop {
        show_totals(g)?;
        draw::present(g)?;
        let (screen, back) = (g.ds16(ds::SCREEN_BUF_SEG), g.ds16(ds::LOAD_BUF_SEG));
        copy_buffer(g, back, screen);
        input::read_controls(g)?;
        if g.ds8(input::PRESSED) & 0x30 != 0 {
            let s = get32(g, SCORE).wrapping_add(get32(g, BONUS));
            set32(g, SCORE, s);
            set32(g, BONUS, 0);
            continue;
        }
        crate::audio::play_sample(g, 0, 4, 1);
        set32(g, SCORE, get32(g, SCORE).wrapping_add(100));
        let (b, borrow) = get32(g, BONUS).overflowing_sub(100);
        set32(g, BONUS, b);
        if borrow {
            break;
        }
    }
    set32(g, SCORE, get32(g, SCORE).wrapping_sub(100));
    gfx::wait_ticks(g, 0x24)
}

/// 13B83h：總分畫在 4428h，獎分畫在 9068h。
fn show_totals(g: &mut Game) -> Flow<()> {
    let back = g.ds16(ds::LOAD_BUF_SEG);
    split_digits(g, get32(g, SCORE))?;
    draw_number(g, back, 0x4428);
    split_digits(g, get32(g, BONUS))?;
    draw_number(g, back, 0x9068);
    Ok(())
}

/// 13C0Eh：以 `div bx`（bx = 10）拆成 6 位，個位在前；最高 5 位的前導 0 改成 FFh。
/// 值大於 655359 時第一次除法（13C17h）的商超過 FFFFh，8086 觸發除法例外。SF.EXE 沒有裝 INT 0
/// 處理常式（dosgolem 重錄時由預設處理接手），MS-DOS 的預設處理印出「Divide overflow」並結束程式
/// （規格 054）。正常玩家路徑可以走到：難度 1 時電腦提早選了後面的魔王，111A0h 之後一直給已打敗的
/// 魔王，重打到總分超過 655359。
fn split_digits(g: &mut Game, v: u32) -> Flow<()> {
    if v / 10 > 0xFFFF {
        return Err(sf_machine::dos::divide_overflow());
    }
    let (mut ax, mut dx) = (v as u16, (v >> 16) as u16);
    for i in 0..6 {
        let n = (dx as u32) << 16 | ax as u32;
        ax = (n / 10) as u16;
        g.set_ds8(DIGITS + i, (n % 10) as u8);
        dx = 0;
    }
    for i in (1..6).rev() {
        if g.ds8(DIGITS + i) != 0 {
            break;
        }
        g.set_ds8(DIGITS + i, 0xFF);
    }
    Ok(())
}

/// 13BAEh：6 位數字從最高位起，每位 9×11 的字圖（NAME.XBB 第 16h 項表頭之後，每字 63h byte），
/// 間隔 0Ch。FFh 的位只留空。
fn draw_number(g: &mut Game, es: u16, di: u16) {
    let bank = g.ds16(load::BANK_P1);
    let font = g.m.mem.r16(bank, 0x2C).wrapping_add(2);
    let mut di = di;
    for k in 0..6u16 {
        let d = g.m.mem.r8(DATA_SEG, DIGITS + 5 - k);
        if d != 0xFF {
            let mut si = font.wrapping_add(d as u16 * 0x63);
            let mut seg = es;
            let r = Raster {
                src: (bank, si),
                src_skip: 0,
                src_seg_step: 0,
                dst: (es, di),
                dst_row: 0,
                dst_seg_step: 0x14,
                step: 1,
                count: 9,
                rows: 0x0B,
                ink: Ink::Glyph(0xA0),
            };
            g.draw(DrawKind::ScoreDigit { digit: d }, r);
            for _ in 0..0x0B {
                let mut p = di;
                for _ in 0..9 {
                    let v = g.m.mem.r8(bank, si);
                    si = si.wrapping_add(1);
                    if v & 0x0F != 0 {
                        g.m.mem.w8(seg, p, v | 0xA0);
                    }
                    p = p.wrapping_add(1);
                }
                seg = seg.wrapping_add(0x14);
            }
        }
        di = di.wrapping_add(0x0C);
    }
}

/// 116C1h：色盤 256 色依亮度 `(30R + 59G + 11B) / 100`（0 當 1）各乘 `(亮度 − 16) / 亮度`
/// （不足 16 時為 0）壓暗到 ds:348h，等垂直回掃後送出前 160 色，再複製回 ds:48h。
fn dim_palette(g: &mut Game) -> Flow<()> {
    for c in 0..0x100u16 {
        let si = ds::PALETTE + c * 3;
        let di = ds::FADE_PALETTE + c * 3;
        let (r, gr, b) = (g.ds8(si) as u16, g.ds8(si + 1) as u16, g.ds8(si + 2) as u16);
        let sum = (r * 0x1E)
            .wrapping_add(gr * 0x3B)
            .wrapping_add(b * 0x0B);
        let luma = (sum / 100) as u8;
        let dl = if luma == 0 { 1 } else { luma };
        let dh = dl.saturating_sub(0x10);
        for i in 0..3 {
            let v = g.ds8(si + i) as u16 * dh as u16;
            g.set_ds8(di + i, (v / dl as u16) as u8);
        }
    }
    g.sync(0x11727)?;
    g.out8(0x3C8, 0);
    for i in 0..0x1E0 {
        let v = g.ds8(ds::FADE_PALETTE + i);
        g.out8(0x3C9, v);
    }
    g.m.mem.movsw(DATA_SEG, ds::PALETTE, DATA_SEG, ds::FADE_PALETTE, 0xF0);
    Ok(())
}
