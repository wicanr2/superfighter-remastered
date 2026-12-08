//! 單打結束時的排行榜（17538h）。
//!
//! 排行榜存在 FIGHT.CFG 位移 40h 起的 10 筆紀錄，每筆 12 byte 名字加 32 位元分數，由高到低
//! 排列。總分不低於某一筆時插在它前面，先以 SFSIGN.RSC 的祝賀畫面逐字打出 ds:43E7h 的文字，
//! 再讓玩家以鍵盤或畫面上的按鍵輸入名字，寫回 FIGHT.CFG。最後顯示排行榜，等 30 秒或按鍵。
//!
//! 字型、游標閃爍與覆蓋模式等狀態放在程式段（cs:17534h 起），屬於對拍的程式比較域，
//! 所以照原位址寫入記憶體。

use crate::{audio, ds, gfx, mouse, Game};
use sf_machine::{Flow, Halt, ReadKind, DATA_SEG, LOAD_SEG, VRAM_SEG};

/// 資源檔名 "SFSIGN.RSC"（ds:4386h）。〔已證實〕
const RESOURCE_NAME: u16 = 0x4386;
/// 設定檔名 "FIGHT.CFG"（ds:439Ch）。〔已證實〕
const CONFIG_NAME: u16 = 0x439C;
/// 資源檔開不了時印的訊息，以 '$' 結尾（ds:43A6h）。〔已證實〕
const MSG_OPEN_FAILURE: u16 = 0x43A6;
/// 進榜時逐字打出的祝賀文字，以 0 結尾，0Dh 換行（ds:43E7h）。〔已證實〕
const CONGRATULATION: u16 = 0x43E7;
/// 按鍵音 PCM 所在段（ds:4380h），資源檔第 4 段。〔已證實（用法）〕
const CLICK_SEG: u16 = 0x4380;
/// 文字游標橫座標（ds:4382h），從 40h 起每字加 9。〔已證實〕
const CURSOR_X: u16 = 0x4382;
/// 文字游標縱座標（ds:4384h），從 18h 起每行加 0Ch。〔已證實〕
const CURSOR_Y: u16 = 0x4384;
/// 畫面按鍵 2Bh 個框（ds:4457h），每項 x0、y0、x1、y1，含兩端。〔已證實〕
const KEY_BOXES: u16 = 0x4457;
/// 畫面按鍵對應的字元，以 0 結尾（ds:45AFh）。08h 為倒退，0Dh 為輸入。〔已證實〕
const KEY_CHARS: u16 = 0x45AF;
/// 畫面按鍵框數。
const KEY_COUNT: u16 = 0x2B;
/// 畫面按鍵「倒退」與兩個「輸入」的框號。
const KEY_BACKSPACE: u16 = 0x0B;
const KEY_ENTER: [u16; 2] = [0x16, 0x21];

/// 排行榜在設定檔影像中的起點與筆數；每筆 10h byte。
const TABLE: u16 = 0x40;
const ENTRIES: u16 = 10;
const ENTRY_SIZE: u16 = 0x10;
const NAME_LEN: u16 = 12;
/// 設定檔影像總長（含排行榜）。
const CONFIG_LEN: u16 = 0xE0;

/// cs:17534h／17536h：字型的位移與段，資源檔第 2 段，每字 0Fh byte、取前 12 列。
const FONT_OFF: u16 = 0x7534;
const FONT_SEG: u16 = 0x7536;
/// cs:178CFh：文字游標閃爍狀態，每次輪詢沒有輸入時切換。
const CURSOR_BLINK: u16 = 0x78CF;
/// cs:17A8Ah：0 時字元的空白點塗 0Ah，非 0 時保留底圖。
const TRANSPARENT: u16 = 0x7A8A;
/// cs:17B4Fh：畫面按鍵框的高 4 位元色。
const HIGHLIGHT: u16 = 0x7B4F;

/// 文字游標字元與空白。
const GLYPH_CURSOR: u8 = 0x16;
const GLYPH_SPACE: u8 = 0x20;
/// 文字與空白背景的色號。
const COLOUR_TEXT: u8 = 0x1A;
const COLOUR_BACKGROUND: u8 = 0x0A;

