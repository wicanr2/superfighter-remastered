//! 對戰判定：命中（1538Ch）、招式輸入（12202h）、傷害（15BD8h／15C51h）、
//! 受擊反應（15ADBh）、血量扣減（13FECh）與命中停頓（15CCAh）。
//!
//! 原版多數函式有 P1、P2 兩份；這裡以 [`Side`] 寫成一份。`a` 是攻擊方，`v` 是受擊方。
//! 兩份之間的不對稱照原版保留，在分支處註明。語意除註明外都是〔假說〕。

use crate::fighter::{self, Side, P1, P2};
use crate::input::{self, PRESSED};
use crate::{audio, draw, ds, gfx, kbd, launcher, Game};
use sf_machine::Flow;

/// 血量（字組，ds:169Ch，P2 在 169Eh），滿血 7Ch。〔已證實（用法）〕
pub const HEALTH: u16 = 0x169C;
/// 待扣血量（字組，ds:16A0h），每格最多扣 2。〔強推論〕
pub const PENDING: u16 = 0x16A0;
/// 暈眩累積（字組，ds:16A4h），超過 28h 時暈眩。〔強推論〕
pub const STUN: u16 = 0x16A4;
/// 暈眩旗標（字組，ds:16A8h），80h 時動作結束改接動作 0Fh。〔強推論〕
pub const STUN_FLAG: u16 = fighter::PENDING_0F;
/// 這格要套用的受擊動作（ds:1702h，P2 在 1703h），0 表示沒有。〔強推論〕
pub const REACTION: u16 = 0x1702;
/// 本格目前圖號的攻擊旗標（ds:16AEh，P2 在 16AFh）：位元 7 有攻擊範圍、位元 6 無敵、
/// 低 4 位元為範圍編號。〔強推論〕
pub const ATTACK: u16 = 0x16AE;
/// 本格目前圖號的受擊旗標（ds:16B0h，P2 在 16B1h）。〔假說〕
pub const DEFENSE: u16 = 0x16B0;
/// 命中火花：計數 1–5（字組，ds:3EABh，P2 在 3EB1h），x 在 +2，y 在 +4。〔強推論〕
pub const SPARK: u16 = 0x3EAB;
/// 繪製順序（ds:1335h），12202h 依出招的一方設定。
const DRAW_ORDER: u16 = draw::DRAW_ORDER;
/// 招式比對與攻擊範圍借用的暫存（ds:2h、4h、6h、8h）。
const BOX_LEFT: u16 = 0x0002;
const BOX_RIGHT: u16 = 0x0004;
const BOX_TOP: u16 = 0x0006;
const BOX_BOTTOM: u16 = 0x0008;

pub fn spark(s: Side) -> u16 {
    SPARK + 6 * s.0
}

fn add_b(ax: u16, b: u8) -> u16 {
    ax.wrapping_add(b as u16)
}

fn clamp0(v: u16) -> u16 {
    if v & 0x8000 != 0 {
        0
    } else {
        v
    }
}

fn abs16(v: u16) -> u16 {
    if v & 0x8000 != 0 {
        v.wrapping_neg()
    } else {
        v
    }
}

/// 圖號 `sprite` 在 `s` 判定表裡的 4 byte 旗標的位移。
fn sprite_flags(s: Side, sprite: u8) -> u16 {
    s.moves() + 0x48 + ((sprite as u16) << 2)
}

/// 1538Ch：兩方各自檢查本體與飛行道具是否打中對方，最後套用受擊動作。
pub fn resolve_hits(g: &mut Game) -> Flow<()> {
    g.sync(0x1538C)?;
    for s in [P1, P2] {
        g.set_ds8(s.b(REACTION), 0);
    }
    for s in [P1, P2] {
        let at = sprite_flags(s, g.ds8(s.frame(fighter::F_SPRITE))) + (g.ds8(s.frame(fighter::F_FLAGS)) & 1) as u16;
        g.set_ds8(s.b(ATTACK), g.ds8(at));
        g.set_ds8(s.b(DEFENSE), g.ds8(at + 2));
    }
    for a in [P1, P2] {
        let v = a.other();
        if g.ds8(a.b(fighter::NO_DX)) == 0 {
            if g.ds8(v.b(ATTACK)) & 0x40 != 0 {
                continue;
            }
            if g.ds8(a.b(ATTACK)) & 0x80 != 0 {
                body_hit(g, a);
            }
        }
        projectile_hit(g, a);
    }
    for v in [P1, P2] {
        let r = g.ds8(v.b(REACTION));
        if r == 0 {
            continue;
        }
        let a = v.other();
        set_action(g, v, r);
        g.set_ds8(v.frame(fighter::F_FLAGS), 0);
        g.set_ds8(v.b(fighter::FACING), g.ds8(a.b(fighter::FACING)) ^ 0xFF);
        g.set_ds8(v.b(PRESSED), 0);
        g.set_ds8(0x15A6 + v.0, 0);
        g.set_ds16(a.w(STUN), 0);
        g.set_ds16(a.w(STUN_FLAG), 0);
    }
    Ok(())
}

