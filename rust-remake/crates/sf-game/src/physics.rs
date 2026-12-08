//! 129C9h：兩名角色的推擠與鏡頭捲動。
//!
//! 先把兩人依左右重排到暫存區 ds:16BEh–16D4h（左方一組、右方一組），依各自的
//! 移動目標（待夾限的 x）與目前左緣處理互推與鏡頭，最後依左右寫回。動作格旗標
//! bit 7 的一方先由 130F8h 貼到對手身邊（投技之類）。分支照原版逐條保留。

use crate::fighter::{self, Side, P1, P2};
use crate::Game;
use sf_machine::Flow;

// 暫存區（左方 L、右方 R）。
const L_TARGET: u16 = 0x16BE;
const L_LEFT: u16 = 0x16C0;
const L_WIDTH: u16 = 0x16C2;
const L_DX0: u16 = 0x16C4;
const L_X: u16 = 0x16C6;
const R_TARGET: u16 = 0x16C8;
const R_LEFT: u16 = 0x16CA;
const R_WIDTH: u16 = 0x16CC;
const R_DX0: u16 = 0x16CE;
const R_X: u16 = 0x16D0;
const L_CLAMPED: u16 = 0x16D2;
const R_CLAMPED: u16 = 0x16D4;
/// 兩人面對面且上下重疊超過 8 列（ds:1336h）。〔強推論〕
pub const OVERLAP: u16 = 0x1336;
const CAM: u16 = fighter::CAMERA_X;
/// 130F8h 借用的暫存（ds:2h、ds:4h）。
const SCRATCH_A: u16 = 0x0002;
const SCRATCH_B: u16 = 0x0004;

fn rd(g: &Game, a: u16) -> u16 {
    g.ds16(a)
}

fn wr(g: &mut Game, a: u16, v: u16) {
    g.set_ds16(a, v);
}

fn overlap(g: &Game) -> bool {
    g.ds16(OVERLAP) & 0xFF != 0
}

/// 129C9h。
pub fn resolve(g: &mut Game) -> Flow<()> {
    g.sync(0x129C9)?;
    for s in [P1, P2] {
        if g.ds8(s.frame(fighter::F_FLAGS)) & 0x80 != 0 {
            grab(g, s);
        }
    }
    for s in [P1, P2] {
        let top = (g.ds8(s.frame(2)) as u16).wrapping_sub(g.ds16(s.w(fighter::HEIGHT)));
        g.set_ds16(s.w(crate::draw::TOP), top);
    }
    wr(g, OVERLAP, 0);
    let p1_left = rd(g, P1.w(fighter::LEFT_CLAMPED)) <= rd(g, P2.w(fighter::LEFT_CLAMPED));
    let (l, r) = if p1_left { (P1, P2) } else { (P2, P1) };
    wr(g, L_WIDTH, g.ds8(l.b(fighter::WIDTH)) as u16);
    wr(g, R_WIDTH, g.ds8(r.b(fighter::WIDTH)) as u16);
    wr(g, L_DX0, g.ds8(l.frame(fighter::F_DX0)) as u16);
    wr(g, R_DX0, g.ds8(r.frame(fighter::F_DX0)) as u16);
    wr(g, L_X, rd(g, l.w(fighter::X)));
    wr(g, R_X, rd(g, r.w(fighter::X)));
    wr(g, L_TARGET, rd(g, l.w(fighter::X_NEXT)));
    wr(g, L_LEFT, rd(g, l.w(fighter::LEFT)));
    wr(g, R_TARGET, rd(g, r.w(fighter::X_NEXT)));
    wr(g, R_LEFT, rd(g, r.w(fighter::LEFT)));
    wr(g, L_CLAMPED, rd(g, l.w(fighter::LEFT_CLAMPED)));
    wr(g, R_CLAMPED, rd(g, r.w(fighter::LEFT_CLAMPED)));
    // 12AC4h：左方面向右、右方面向左，且兩人都沒有動作格旗標 bit 5 時，量上下重疊。
    if g.ds8(l.b(fighter::FACING)) == 0 && g.ds8(r.b(fighter::FACING)) != 0 {
        let flags = g.ds8(P1.frame(fighter::F_FLAGS)) | g.ds8(P2.frame(fighter::F_FLAGS));
        if flags & 0x20 == 0 {
            let t1 = rd(g, P1.w(crate::draw::TOP));
            let t2 = rd(g, P2.w(crate::draw::TOP));
            let top = if t2 > t1 { t2 } else { t1 };
            let b1 = (g.ds8(P1.b(fighter::HEIGHT_PX)) as u16).wrapping_add(t1);
            let b2 = (g.ds8(P2.b(fighter::HEIGHT_PX)) as u16).wrapping_add(t2);
            let bottom = if b1 > b2 { b2 } else { b1 };
            if let Some(d) = bottom.checked_sub(top) {
                if d > 8 {
                    wr(g, OVERLAP, 1);
                }
            }
        }
    }
    move_left_fighter(g);
    move_right_fighter(g);
    write_back(g);
    Ok(())
}

