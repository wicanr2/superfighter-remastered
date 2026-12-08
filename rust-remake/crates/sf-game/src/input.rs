//! 對戰中每格讀兩名玩家的輸入（118BEh）。
//!
//! 每方依控制方式（ds:3EB7h、3EB8h）取得一個輸入 byte：2、3 取鍵盤 ISR 整理的值，0、1
//! 讀搖桿，4 由 AI 產生。低 4 位元是方向，高 4 位元是按鍵。取得後記錄方向歷史，
//! 供招式比對使用，並算出這格新按下的位元。

use crate::fighter::{Side, P1, P2};
use crate::{ai, config, ds, kbd, Game};
use sf_machine::{Flow, ReadKind};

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
            source(g, control)?;
        }
        // 11962h：2、3 取鍵盤值（118B0h、118B7h）；其他值不動暫存，沿用前一次的內容。
        match control {
            2 => g.set_ds8(RAW, g.ds8(kbd::KEY_VALUE)),
            3 => g.set_ds8(RAW, g.ds8(kbd::KEY_VALUE + 1)),
            _ => {}
        }
        // 118F2h／11927h `mov al, [3EBAh]` 之前：練習模式在這裡把電腦的輸入清為中立。
        crate::training::neutral_cpu(g, control);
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

/// 11962h 的搖桿分支：0 為搖桿 A（117A3h），1 為搖桿 B（11827h）。
fn source(g: &mut Game, control: u8) -> Flow<()> {
    match control {
        0 => joystick(g, &JOYSTICK_A),
        1 => joystick(g, &JOYSTICK_B),
        _ => Ok(()),
    }
}

/// 兩軸計數（字組，ds:3EEDh、3EEFh）。〔已證實（用法）〕
const AXIS_COUNT: u16 = 0x3EED;

/// 一支搖桿的讀法：讀值位置、觸發值、兩軸位元、按鈕位元、校準值。
struct Joystick {
    zero_site: u32,
    count_site: u32,
    button_site: u32,
    trigger: u8,
    axes: [u8; 2],
    buttons: u8,
    /// 按鈕反相後右移幾位，落到位元 4、5。
    button_shift: u8,
    calibration: u16,
}

const JOYSTICK_A: Joystick = Joystick {
    zero_site: 0x117AE,
    count_site: 0x117C9,
    button_site: 0x117E6,
    trigger: 0x03,
    axes: [0x01, 0x02],
    buttons: 0x30,
    button_shift: 0,
    calibration: config::JOYSTICK_A,
};

const JOYSTICK_B: Joystick = Joystick {
    zero_site: 0x11832,
    count_site: 0x1184D,
    button_site: 0x11867,
    trigger: 0x0C,
    axes: [0x04, 0x08],
    buttons: 0xC0,
    button_shift: 2,
    calibration: config::JOYSTICK_B,
};

/// 117A3h／11827h：讀一支搖桿到 ds:3EBAh。〔強推論：dosgolem 沒有搖桿，trace 走不到〕
///
/// 偵測到搖桿（ds:28h 非 0）時先等四軸歸零。清掉兩軸計數與暫存，以 `trigger` 觸發 201h，
/// 每讀一次，兩軸位元仍為 1 的就計數加 1，兩軸都為 0 時停。再讀一次取按鈕，反相後
/// 移到位元 4、5（搖桿 B 右移 2 位）。方向依校準值：X 計數不大於 +0 設位元 1、不小於
/// +2 設位元 0；Y 計數不大於 +4 設位元 3、不小於 +6 設位元 2。
fn joystick(g: &mut Game, j: &Joystick) -> Flow<()> {
    if g.ds16(config::JOYSTICK_PRESENT) != 0 {
        while g.read(j.zero_site, ReadKind::GamePort)?[0] as u8 & 0x0F != 0 {}
    }
    g.set_ds16(AXIS_COUNT, 0);
    g.set_ds16(AXIS_COUNT + 2, 0);
    g.set_ds8(RAW, 0);
    g.out8(0x201, j.trigger);
    loop {
        let v = g.read(j.count_site, ReadKind::GamePort)?[0] as u8;
        for (k, bit) in j.axes.iter().enumerate() {
            if v & bit != 0 {
                let at = AXIS_COUNT + 2 * k as u16;
                g.set_ds16(at, g.ds16(at).wrapping_add(1));
            }
        }
        if v & (j.axes[0] | j.axes[1]) == 0 {
            break;
        }
    }
    let v = g.read(j.button_site, ReadKind::GamePort)?[0] as u8;
    let mut raw = ((v & j.buttons) ^ j.buttons) >> j.button_shift;
    let c = j.calibration;
    let x = g.ds16(AXIS_COUNT);
    if x <= g.ds16(c) {
        raw |= 0x02;
    }
    if x >= g.ds16(c + 2) {
        raw |= 0x01;
    }
    let y = g.ds16(AXIS_COUNT + 2);
    if y <= g.ds16(c + 4) {
        raw |= 0x08;
    }
    if y >= g.ds16(c + 6) {
        raw |= 0x04;
    }
    g.set_ds8(RAW, raw);
    Ok(())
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