/// 依攻擊方位置與朝向，把攻擊範圍表第 `index` 項換算成場景座標，寫入 ds:2h–8h。
/// 回傳表項位移。
fn attack_box(g: &mut Game, a: Side, index: u8) -> u16 {
    let t = a.moves() + 0x168 + ((index & 0x0F) as u16) * 8;
    let mut left = g.ds8(t) as u16;
    let top = g.ds8(t + 1) as u16;
    let mut right = g.ds8(t + 2) as u16;
    let bottom = g.ds8(t + 3) as u16;
    if g.ds8(a.b(fighter::FACING)) == 0 {
        left = g.ds16(a.w(fighter::X)).wrapping_add(left);
        right = right.wrapping_add(left);
    } else {
        let ax = ((g.ds8(a.frame(fighter::F_DX0)) as u16) << 1).wrapping_add(g.ds16(a.w(fighter::RIGHT)));
        let (ax, borrow) = ax.overflowing_sub(left);
        let ax = ax.wrapping_sub(right).wrapping_sub(borrow as u16);
        right = right.wrapping_add(ax);
        left = clamp0(ax);
    }
    left = clamp0(left);
    right = clamp0(right);
    let top = top.wrapping_sub(g.ds16(a.w(fighter::HEIGHT)));
    g.set_ds16(BOX_LEFT, left);
    g.set_ds16(BOX_RIGHT, right);
    g.set_ds16(BOX_TOP, top);
    g.set_ds16(BOX_BOTTOM, bottom.wrapping_add(top));
    t
}

/// 範圍與受擊方本體重疊。`margin` 是下緣內縮量，`touch` 為真時右緣相等也算重疊。
fn overlaps(g: &Game, v: Side, margin: u16, touch: bool) -> bool {
    if g.ds16(v.w(fighter::LEFT_CLAMPED)) > g.ds16(BOX_RIGHT) {
        return false;
    }
    let right = add_b(g.ds16(v.w(fighter::RIGHT)), g.ds8(v.frame(fighter::F_DX0)));
    let left = g.ds16(BOX_LEFT);
    if right < left || (!touch && right == left) {
        return false;
    }
    let top = g.ds16(v.w(draw::TOP));
    if g.ds16(BOX_BOTTOM) <= top {
        return false;
    }
    g.ds16(BOX_TOP) <= add_b(top, g.ds8(v.b(fighter::HEIGHT_PX))).wrapping_sub(margin)
}