/// 12D42h／12F8Ah：由左緣算回兩人的 x。
fn update_x(g: &mut Game) {
    wr(g, L_X, rd(g, L_LEFT).wrapping_sub(rd(g, L_DX0)));
    wr(g, R_X, rd(g, R_LEFT).wrapping_sub(rd(g, R_DX0)));
}

/// 12B08h：左方。
fn move_left_fighter(g: &mut Game) {
    let target = rd(g, L_TARGET);
    let left = rd(g, L_LEFT);
    if target == left {
        return;
    }
    if target > left {
        left_moves_right(g);
    } else {
        left_moves_left(g);
    }
    update_x(g);
}

/// 12B19h：左方往右。
fn left_moves_right(g: &mut Game) {
    let cam = rd(g, CAM);
    if cam > 0x9E {
        if !overlap(g) {
            wr(g, L_LEFT, rd(g, L_TARGET));
            return;
        }
        if rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT)) <= rd(g, R_LEFT) {
            let (ax, borrow) = rd(g, L_WIDTH).wrapping_add(rd(g, L_TARGET)).overflowing_sub(rd(g, R_LEFT));
            if borrow {
                wr(g, L_LEFT, rd(g, L_TARGET));
                return;
            }
            wr(g, L_LEFT, rd(g, L_TARGET).wrapping_sub(ax));
        }
        // 12B53h：右方被推，最多推到 1DFh。
        let (room, borrow) = 0x1DFu16.overflowing_sub(rd(g, R_WIDTH).wrapping_add(rd(g, R_LEFT)));
        if borrow {
            return;
        }
        let mut d = rd(g, L_TARGET).wrapping_sub(rd(g, L_LEFT));
        if d >= room {
            d = room;
        }
        add(g, R_LEFT, d);
        add(g, R_TARGET, d);
        add(g, L_LEFT, d);
        return;
    }
    // 12B89h
    if cam.wrapping_add(0x40) > rd(g, L_LEFT) {
        // 12C35h：靠近鏡頭左緣時鏡頭跟一半。
        if overlap(g) && rd(g, L_LEFT).wrapping_add(rd(g, L_WIDTH)) > rd(g, R_LEFT) {
            let d = rd(g, L_TARGET).wrapping_sub(rd(g, L_LEFT));
            add(g, R_LEFT, d);
            add(g, R_TARGET, d);
        }
        let d = rd(g, L_TARGET).wrapping_sub(rd(g, L_LEFT)) >> 1;
        add(g, CAM, d);
        if rd(g, CAM) > 0x9F {
            wr(g, CAM, 0x9F);
        }
        wr(g, L_LEFT, rd(g, L_TARGET));
        return;
    }
    if !overlap(g) {
        wr(g, L_LEFT, rd(g, L_TARGET));
        return;
    }
    if rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT)) <= rd(g, R_LEFT) {
        let (ax, borrow) = rd(g, L_WIDTH).wrapping_add(rd(g, L_TARGET)).overflowing_sub(rd(g, R_LEFT));
        if borrow {
            wr(g, L_LEFT, rd(g, L_TARGET));
            return;
        }
        wr(g, L_LEFT, rd(g, L_TARGET).wrapping_sub(ax));
    }
    // 12BCAh
    if rd(g, R_WIDTH).wrapping_add(rd(g, R_LEFT)) <= cam.wrapping_add(0x100) {
        let d = rd(g, L_TARGET).wrapping_sub(rd(g, L_LEFT));
        add(g, R_LEFT, d);
        add(g, R_TARGET, d);
        wr(g, L_LEFT, rd(g, L_TARGET));
        return;
    }
    // 12BFDh：推著右方一起捲動鏡頭。
    let d = rd(g, L_TARGET).wrapping_sub(rd(g, L_LEFT));
    let mut bx = d;
    let c = d.wrapping_add(rd(g, CAM));
    wr(g, CAM, c);
    if c >= 0x9F {
        wr(g, CAM, 0x9F);
    }
    let (over, borrow) = rd(g, R_WIDTH).wrapping_add(rd(g, R_LEFT)).overflowing_sub(0x1DF);
    if !borrow {
        bx = bx.wrapping_sub(over);
    }
    add(g, R_LEFT, bx);
    add(g, R_TARGET, bx);
    add(g, L_LEFT, bx);
}

