//! 角色動作：動作表逐格推進（148A7h）、轉身與輸入選動作（11D18h／11E83h）、
//! 位置夾限（1500Ah／150D1h）與飛行道具。
//!
//! 原版每個函式都有 P1、P2 兩份，只差在 DS 位移；這裡寫成一份，以 [`Side`] 換算位移。
//! 兩份之間的不對稱照原版保留，在分支處註明。

use crate::{audio, ds, Game};
use sf_machine::Flow;

/// 角色一方。0 為 P1，1 為 P2。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Side(pub u16);

pub const P1: Side = Side(0);
pub const P2: Side = Side(1);

impl Side {
    pub fn other(self) -> Side {
        Side(self.0 ^ 1)
    }
    /// 兩方相鄰的 byte 變數。
    pub fn b(self, base: u16) -> u16 {
        base + self.0
    }
    /// 兩方相鄰的字組變數。
    pub fn w(self, base: u16) -> u16 {
        base + 2 * self.0
    }
    /// 目前動作格（8 byte）內的欄位。
    pub fn frame(self, field: u16) -> u16 {
        FRAME + 8 * self.0 + field
    }
    /// 第二組動作（3 byte）內的欄位。
    pub fn alt(self, field: u16) -> u16 {
        ALT + 3 * self.0 + field
    }
    /// 動作表（600h byte）。
    pub fn actions(self) -> u16 {
        ACTIONS + 0x600 * self.0
    }
    /// 飛行道具（17h byte）內的欄位。
    pub fn proj(self, field: u16) -> u16 {
        PROJ + 0x17 * self.0 + field
    }
    /// 飛行道具的發射參數（6 byte）內的欄位。
    pub fn spawn(self, field: u16) -> u16 {
        SPAWN + 6 * self.0 + field
    }
    /// 招式與判定表（4C8h byte）。
    pub fn moves(self) -> u16 {
        MOVES + 0x4C8 * self.0
    }
}

// 每方一份的變數（以 P1 的位移表示）。語意除註明外都是〔假說〕。