/// 15540h／157D7h 之後：本體命中。
fn body_hit(g: &mut Game, a: Side) {
    let v = a.other();
    let t = attack_box(g, a, g.ds8(a.b(ATTACK)));
    if !overlaps(g, v, 0, false) {
        return;
    }
    add8(g, a.b(fighter::NO_DX), 1);
    g.set_ds16(spark(a), 1);
    let x = clamp0(g.ds16(P1.w(fighter::LEFT))).max(clamp0(g.ds16(P2.w(fighter::LEFT))));
    g.set_ds16(spark(a) + 2, x.wrapping_sub(8));
    let y = g.ds16(P1.w(draw::TOP)).max(g.ds16(P2.w(draw::TOP)));
    g.set_ds16(spark(a) + 4, clamp0(y));
    g.set_ds8(v.b(fighter::PUSH), 1);
    // 受擊方貼近場景邊緣時攻擊方也被推開。P2 打 P1 時以 `sbb` 減 1E0h，帶入前一個加法的進位。
    let d = if g.ds8(v.b(fighter::FACING)) == 0 {
        g.ds16(v.w(fighter::LEFT))
    } else {
        let (sum, carry) = (g.ds8(v.b(fighter::WIDTH)) as u16).overflowing_add(g.ds16(v.w(fighter::LEFT)));
        let borrow = if a == P2 { carry as u16 } else { 0 };
        sum.wrapping_sub(0x1E0).wrapping_sub(borrow)
    };
    if abs16(d) <= 0x10 {
        g.set_ds8(a.b(fighter::PUSH), 1);
    }
    damage(g, v, 0);
    let dying = g.ds16(v.w(PENDING)) >= g.ds16(v.w(HEALTH));
    let mut al = g.ds8(t + 4);
    if al == 0 {
        let act = g.ds8(v.b(fighter::ACTION));
        al = if !dying && (act == 7 || act == 8) { 0 } else { g.ds8(t + 5) };
    } else if g.ds16(v.w(STUN_FLAG)) & 0x80 != 0 {
        al = 0x0C;
    } else if dying {
        voice(g, v);
        g.set_ds8(v.b(REACTION), 0x0C);
        return;
    } else {
        let cx = g.ds16(spark(a));
        let (r, cx) = reaction_for(g, v, al, cx);
        g.set_ds16(spark(a), cx);
        al = r;
    }
    if al == 0 {
        audio::play_effect(g, 2);
        return;
    }
    g.set_ds8(v.b(REACTION), al);
    audio::play_effect(g, if g.ds8(a.b(fighter::ACTION)) >= 0x22 { 3 } else { 1 });
}

/// 155DDh／15933h：飛行道具命中。範圍原點取自道具，下緣內縮 10h，右緣相等也算命中。
fn projectile_hit(g: &mut Game, a: Side) {
    let v = a.other();
    if g.ds8(a.proj(fighter::PR_ACTIVE)) == 0 {
        return;
    }
    let sprite = g.ds8(a.proj(fighter::PR_FRAME + fighter::F_SPRITE));
    let flag = g.ds8(a.proj(fighter::PR_FRAME + fighter::F_FLAGS)) & 1;
    let at = g.ds8(sprite_flags(a, sprite) + flag as u16);
    if at & 0x80 == 0 {
        return;
    }
    let t = a.moves() + 0x168 + ((at & 0x0F) as u16) * 8;
    let left = g.ds8(t) as u16;
    let top = g.ds8(t + 1) as u16;
    let right = g.ds8(t + 2) as u16;
    let bottom = g.ds8(t + 3) as u16;
    let ax = if g.ds8(a.proj(fighter::PR_FACING)) != 0 {
        let (ax, borrow) = g.ds16(a.proj(fighter::PR_RIGHT)).overflowing_sub(left);
        ax.wrapping_sub(right).wrapping_sub(borrow as u16).wrapping_add(g.ds16(a.proj(fighter::PR_X)))
    } else {
        left.wrapping_sub(g.ds8(a.proj(fighter::PR_FRAME + 1)) as u16).wrapping_add(g.ds16(a.proj(fighter::PR_X)))
    };
    let ax = clamp0(ax);
    g.set_ds16(BOX_LEFT, ax);
    g.set_ds16(BOX_RIGHT, right.wrapping_add(ax));
    let top = top
        .wrapping_sub(g.ds8(a.proj(fighter::PR_FRAME + 2)) as u16)
        .wrapping_add(g.ds16(a.proj(fighter::PR_Y)));
    g.set_ds16(BOX_TOP, top);
    g.set_ds16(BOX_BOTTOM, bottom.wrapping_add(top));
    if !overlaps(g, v, 0x10, true) {
        return;
    }
    g.set_ds8(v.b(fighter::PUSH), 1);
    g.set_ds8(a.proj(fighter::PR_FRAME + fighter::F_TIMER), 0);
    g.set_ds8(a.proj(fighter::PR_STEP), 2);
    damage(g, v, 0x27);
    let mut al = g.ds8(t + 4);
    if al == 0 {
        al = g.ds8(t + 5);
    } else if g.ds16(v.w(PENDING)) >= g.ds16(v.w(HEALTH)) {
        voice(g, v);
        al = 0x0C;
    } else {
        al = reaction_for(g, v, al, 0).0;
    }
    if al == 0 {
        audio::play_effect(g, 2);
        return;
    }
    g.set_ds8(v.b(REACTION), al);
    audio::play_effect(g, 3);
}