/// 12C7Dh：左方往左。
fn left_moves_left(g: &mut Game) {
    let cam = rd(g, CAM);
    if cam == 0 {
        if rd(g, L_TARGET) & 0x8000 != 0 {
            wr(g, L_TARGET, rd(g, L_LEFT));
        }
        wr(g, L_LEFT, rd(g, L_TARGET));
        return;
    }
    if cam.wrapping_add(0x40) <= rd(g, L_LEFT) {
        let mut ax = rd(g, L_TARGET);
        if ax & 0x8000 != 0 {
            ax = 0;
        }
        if ax < cam {
            ax = cam;
        }
        wr(g, L_LEFT, ax);
        return;
    }
    // 12CC2h
    let right = rd(g, R_WIDTH).wrapping_add(rd(g, R_LEFT));
    let d = if right > cam.wrapping_add(0x100) {
        if right > cam.wrapping_add(0x13F) {
            if cam >= rd(g, L_TARGET) {
                wr(g, L_TARGET, cam);
            }
            wr(g, L_LEFT, rd(g, L_TARGET));
            return;
        }
        rd(g, L_LEFT).wrapping_sub(rd(g, L_TARGET)) >> 1
    } else {
        rd(g, L_LEFT).wrapping_sub(rd(g, L_TARGET))
    };
    // 12D08h
    let (c, borrow) = rd(g, CAM).overflowing_sub(d);
    wr(g, CAM, if borrow { 0 } else { c });
    let bx = rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH));
    if bx > rd(g, CAM).wrapping_add(0x13F) {
        wr(g, CAM, bx.wrapping_sub(0x13F));
    }
    if rd(g, CAM) > rd(g, L_TARGET) {
        wr(g, L_TARGET, rd(g, CAM));
    }
    wr(g, L_LEFT, rd(g, L_TARGET));
}

/// 12D56h：右方。
fn move_right_fighter(g: &mut Game) {
    let target = rd(g, R_TARGET);
    let left = rd(g, R_LEFT);
    if target == left {
        return;
    }
    if target < left {
        right_moves_left(g);
    } else {
        right_moves_right(g);
    }
    update_x(g);
}

