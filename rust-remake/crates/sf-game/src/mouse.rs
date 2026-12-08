//! 滑鼠游標：16×16 背景的保存與還原、以兩張遮罩畫游標。
//!
//! 游標直接畫在 A000h，底下的背景存在 ds:656h。狀態由兩個旗標表示，語意依寫入點：
//! [`ds::CURSOR_HIDDEN`] 為 0 表示游標在畫面上；[`ds::MOUSE_CURSOR_ON`] 非 0 時
//! [`draw_cursor`] 才重畫。

use crate::{ds, Game};
use sf_machine::{Flow, ReadKind, DATA_SEG, VRAM_SEG};

/// 畫面寬 320，游標每列 16 點，`add di, 130h` 換到下一列。
const ROW_SKIP: u16 = 0x130;

/// 把 ds:656h 的背景放回 A000h 的游標位置（105C8h、10501h 兩段相同的迴圈）。
fn restore_background(g: &mut Game) {
    let mut di = g.ds16(ds::CURSOR_POS);
    let mut si = ds::CURSOR_BACKGROUND;
    for _ in 0..16 {
        let (s, d) = g.m.mem.movsb(VRAM_SEG, di, DATA_SEG, si, 16);
        si = s;
        di = d.wrapping_add(ROW_SKIP);
    }
}

/// 105A4h（far）：停止重畫；游標在畫面上時還原背景並標為不在畫面上。
pub fn hide_cursor(g: &mut Game) {
    g.set_ds16(ds::MOUSE_CURSOR_ON, 0);
    let hidden = g.ds16(ds::CURSOR_HIDDEN);
    if hidden == 0 {
        restore_background(g);
        g.set_ds16(ds::CURSOR_HIDDEN, hidden.wrapping_sub(1));
    }
}

/// 以 `mask` 的 16 個字組在 `pos` 畫一個 16×16 圖樣。位元由高到低對應左到右；
/// `draw_on` 為位元值等於它的點寫 `colour`，其餘跳過（10550h、1057Ah）。
fn draw_mask(g: &mut Game, pos: u16, mask: u16, draw_on: bool, colour: u8) {
    let mut di = pos;
    let mut si = mask;
    for _ in 0..16 {
        let mut bits = g.ds16(si);
        for _ in 0..16 {
            let bit = bits & 0x8000 != 0;
            bits <<= 1;
            if bit == draw_on {
                g.m.mem.w8(VRAM_SEG, di, colour);
            }
            di = di.wrapping_add(1);
        }
        di = di.wrapping_add(ROW_SKIP);
        si = si.wrapping_add(2);
    }
}

/// 104D1h（far）：INT 33h 的游標移動回呼，選單也直接呼叫。
///
/// [`ds::MOUSE_CURSOR_ON`] 為 0 時不做事。否則先清旗標，游標在畫面上就還原舊背景，
/// 再以 INT 33h AX=3 取位置（橫座標除以 2），存下新位置的 16×16 背景，畫黑色遮罩與
/// 白色遮罩，最後設回兩個旗標。位移 `y * 320 + x / 2` 取 16 位元。
pub fn draw_cursor(g: &mut Game) -> Flow<()> {
    if g.ds16(ds::MOUSE_CURSOR_ON) == 0 {
        return Ok(());
    }
    g.set_ds16(ds::MOUSE_CURSOR_ON, 0);
    if g.ds16(ds::CURSOR_HIDDEN) == 0 {
        restore_background(g);
    }
    let r = g.read(0x10510, ReadKind::MouseState)?;
    let (cx, dx) = (r[1], r[2]);
    let pos = dx.wrapping_mul(320).wrapping_add(cx >> 1);
    let mut si = pos;
    let mut di = ds::CURSOR_BACKGROUND;
    for _ in 0..16 {
        let (s, d) = g.m.mem.movsb(DATA_SEG, di, VRAM_SEG, si, 16);
        di = d;
        si = s.wrapping_add(ROW_SKIP);
    }
    g.set_ds16(ds::CURSOR_POS, pos);
    draw_mask(g, pos, ds::CURSOR_BLACK_MASK, false, 0x00);
    draw_mask(g, pos, ds::CURSOR_WHITE_MASK, true, 0xFF);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    g.set_ds16(ds::CURSOR_HIDDEN, 0);
    Ok(())
}
