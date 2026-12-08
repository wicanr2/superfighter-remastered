//! 標題選單第 2 項：操作設定（10D42h）。
//!
//! 畫面是 3 列 × 4 欄的 12 格（ds:1246h 的框表）。第 0 列選第一人的控制方式
//! （ds:1230h），第 1 列選第二人（ds:1231h），值是欄號：0、1 為搖桿 A、B，2、3 為兩組
//! 鍵盤〔強推論：選 0、1 時進入搖桿校準，失敗退回 2、3〕。第 2 列前三格選電腦難度
//! （ds:1232h），第 2 列第 3 格（0Bh）是離開。目前選項框是 ds:1244h。
//!
//! 搖桿以遊戲埠 201h 讀取，讀值由宿主提供（[`ReadKind::GamePort`]）。dosgolem 沒有搖桿，
//! 讀到 FFh：偵測失敗，校準要按 Esc 才離開。

use crate::{audio, ds, gfx, mouse, title, Game};
use sf_machine::{Flow, ReadKind};

/// ds:28h：1026Ch 的搖桿偵測結果，FFFFh 為有。
pub const JOYSTICK_PRESENT: u16 = 0x0028;
/// ds:1232h：電腦難度（[`crate::load::AI_LEVEL`]），第 2 列的欄號。
pub const AI_LEVEL: u16 = crate::load::AI_LEVEL;
/// ds:1234h–123Ah：搖桿 A 兩軸的校準值（1084Ch）。
pub const JOYSTICK_A: u16 = 0x1234;
/// ds:123Ch–1242h：搖桿 B 兩軸的校準值（108F1h）。
pub const JOYSTICK_B: u16 = 0x123C;
/// ds:1244h：目前選項框（0–0Bh）。
pub const CURSOR: u16 = 0x1244;
/// ds:1246h：12 個選項框，每個 x0, y0, x1, y1 四個字組。
pub const BOXES: u16 = 0x1246;
/// ds:12A6h：校準提示文字的兩個色（色號 61h、62h）的 RGB。
pub const PROMPT_COLOURS: u16 = 0x12A6;
/// 離開項的框號。
const EXIT_BOX: u16 = 0x0B;
const GAME_PORT: u16 = 0x201;

/// 10D42h：操作設定。
pub fn config(g: &mut Game) -> Flow<()> {
    g.sync(0x10D42)?;
    detect_joystick(g)?;
    g.set_ds16(CURSOR, 0);
    title::load_picture(g, 2)?;
    gfx::dac_black(g);
    mark(g, 0x20);
    gfx::copy_screen(g);
    // 色號 255 設為白（ds:48h + 2FDh）。
    for i in 0..3 {
        g.set_ds8(ds::PALETTE + 0x2FD + i, 0x3F);
    }
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    gfx::fade(g, 0)?;
    menu(g)?;
    gfx::fade(g, 1)?;
    mouse::hide_cursor(g);
    Ok(())
}

/// 1026Ch：觸發 201h 的單穩態計時，之後每 tick 看一次低 4 位元（四軸），最多 10 次。
/// 全部歸零時 ds:28h = FFFFh。計數用 ds:1Ah。
fn detect_joystick(g: &mut Game) -> Flow<()> {
    g.set_ds16(JOYSTICK_PRESENT, 0);
    g.set_ds16(ds::FRAME_COUNTER, 0);
    g.out8(GAME_PORT, 0x0F);
    loop {
        gfx::wait_ticks(g, 1)?;
        let n = g.ds16(ds::FRAME_COUNTER).wrapping_add(1);
        g.set_ds16(ds::FRAME_COUNTER, n);
        if n > 9 {
            return Ok(());
        }
        if g.read(0x10292, ReadKind::GamePort)?[0] as u8 & 0x0F == 0 {
            g.set_ds16(JOYSTICK_PRESENT, 0xFFFF);
            return Ok(());
        }
    }
}

/// 109C2h：畫面緩衝（ds:0Ch 段）上從 (x, y) 起 `width` × `rows` 的每一點加 `dl`。
/// `width` 為 0 時 `loop` 跑 65536 次，`rows` 為 0 時 256 列。
fn tint(g: &mut Game, x: u16, y: u16, width: u16, rows: u8, dl: u8) {
    let es = g.ds16(ds::SCREEN_BUF_SEG);
    let mut row = x.wrapping_add(y.wrapping_mul(0x140));
    let rows = if rows == 0 { 256 } else { rows as u32 };
    let width = if width == 0 { 0x10000 } else { width as u32 };
    for _ in 0..rows {
        let mut si = row;
        for _ in 0..width {
            let v = g.m.mem.r8(es, si).wrapping_add(dl);
            g.m.mem.w8(es, si, v);
            si = si.wrapping_add(1);
        }
        row = row.wrapping_add(0x140);
    }
}