/// 17538h（far）：以總分 `score` 顯示排行榜，進榜時輸入名字並寫回設定檔。
pub fn show(g: &mut Game, score: u32) -> Flow<()> {
    g.sync(0x17538)?;
    g.set_ds16(ds::MOUSE_BUTTONS, 0);
    let buf = g.ds16(ds::SEG_10);
    g.m.mem.w16(LOAD_SEG, FONT_SEG, buf.wrapping_add(0x14));
    g.m.mem.w16(LOAD_SEG, FONT_OFF, 0);
    let entry_picture = buf.wrapping_add(0xA0);
    let table_picture = buf.wrapping_add(0x488);
    g.set_ds16(CLICK_SEG, buf.wrapping_add(0x870));
    // 17582h：資源檔依序是音樂、字型、祝賀畫面、按鍵音、排行榜畫面。
    let name = g.ds_asciiz(RESOURCE_NAME);
    let h = match g.m.dos.open(&name, 0) {
        Ok(h) => h,
        Err(_) => {
            // 17BD9h：回文字模式、印訊息、結束。
            g.m.vga.set_mode(3);
            return Err(Halt::Exit(g.ds_dollar(MSG_OPEN_FAILURE)));
        }
    };
    let font = (g.m.mem.r16(LOAD_SEG, FONT_SEG), g.m.mem.r16(LOAD_SEG, FONT_OFF));
    for (count, seg, off) in [
        (0x2488, g.ds16(ds::DATA_BUF_SEG), 0),
        (0x0780, font.0, font.1),
        (0x392F, entry_picture, 0),
        (0x0102, g.ds16(CLICK_SEG), 0),
        (0x3A58, table_picture, 0),
    ] {
        read_into(g, h, count, seg, off);
    }
    let _ = g.m.dos.close(h);
    // 175F4h：設定檔讀不到時排行榜全為 0。
    g.m.mem.stosb(buf, 0, 0, CONFIG_LEN);
    let name = g.ds_asciiz(CONFIG_NAME);
    if let Ok(h) = g.m.dos.open(&name, 0) {
        read_into(g, h, CONFIG_LEN, buf, 0);
        let _ = g.m.dos.close(h);
    }
    let rank = rank_of(g, buf, score);
    gfx::fade(g, 1)?;
    mouse::hide_cursor(g);
    clear_screen(g, 0);
    let music = g.ds16(ds::DATA_BUF_SEG);
    audio::play_music(g, music, 0)?;
    if rank < ENTRIES {
        enter_name(g, buf, rank, score, entry_picture)?;
    }
    show_table(g, buf, table_picture)?;
    Ok(())
}

/// DOS 讀檔到 `seg:off`。原版不檢查錯誤。
fn read_into(g: &mut Game, h: u16, count: u16, seg: u16, off: u16) {
    let data = g.m.dos.read(h, count).unwrap_or_default();
    let at = sf_machine::linear(seg, off);
    g.m.mem.slice_mut(at, data.len()).copy_from_slice(&data);
}

/// 17625h：第一筆分數不高於 `score` 的名次；都比較高時為 10。
fn rank_of(g: &Game, buf: u16, score: u32) -> u16 {
    for k in 0..ENTRIES {
        let at = TABLE + k * ENTRY_SIZE + NAME_LEN;
        let v = g.m.mem.r16(buf, at) as u32 | (g.m.mem.r16(buf, at + 2) as u32) << 16;
        if v <= score {
            return k;
        }
    }
    ENTRIES
}

