//! 對戰結束後的結果報紙與單打接關選單（160AAh）。
//!
//! 報紙由六份圖檔組成：背景（第 6 項）、勝方與敗方肖像（第 4、5 項，依勝負互換）、國旗
//! （第 7 項）、名字（第 8 項）、依各回合勝方選的標題（第 0Ah 項）。畫好後播音樂，等 360
//! tick 或按鍵、按滑鼠。單打時再看 P1 是否贏了：贏了把對手從名單劃掉，輸了顯示「再戰／
//! 放棄」選單（第 9 項）。

use crate::{audio, battle, boot, ds, files, gfx, mouse, score, title, Game};
use sf_machine::{Flow, ReadKind, VRAM_SEG};

/// 單打的選擇（ds:422Eh）：0 繼續（贏了打下一位，或輸了選再戰），1 結束。〔已證實（用法）〕
pub const CHOICE: u16 = 0x422E;
/// 標題圖編號（ds:4228h），取自 ds:423Bh 表第 ds:1324h 項。〔已證實〕
const HEADLINE: u16 = 0x4228;
/// P2 贏下的回合位元組合到標題圖編號的對照表（ds:423Bh）。〔強推論〕
const HEADLINES: u16 = 0x423B;
/// 角色編號到國旗編號的對照表（ds:4230h）。〔強推論〕
const FLAGS: u16 = 0x4230;
/// 接關選單兩個選項框（ds:4242h），每項 x0、y0、x1、y1 四個字組。〔已證實〕
const BOXES: u16 = 0x4242;

/// 15ED8h／15F49h 的來源。
struct Picture {
    seg: u16,
    off: u16,
    width: u16,
    rows: u16,
}

/// 15ED8h：`rows` 列、每列 `width` byte 從 `seg:off` 連續讀出，各加 `add` 後寫到
/// `es:di`；每列 di 回到起點、es 加 14h。`mirror` 為真時是 15F49h：每列從右往左寫。
fn blit(g: &mut Game, p: &Picture, add: u8, es: u16, di: u16, mirror: bool) {
    let mut si = p.off;
    let mut es = es;
    let mut rows = p.rows;
    loop {
        let mut cx = p.width;
        let mut d = if mirror { di.wrapping_add(cx).wrapping_sub(1) } else { di };
        loop {
            let v = g.m.mem.r8(p.seg, si).wrapping_add(add);
            si = si.wrapping_add(1);
            g.m.mem.w8(es, d, v);
            d = if mirror { d.wrapping_sub(1) } else { d.wrapping_add(1) };
            cx = cx.wrapping_sub(1);
            if cx == 0 {
                break;
            }
        }
        es = es.wrapping_add(0x14);
        rows = rows.wrapping_sub(1);
        if rows == 0 {
            return;
        }
    }
}

/// 15F7Bh：從 `seg:off` 複製 `words` 個字組到色盤 ds:48h + `dst`。
fn copy_palette(g: &mut Game, seg: u16, off: u16, words: u16, dst: u16) {
    g.m.mem.movsw(sf_machine::DATA_SEG, ds::PALETTE.wrapping_add(dst), seg, off, words);
}

/// 16058h：P1 回合勝數多於 P2 時回傳 0，否則 1。
fn p1_lost(g: &Game) -> u16 {
    if g.ds16(ds::ROUND_WINS_P1) > g.ds16(ds::ROUND_WINS_P2) {
        0
    } else {
        1
    }
}

/// 肖像檔中第 `id` 張：每張 21F1h byte，前 60h byte 是 32 色色盤，點陣從 300h 起。
/// 原版以段值 `ds:10h + id × 21Fh`、位移 `id` 定位。
fn portrait(g: &Game, id: u16) -> (u16, u16) {
    let seg = g.ds16(ds::SEG_10).wrapping_add(id.wrapping_mul(0x21F));
    (seg, id)
}