/// 12D67h：右方往左。
fn right_moves_left(g: &mut Game) {
    let cam = rd(g, CAM);
    if cam == 0 {
        if overlap(g) {
            let ax = rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT));
            if ax <= rd(g, R_LEFT) {
                if ax < rd(g, R_TARGET) {
                    wr(g, R_LEFT, rd(g, R_TARGET));
                    return;
                }
                wr(g, R_LEFT, ax);
            }
            // 12D97h
            if rd(g, L_LEFT) & 0x8000 != 0 {
                return;
            }
            let d = rd(g, R_LEFT).wrapping_sub(rd(g, R_TARGET));
            let (v, borrow) = rd(g, L_LEFT).overflowing_sub(d);
            wr(g, L_LEFT, v);
            if borrow {
                wr(g, R_TARGET, v.wrapping_add(rd(g, L_WIDTH)));
                wr(g, L_LEFT, 0);
            }
        }
        wr(g, R_LEFT, rd(g, R_TARGET));
        return;
    }
    // 12DC8h
    if rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH)) > cam.wrapping_add(0x100) {
        // 12E58h
        if overlap(g) && rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT)) > rd(g, R_LEFT) {
            let d = rd(g, R_LEFT).wrapping_sub(rd(g, R_TARGET));
            sub(g, L_LEFT, d);
        }
        let d = rd(g, R_LEFT).wrapping_sub(rd(g, R_TARGET)) >> 1;
        let (c, borrow) = rd(g, CAM).overflowing_sub(d);
        wr(g, CAM, if borrow { 0 } else { c });
        if overlap(g) {
            let (d, borrow) = rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT)).overflowing_sub(rd(g, R_TARGET));
            if !borrow {
                sub(g, L_LEFT, d);
            }
        }
        wr(g, R_LEFT, rd(g, R_TARGET));
        return;
    }
    if !overlap(g) {
        wr(g, R_LEFT, rd(g, R_TARGET));
        return;
    }
    let ax = rd(g, L_WIDTH).wrapping_add(rd(g, L_LEFT));
    if ax <= rd(g, R_LEFT) {
        if ax < rd(g, R_TARGET) {
            wr(g, R_LEFT, rd(g, R_TARGET));
            return;
        }
        wr(g, R_LEFT, ax);
    }
    // 12E05h
    if cam.wrapping_add(0x40) > rd(g, L_LEFT) {
        // 12E2Bh：推著左方一起捲動鏡頭。
        let mut d = rd(g, R_LEFT).wrapping_sub(rd(g, R_TARGET));
        let (c, borrow) = rd(g, CAM).overflowing_sub(d);
        wr(g, CAM, if borrow { 0 } else { c });
        let (v, borrow) = rd(g, L_LEFT).overflowing_sub(d);
        wr(g, L_LEFT, v);
        if borrow {
            d = d.wrapping_add(v);
            wr(g, L_LEFT, 0);
        }
        sub(g, R_LEFT, d);
        return;
    }
    let d = rd(g, R_LEFT).wrapping_sub(rd(g, R_TARGET));
    sub(g, L_LEFT, d);
    wr(g, R_LEFT, rd(g, R_TARGET));
}