fn add8(g: &mut Game, a: u16, d: u8) {
    g.set_ds8(a, g.ds8(a).wrapping_add(d));
}

/// 受擊方的角色語音（ds:3F5Eh 以角色編號索引）。
fn voice(g: &mut Game, v: Side) {
    let id = g.ds16(v.w(ds::FIGHTER_P1));
    let n = g.ds8(fighter::VOICE.wrapping_add(id));
    audio::play_effect(g, n as u16);
}

/// 以受擊方目前的圖號旗標、高度與動作呼叫 15ADBh。
fn reaction_for(g: &Game, v: Side, kind: u8, cx: u16) -> (u8, u16) {
    let ah = g.ds8(sprite_flags(v, g.ds8(v.frame(fighter::F_SPRITE))));
    let height = g.ds16(v.w(fighter::HEIGHT));
    reaction(kind, ah, height, g.ds8(v.b(fighter::ACTION)), cx)
}

/// 15ADBh：受擊種類 `kind` 換成受擊動作。`ah` 是受擊方圖號旗標（位元 5），`height` 非 0
/// 表示在空中，`action` 是受擊方目前動作（7、8 為防禦）。種類 3、7 在空中時另把 cx 清 0。
pub fn reaction(kind: u8, ah: u8, height: u16, action: u8, cx: u16) -> (u8, u16) {
    let air = height != 0;
    let pick = |base: u8| if ah & 0x20 != 0 { 9 } else { base };
    let guard78 = action == 7 || action == 8;
    match kind {
        1 => (if air { 0x0D } else if guard78 { 0 } else { pick(0x0A) }, cx),
        2 => (if air { 0x0D } else if guard78 { 0 } else { pick(0x0B) }, cx),
        3 if air => (0, 0),
        3 => (if action == 8 { 0 } else { pick(0x0B) }, cx),
        4 => (if air { 0x0D } else if action == 7 { 0 } else { pick(0x0A) }, cx),
        5 => (if air { 0x0C } else if guard78 { 0 } else { pick(0x0A) }, cx),
        6 => (if air { 0x0C } else if action == 7 { 0 } else { pick(0x0A) }, cx),
        7 if air => (0, 0),
        7 => (if action == 8 { 0 } else { 0x0C }, cx),
        _ => (kind, cx),
    }
}

/// 15C51h（受擊方 P1）／15BD8h（P2）：依攻擊方的動作（`action` 為 0 時取目前動作或第二組
/// 動作）與受擊方圖號的受擊欄查傷害，累加到待扣血量與暈眩值。待扣達到血量時設倒地旗標。
pub fn damage(g: &mut Game, v: Side, action: u16) {
    let a = v.other();
    let column = g.ds8(sprite_flags(v, g.ds8(v.frame(fighter::F_SPRITE))) + 2) & 0x0F;
    let mut bx = action;
    if bx == 0 {
        bx = g.ds8(a.b(fighter::ACTION)) as u16;
        let alt = g.ds8(a.alt(0));
        if alt != 0 {
            bx = alt as u16;
        }
    }
    let bx = bx.checked_sub(0x1A).unwrap_or(0);
    let bx = (bx << 4).wrapping_add(column as u16);
    let cx = g.ds8(a.moves() + 0x1E8 + bx) as u16;
    g.set_ds16(v.w(STUN), g.ds16(v.w(STUN)).wrapping_add(cx));
    // 15C95h／15C1Ch `add cx, [16A0h／16A2h]` 之前：練習模式在這裡擋下傷害。
    let cx = crate::training::block_damage(g, v, cx);
    // 同一位置：通關輔助（規格 055）。
    let cx = crate::assist::damage(g, v, cx);
    let cx = cx.wrapping_add(g.ds16(v.w(PENDING)));
    g.set_ds16(v.w(PENDING), cx);
    if cx >= g.ds16(v.w(HEALTH)) {
        g.set_ds16(v.w(PENDING), g.ds16(v.w(HEALTH)));
        g.set_ds8(v.b(fighter::KO), 1);
    }
    g.set_ds16(v.w(STUN_FLAG), 0);
    if g.ds16(v.w(STUN)) > 0x28 {
        g.set_ds16(v.w(STUN_FLAG), 0x80);
        g.set_ds16(v.w(STUN), 0);
    }
}