/// 109F2h：第 `i` 框的範圍內加 `dl`：x 從 x0 − 1 起 x1 − x0 + 1 點，y 從 y0 + 1 起
/// y1 − y0 + 1 列（列數取 8 位元）。
fn tint_box(g: &mut Game, i: u16, dl: u8) {
    let b = BOXES.wrapping_add(i << 3);
    let x0 = g.ds16(b).wrapping_sub(1);
    let y0 = g.ds16(b.wrapping_add(2)).wrapping_add(1);
    let x1 = g.ds16(b.wrapping_add(4)).wrapping_sub(1);
    let y1 = g.ds16(b.wrapping_add(6)).wrapping_add(1);
    let rows = (y1.wrapping_sub(y0) as u8).wrapping_add(1);
    tint(g, x0, y0, x1.wrapping_sub(x0).wrapping_add(1), rows, dl);
}

/// 10A16h（`dl` = 20h，標出）與 10A3Eh（`dl` = E0h，取消）：目前三個設定值所在的框。
fn mark(g: &mut Game, dl: u8) {
    let p1 = g.ds8(ds::CONTROL_CONFIG) as u16;
    tint_box(g, p1, dl);
    let p2 = g.ds8(ds::CONTROL_CONFIG + 1) as u16;
    tint_box(g, p2.wrapping_add(4), dl);
    let level = g.ds16(AI_LEVEL);
    tint_box(g, level.wrapping_add(8), dl);
}

/// 10CEAh：以色號 33h 畫目前選項框。
fn draw_box(g: &mut Game) {
    let b = BOXES.wrapping_add(g.ds16(CURSOR) << 3);
    title::draw_frame(g, b);
}

/// 10A66h 的 10AC7h、10B1Fh 的 10BFAh 與 10C2Ah、10C89h 的 10CC9h 相同的序列：
/// 收起游標、整屏複製、畫選項框、允許游標重畫。
fn redraw(g: &mut Game) {
    mouse::hide_cursor(g);
    gfx::copy_screen(g);
    draw_box(g);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
}

/// 10A66h：選定目前的框。
///
/// 先取消舊標示，再依列寫入設定：第 0 列設第一人，若與第二人相同，第二人改為 3
/// （選的是 3 時改為 2）；第 1 列對稱（改為 2，選 2 時改為 3）；第 2 列設難度。
/// 不是這三列時直接返回，標示不重畫。重畫後，選到第 0、1 欄時進入搖桿校準；
/// 按 Esc 放棄時框號往後移（0 → 2、1 → 2、4 → 7、5 → 7），以 `jmp 10A66h` 重新選定。
fn select(g: &mut Game) -> Flow<()> {
    loop {
        mark(g, 0xE0);
        let cursor = g.ds16(CURSOR);
        // div bl：AL = 商（列）、AH = 餘（欄）。
        let row = (cursor / 4) as u8;
        let col = (cursor % 4) as u8;
        let p1 = ds::CONTROL_CONFIG;
        let p2 = ds::CONTROL_CONFIG + 1;
        match row {
            0 => {
                if g.ds8(p2) == col {
                    g.set_ds8(p2, if col == 3 { 2 } else { 3 });
                }
                g.set_ds8(p1, col);
            }
            1 => {
                if g.ds8(p1) == col {
                    g.set_ds8(p1, if col == 2 { 3 } else { 2 });
                }
                g.set_ds8(p2, col);
            }
            2 => g.set_ds16(AI_LEVEL, col as u16),
            _ => return Ok(()),
        }
        mark(g, 0x20);
        mouse::hide_cursor(g);
        gfx::copy_screen(g);
        draw_box(g);
        let calibrated = match g.ds16(CURSOR) & 0xFFFB {
            0 => calibrate_a(g)?,
            1 => calibrate_b(g)?,
            _ => true,
        };
        if calibrated {
            g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
            return Ok(());
        }
        let step = if g.ds16(CURSOR) & 0xFFFB == 0 { 2 } else { 1 };
        let c = g.ds16(CURSOR).wrapping_add(step);
        g.set_ds16(CURSOR, if c == 2 { c } else { c.wrapping_add(1) });
    }
}