/// 12EAFh：右方往右。
fn right_moves_right(g: &mut Game) {
    let cam = rd(g, CAM);
    if cam > 0x9E {
        if rd(g, R_TARGET).wrapping_add(rd(g, R_WIDTH)) > 0x1DE {
            wr(g, R_TARGET, rd(g, R_LEFT));
        }
        wr(g, R_LEFT, rd(g, R_TARGET));
        return;
    }
    if rd(g, R_WIDTH).wrapping_add(rd(g, R_LEFT)) <= cam.wrapping_add(0x100) {
        let mut ax = rd(g, R_TARGET).wrapping_add(rd(g, R_WIDTH));
        let bx = cam.wrapping_add(0x13F);
        if ax > bx {
            ax = bx;
        }
        wr(g, R_LEFT, ax.wrapping_sub(rd(g, R_WIDTH)));
        return;
    }
    // 12F05h：鏡頭依左方（已夾限的左緣）決定跟多少。
    let clamped = rd(g, L_CLAMPED);
    let d = if cam.wrapping_add(0x40) <= clamped {
        rd(g, R_TARGET).wrapping_sub(rd(g, R_LEFT))
    } else if cam < clamped {
        rd(g, R_TARGET).wrapping_sub(rd(g, R_LEFT)) >> 1
    } else {
        let a = cam.wrapping_add(0x13F);
        if rd(g, R_WIDTH).wrapping_add(rd(g, R_TARGET)) >= a {
            wr(g, R_TARGET, a.wrapping_sub(rd(g, R_WIDTH)));
        }
        wr(g, R_LEFT, rd(g, R_TARGET));
        return;
    };
    // 12F49h
    add(g, CAM, d);
    if rd(g, CAM) > 0x9F {
        wr(g, CAM, 0x9F);
    }
    if rd(g, L_LEFT) < rd(g, CAM) {
        wr(g, CAM, rd(g, L_LEFT));
    }
    let bx = rd(g, CAM).wrapping_add(0x13F);
    if rd(g, R_TARGET).wrapping_add(rd(g, R_WIDTH)) > bx {
        wr(g, R_TARGET, bx.wrapping_sub(rd(g, R_WIDTH)));
    }
    wr(g, R_LEFT, rd(g, R_TARGET));
}

fn add(g: &mut Game, a: u16, d: u16) {
    wr(g, a, rd(g, a).wrapping_add(d));
}

fn sub(g: &mut Game, a: u16, d: u16) {
    wr(g, a, rd(g, a).wrapping_sub(d));
}

/// 12F9Eh：依兩人目前的左緣（負值當 0）決定誰是左方，寫回左緣與 x；面向左的一方
/// 重算右緣。最後依兩人較高的離地高度算畫面垂直位移 `0Ch - 高度 / 8`（不小於 0）。
fn write_back(g: &mut Game) {
    let clamp = |v: u16| if v & 0x8000 != 0 { 0 } else { v };
    let a = clamp(rd(g, P1.w(fighter::LEFT)));
    let b = clamp(rd(g, P2.w(fighter::LEFT)));
    let (l, r) = if a <= b { (P1, P2) } else { (P2, P1) };
    let (ll, rl, lx, rx) = (rd(g, L_LEFT), rd(g, R_LEFT), rd(g, L_X), rd(g, R_X));
    wr(g, l.w(fighter::LEFT), ll);
    wr(g, r.w(fighter::LEFT), rl);
    wr(g, l.w(fighter::X), lx);
    wr(g, r.w(fighter::X), rx);
    for s in [P1, P2] {
        if g.ds8(s.b(fighter::FACING)) != 0 {
            let right = (g.ds8(s.b(fighter::WIDTH)) as u16).wrapping_add(rd(g, s.w(fighter::X)));
            wr(g, s.w(fighter::RIGHT), right);
        }
    }
    let h1 = rd(g, P1.w(fighter::HEIGHT));
    let h2 = rd(g, P2.w(fighter::HEIGHT));
    let h = if h1 < h2 { h2 } else { h1 };
    let y = 0x0Cu16.checked_sub(h >> 3).unwrap_or(0);
    g.set_ds8(crate::draw::SCROLL_Y, y as u8);
}

/// 13034h／13096h：動作格旗標 bit 7 的一方 `s` 當左方、對手當右方，由 130F8h 貼齊，
/// 再寫回兩人的左緣、x 與移動目標。
fn grab(g: &mut Game, s: Side) {
    let o = s.other();
    wr(g, L_WIDTH, g.ds8(s.b(fighter::WIDTH)) as u16);
    wr(g, R_WIDTH, g.ds8(o.b(fighter::WIDTH)) as u16);
    wr(g, L_LEFT, rd(g, s.w(fighter::LEFT)));
    wr(g, L_TARGET, rd(g, s.w(fighter::X_NEXT)));
    wr(g, R_LEFT, rd(g, o.w(fighter::LEFT)));
    wr(g, R_TARGET, rd(g, o.w(fighter::X_NEXT)));
    wr(g, L_CLAMPED, rd(g, s.w(fighter::LEFT_CLAMPED)));
    wr(g, R_CLAMPED, rd(g, o.w(fighter::LEFT_CLAMPED)));
    attach(g);
    for (side, left, target) in [(s, L_LEFT, L_TARGET), (o, R_LEFT, R_TARGET)] {
        let v = rd(g, left);
        wr(g, side.w(fighter::LEFT), v);
        let x = v.wrapping_sub(g.ds8(side.frame(fighter::F_DX0)) as u16);
        wr(g, side.w(fighter::X), x);
        wr(g, side.w(fighter::X_NEXT), rd(g, target));
    }
}

