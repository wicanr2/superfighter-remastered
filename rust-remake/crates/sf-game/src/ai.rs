//! 電腦控制（11988h：P1，11AD2h：P2）。
//!
//! AI 依對手目前的動作、兩人距離（3 級）與亂數，從 AIDATA.DAT 讀入的表（ds:15DAh）選一段
//! 指令稿；稿在角色判定表 +2C8h 起，每段 16 byte，每項 2 byte：旗標（低 4 位元為持續格數）、
//! 輸入值。每格產生一個輸入值寫到 ds:3EBAh，之後與玩家輸入走同一條路徑。
//! 語意除註明外都是〔假說〕；P1、P2 兩份的不對稱照原版保留。

use crate::combat;
use crate::fighter::{self, Side, P1, P2};
use crate::input::RAW;
use crate::Game;

/// 指令稿目前位置（字組，ds:15A2h，P2 在 15A4h）。〔已證實〕
const POS: u16 = 0x15A2;
/// 目前指令的旗標（ds:15A6h，P2 在 15A7h）。〔已證實〕
pub const COMMAND: u16 = 0x15A6;
/// 目前指令的輸入值（ds:15A8h，P2 在 15A9h）。〔已證實〕
const INPUT: u16 = 0x15A8;
/// 目前指令剩餘格數（ds:15AAh，P2 在 15ABh）。〔已證實〕
const COUNT: u16 = 0x15AA;
/// 讀輸入前由 ds:159Eh／159Fh 複製的亂數 byte（ds:15A0h）。〔已證實〕
pub const SEED: u16 = 0x15A0;
/// 對手動作到 AI 表列號的對照（ds:15ACh）。〔強推論〕
const ACTION_ROW: u16 = 0x15AC;

fn script(s: Side) -> u16 {
    s.moves() + 0x2C8
}

/// 11988h／11AD2h：產生一格的輸入值。
pub fn think(g: &mut Game, s: Side) {
    let o = s.other();
    let dx = g.ds16(P1.w(fighter::X)).wrapping_sub(g.ds16(P2.w(fighter::X)));
    let dist = if dx & 0x8000 != 0 { dx.wrapping_neg() } else { dx };
    let range: u8 = if dist <= 0x48 {
        0
    } else if dist <= 0x96 {
        1
    } else {
        2
    };
    let mut fresh = true;
    if g.ds8(s.b(COMMAND)) != 0 {
        if g.ds8(s.b(COUNT)) == 0 {
            let pos = g.ds16(s.w(POS));
            let cmd = g.ds8(script(s).wrapping_add(pos));
            if cmd != 0 {
                g.set_ds8(s.b(COMMAND), cmd);
                g.set_ds8(s.b(COUNT), cmd & 0x0F);
                g.set_ds8(s.b(INPUT), g.ds8(script(s).wrapping_add(pos).wrapping_add(1)));
                g.set_ds16(s.w(POS), pos.wrapping_add(2));
                fresh = false;
            }
        } else {
            fresh = false;
        }
        if !fresh {
            g.set_ds8(RAW, g.ds8(s.b(INPUT)));
            g.set_ds8(s.b(COUNT), g.ds8(s.b(COUNT)).wrapping_sub(1));
        }
    }
    if fresh && g.ds8(s.frame(fighter::F_FLAGS)) & 6 != 0 {
        new_script(g, s, range);
    }
    let cmd = g.ds8(s.b(COMMAND));
    let opp_action = g.ds8(o.b(fighter::ACTION));
    let mut guarded = false;
    if cmd & 0x10 != 0 {
        // 對手有飛行道具，或對手的動作（第二組優先）為 1Ah 以後的攻擊。
        let threat = g.ds8(o.proj(fighter::PR_ACTIVE)) != 0 || {
            let alt = g.ds8(o.alt(0));
            let a = if alt != 0 { alt } else { opp_action };
            a >= 0x1A
        };
        if threat && (opp_action == 0 || g.ds8(o.b(combat::ATTACK)) & 0x80 == 0) {
            g.set_ds8(RAW, g.ds8(s.b(INPUT)) & 0xFC | 2);
            g.set_ds8(s.b(COUNT), g.ds8(s.b(COUNT)).wrapping_add(1));
            guarded = true;
        }
    }
    if !guarded {
        let bits = cmd & 0x60;
        let facing_same = g.ds8(s.b(fighter::FACING)) == g.ds8(o.b(fighter::FACING));
        if bits != 0 && range == 0 && (opp_action == 0x0F || !facing_same) {
            g.set_ds8(RAW, g.ds8(RAW) | bits >> 1);
        }
    }
    if g.ds8(s.b(fighter::FACING)) != 0 {
        let v = g.ds8(RAW);
        g.set_ds8(RAW, v & 0xFC | (v & 1) << 1 | (v & 2) >> 1);
    }
}

/// 11A73h（P1）／11BBDh（P2）：依對手動作、距離與亂數選新的指令稿，並取第一項。
/// 只有 P1 這份把 21h 以後的動作號加 6 再查表。
fn new_script(g: &mut Game, s: Side, range: u8) {
    let o = s.other();
    let alt = g.ds8(o.alt(0));
    let mut action = if alt != 0 { alt } else { g.ds8(o.b(fighter::ACTION)) } as u16;
    if s == P1 && action > 0x21 {
        action += 6;
    }
    let row = (g.ds8(ACTION_ROW.wrapping_add(action)) as u16).wrapping_mul(0x0C);
    let col = ((g.ds8(SEED) & 3).wrapping_add(range << 2)) as u16;
    let pick = g.ds8(crate::load::AI_DATA.wrapping_add(row.wrapping_add(col))) as u16;
    let pos = pick << 4;
    let cmd = g.ds8(script(s).wrapping_add(pos));
    g.set_ds8(s.b(COMMAND), cmd);
    g.set_ds8(s.b(COUNT), cmd & 0x0F);
    let input = g.ds8(script(s).wrapping_add(pos).wrapping_add(1));
    g.set_ds8(s.b(INPUT), input);
    g.set_ds16(s.w(POS), pos.wrapping_add(2));
    g.set_ds8(RAW, input);
}