/// 10996h：色號 61h、62h 設為 ds:12A6h 的 RGB，顯出校準提示。
fn show_prompt(g: &mut Game) {
    g.out8(0x3C8, 0x61);
    for i in 0..6 {
        let v = g.ds8(PROMPT_COLOURS + i);
        g.out8(0x3C9, v);
    }
}

/// 109AFh：色號 61h、62h 設回黑。
fn hide_prompt(g: &mut Game) {
    g.out8(0x3C8, 0x61);
    for _ in 0..6 {
        g.out8(0x3C9, 0);
    }
}

/// 等按鈕的迴圈：收起游標、顯出提示，每輪看 BIOS 鍵盤緩衝（Esc 放棄，其他鍵丟掉），
/// 再讀 201h，`buttons` 的位元有一個是 0（按下）就結束。回傳 false 表示按了 Esc。
fn wait_button(g: &mut Game, sites: [u32; 4], buttons: u8) -> Flow<bool> {
    g.set_ds16(ds::MOUSE_CURSOR_ON, 0);
    mouse::hide_cursor(g);
    show_prompt(g);
    loop {
        g.sync(sites[0])?;
        let buf = g.read(sites[1], ReadKind::KeyBuffer)?;
        if buf[0] as u8 != buf[1] as u8 {
            let key = g.read(sites[2], ReadKind::KeyRead)?[0];
            if key as u8 == 0x1B {
                hide_prompt(g);
                return Ok(false);
            }
        }
        if g.read(sites[3], ReadKind::GamePort)?[0] as u8 & buttons != buttons {
            return Ok(true);
        }
    }
}

/// 觸發 201h 後計數兩軸仍為 1 的讀取次數，各存到 `base + 2`、`base + 6`，
/// 再把一半存到 `base`、`base + 4`，計數加上一半（即 1.5 倍）。
fn measure(g: &mut Game, site: u32, base: u16, trigger: u8, bits: [u8; 2]) -> Flow<()> {
    g.set_ds16(base + 2, 0);
    g.set_ds16(base + 6, 0);
    g.out8(GAME_PORT, trigger);
    loop {
        let v = g.read(site, ReadKind::GamePort)?[0] as u8;
        for (k, bit) in bits.iter().enumerate() {
            if v & bit != 0 {
                let at = base + 2 + 4 * k as u16;
                g.set_ds16(at, g.ds16(at).wrapping_add(1));
            }
        }
        if v & (bits[0] | bits[1]) == 0 {
            break;
        }
    }
    for k in 0..2u16 {
        let count = g.ds16(base + 2 + 4 * k);
        g.set_ds16(base + 4 * k, count >> 1);
        g.set_ds16(base + 2 + 4 * k, count.wrapping_add(count >> 1));
    }
    Ok(())
}

/// 1084Ch：搖桿 A 校準。等按鈕 1、2（位元 4、5）其中一個按下；偵測到搖桿時再等
/// 四軸歸零；然後量 X、Y 軸（位元 0、1）。回傳 false 表示按 Esc 放棄（carry 設起）。
fn calibrate_a(g: &mut Game) -> Flow<bool> {
    if !wait_button(g, [0x1085A, 0x1085E, 0x1086D, 0x10882], 0x30)? {
        return Ok(false);
    }
    if g.ds16(JOYSTICK_PRESENT) != 0 {
        while g.read(0x10896, ReadKind::GamePort)?[0] as u8 & 0x0F != 0 {}
    }
    measure(g, 0x108AE, JOYSTICK_A, 3, [1, 2])?;
    hide_prompt(g);
    Ok(true)
}

/// 108F1h：搖桿 B 校準。等按鈕 3、4（位元 6、7）；兩人設定值相加（8 位元）小於 2 時
/// 再等四軸歸零；然後量位元 2、3 兩軸。
fn calibrate_b(g: &mut Game) -> Flow<bool> {
    if !wait_button(g, [0x108FF, 0x10903, 0x10912, 0x10927], 0xC0)? {
        return Ok(false);
    }
    let sum = g.ds8(ds::CONTROL_CONFIG).wrapping_add(g.ds8(ds::CONTROL_CONFIG + 1));
    if sum < 2 {
        while g.read(0x1093E, ReadKind::GamePort)?[0] as u8 & 0x0F != 0 {}
    }
    measure(g, 0x10956, JOYSTICK_B, 0x0C, [4, 8])?;
    hide_prompt(g);
    Ok(true)
}

