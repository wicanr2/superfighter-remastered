//! 對戰中每格讀兩名玩家的輸入（118BEh）。
//!
//! 每方依控制方式（ds:3EB7h、3EB8h）取得一個輸入 byte：2、3 取鍵盤 ISR 整理的值，0、1
//! 讀搖桿，4 由 AI 產生。低 4 位元是方向，高 4 位元是按鍵。取得後記錄方向歷史，
//! 供招式比對使用，並算出這格新按下的位元。

use crate::fighter::{Side, P1, P2};
use crate::{ai, ds, kbd, Game};
use sf_machine::{Flow, Halt, ReadKind};

/// 輸入的暫存（ds:3EBAh），各取值函式寫入。〔已證實〕
pub const RAW: u16 = 0x3EBA;
/// 這格的輸入（ds:3EBBh，P2 在 3EBCh）。〔已證實〕
pub const HELD: u16 = 0x3EBB;
/// 這格新按下的位元（ds:3EBDh，P2 在 3EBEh）。〔已證實〕
pub const PRESSED: u16 = 0x3EBD;
/// 上一格的輸入（ds:3EBFh，P2 在 3EC0h）。〔已證實〕
pub const PREV: u16 = 0x3EBF;
/// 方向歷史的寫入位置（字組，ds:3EC1h，P2 在 3EC3h），0–0Fh 循環。〔已證實〕
pub const HISTORY_POS: u16 = 0x3EC1;
/// 方向歷史（16 byte，ds:3ECDh，P2 在 3EDDh）。〔已證實〕
pub const HISTORY: u16 = 0x3ECD;
/// 同一方向持續的格數（字組，ds:3EC5h，P2 在 3EC9h）。〔已證實〕
const REPEAT: u16 = 0x3EC5;
/// 沒有方向的格數（字組，ds:3EC7h，P2 在 3ECBh）。〔已證實〕
const IDLE: u16 = 0x3EC7;
/// 控制方式：電腦。〔已證實（用法）〕
pub const CPU: u8 = 4;
/// AI 用的亂數 byte（ds:15A0h），讀輸入前由 ds:159Eh 或 159Fh 複製。〔已證實〕
const AI_SEED: u16 = 0x15A0;

pub fn history(s: Side) -> u16 {
    HISTORY + 0x10 * s.0
}

/// 118BEh。
pub fn read_controls(g: &mut Game) -> Flow<()> {
    g.sync(0x118BE)?;
    let ko = g.ds8(kbd::KO_P1) | g.ds8(kbd::KO_P2);
    if ko != 0 && ko & 0x80 == 0 {
        g.set_ds8(P1.b(PRESSED), 0);
        g.set_ds8(P2.b(PRESSED), 0);
        return Ok(());
    }
    for s in [P1, P2] {
        let control = g.ds8(s.b(ds::CONTROL_P1));
        if control == CPU {
            g.set_ds8(AI_SEED, g.ds8(s.b(ds::RNG_STATE)));
            ai::think(g, s);
        } else {
            source(control)?;
        }
        // 11962h：2、3 取鍵盤值；其他值不動暫存，沿用前一次的內容。
        match control {
            2 => g.set_ds8(RAW, g.ds8(kbd::KEY_VALUE)),
            3 => g.set_ds8(RAW, g.ds8(kbd::KEY_VALUE + 1)),
            _ => {}
        }
        g.set_ds8(s.b(HELD), g.ds8(RAW));
        record(g, s);
        let cur = g.ds8(s.b(HELD));
        let pressed = (cur ^ g.ds8(s.b(PREV))) & cur;
        g.set_ds8(s.b(PRESSED), pressed);
        g.set_ds8(s.b(PREV), cur);
    }
    // 展示模式下按滑鼠鍵中止。
    if g.ds16(ds::TOP_MODE) == 4 && g.ds16(ds::MOUSE_PRESENT) != 0 {
        let bx = g.read(0x11954, ReadKind::MouseState)?[0];
        if bx & 7 != 0 {
            g.set_ds8(kbd::BATTLE_FLAGS, 0x80);
        }
    }
    Ok(())
}

/// 0、1 為搖桿（117A3h、11827h），讀 201h 埠的計時迴圈尚未移植。
fn source(control: u8) -> Flow<()> {
    match control {
        0 => Err(Halt::Unported(0x117A3)),
        1 => Err(Halt::Unported(0x11827)),
        _ => Ok(()),
    }
}

/// 11C38h／11CA8h：方向改變時寫入歷史；同一方向持續超過 4 格再寫一次。
/// 連續超過 3 格沒有方向就清空歷史（11C93h／11D03h）。
fn record(g: &mut Game, s: Side) {
    let dir = g.ds8(s.b(HELD)) & 0x0F;
    let prev = g.ds8(s.b(PREV)) & 0x0F;
    let repeat = REPEAT + 4 * s.0;
    let idle = IDLE + 4 * s.0;
    if dir == 0 {
        g.set_ds16(repeat, 0);
        let n = g.ds16(idle).wrapping_add(1);
        g.set_ds16(idle, n);
        if n <= 3 {
            return;
        }
        for i in 0..0x10 {
            g.set_ds8(history(s) + i, 0);
        }
        g.set_ds16(s.w(HISTORY_POS), 0);
        g.set_ds16(idle, 0);
        return;
    }
    let push = if dir == prev {
        let n = g.ds16(repeat).wrapping_add(1);
        g.set_ds16(repeat, n);
        if n > 4 {
            g.set_ds16(repeat, 0);
        }
        n > 4
    } else {
        g.set_ds16(repeat, 0);
        true
    };
    if push {
        let si = g.ds16(s.w(HISTORY_POS));
        g.set_ds8(history(s).wrapping_add(si), dir);
        g.set_ds16(s.w(HISTORY_POS), si.wrapping_add(1) & 0x0F);
    }
    g.set_ds16(idle, 0);
}