/// 130F8h：兩人範圍重疊時把左方貼到右方旁邊，並限制在場內與鏡頭內。
fn attach(g: &mut Game) {
    let l_right = rd(g, L_LEFT).wrapping_add(rd(g, L_WIDTH));
    let r_right = rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH));
    wr(g, SCRATCH_A, l_right);
    wr(g, SCRATCH_B, r_right);
    let touching = rd(g, L_CLAMPED) <= r_right && rd(g, R_CLAMPED) <= l_right;
    let set_l = |g: &mut Game, v: u16| {
        wr(g, L_LEFT, v);
        wr(g, L_TARGET, v);
    };
    let set_r = |g: &mut Game, v: u16| {
        wr(g, R_LEFT, v);
        wr(g, R_TARGET, v);
    };
    if rd(g, L_LEFT) & 0x8000 != 0 {
        set_l(g, 0);
        if touching {
            if rd(g, R_LEFT) == 0 {
                let v = rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH));
                set_l(g, v);
            } else {
                let v = rd(g, L_LEFT).wrapping_add(rd(g, L_WIDTH));
                set_r(g, v);
            }
        }
        return;
    }
    if rd(g, L_LEFT).wrapping_add(rd(g, L_WIDTH)) > 0x1DF {
        set_l(g, 0x1DFu16.wrapping_sub(rd(g, L_WIDTH)));
        if touching {
            if rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH)) >= 0x1DF {
                set_l(g, rd(g, R_LEFT).wrapping_sub(rd(g, L_WIDTH)));
            } else {
                set_r(g, rd(g, L_LEFT).wrapping_sub(rd(g, R_WIDTH)));
            }
        }
        return;
    }
    if !touching {
        return;
    }
    let mut ax = rd(g, L_LEFT);
    if ax & 0x8000 != 0 {
        ax = 0;
    }
    let mut bx = rd(g, R_LEFT);
    if bx & 0x8000 != 0 {
        bx = 0;
        ax = 1;
    }
    let cam = rd(g, CAM);
    if ax <= bx {
        // 131D8h：貼在右方左邊。
        let mut v = rd(g, R_LEFT).wrapping_sub(rd(g, L_WIDTH));
        if v & 0x8000 != 0 {
            set_l(g, 0);
            set_r(g, rd(g, L_WIDTH));
            return;
        }
        if v <= cam {
            set_r(g, cam.wrapping_add(rd(g, L_WIDTH)));
            v = cam;
        }
        set_l(g, v);
        return;
    }
    // 1321Bh：貼在右方右邊。
    let ax = rd(g, R_LEFT).wrapping_add(rd(g, R_WIDTH)).wrapping_add(rd(g, L_WIDTH));
    if ax > 0x1DF {
        let v = 0x1DFu16.wrapping_sub(rd(g, L_WIDTH));
        set_l(g, v);
        set_r(g, v.wrapping_sub(rd(g, R_WIDTH)));
        return;
    }
    let bx = cam.wrapping_add(0x13F);
    if bx > ax {
        set_l(g, ax.wrapping_sub(rd(g, L_WIDTH)));
        return;
    }
    let v = bx.wrapping_sub(rd(g, L_WIDTH));
    set_l(g, v);
    set_r(g, v.wrapping_sub(rd(g, R_WIDTH)));
}
