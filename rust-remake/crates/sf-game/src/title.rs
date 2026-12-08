//! 片頭與標題。

use crate::{audio, ds, files, gfx, mouse, Game};
use sf_machine::{Flow, ReadKind, DATA_SEG, VRAM_SEG};

/// 讀檔名表第 `si` 項到 ds:0Eh，解碼到 ds:0Ch:0000，色盤寫 ds:48h。
/// 對應 10634h 內兩段相同的序列（10634h–1065Ah、10684h–106AAh）與 11440h–11466h。
pub(crate) fn load_picture(g: &mut Game, si: u16) -> Flow<()> {
    let load = g.ds16(ds::LOAD_BUF_SEG);
    files::load_file(g, si, load)?;
    let screen = g.ds16(ds::SCREEN_BUF_SEG);
    let len = g.ds16(ds::FILE_SIZE);
    // 100DEh 返回時 es = 遊戲資料段，di = 48h，所以色盤落在 ds:48h。
    gfx::decode_rle(g, load, 0, len, DATA_SEG, ds::PALETTE, screen, 0);
    Ok(())
}

/// 10634h：片頭圖淡入、等 6 tick，再載入標題圖並畫上標題字，進入標題選單。
pub fn title(g: &mut Game) -> Flow<()> {
    load_picture(g, 0)?;
    gfx::dac_black(g);
    g.m.vga.refresh_enabled = true;
    gfx::copy_screen(g);
    // 色號 255 設為白（ds:48h + 2FDh）。
    for i in 0..3 {
        g.set_ds8(ds::PALETTE + 0x2FD + i, 0x3F);
    }
    gfx::fade(g, 0)?;
    gfx::wait_ticks(g, 6)?;
    load_picture(g, 1)?;
    gfx::draw_title_overlay(g);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    title_menu(g)
}

/// `loop` 指令的次數：cx 為 0 時 65536 次。
fn loop_count(cx: u16) -> u32 {
    if cx == 0 {
        0x10000
    } else {
        cx as u32
    }
}

/// 10479h：以色號 33h 畫目前選項（ds:18h）的框，框座標取自 ds:800h + ds:18h × 8。
/// ds:18h 為 4 時讀到選項框表之後的 ds:820h，原版照樣畫，這裡也照樣算。
fn draw_menu_box(g: &mut Game) {
    draw_frame(g, ds::MENU_BOXES.wrapping_add(g.ds16(ds::TOP_MODE) << 3));
}

/// 10479h 與 10CEAh 共用的畫法：在 A000h 以色號 33h 畫 ds:`b` 的框（x0, y0, x1, y1 四個字組）。
///
/// 上緣自左向右寫 x1 − x0 + 1 點；右緣從上緣終點的下一點起往下寫 y1 − y0 − 1 點；
/// 再反向（std）寫下緣與左緣。
pub(crate) fn draw_frame(g: &mut Game, b: u16) {
    const COLOUR: u8 = 0x33;
    let x0 = g.ds16(b);
    let y0 = g.ds16(b.wrapping_add(2));
    let x1 = g.ds16(b.wrapping_add(4));
    let y1 = g.ds16(b.wrapping_add(6));
    let width = x1.wrapping_sub(x0).wrapping_add(1);
    let height = y1.wrapping_sub(y0).wrapping_sub(1);
    let mut di = y0.wrapping_mul(0x140).wrapping_add(x0);
    di = g.m.mem.stosb(VRAM_SEG, di, COLOUR, width);
    for _ in 0..loop_count(height) {
        g.m.mem.w8(VRAM_SEG, di, COLOUR);
        di = di.wrapping_add(1).wrapping_add(0x13F);
    }
    for _ in 0..width {
        g.m.mem.w8(VRAM_SEG, di, COLOUR);
        di = di.wrapping_sub(1);
    }
    for _ in 0..loop_count(height) {
        g.m.mem.w8(VRAM_SEG, di, COLOUR);
        di = di.wrapping_sub(1).wrapping_sub(0x13F);
    }
}

/// 選項改變後重畫：收起游標、重畫標題字（清掉舊框）、畫新框、允許游標重畫。
/// 對應 103D3h–103DEh、103FDh–10408h 與 10458h–10463h 三段相同的序列。
fn redraw_selection(g: &mut Game) {
    mouse::hide_cursor(g);
    gfx::draw_title_overlay(g);
    draw_menu_box(g);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
}

/// 色號 `colour` 依 ds:1Ch 閃爍：取 ds:820h 色表第 (ds:1Ch & ~1) × 2 byte 起的 RGB 寫進 DAC，
/// ds:1Ch 加 1，到 10h 歸零。標題選單（102D5h，色號 33h）與選角（1110Bh，色號 F1h）共用。
pub(crate) fn blink(g: &mut Game, colour: u8) {
    let step = g.ds16(ds::MENU_BLINK_STEP);
    let si = ds::MENU_BLINK_COLOURS.wrapping_add((step & 0xFFFE) << 1);
    g.out8(0x3C8, colour);
    for k in 0..3 {
        let v = g.ds8(si.wrapping_add(k));
        g.out8(0x3C9, v);
    }
    let step = step.wrapping_add(1);
    g.set_ds16(ds::MENU_BLINK_STEP, if step < 0x10 { step } else { 0 });
}