/// 124E5h／124FDh：換動作，從第 0 格開始，結束第二組動作。
pub fn set_action(g: &mut Game, s: Side, action: u8) {
    g.set_ds8(s.b(fighter::ACTION), action);
    g.set_ds8(s.frame(fighter::F_TIMER), 0);
    g.set_ds8(s.b(fighter::STEP), 0);
    g.set_ds8(s.alt(0), 0);
    let f = g.ds8(s.frame(fighter::F_FLAGS)) & 0xFB;
    g.set_ds8(s.frame(fighter::F_FLAGS), f);
}

/// 12202h：先 P2 後 P1，處理可出招動作格（旗標位元 2）時新按下的按鍵。
pub fn special_moves(g: &mut Game) -> Flow<()> {
    g.sync(0x12202)?;
    for s in [P2, P1] {
        if g.ds8(s.frame(fighter::F_FLAGS)) & 4 == 0 || g.ds8(s.b(PRESSED)) & 0xF0 == 0 {
            continue;
        }
        g.set_ds8(DRAW_ORDER, (s == P2) as u8);
        if let Some(entry) = match_move(g, s) {
            if start_move(g, s, entry)? {
                continue;
            }
        }
        basic_attack(g, s)?;
    }
    Ok(())
}

/// 招式成立就出招並回傳真；條件不符回傳假，改走一般攻擊。
fn start_move(g: &mut Game, s: Side, entry: u16) -> Flow<bool> {
    let v = s.other();
    let mut flags = g.ds8(entry + 2);
    if flags & 0x80 != 0 {
        // 投技：受擊方無敵或受擊旗標位元 4 時不成立。
        if g.ds8(v.b(DEFENSE)) & 0x10 != 0 || g.ds8(v.b(ATTACK)) & 0x40 != 0 {
            return Ok(false);
        }
        grab(g, s, flags);
        let r = g.ds8(v.b(REACTION));
        if r == 0 {
            return Ok(false);
        }
        set_action(g, v, r);
        let mut f = g.ds8(s.b(fighter::FACING));
        if g.ds8(entry + 2) & 0x40 != 0 {
            f ^= 0xFF;
        }
        g.set_ds8(v.b(fighter::FACING), f);
        g.set_ds16(v.w(fighter::X), g.ds16(s.w(fighter::X)));
        g.set_ds16(v.w(fighter::HEIGHT), g.ds16(s.w(fighter::HEIGHT)));
        let d = g.ds8(s.frame(fighter::F_DX0)).wrapping_sub(g.ds8(v.frame(fighter::F_DX0)));
        let right = ((d as i8 as i16 as u16) << 1).wrapping_add(g.ds16(s.w(fighter::RIGHT)));
        g.set_ds16(v.w(fighter::RIGHT), right);
        g.set_ds8(v.b(fighter::PREV_DX), g.ds8(v.frame(fighter::F_DX0)));
        for side in [s, v] {
            let f = g.ds8(side.frame(fighter::F_FLAGS)) & 0xFD;
            g.set_ds8(side.frame(fighter::F_FLAGS), f);
        }
        damage(g, v, g.ds8(entry) as u16);
        g.set_ds16(v.w(STUN), 0);
        g.set_ds16(v.w(STUN_FLAG), 0);
        flags = g.ds8(entry + 2);
    }
    // 位元 4、5：30h 不限，20h 限空中，其他限地面。
    let height = g.ds16(s.w(fighter::HEIGHT));
    let ok = match flags & 0x30 {
        0x30 => true,
        0x20 => height != 0,
        _ => height == 0,
    };
    if !ok {
        return Ok(false);
    }
    set_action(g, s, g.ds8(entry));
    let mut sample = g.ds8(entry + 0x0B);
    if sample != 0 {
        // 只有 P2 這份把位元 6 換成位元 7（P2 的語音放在另一個音效庫）。
        if s == P2 && sample & 0x40 != 0 {
            sample ^= 0xC0;
        }
        audio::play_sample(g, sample as u16, 3, 1);
    }
    let f = g.ds8(s.frame(fighter::F_FLAGS)) & 0xF9;
    g.set_ds8(s.frame(fighter::F_FLAGS), f);
    Ok(true)
}