/// 160AAh：畫結果報紙並等待；回傳 [`CHOICE`]。
pub fn show(g: &mut Game) -> Flow<u16> {
    g.sync(0x160AA)?;
    let rounds = g.ds16(battle::P2_ROUNDS);
    g.set_ds16(HEADLINE, g.ds8(HEADLINES.wrapping_add(rounds)) as u16);
    title::load_picture(g, 6)?;
    gfx::dac_black(g);
    gfx::copy_screen(g);
    let buf = g.ds16(ds::SEG_10);
    let p1 = g.ds16(ds::FIGHTER_P1);
    let p2 = g.ds16(ds::FIGHTER_P2);
    // 勝方用第 4 項、敗方用第 5 項。
    let file = p1_lost(g) + 4;
    files::load_file(g, file, buf)?;
    let (seg, off) = portrait(g, p1);
    let pic = Picture { seg, off: off.wrapping_add(0x300), width: 0x59, rows: 0x59 };
    blit(g, &pic, 0x30, VRAM_SEG, 0x2A92, false);
    copy_palette(g, seg, off, 0x30, 0x90);
    files::load_file(g, file ^ 1, buf)?;
    let (seg, off) = portrait(g, p2);
    let pic = Picture { seg, off: off.wrapping_add(0x300), width: 0x59, rows: 0x59 };
    blit(g, &pic, 0x50, VRAM_SEG, 0x2B56, true);
    copy_palette(g, seg, off, 0x30, 0xF0);
    // 國旗：每面 41h × 21h，第 f 面在段 ds:10h + f × 86h、位移 f × 3 + 2。
    files::load_file(g, 7, buf)?;
    for (id, di) in [(p1, 0xC09E), (p2, 0xC162)] {
        let f = g.ds8(FLAGS.wrapping_add(id)) as u16;
        let pic = Picture {
            seg: buf.wrapping_add(f.wrapping_mul(0x86)),
            off: f.wrapping_mul(3).wrapping_add(2),
            width: 0x41,
            rows: 0x21,
        };
        blit(g, &pic, 0x70, VRAM_SEG, di, false);
    }
    // 名字：檔頭是各角色的位移表，每項指向寬、高兩 byte 加點陣；以中心對齊。
    files::load_file(g, 8, buf)?;
    for (id, centre) in [(p1, 0xA7BFu16), (p2, 0xA883)] {
        let at = g.m.mem.r16(buf, id.wrapping_shl(1));
        let width = g.m.mem.r8(buf, at) as u16;
        let rows = g.m.mem.r8(buf, at.wrapping_add(1)) as u16;
        let pic = Picture { seg: buf, off: at.wrapping_add(2), width, rows };
        blit(g, &pic, 0x80, VRAM_SEG, centre.wrapping_sub(width >> 1), false);
    }
    // 標題：每張 41h × A9h，第 h 張在段 ds:10h + h × 2AEh、位移 h × 0Bh + 2。
    files::load_file(g, 0x0A, buf)?;
    let h = g.ds16(HEADLINE);
    let pic = Picture {
        seg: buf.wrapping_add(h.wrapping_mul(0x2AE)),
        off: h.wrapping_mul(0x0B).wrapping_add(2),
        width: 0x41,
        rows: 0xA9,
    };
    blit(g, &pic, 0, VRAM_SEG, 0x1340, false);
    audio::stop_music(g)?;
    files::load_music(g, 1)?;
    files::play_loaded_music(g)?;
    files::load_sample(g, 3, 0)?;
    boot::flush_keyboard(g)?;
    gfx::fade(g, 0)?;
    wait(g)?;
    g.set_ds16(CHOICE, 1);
    if g.ds16(ds::TOP_MODE) == 0 {
        files::load_file(g, 9, buf)?;
        if p1_lost(g) == 0 {
            // 16376h：打敗的對手從名單劃掉。
            let bit = if p2 >= 16 { 0 } else { 1u16 << p2 };
            g.set_ds16(ds::ROSTER, g.ds16(ds::ROSTER) & !bit);
            g.set_ds16(CHOICE, 0);
        } else {
            continue_menu(g, buf)?;
        }
    }
    let choice = g.ds16(CHOICE);
    mouse::hide_cursor(g);
    Ok(choice)
}