/// 102D5h–10357h：選項框色號 33h 閃爍，色號 7–14 輪轉一格。
fn animate_colours(g: &mut Game) {
    blink(g, 0x33);

    // 色盤 ds:48h 的色號 7 在 +15h。先存下色號 7，把 8–14 往前搬一格（ds:60h → ds:5Dh，
    // 15h byte），再把存下的色號 7 放到色號 14（+2Ah），然後把色號 7–14 寫進 DAC。
    let c7 = ds::PALETTE + 0x15;
    let saved = [g.ds8(c7), g.ds8(c7 + 1), g.ds8(c7 + 2)];
    g.m.mem.movsb(DATA_SEG, 0x5D, DATA_SEG, 0x60, 0x15);
    for (k, v) in saved.iter().enumerate() {
        g.set_ds8(ds::PALETTE + 0x2A + k as u16, *v);
    }
    g.out8(0x3C8, 7);
    for k in 0..0x18 {
        let v = g.ds8(c7 + k);
        g.out8(0x3C9, v);
    }
}

/// 10418h：游標落在哪個選項框內。`cx`、`dx` 是 INT 33h 的座標（橫座標除以 2 後比較），
/// 框為左上含、右下不含。落在非目前選項時改選並重畫，再重畫游標。
///
/// 回傳原版返回時的 bx：游標不在畫面上（ds:648h 非零）時原樣傳回呼叫端的 bx；
/// 落在第 i 框時為 i；都不在時為 4。
fn hover(g: &mut Game, bx: u16, cx: u16, dx: u16) -> Flow<u16> {
    if g.ds16(ds::CURSOR_HIDDEN) != 0 {
        return Ok(bx);
    }
    let x = cx >> 1;
    for i in 0..4u16 {
        let b = ds::MENU_BOXES + i * 8;
        let inside = g.ds16(b) <= x
            && g.ds16(b + 2) <= dx
            && g.ds16(b + 4) > x
            && g.ds16(b + 6) > dx;
        if !inside {
            continue;
        }
        if i != g.ds16(ds::TOP_MODE) {
            g.set_ds16(ds::TOP_MODE, i);
            redraw_selection(g);
            mouse::draw_cursor(g)?;
        }
        return Ok(i);
    }
    Ok(4)
}

/// 10375h–10397h：滑鼠。按鍵狀態有變而且有鍵按著時，以 10418h 的結果決定是否選定
/// （bx < 4）；其他情形只跟隨游標。回傳 true 表示選定。
fn mouse_step(g: &mut Game) -> Flow<bool> {
    let r = g.read(0x10378, ReadKind::MouseState)?;
    let (bx, cx, dx) = (r[0], r[1], r[2]);
    if bx != g.ds16(ds::MOUSE_BUTTONS) {
        g.set_ds16(ds::MOUSE_BUTTONS, bx);
        if bx & 7 != 0 {
            return Ok(hover(g, bx, cx, dx)? < 4);
        }
    }
    hover(g, bx, cx, dx)?;
    Ok(false)
}

/// 102CAh：標題選單。
///
/// 每輪等垂直回掃，閃爍與輪轉色盤，再看 BIOS 鍵盤緩衝：Enter 選定，左右鍵（4B00h、
/// 4D00h）在選項 0–3 間循環。接著處理滑鼠，等 2 tick，ds:1Ah 計數超過 A0h 時設
/// ds:18h = 4（展示）並離開。離開前播 1 號音效。選定的選項留在 ds:18h。
pub fn title_menu(g: &mut Game) -> Flow<()> {
    g.sync(0x102CA)?;
    draw_menu_box(g);
    loop {
        g.sync(0x102D5)?;
        animate_colours(g);
        // 10359h：頭尾不同才以 INT 16h 讀一鍵。
        let buf = g.read(0x1035D, ReadKind::KeyBuffer)?;
        if buf[0] as u8 != buf[1] as u8 {
            let key = g.read(0x1036C, ReadKind::KeyRead)?[0];
            if key as u8 == 0x0D {
                break;
            }
            let mode = g.ds16(ds::TOP_MODE);
            if key == 0x4B00 {
                let base = if mode == 0 { 4 } else { mode };
                g.set_ds16(ds::TOP_MODE, base.wrapping_sub(1));
                redraw_selection(g);
            } else if key == 0x4D00 {
                let base = if mode >= 3 { 0xFFFF } else { mode };
                g.set_ds16(ds::TOP_MODE, base.wrapping_add(1));
                redraw_selection(g);
            }
        }
        if mouse_step(g)? {
            break;
        }
        gfx::wait_ticks(g, 2)?;
        let n = g.ds16(ds::FRAME_COUNTER).wrapping_add(1);
        g.set_ds16(ds::FRAME_COUNTER, n);
        if n > 0xA0 {
            g.set_ds16(ds::TOP_MODE, 4);
            break;
        }
    }
    audio::play_effect(g, 1);
    Ok(())
}