/// 離地高度（字組，ds:133Ah），動作格的 dy 累加，負值歸零。〔強推論〕
pub const HEIGHT: u16 = 0x133A;
/// 角色 x（字組，ds:133Eh）。〔強推論〕
pub const X: u16 = 0x133E;
/// 移動後待夾限的 x（字組，ds:1342h）。
pub const X_NEXT: u16 = 0x1342;
/// 倒地旗標（ds:169Ah）。位元 7 時不移動。
pub const KO: u16 = 0x169A;
/// 字組，位元 7 時動作結束改接動作 0Fh（ds:16A8h）。
pub const PENDING_0F: u16 = 0x16A8;
/// 目前圖號的副本（ds:16B2h）。
pub const SPRITE_SAVED: u16 = 0x16B2;
/// 朝向（ds:16B4h），0 或 FFh。
pub const FACING: u16 = 0x16B4;
/// 上一格的 x 位移（ds:16B6h）。
pub const PREV_DX: u16 = 0x16B6;
/// 第二組動作：動作、步、剩餘格數（ds:16B8h 起 3 byte）。
pub const ALT: u16 = 0x16B8;
/// 左緣（字組，ds:16D6h）。
pub const LEFT: u16 = 0x16D6;
/// 左緣，負值歸零（字組，ds:16DAh）。
pub const LEFT_CLAMPED: u16 = 0x16DA;
/// 右緣（字組，ds:16E2h）。
pub const RIGHT: u16 = 0x16E2;
/// 目前圖寬（ds:16E6h），由 11581h 自圖檔表頭取得。〔強推論〕
pub const WIDTH: u16 = 0x16E6;
/// 目前圖高（ds:16E8h）。〔強推論〕
pub const HEIGHT_PX: u16 = 0x16E8;
/// 動作編號（ds:16EAh）。〔強推論〕
pub const ACTION: u16 = 0x16EA;
/// 動作內第幾格（ds:16ECh）。〔強推論〕
pub const STEP: u16 = 0x16EC;
/// 目前動作格（ds:16EEh 起 8 byte）：旗標、x 位移、y 位移、格數、圖號、子計數上限、dx、dy。
pub const FRAME: u16 = 0x16EE;
/// 動作格位移：旗標。
pub const F_FLAGS: u16 = 0;
pub const F_DX0: u16 = 1;
/// 剩餘格數（ds:16F1h），低 6 位元。
pub const F_TIMER: u16 = 3;
pub const F_SPRITE: u16 = 4;
pub const F_SUB: u16 = 5;
pub const F_DX: u16 = 6;
pub const F_DY: u16 = 7;
/// 格數欄位的原值（ds:16FEh）。
pub const TIMER_RAW: u16 = 0x16FE;
/// 子計數（ds:1700h），到動作格的上限歸零；非零時不移動。
pub const SUB: u16 = 0x1700;
/// 非零時不套用動作格 dx（ds:1704h）。
pub const NO_DX: u16 = 0x1704;
/// 被推動的格數（ds:2F10h），1–6。
pub const PUSH: u16 = 0x2F10;
/// 動作表（ds:1946h，P2 在 1F46h），開頭是各動作的位移表，每格 8 byte。
pub const ACTIONS: u16 = 0x1946;
/// 圖檔索引（ds:1706h，P2 在 1826h），每項 4 byte：段位移、位移。
pub const SPRITE_INDEX: u16 = 0x1706;
/// 角色資料檔的招式與判定表（ds:2546h，P2 在 2A0Eh）。開頭是招式比對表（每項 0Ch byte，
/// 第 1 byte 為 0 結束）；+48h 起每個圖號 4 byte，第 0、1 byte 是攻擊旗標（依動作格旗標位元 0
/// 二選一），第 2、3 byte 是受擊旗標；+168h 起是攻擊範圍（每項 8 byte）；+1E8h 起是傷害表。〔強推論〕
pub const MOVES: u16 = 0x2546;
/// 飛行道具（ds:2ED6h 起 17h byte）。
pub const PROJ: u16 = 0x2ED6;
pub const PR_X: u16 = 0x00;
pub const PR_Y: u16 = 0x02;
pub const PR_WIDTH: u16 = 0x04;
pub const PR_RIGHT: u16 = 0x06;
pub const PR_STEP: u16 = 0x08;
pub const PR_SUB: u16 = 0x09;
pub const PR_DX0: u16 = 0x0A;
pub const PR_DY0: u16 = 0x0B;
pub const PR_TIMER_RAW: u16 = 0x0C;
/// 飛行道具狀態：0 無，1 待發射，位元 7 飛行中。
pub const PR_ACTIVE: u16 = 0x0D;
pub const PR_FACING: u16 = 0x0E;
/// 飛行道具目前的動作格（8 byte）。
pub const PR_FRAME: u16 = 0x0F;
/// 發射參數（ds:2F04h 起 6 byte）：旗標、x 位移、y 位移、?、?、寬。
pub const SPAWN: u16 = 0x2F04;
/// 動作結束後接的動作（ds:3F9Ah，以動作編號索引，兩方共用）。
pub const NEXT_ACTION: u16 = 0x3F9A;
/// 各角色的音效號（ds:3F5Eh，以角色編號索引）。
pub const VOICE: u16 = 0x3F5E;
/// 場景左緣（字組，ds:1332h）。〔強推論〕
pub const CAMERA_X: u16 = 0x1332;
/// 動作結束時清除位元 7 的旗標（P1 在 ds:15A7h，P2 在 15A6h，方向相反）。
fn end_flag(s: Side) -> u16 {
    0x15A7 - s.0
}

/// 字組加無號 byte（`add al,b; adc ah,0`）。
fn add_b(ax: u16, b: u8) -> u16 {
    ax.wrapping_add(b as u16)
}

/// 字組減無號 byte（`sub al,b; sbb ah,0`）。
fn sub_b(ax: u16, b: u8) -> u16 {
    ax.wrapping_sub(b as u16)
}

/// `cbw`。
fn cbw(al: u8) -> u16 {
    al as i8 as i16 as u16
}

/// 依朝向取正負：`xor al,f; sub al,f`，f 為 0 或 FFh。
fn facing_sign(al: u8, facing: u8) -> u8 {
    (al ^ facing).wrapping_sub(facing)
}

/// 動作表第 `action` 個動作第 `step` 格的位移。
fn frame_addr(g: &Game, s: Side, action: u8, step: u8) -> u16 {
    let table = s.actions();
    let rel = g.ds16(table.wrapping_add((action as u16) << 1));
    table.wrapping_add(rel).wrapping_add((step as u16) << 3)
}