/// 17675h–177C1h：插入新紀錄、打出祝賀文字、輸入名字、寫回設定檔。
fn enter_name(g: &mut Game, buf: u16, rank: u16, score: u32, picture: u16) -> Flow<()> {
    let entry = rank * ENTRY_SIZE + TABLE;
    // 1768Ah：std; rep movsb 由 CFh 往 DFh 搬，後面各筆下移一格，最後一筆丟棄。
    let count = ENTRY_SIZE * (ENTRIES - 1 - rank);
    for i in 0..count {
        let v = g.m.mem.r8(buf, 0xCF - i);
        g.m.mem.w8(buf, 0xDF - i, v);
    }
    g.m.mem.stosb(buf, entry, 0, NAME_LEN);
    g.m.mem.w16(buf, entry + NAME_LEN, score as u16);
    g.m.mem.w16(buf, entry + NAME_LEN + 2, (score >> 16) as u16);
    gfx::decode_rle(g, picture, 0, 0x392F, DATA_SEG, ds::PALETTE, VRAM_SEG, 0);
    // 17B49h：INT 10h AX=1001h 設邊框色（BH = 0Eh）。
    g.m.vga.overscan = 0x0E;
    gfx::dac_black(g);
    // 色 0 為黑、色 FFh 為白。
    for i in 0..3 {
        g.set_ds8(ds::PALETTE + i, 0);
        g.set_ds8(ds::PALETTE + 0x2FD + i, 0x3F);
    }
    gfx::fade(g, 0)?;
    drain(g)?;
    g.m.mem.w8(LOAD_SEG, TRANSPARENT, 0);
    g.set_ds16(CURSOR_X, 0x40);
    g.set_ds16(CURSOR_Y, 0x18);
    let mut si = CONGRATULATION;
    loop {
        let c = g.ds8(si);
        si = si.wrapping_add(1);
        if c == 0 {
            break;
        }
        type_key(g, c as u16)?;
    }
    drain(g)?;
    // 17734h：var_10 為已存的字數（上限 12），var_18 為畫面上的字數。
    let mut di = entry;
    let mut stored: i16 = 0;
    let mut shown: i16 = 0;
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    loop {
        g.sync(0x1774B)?;
        let key = poll(g)?;
        let ax = type_key(g, key)?;
        match ax {
            0 => {}
            0x0D => {
                if (stored as u16) < NAME_LEN {
                    g.m.mem.w8(buf, di, 0);
                }
                break;
            }
            0x08 => {
                if stored == 0 {
                    continue;
                }
                if shown <= stored {
                    stored -= 1;
                    di = di.wrapping_sub(1);
                }
                shown -= 1;
            }
            _ => {
                shown += 1;
                if stored >= NAME_LEN as i16 {
                    continue;
                }
                g.m.mem.w8(buf, di, ax as u8);
                di = di.wrapping_add(1);
                stored += 1;
            }
        }
    }
    // 17792h：以 3D01h 開檔寫回。原版不檢查開檔結果，1779Ah 直接把 AX 存成 handle：失敗時
    // 錯誤碼 2–4 會是 DOS 標準裝置（stderr、aux、prn）的 handle，224 byte 設定送到裝置上。
    // FIGHT.CFG 開機時已讀過，寫入層總是可寫，只有執行中檔案消失才走到這裡；這條路徑不翻譯。
    let name = g.ds_asciiz(CONFIG_NAME);
    let h = g.m.dos.open(&name, 1).map_err(|_| Halt::Unported(0x1779A))?;
    let data = g.m.mem.slice(sf_machine::linear(buf, 0), CONFIG_LEN as usize).to_vec();
    let _ = g.m.dos.write(h, &data);
    let _ = g.m.dos.close(h);
    gfx::fade(g, 1)?;
    mouse::hide_cursor(g);
    // 177C1h：AL 是淡出最後送進 DAC 的值（全黑為 0）；游標在畫面上時 hide_cursor 令 AX = A000h，
    // AL 也是 0。
    clear_screen(g, 0);
    Ok(())
}