/// 1631Ah–16350h：最多 360 tick，每 tick 看一次鍵盤與滑鼠按鍵，有就提早結束。
/// INT 16h 讀鍵之後以 `jnz` 判斷，ZF 是讀鍵前 `cmp` 頭尾不相等的結果，所以一定離開。
fn wait(g: &mut Game) -> Flow<()> {
    let mut dx: u16 = 0x168;
    loop {
        gfx::wait_ticks(g, 1)?;
        g.sync(0x16323)?;
        let buf = g.read(0x16327, ReadKind::KeyBuffer)?;
        if buf[0] as u8 != buf[1] as u8 {
            g.read(0x16336, ReadKind::KeyRead)?;
            return Ok(());
        }
        let bx = g.read(0x16343, ReadKind::MouseState)?[0];
        g.set_ds16(ds::MOUSE_BUTTONS, bx);
        if bx != 0 {
            return Ok(());
        }
        dx = dx.wrapping_sub(1);
        if dx == 0 {
            return Ok(());
        }
    }
}

/// 16399h–164C2h：再戰／放棄。選項框閃爍色 F1h，左右鍵切換，Enter 或滑鼠左鍵選定。
/// 選定時總分先加 1（只加低字），再扣 12000；不夠扣時總分改成加 1 後的低字除以 100 的餘數。
fn continue_menu(g: &mut Game, buf: u16) -> Flow<()> {
    let panel = Picture { seg: buf, off: 2, width: 0x81, rows: 0x39 };
    blit(g, &panel, 0, VRAM_SEG, 0xA7E0, false);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    g.set_ds16(CHOICE, 0);
    draw_box(g, 0, 0xF1);
    'retrace: loop {
        g.sync(0x163DC)?;
        let si = (g.ds16(ds::MENU_BLINK_STEP) & 0xFFFE) << 1;
        g.out8(0x3C8, 0xF1);
        for i in 0..3 {
            let v = g.ds8(ds::MENU_BLINK_COLOURS.wrapping_add(si).wrapping_add(i));
            g.out8(0x3C9, v);
        }
        let step = g.ds16(ds::MENU_BLINK_STEP).wrapping_add(1);
        g.set_ds16(ds::MENU_BLINK_STEP, if step >= 0x10 { 0 } else { step });
        loop {
            // 1641Ah
            let kb = g.read(0x1641E, ReadKind::KeyBuffer)?;
            if kb[0] as u8 != kb[1] as u8 {
                let key = g.read(0x1642D, ReadKind::KeyRead)?[0];
                if key as u8 == 0x0D {
                    break 'retrace;
                }
                if key == 0x4B00 || key == 0x4D00 {
                    g.set_ds16(CHOICE, g.ds16(CHOICE) ^ 1);
                    mouse::hide_cursor(g);
                    let c = g.ds16(CHOICE);
                    draw_box(g, c ^ 1, 0xF0);
                    draw_box(g, c, 0xF1);
                    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
                    continue 'retrace;
                }
                // 其他鍵：不等回掃，直接再看下一鍵。
                continue;
            }
            let r = g.read(0x16439, ReadKind::MouseState)?;
            let (bx, cx, dx) = (r[0], r[1], r[2]);
            if bx != g.ds16(ds::MOUSE_BUTTONS) {
                g.set_ds16(ds::MOUSE_BUTTONS, bx);
                if bx & 7 != 0 {
                    if hover(g, bx, cx, dx)? < 2 {
                        break 'retrace;
                    }
                    gfx::wait_ticks(g, 2)?;
                    continue 'retrace;
                }
            }
            hover(g, bx, cx, dx)?;
            gfx::wait_ticks(g, 2)?;
            continue 'retrace;
        }
    }
    // 1649Ah
    let lo = g.ds16(score::SCORE).wrapping_add(1);
    g.set_ds16(score::SCORE, lo);
    let rem = lo % 100;
    let total = g.ds16(score::SCORE) as u32 | (g.ds16(score::SCORE + 2) as u32) << 16;
    match total.checked_sub(0x2EE0) {
        Some(v) => {
            g.set_ds16(score::SCORE, v as u16);
            g.set_ds16(score::SCORE + 2, (v >> 16) as u16);
        }
        None => {
            g.set_ds16(score::SCORE, rem);
            g.set_ds16(score::SCORE + 2, 0);
        }
    }
    audio::play_effect(g, 1);
    Ok(())
}