/// 148A7h：兩名角色各推進一格，再推進各自的飛行道具。
pub fn advance(g: &mut Game) -> Flow<()> {
    g.sync(0x148A7)?;
    for s in [P1, P2] {
        advance_fighter(g, s)?;
        advance_projectile(g, s);
    }
    Ok(())
}

/// 148A7h–14B02h（P2 為 14C58h–14EB3h）。
fn advance_fighter(g: &mut Game, s: Side) -> Flow<()> {
    if g.ds8(s.frame(F_TIMER)) == 0 {
        load_frame(g, s)?;
    }
    // 149E2h：由 x 與圖寬算左右緣。
    if g.ds8(s.b(FACING)) != 0 {
        let x = sub_b(g.ds16(s.w(RIGHT)), g.ds8(s.b(WIDTH)));
        g.set_ds16(s.w(X), x);
    } else {
        let right = add_b(g.ds16(s.w(X)), g.ds8(s.b(WIDTH)));
        g.set_ds16(s.w(RIGHT), right);
    }
    update_edges(g, s);
    // 14A23h：移動。
    if g.ds8(s.b(SUB)) == 0 && g.ds8(s.b(KO)) & 0x80 == 0 {
        if g.ds8(s.b(NO_DX)) == 0 {
            let dx = facing_sign(g.ds8(s.frame(F_DX)), g.ds8(s.b(FACING)));
            let next = g.ds16(s.w(X_NEXT)).wrapping_add(cbw(dx));
            g.set_ds16(s.w(X_NEXT), next);
            clamp_x(g, s);
        }
        let h = g.ds16(s.w(HEIGHT)).wrapping_add(cbw(g.ds8(s.frame(F_DY))));
        g.set_ds16(s.w(HEIGHT), if h & 0x8000 != 0 { 0 } else { h });
    }
    // 14A67h：被推動時每格退 8。
    if g.ds8(s.b(PUSH)) != 0 {
        let n = g.ds8(s.b(PUSH)).wrapping_add(1);
        g.set_ds8(s.b(PUSH), if n > 6 { 0 } else { n });
        let dx = facing_sign(0xF8, g.ds8(s.b(FACING)));
        let next = cbw(dx).wrapping_add(g.ds16(s.w(LEFT)));
        g.set_ds16(s.w(X_NEXT), next);
        clamp_x(g, s);
    }
    // 14A93h
    let sub = g.ds8(s.b(SUB)).wrapping_add(1);
    g.set_ds8(s.b(SUB), if sub >= g.ds8(s.frame(F_SUB)) { 0 } else { sub });
    if g.ds8(s.alt(0)) != 0 {
        let t = g.ds8(s.alt(2)).wrapping_sub(1);
        g.set_ds8(s.alt(2), t);
        if t == 0 {
            g.set_ds8(s.alt(1), g.ds8(s.alt(1)).wrapping_add(1));
            alt_frame(g, s);
        }
    }
    let t = g.ds8(s.frame(F_TIMER)).wrapping_sub(1);
    g.set_ds8(s.frame(F_TIMER), t);
    if t != 0 {
        return Ok(());
    }
    let flags = g.ds8(s.frame(F_FLAGS));
    if flags & 0x40 != 0 {
        // 落地格：還在空中就停在這格。
        if g.ds16(s.w(HEIGHT)) != 0 {
            g.set_ds8(s.frame(F_TIMER), 1);
            return Ok(());
        }
        // 14ACEh：倒地旗標看的是對手。
        if g.ds8(s.b(ACTION)) != 0x0D && g.ds8(s.other().b(KO)) == 0 && g.ds16(0x3F5C) != 2 {
            audio::play_effect(g, 4);
        }
    }
    let mut step = g.ds8(s.b(STEP));
    if flags & 8 != 0 {
        step = step.wrapping_add(1);
    }
    g.set_ds8(s.b(STEP), step.wrapping_add(1));
    Ok(())
}