/// 177C4h–178BEh：畫排行榜，等 30 秒或按鍵、按滑鼠。
fn show_table(g: &mut Game, buf: u16, picture: u16) -> Flow<()> {
    gfx::decode_rle(g, picture, 0, 0x3A58, DATA_SEG, ds::PALETTE, VRAM_SEG, 0);
    g.m.mem.w8(LOAD_SEG, TRANSPARENT, 1);
    let mut si = TABLE;
    let mut y: u16 = 0x22;
    for _ in 0..ENTRIES {
        let mut x: u16 = 0x3A;
        for i in 0..NAME_LEN {
            let mut c = g.m.mem.r8(buf, si + i);
            if c == 0 || c >= 0x80 {
                break;
            }
            if (b'a'..=b'z').contains(&c) {
                c = c.wrapping_add(0xE0);
            }
            draw_char(g, c, 7, x, y);
            x = x.wrapping_add(9);
        }
        // 17BF1h：ltoa(分數, 10)，只畫數字。
        let v = g.m.mem.r16(buf, si + NAME_LEN) as u32 | (g.m.mem.r16(buf, si + NAME_LEN + 2) as u32) << 16;
        let mut x: u16 = 0xB8;
        for c in v.to_string().bytes().take(10) {
            draw_char(g, c, 6, x, y);
            x = x.wrapping_add(9);
        }
        y = y.wrapping_add(0x0E);
        si += ENTRY_SIZE;
    }
    // 17B49h：邊框色還原為 0。
    g.m.vga.overscan = 0;
    gfx::dac_black(g);
    gfx::fade(g, 0)?;
    mouse::draw_cursor(g)?;
    g.set_ds16(ds::CURSOR_HIDDEN, 1);
    drain(g)?;
    g.sync(0x178AF)?;
    wait(g, 0x1E, 0)?;
    Ok(())
}

/// 17BC5h：整個 A000h 填 `colour`。
fn clear_screen(g: &mut Game, colour: u8) {
    g.m.mem.stosb(VRAM_SEG, 0, colour, 0xFA00);
}

/// 17A8Bh：在 (`x`, `y`) 以 `colour` 畫字元 `c`，8 點 × 12 列。
fn draw_char(g: &mut Game, c: u8, colour: u8, x: u16, y: u16) {
    let font_seg = g.m.mem.r16(LOAD_SEG, FONT_SEG);
    let mut si = g.m.mem.r16(LOAD_SEG, FONT_OFF).wrapping_add(c as u16 * 0x0F);
    let mut di = y.wrapping_mul(0x140).wrapping_add(x);
    let opaque = g.m.mem.r8(LOAD_SEG, TRANSPARENT) == 0;
    for _ in 0..12 {
        let bits = g.m.mem.r8(font_seg, si);
        si = si.wrapping_add(1);
        let mut mask: u8 = 0x80;
        while mask != 0 {
            if bits & mask != 0 {
                g.m.mem.w8(VRAM_SEG, di, colour);
            } else if opaque {
                g.m.mem.w8(VRAM_SEG, di, COLOUR_BACKGROUND);
            }
            di = di.wrapping_add(1);
            mask >>= 1;
        }
        di = di.wrapping_add(0x138);
    }
}

fn key_box(g: &Game, index: u16, field: u16) -> u16 {
    g.ds16(KEY_BOXES.wrapping_add(index << 3).wrapping_add(field))
}

/// 17B50h：把第 `index` 個畫面按鍵框內各點的高 4 位元設為 `level`。
fn highlight(g: &mut Game, level: u8, index: u16) {
    let high = level << 4;
    g.m.mem.w8(LOAD_SEG, HIGHLIGHT, high);
    let (x0, y0) = (key_box(g, index, 0), key_box(g, index, 2));
    let (x1, y1) = (key_box(g, index, 4), key_box(g, index, 6));
    let mut row = y0.wrapping_mul(0x140).wrapping_add(x0);
    for _ in 0..y1.wrapping_sub(y0).wrapping_add(1) {
        let mut di = row;
        let mut x = x0;
        loop {
            let v = g.m.mem.r8(VRAM_SEG, di) & 0x0F | high;
            g.m.mem.w8(VRAM_SEG, di, v);
            di = di.wrapping_add(1);
            x = x.wrapping_add(1);
            if (x as i16) > (x1 as i16) {
                break;
            }
        }
        row = row.wrapping_add(0x140);
    }
}

/// 17BA0h：播放按鍵音，等 5/100 秒（期間的按鍵會被取走）。
fn click(g: &mut Game) -> Flow<()> {
    let seg = g.ds16(CLICK_SEG);
    audio::play_buffer(g, seg, 0, 2, 1);
    wait(g, 0, 5)?;
    Ok(())
}