fn box_field(g: &Game, si: u16, field: u16) -> u16 {
    g.ds16(BOXES.wrapping_add(si).wrapping_add(field))
}

/// 15F98h：以色號 `colour` 畫第 `index` 個選項框。上緣左到右 x1 − x0 點，右緣往下
/// y1 − y0 點，下緣右到左，左緣往上；`loop` 的次數為 0 時是 65536 次。
fn draw_box(g: &mut Game, index: u16, colour: u8) {
    let si = index << 3;
    let (x0, y0) = (box_field(g, si, 0), box_field(g, si, 2));
    let (x1, y1) = (box_field(g, si, 4), box_field(g, si, 6));
    let mut di = y0.wrapping_mul(0x140).wrapping_add(x0);
    let w = x1.wrapping_sub(x0);
    let h = y1.wrapping_sub(y0);
    di = g.m.mem.stosb(VRAM_SEG, di, colour, w);
    for _ in 0..loop_count(h) {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_add(1).wrapping_add(0x13F);
    }
    for _ in 0..w {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_sub(1);
    }
    for _ in 0..loop_count(h) {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_sub(1).wrapping_sub(0x13F);
    }
}

fn loop_count(cx: u16) -> u32 {
    if cx == 0 {
        0x10000
    } else {
        cx as u32
    }
}

/// 15FE8h：游標（橫座標除以 2）落在哪個選項框。落在新的框時改選、重畫兩框並重畫游標。
/// 回傳框號；都不在時回傳 2。游標不在畫面上（ds:648h 非 0）時不判斷，原樣回傳 `bx`。
fn hover(g: &mut Game, bx: u16, cx: u16, dx: u16) -> Flow<u16> {
    if g.ds16(ds::CURSOR_HIDDEN) != 0 {
        return Ok(bx);
    }
    let x = cx >> 1;
    for i in 0..2u16 {
        let si = i << 3;
        let inside = box_field(g, si, 0) <= x
            && box_field(g, si, 2) <= dx
            && box_field(g, si, 4) > x
            && box_field(g, si, 6) > dx;
        if !inside {
            continue;
        }
        if i == g.ds16(CHOICE) {
            return Ok(i);
        }
        g.set_ds16(CHOICE, i);
        mouse::hide_cursor(g);
        draw_box(g, i ^ 1, 0xF0);
        draw_box(g, i, 0xF1);
        g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
        mouse::draw_cursor(g)?;
        return Ok(i);
    }
    Ok(2)
}

/// 1070Ah：單打是否結束。電腦難度 ds:1232h 為 0 時看名單低 8 位元，否則看低 11 位元；
/// 全部劃掉就呼叫 174FEh（結局）並回傳 FFFFh，否則回傳 160AAh 的選擇。
pub fn single_finished(g: &mut Game, choice: u16) -> Flow<u16> {
    let roster = g.ds16(ds::ROSTER);
    let mask = if g.ds16(crate::load::AI_LEVEL) == 0 { 0x00FF } else { 0x07FF };
    if roster & mask != 0 {
        return Ok(choice);
    }
    g.sync(0x174FE)?;
    Err(sf_machine::Halt::Unported(0x174FE))
}