/// 148B1h–149E2h：讀下一個動作格；動作結束時接下一個動作，閒置時由輸入選動作。
fn load_frame(g: &mut Game, s: Side) -> Flow<()> {
    let si = loop {
        if g.ds8(s.alt(0)) == 0 {
            g.set_ds8(s.b(NO_DX), 0);
        }
        recover_turn(g, s);
        let si = frame_addr(g, s, g.ds8(s.b(ACTION)), g.ds8(s.b(STEP)));
        g.m.mem.movsb(sf_machine::DATA_SEG, s.frame(0), sf_machine::DATA_SEG, si, 8);
        g.set_ds8(s.b(SPRITE_SAVED), g.ds8(s.frame(F_SPRITE)));
        let flags = g.ds8(s.frame(F_FLAGS));
        if flags & 0x80 != 0 {
            g.set_ds8(s.alt(0), 0);
        }
        if flags != 0 {
            break si.wrapping_add(8);
        }
        // 1490Eh：動作結束。
        if g.ds8(end_flag(s)) & 0x80 != 0 {
            g.set_ds8(end_flag(s), 0);
        }
        let mut next = g.ds8(NEXT_ACTION.wrapping_add(g.ds8(s.b(ACTION)) as u16));
        let ko = g.ds8(s.b(KO));
        if next == 0x0D && (ko != 0 || g.ds16(s.w(PENDING_0F)) & 0x80 != 0) {
            next = 0x0C;
        } else if ko != 0 && next == 0x0E {
            g.set_ds8(s.b(STEP), g.ds8(s.b(STEP)).wrapping_sub(1));
            g.set_ds8(s.b(KO), 0x80);
            continue;
        }
        g.set_ds8(s.b(ACTION), next);
        g.set_ds8(s.alt(0), 0);
        g.set_ds8(s.b(STEP), 0);
        if next != 0 {
            continue;
        }
        if g.ds16(s.w(PENDING_0F)) & 0x80 != 0 {
            g.set_ds16(s.w(PENDING_0F), 0);
            g.set_ds8(s.b(ACTION), 0x0F);
            continue;
        }
        g.set_ds8(s.frame(F_FLAGS), 2);
        choose_action(g, s)?;
    };
    // 1497Dh
    if g.ds8(s.frame(F_FLAGS)) & 8 != 0 {
        g.m.mem.movsb(sf_machine::DATA_SEG, s.spawn(0), sf_machine::DATA_SEG, si, 6);
        if g.ds8(s.spawn(0)) & 8 != 0 {
            g.set_ds8(s.spawn(4), 0);
            g.set_ds8(s.proj(PR_ACTIVE), 1);
            g.set_ds8(end_flag(s), 0);
        }
    }
    // 149A2h
    let raw = g.ds8(s.frame(F_TIMER));
    g.set_ds8(s.b(TIMER_RAW), raw);
    g.set_ds8(s.frame(F_TIMER), raw & 0x3F);
    g.set_ds8(s.b(SUB), 0);
    sprite_size(g, s);
    if g.ds8(s.alt(0)) != 0 {
        // 12515h 會改寫 ds:16BAh，這裡還原。
        let keep = g.ds8(s.alt(2));
        alt_frame(g, s);
        g.set_ds8(s.alt(2), keep);
    }
    if g.ds8(s.b(FACING)) != 0 {
        let d = g.ds8(s.b(PREV_DX)).wrapping_sub(g.ds8(s.frame(F_DX0)));
        let right = g.ds16(s.w(RIGHT)).wrapping_add(cbw(d) << 1);
        g.set_ds16(s.w(RIGHT), right);
    }
    g.set_ds8(s.b(PREV_DX), g.ds8(s.frame(F_DX0)));
    Ok(())
}

/// 14A06h（與 12597h）：左緣 = x + 動作格 x 位移；負值的左緣另存為 0。
fn update_edges(g: &mut Game, s: Side) {
    let left = (g.ds8(s.frame(F_DX0)) as u16).wrapping_add(g.ds16(s.w(X)));
    g.set_ds16(s.w(LEFT), left);
    g.set_ds16(s.w(X_NEXT), left);
    g.set_ds16(s.w(LEFT_CLAMPED), if left & 0x8000 != 0 { 0 } else { left });
}

/// 11581h／115A4h：由圖號查圖檔表頭，取寬與高。
pub fn sprite_size(g: &mut Game, s: Side) {
    let bx = (g.ds8(s.frame(F_SPRITE)) as u16) << 2;
    let index = SPRITE_INDEX + 0x120 * s.0;
    let si = g.ds16(index.wrapping_add(bx).wrapping_add(2));
    let seg = g.ds16(index.wrapping_add(bx)).wrapping_add(g.ds16(s.w(crate::load::BANK_P1)));
    let header = g.m.mem.r16(seg, si);
    g.set_ds8(s.b(WIDTH), header as u8);
    g.set_ds8(s.b(HEIGHT_PX), (header >> 8) as u8);
}