/// 122E7h／12455h：一般攻擊。按鍵位元 4、5 各查一張以目前動作（0–8）索引的表；
/// ds:3F91h 非 0 的動作在空中改用第二組動作，在地面換成 1Bh 或 1Eh。
fn basic_attack(g: &mut Game, s: Side) -> Flow<()> {
    let pressed = g.ds8(s.b(PRESSED));
    let (table, ground) = if pressed & 0x10 != 0 {
        (0x3F7Fu16, 0x1Bu8)
    } else if pressed & 0x20 != 0 {
        (0x3F88, 0x1E)
    } else {
        return Ok(());
    };
    let act = g.ds8(s.b(fighter::ACTION));
    if act > 8 {
        return Ok(());
    }
    let mut al = g.ds8(table + act as u16);
    if g.ds8(0x3F91 + act as u16) != 0 {
        if g.ds16(s.w(fighter::HEIGHT)) == 0 {
            al = ground;
        } else {
            g.set_ds8(s.alt(0), al);
            g.set_ds8(s.alt(1), 0);
            fighter::alt_frame(g, s);
            return finish_basic(g, s);
        }
    }
    g.set_ds8(s.b(fighter::ACTION), al);
    g.set_ds8(s.frame(fighter::F_TIMER), 0);
    g.set_ds8(s.b(fighter::STEP), 0);
    finish_basic(g, s)
}

fn finish_basic(g: &mut Game, s: Side) -> Flow<()> {
    let f = g.ds8(s.frame(fighter::F_FLAGS)) & 0xFD;
    g.set_ds8(s.frame(fighter::F_FLAGS), f);
    audio::play_effect(g, 0);
    Ok(())
}

/// 128CDh／1294Bh（SF.COM 補丁後）：從最新的方向歷史往回比對招式表。每項第 3 byte 是按鍵
/// 位元，第 4 byte 起是期待的方向序列（0 結束）；位元 7 的項只要求任一位元相符。比對本身由
/// INT 62h 完成。成立時回傳表項位移。
fn match_move(g: &mut Game, s: Side) -> Option<u16> {
    let mut si = g.ds16(s.w(input::HISTORY_POS));
    if si == 0 {
        si = 0x10;
    }
    g.set_ds16(0x0002, si.wrapping_sub(1));
    let mut bx = s.moves();
    loop {
        if g.ds8(bx) == 0 {
            return None;
        }
        if entry_matches(g, s, bx) {
            return Some(bx);
        }
        bx = bx.wrapping_add(0x0C);
    }
}

fn entry_matches(g: &mut Game, s: Side, bx: u16) -> bool {
    let mut si = g.ds16(0x0002);
    if g.ds8(s.b(PRESSED)) & 0xF0 != g.ds8(bx + 3) {
        return false;
    }
    let mut di = 4u16;
    loop {
        let mut al = g.ds8(input::history(s).wrapping_add(si));
        if g.ds8(s.b(fighter::FACING)) != 0 {
            al = al & 0xFC | (al & 1) << 1 | (al & 2) >> 1;
        }
        let want = g.ds8(bx.wrapping_add(di));
        if want == 0 {
            return true;
        }
        if want & 0x80 != 0 {
            if want & al == 0 {
                return false;
            }
            al = 0xFF;
        }
        let (r, next) = launcher::int62(&g.m.mem, al, bx, di, si);
        si = next;
        match r {
            0 => return false,
            1 => si = 0x10,
            _ => {}
        }
        si = si.wrapping_sub(1);
        di = di.wrapping_add(1);
    }
}

/// 1265Fh（攻擊方 P1）／12796h（P2）：投技範圍。成立時攻擊方停止位移，受擊動作寫入
/// ds:1702h + 受擊方。
fn grab(g: &mut Game, a: Side, flags: u8) {
    let v = a.other();
    g.set_ds8(v.b(REACTION), 0);
    let h1 = g.ds16(P1.w(fighter::HEIGHT));
    let h2 = g.ds16(P2.w(fighter::HEIGHT));
    let ok = match flags & 0x30 {
        0x30 => true,
        0x20 => h1 != 0 && h2 != 0,
        _ => h1 | h2 == 0,
    };
    if !ok {
        return;
    }
    let t = attack_box(g, a, flags);
    if !overlaps(g, v, 0, false) {
        return;
    }
    add8(g, a.b(fighter::NO_DX), 1);
    let al = g.ds8(t + 4);
    let r = if al == 0 { g.ds8(t + 5) } else { reaction_for(g, v, al, 0).0 };
    g.set_ds8(v.b(REACTION), r);
}

