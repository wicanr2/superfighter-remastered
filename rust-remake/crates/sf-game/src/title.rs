//! 片頭與標題。

use crate::{ds, files, gfx, Game};
use sf_machine::{Flow, Halt, DATA_SEG};

/// 讀檔名表第 `si` 項到 ds:0Eh，解碼到 ds:0Ch:0000，色盤寫 ds:48h。
/// 對應 10634h 內兩段相同的序列（10634h–1065Ah、10684h–106AAh）。
fn load_picture(g: &mut Game, si: u16) -> Flow<()> {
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

/// 102CAh：標題選單。尚未翻譯；入口是對拍檢查點。
pub fn title_menu(g: &mut Game) -> Flow<()> {
    g.sync(0x102CA)?;
    Err(Halt::Unported(0x102CA))
}