/// 12515h／125BAh：第二組動作的一格。動作格前兩個位移與圖號取自第二組，格數存到
/// ds:16BAh（低 6 位元）與 ds:16FEh；第二組結束時恢復原圖號。最後重算左右緣。
pub fn alt_frame(g: &mut Game, s: Side) {
    let si = frame_addr(g, s, g.ds8(s.alt(0)), g.ds8(s.alt(1)));
    if g.ds8(si) == 0 {
        g.set_ds8(s.alt(0), 0);
        g.set_ds8(s.frame(F_SPRITE), g.ds8(s.b(SPRITE_SAVED)));
    } else {
        g.set_ds8(s.frame(1), g.ds8(si + 1));
        g.set_ds8(s.frame(2), g.ds8(si + 2));
        let t = g.ds8(si + 3);
        g.set_ds8(s.alt(2), t & 0x3F);
        g.set_ds8(s.b(TIMER_RAW), t);
        g.set_ds8(s.frame(F_SPRITE), g.ds8(si + 4));
    }
    sprite_size(g, s);
    if g.ds8(s.b(FACING)) != 0 {
        let d = g.ds8(s.b(PREV_DX)).wrapping_sub(g.ds8(s.frame(F_DX0)));
        let right = g.ds16(s.w(RIGHT)).wrapping_add(cbw(d) << 1);
        g.set_ds16(s.w(RIGHT), right);
        let x = sub_b(right, g.ds8(s.b(WIDTH)));
        g.set_ds16(s.w(X), x);
    }
    g.set_ds8(s.b(PREV_DX), g.ds8(s.frame(F_DX0)));
    let right = add_b(g.ds16(s.w(X)), g.ds8(s.b(WIDTH)));
    g.set_ds16(s.w(RIGHT), right);
    update_edges(g, s);
    let f = g.ds8(s.frame(F_FLAGS)) & 0xFB;
    g.set_ds8(s.frame(F_FLAGS), f);
}

/// 15198h／151CFh：倒地中的動作 17h 播到第 8 格以後，改接動作 0Ch、轉身並播角色音效。
fn recover_turn(g: &mut Game, s: Side) {
    if g.ds8(s.b(KO)) == 0 || g.ds8(s.b(ACTION)) != 0x17 || g.ds8(s.b(STEP)) < 8 {
        return;
    }
    g.set_ds8(s.frame(F_TIMER), 0);
    g.set_ds8(s.b(ACTION), 0x0C);
    g.set_ds8(s.b(STEP), 0);
    g.set_ds8(s.b(FACING), g.ds8(s.b(FACING)) ^ 0xFF);
    let id = g.ds16(s.w(ds::FIGHTER_P1));
    let voice = g.ds8(VOICE.wrapping_add(id));
    audio::play_effect(g, voice as u16);
}

/// 1500Ah／150D1h：把待夾限的 x 與左緣限制在場內（-8 到 1E7h 減圖寬）。
fn clamp_x(g: &mut Game, s: Side) {
    let width = g.ds8(s.b(WIDTH));
    let left = g.ds16(s.w(LEFT));
    let mut next = g.ds16(s.w(X_NEXT));
    if next & 0x8000 != 0 {
        if left & 0x8000 == 0 {
            next = 0;
        } else if left > next {
            next = left;
        }
    }
    if add_b(next, width) > 0x1DF {
        if add_b(left, width) <= 0x1DF {
            next = sub_b(0x1DF, width);
        } else if left <= next {
            next = left;
        }
    }
    g.set_ds16(s.w(X_NEXT), next);
    if left & 0x8000 != 0 {
        if left <= 0xFFF8 {
            g.set_ds16(s.w(LEFT), 0xFFF8);
        }
    } else if add_b(left, width) > 0x1E7 {
        g.set_ds16(s.w(LEFT), sub_b(0x1E7, width));
    }
    let next = g.ds16(s.w(X_NEXT));
    if next & 0x8000 != 0 {
        if next <= 0xFFF8 {
            g.set_ds16(s.w(X_NEXT), 0xFFF8);
        }
    } else if add_b(next, width) > 0x1E7 {
        g.set_ds16(s.w(X_NEXT), sub_b(0x1E7, width));
    }
}