/// 178D0h：處理一個輸入並更新畫面。回傳處理後的字元；沒有輸入、游標到底或不是畫面按鍵的
/// 字元時回傳 0。
fn type_key(g: &mut Game, ax: u16) -> Flow<u16> {
    let (x, y) = (g.ds16(CURSOR_X), g.ds16(CURSOR_Y));
    match ax {
        0 => {
            let blink = g.m.mem.r8(LOAD_SEG, CURSOR_BLINK) ^ 1;
            g.m.mem.w8(LOAD_SEG, CURSOR_BLINK, blink);
            let c = if blink == 0 { GLYPH_SPACE } else { GLYPH_CURSOR };
            draw_char(g, c, COLOUR_TEXT, x, y);
            Ok(0)
        }
        0x0D => {
            for k in KEY_ENTER {
                highlight(g, 2, k);
            }
            click(g)?;
            draw_char(g, GLYPH_SPACE, COLOUR_BACKGROUND, g.ds16(CURSOR_X), g.ds16(CURSOR_Y));
            g.set_ds16(CURSOR_X, 0x40);
            let mut y = g.ds16(CURSOR_Y).wrapping_add(0x0C);
            g.set_ds16(CURSOR_Y, y);
            if (y as i16) >= 0x48 {
                scroll(g)?;
                y = y.wrapping_sub(0x0C);
                g.set_ds16(CURSOR_Y, y);
            }
            draw_char(g, GLYPH_CURSOR, COLOUR_TEXT, 0x40, y);
            for k in KEY_ENTER {
                highlight(g, 1, k);
            }
            Ok(0x0D)
        }
        0x08 => {
            highlight(g, 2, KEY_BACKSPACE);
            click(g)?;
            highlight(g, 1, KEY_BACKSPACE);
            let (x, y) = (g.ds16(CURSOR_X), g.ds16(CURSOR_Y));
            if (x as i16) <= 0x40 {
                return Ok(0);
            }
            draw_char(g, GLYPH_SPACE, COLOUR_BACKGROUND, x, y);
            let x = x.wrapping_sub(9);
            g.set_ds16(CURSOR_X, x);
            draw_char(g, GLYPH_CURSOR, COLOUR_TEXT, x, y);
            Ok(0x08)
        }
        _ => {
            if (x as i16) >= 0xFD {
                return Ok(0);
            }
            let ax = if (0x61..=0x7A).contains(&ax) { ax - 0x20 } else { ax };
            let c = ax as u8;
            let mut index = 0u16;
            loop {
                let k = g.ds8(KEY_CHARS.wrapping_add(index));
                if k == 0 {
                    return Ok(0);
                }
                if k == c {
                    break;
                }
                index += 1;
            }
            highlight(g, 2, index);
            draw_char(g, c, COLOUR_TEXT, x, y);
            let x = x.wrapping_add(9);
            g.set_ds16(CURSOR_X, x);
            draw_char(g, GLYPH_CURSOR, COLOUR_TEXT, x, y);
            click(g)?;
            highlight(g, 1, index);
            Ok(ax)
        }
    }
}

/// 17AE8h：文字區上捲一行（第 36–71 列搬到第 24–59 列，第 60–71 列塗背景色），寬 0BDh。
fn scroll(g: &mut Game) -> Flow<()> {
    mouse::hide_cursor(g);
    let (mut di, mut si) = (0x1E40u16, 0x2D40u16);
    for _ in 0..0x24 {
        g.m.mem.movsb(VRAM_SEG, di, VRAM_SEG, si, 0xBD);
        di = di.wrapping_add(0x140);
        si = si.wrapping_add(0x140);
    }
    for _ in 0..0x0C {
        g.m.mem.stosb(VRAM_SEG, di, COLOUR_BACKGROUND, 0xBD);
        di = di.wrapping_add(0x140);
    }
    mouse::draw_cursor(g)?;
    g.set_ds16(ds::CURSOR_HIDDEN, 1);
    Ok(())
}