/// 10C89h：游標落在哪一框（橫座標除以 2；左上含、右下不含）。落在非目前的框時
/// 改選並重畫，再畫游標。
///
/// 回傳原版返回時的 bx：游標不在畫面上（ds:648h 非零）時原樣傳回呼叫端的 bx；
/// 落在第 i 框時為 i；都不在時為 0Ch。
fn hit_test(g: &mut Game, bx: u16, cx: u16, dx: u16) -> Flow<u16> {
    if g.ds16(ds::CURSOR_HIDDEN) != 0 {
        return Ok(bx);
    }
    let x = cx >> 1;
    for i in 0..12u16 {
        let b = BOXES + i * 8;
        let inside = g.ds16(b) <= x
            && g.ds16(b + 2) <= dx
            && g.ds16(b + 4) > x
            && g.ds16(b + 6) > dx;
        if !inside {
            continue;
        }
        if i != g.ds16(CURSOR) {
            g.set_ds16(CURSOR, i);
            redraw(g);
            mouse::draw_cursor(g)?;
        }
        return Ok(i);
    }
    Ok(0x0C)
}

/// 10B1Fh：選單迴圈。
///
/// 每輪等垂直回掃、色號 33h 閃爍，再看 BIOS 鍵盤緩衝：Esc 離開；Enter 在離開框時
/// 離開，否則選定並直接回到迴圈開頭（不經滑鼠與等待）；方向鍵在列內、欄內循環。
/// 接著處理滑鼠：按鍵狀態有變而且有鍵按著時，依 10C89h 的結果離開（0Bh）、選定
/// （小於 0Bh）或略過；其他情形只跟隨游標。最後等兩次 BIOS tick。離開前播 1 號音效。
fn menu(g: &mut Game) -> Flow<()> {
    draw_box(g);
    'frame: loop {
        g.sync(0x10B2A)?;
        title::blink(g, 0x33);
        let buf = g.read(0x10B6C, ReadKind::KeyBuffer)?;
        if buf[0] as u8 != buf[1] as u8 {
            let key = g.read(0x10B7B, ReadKind::KeyRead)?[0];
            let cursor = g.ds16(CURSOR);
            match key {
                _ if key as u8 == 0x1B => break,
                _ if key as u8 == 0x0D => {
                    if cursor == EXIT_BOX {
                        break;
                    }
                    select(g)?;
                    continue 'frame;
                }
                0x4B00 => {
                    let c = if cursor & 3 == 0 { cursor | 3 } else { cursor.wrapping_sub(1) };
                    g.set_ds16(CURSOR, c);
                    redraw(g);
                }
                0x4D00 => {
                    let c = if cursor & 3 == 3 { cursor & 0xFFFC } else { cursor.wrapping_add(1) };
                    g.set_ds16(CURSOR, c);
                    redraw(g);
                }
                0x4800 => {
                    let c = if cursor >= 4 { cursor - 4 } else { cursor.wrapping_add(8) };
                    g.set_ds16(CURSOR, c);
                    redraw(g);
                }
                0x5000 => {
                    let c = if cursor >= 8 { cursor - 8 } else { cursor.wrapping_add(4) };
                    g.set_ds16(CURSOR, c);
                    redraw(g);
                }
                _ => {}
            }
        }
        // 10B84h
        let r = g.read(0x10B87, ReadKind::MouseState)?;
        let (bx, cx, dx) = (r[0], r[1], r[2]);
        let mut pressed = false;
        if bx != g.ds16(ds::MOUSE_BUTTONS) {
            g.set_ds16(ds::MOUSE_BUTTONS, bx);
            pressed = bx & 7 != 0;
        }
        if pressed {
            let hit = hit_test(g, bx, cx, dx)?;
            if hit == EXIT_BOX {
                break;
            }
            if hit < EXIT_BOX {
                select(g)?;
                mouse::draw_cursor(g)?;
            }
        } else {
            hit_test(g, bx, cx, dx)?;
        }
        // 10BB6h：等兩次 BIOS tick 改變。
        g.sync(0x10BC5)?;
        g.sync(0x10BD0)?;
    }
    audio::play_effect(g, 1);
    Ok(())
}