/// 11D18h／11E83h：閒置時依兩人位置轉身，再依輸入選動作。
///
/// 轉身比較在 P1 用嚴格大小（`jbe`／`ja`），P2 用 `jb`／`jnb`，相等時 P2 會轉、P1 不會。
pub fn choose_action(g: &mut Game, s: Side) -> Flow<()> {
    g.sync(if s == P1 { 0x11D18 } else { 0x11E83 })?;
    if g.ds8(s.frame(F_FLAGS)) & 2 == 0 {
        return Ok(());
    }
    let o = s.other();
    let beyond = |a: u16, b: u16| if s == P1 { a > b } else { a >= b };
    if g.ds8(s.b(FACING)) == 0 {
        let ax = g.ds16(s.w(LEFT_CLAMPED));
        if beyond(ax, g.ds16(o.w(LEFT_CLAMPED))) {
            let ax = add_b(ax, g.ds8(s.b(WIDTH)));
            let bx = add_b(g.ds16(o.w(LEFT)), g.ds8(o.b(WIDTH)));
            if beyond(ax, bx) {
                g.set_ds8(s.b(FACING), 0xFF);
            }
        }
    } else {
        let ax = add_b(g.ds16(s.w(LEFT)), g.ds8(s.b(WIDTH)));
        let bx = add_b(g.ds16(o.w(LEFT)), g.ds8(o.b(WIDTH)));
        if !beyond(ax, bx) && !beyond(g.ds16(s.w(LEFT_CLAMPED)), g.ds16(o.w(LEFT_CLAMPED))) {
            g.set_ds8(s.b(FACING), 0);
        }
    }
    // 11D77h：按鍵低 4 位元；面向左時對調位元 0 與 1。
    let mut keys = g.ds8(s.b(INPUT)) & 0x0F;
    if g.ds8(s.b(FACING)) != 0 {
        let lr = keys & 3;
        keys = keys & 0xFC | (lr & 1) << 1 | lr >> 1;
    }
    let set = |g: &mut Game, action: u8| {
        g.set_ds8(s.b(ACTION), action);
        g.set_ds8(s.frame(F_TIMER), 0);
        g.set_ds8(s.b(STEP), 0);
    };
    // 對手沒有飛行道具、動作編號小於 1Ah、沒有第二組動作。
    let opponent_idle =
        |g: &Game| g.ds8(o.proj(PR_ACTIVE)) == 0 && g.ds8(o.b(ACTION)) < 0x1A && g.ds8(o.alt(0)) == 0;
    match keys {
        9 => set(g, 5),
        0x0A => set(g, 6),
        5 => set(g, 1),
        6 => {
            let action = if opponent_idle(g) { 1 } else { 8 };
            set(g, action);
        }
        _ => {
            if keys & 8 != 0 {
                set(g, 4);
            }
            if keys & 4 != 0 {
                set(g, 1);
            }
            if keys & 1 != 0 && g.ds8(s.b(ACTION)) != 2 {
                set(g, 2);
            }
            if keys & 2 != 0 {
                if opponent_idle(g) {
                    if g.ds8(s.b(ACTION)) == 3 {
                        return Ok(());
                    }
                    set(g, 3);
                } else {
                    set(g, 7);
                }
            }
        }
    }
    Ok(())
}

/// 每格整理過的按鍵（ds:3EBBh）。
pub const INPUT: u16 = 0x3EBB;