/// 17A0Fh：BIOS 鍵盤緩衝有鍵時取出。延伸鍵（AL = 0）回傳整個 AX，其餘只回傳 ASCII。
fn get_key(g: &mut Game) -> Flow<u16> {
    let kb = g.read(0x17A11, ReadKind::KeyBuffer)?;
    if kb[0] as u8 == kb[1] as u8 {
        return Ok(0);
    }
    let ax = g.read(0x17A1A, ReadKind::KeyRead)?[0];
    Ok(if ax & 0xFF == 0 { ax } else { ax & 0xFF })
}

/// 17A23h：先看鍵盤；沒有鍵且有滑鼠時，按鍵狀態改變為按下就回傳游標所在畫面按鍵的字元。
fn poll(g: &mut Game) -> Flow<u16> {
    let key = get_key(g)?;
    if key != 0 {
        return Ok(key);
    }
    if g.ds16(ds::MOUSE_PRESENT) == 0 {
        return Ok(0);
    }
    let r = g.read(0x17A36, ReadKind::MouseState)?;
    let (bx, cx, dx) = (r[0], r[1], r[2]);
    if bx == g.ds16(ds::MOUSE_BUTTONS) {
        return Ok(0);
    }
    g.set_ds16(ds::MOUSE_BUTTONS, bx);
    if bx == 0 {
        return Ok(0);
    }
    let x = cx >> 1;
    for i in 0..KEY_COUNT {
        if x >= key_box(g, i, 0) && dx >= key_box(g, i, 2) && x <= key_box(g, i, 4) && dx <= key_box(g, i, 6) {
            return Ok(g.ds8(KEY_CHARS.wrapping_add(i)) as u16);
        }
    }
    Ok(0)
}

/// 178C6h：把鍵盤與滑鼠的輸入取到沒有為止。
fn drain(g: &mut Game) -> Flow<()> {
    while poll(g)? != 0 {}
    Ok(())
}

/// 17C71h（far）：以 DOS 時間等 `seconds` 秒加 `hundredths` 百分之一秒，期間有按鍵或滑鼠
/// 按下就提早返回。回傳 0 表示時間到，否則為鍵值或 1（滑鼠）。兩者都為 0 時立即返回。
///
/// 目標時間只比較「時:分」與「秒:百分之一秒」兩個字組；跨午夜時目標的時歸 0，
/// 現在時間的時大於目標就立即結束。
fn wait(g: &mut Game, seconds: u8, hundredths: u8) -> Flow<u16> {
    if seconds == 0 && hundredths == 0 {
        return Ok(0);
    }
    let now = g.read(0x17C8A, ReadKind::DosTime)?;
    let (cx, dx) = (now[0], now[1]);
    let mut sec = seconds.wrapping_add((dx >> 8) as u8);
    let mut hund = hundredths.wrapping_add(dx as u8);
    let (mut hour, mut min) = ((cx >> 8) as u8, cx as u8);
    if hund >= 100 {
        hund -= 100;
        sec = sec.wrapping_add(1);
    }
    if sec >= 60 {
        sec -= 60;
        min = min.wrapping_add(1);
    }
    if min >= 60 {
        min -= 60;
        hour = hour.wrapping_add(1);
    }
    if hour == 24 {
        hour = 0;
    }
    let until_hm = (hour as u16) << 8 | min as u16;
    let until_sh = (sec as u16) << 8 | hund as u16;
    loop {
        let now = g.read(0x17CBE, ReadKind::DosTime)?;
        let (cx, dx) = (now[0], now[1]);
        if cx > until_hm || (cx == until_hm && dx >= until_sh) {
            return Ok(0);
        }
        let mut got = 0;
        let mut mouse_down = false;
        if g.ds16(ds::MOUSE_PRESENT) != 0 {
            let bx = g.read(0x17CD9, ReadKind::MouseState)?[0];
            if bx != g.ds16(ds::MOUSE_BUTTONS) {
                g.set_ds16(ds::MOUSE_BUTTONS, bx);
                if bx != 0 {
                    got = 1;
                    mouse_down = true;
                }
            }
        }
        if !mouse_down {
            got = get_key(g)?;
        }
        if got != 0 {
            return Ok(got);
        }
    }
}