/// 13FECh：暈眩值每 16 格減 1，旗標計數超過 44h 時兩者清 0；待扣血量每格最多扣 2，
/// 每扣 1 先在血條畫一格（ADh）。
pub fn drain_health(g: &mut Game) -> Flow<()> {
    g.sync(0x13FEC)?;
    for s in [P1, P2] {
        if g.ds16(s.w(STUN)) != 0 {
            if g.ds16(ds::FRAME_COUNTER) & 0x0F == 0x0F {
                g.set_ds16(s.w(STUN), g.ds16(s.w(STUN)).wrapping_sub(1));
            }
            let n = g.ds16(s.w(STUN_FLAG)).wrapping_add(1);
            g.set_ds16(s.w(STUN_FLAG), n);
            if n > 0x44 {
                g.set_ds16(s.w(STUN), 0);
                g.set_ds16(s.w(STUN_FLAG), 0);
            }
        }
        for _ in 0..2 {
            if g.ds16(s.w(PENDING)) & 0xFF == 0 {
                break;
            }
            health_mark(g, s, 0xAD);
            g.set_ds16(s.w(PENDING), g.ds16(s.w(PENDING)).wrapping_sub(1));
            g.set_ds16(s.w(HEALTH), g.ds16(s.w(HEALTH)).wrapping_sub(1));
        }
    }
    Ok(())
}

/// 1409Bh／140BDh／140DDh：在介面疊圖的血條位置畫一條 6 列高的直線。P1 由 90CFh 往左，
/// P2 由 90F0h 往右，依目前血量定位。
fn health_mark(g: &mut Game, s: Side, colour: u8) {
    let es = g.ds16(ds::SCREEN_BUF_SEG).wrapping_add(0x1000);
    let health = g.ds16(s.w(HEALTH));
    let mut di = if s == P1 { 0x90CFu16.wrapping_sub(health) } else { 0x90F0u16.wrapping_add(health) };
    for _ in 0..6 {
        g.m.mem.w8(es, di, colour);
        di = di.wrapping_add(0x140);
    }
}

/// 140DDh：回血時兩條血條各補一格（AEh）。
pub fn refill_marks(g: &mut Game) -> Flow<()> {
    g.sync(0x140DD)?;
    for s in [P1, P2] {
        health_mark(g, s, 0xAE);
    }
    Ok(())
}

/// 15CCAh：命中停頓。有人倒地時（ds:3EF1h 位元 0 未設）停 3 個 tick；火花剛出現第 2 格時停 5 個。
pub fn hit_pause(g: &mut Game) -> Flow<()> {
    g.sync(0x15CCA)?;
    if g.ds8(kbd::KO_P1) | g.ds8(kbd::KO_P2) != 0 {
        if g.ds8(kbd::BATTLE_FLAGS) & 1 == 0 {
            gfx::wait_ticks(g, 3)?;
        }
        return Ok(());
    }
    if g.ds16(spark(P1)) | g.ds16(spark(P2)) == 2 {
        gfx::wait_ticks(g, 5)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaction_follows_15adb() {
        assert_eq!(reaction(1, 0, 0, 0, 5), (0x0A, 5));
        assert_eq!(reaction(1, 0x20, 0, 0, 5), (9, 5));
        assert_eq!(reaction(1, 0, 1, 7, 5), (0x0D, 5));
        assert_eq!(reaction(2, 0, 0, 8, 5), (0, 5));
        assert_eq!(reaction(3, 0, 3, 0, 5), (0, 0));
        assert_eq!(reaction(3, 0, 0, 7, 5), (0x0B, 5));
        assert_eq!(reaction(4, 0, 0, 8, 5), (0x0A, 5));
        assert_eq!(reaction(6, 0, 2, 0, 5), (0x0C, 5));
        assert_eq!(reaction(7, 0x20, 0, 0, 5), (0x0C, 5));
        assert_eq!(reaction(7, 0, 1, 0, 5), (0, 0));
        assert_eq!(reaction(9, 0, 0, 0, 5), (9, 5));
    }
}