/// 14B02h–14C58h（P2 為 14EB3h–15009h）：飛行道具。
fn advance_projectile(g: &mut Game, s: Side) {
    let active = g.ds8(s.proj(PR_ACTIVE));
    if active == 0 {
        return;
    }
    if active & 0x80 == 0 {
        // 發射。P1 的 y 取 ds:2EE1h 的舊值（14B15h 讀了 2F06h 隨即被覆蓋），
        // P2 先把 2F0Ch 存到 2EF8h 再用。
        let dy0 = if s == P1 {
            g.ds8(s.proj(PR_DY0))
        } else {
            let v = g.ds8(s.spawn(2));
            g.set_ds8(s.proj(PR_DY0), v);
            v
        };
        let y = (dy0 as u16).wrapping_sub(g.ds16(s.w(HEIGHT)));
        g.set_ds16(s.proj(PR_Y), y);
        let off = g.ds8(s.spawn(1));
        let width = g.ds8(s.spawn(5));
        let x = if g.ds8(s.b(FACING)) == 0 {
            add_b(g.ds16(s.w(X)), off)
        } else {
            let x = ((g.ds8(s.frame(F_DX0)) as u16) << 1).wrapping_add(g.ds16(s.w(RIGHT)));
            sub_b(sub_b(x, off), width)
        };
        g.set_ds16(s.proj(PR_X), x);
        g.set_ds8(s.proj(PR_STEP), 0);
        g.set_ds8(s.proj(PR_FRAME + F_TIMER), 0);
        g.set_ds8(s.proj(PR_DX0), off);
        g.set_ds8(s.proj(PR_FACING), g.ds8(s.b(FACING)));
        g.set_ds16(s.proj(PR_WIDTH), width as u16);
        g.set_ds16(s.proj(PR_RIGHT), add_b(width as u16, off));
        g.set_ds8(s.proj(PR_ACTIVE), active | 0x80);
    }
    // 14B7Fh：飛行道具用動作 27h。
    if g.ds8(s.proj(PR_FRAME + F_TIMER)) == 0 {
        let si = frame_addr(g, s, 0x27, g.ds8(s.proj(PR_STEP)));
        g.m.mem.movsb(sf_machine::DATA_SEG, s.proj(PR_FRAME), sf_machine::DATA_SEG, si, 8);
        if g.ds8(s.proj(PR_FRAME)) == 0 {
            g.set_ds8(s.proj(PR_ACTIVE), 0);
            return;
        }
        let raw = g.ds8(s.proj(PR_FRAME + F_TIMER));
        g.set_ds8(s.proj(PR_TIMER_RAW), raw);
        g.set_ds8(s.proj(PR_FRAME + F_TIMER), raw & 0x3F);
        g.set_ds8(s.proj(PR_SUB), 0);
        let dy = g.ds8(s.proj(PR_FRAME + 2));
        let d = dy.wrapping_sub(g.ds8(s.proj(PR_DY0)));
        g.set_ds8(s.proj(PR_DY0), dy);
        g.set_ds16(s.proj(PR_Y), g.ds16(s.proj(PR_Y)).wrapping_add(cbw(d)));
        if g.ds8(s.proj(PR_FACING)) == 0 {
            let dx = g.ds8(s.proj(PR_FRAME + F_DX0));
            let d = dx.wrapping_sub(g.ds8(s.proj(PR_DX0)));
            g.set_ds8(s.proj(PR_DX0), dx);
            g.set_ds16(s.proj(PR_X), g.ds16(s.proj(PR_X)).wrapping_add(cbw(d)));
        }
    }
    // 14BF7h
    if g.ds8(s.proj(PR_SUB)) == 0 {
        let dx = facing_sign(g.ds8(s.proj(PR_FRAME + F_DX)), g.ds8(s.proj(PR_FACING)));
        let x = g.ds16(s.proj(PR_X)).wrapping_add(cbw(dx));
        g.set_ds16(s.proj(PR_X), x);
        // 出了畫面就消失。
        let camera = g.ds16(CAMERA_X);
        let gone = x & 0x8000 != 0
            || x < camera
            || x.wrapping_sub(camera).wrapping_add(g.ds16(s.proj(PR_WIDTH))) > 0x140;
        if gone {
            g.set_ds8(s.proj(PR_ACTIVE), 0);
            return;
        }
    }
    let sub = g.ds8(s.proj(PR_SUB)).wrapping_add(1);
    let limit = g.ds8(s.proj(PR_FRAME + F_SUB));
    g.set_ds8(s.proj(PR_SUB), if sub >= limit { 0 } else { sub });
    let t = g.ds8(s.proj(PR_FRAME + F_TIMER)).wrapping_sub(1);
    g.set_ds8(s.proj(PR_FRAME + F_TIMER), t);
    if t != 0 {
        return;
    }
    let step = g.ds8(s.proj(PR_STEP));
    g.set_ds8(s.proj(PR_STEP), if step & 0xFE != 0 { step.wrapping_add(1) } else { step ^ 1 });
}
