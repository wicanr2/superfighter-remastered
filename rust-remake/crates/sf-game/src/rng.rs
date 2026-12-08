//! 亂數：ds:159Eh–15A0h 的 24 位元移位暫存器。

use crate::{ds, Game};
use sf_machine::{Flow, ReadKind};

/// `rcr al, 1`：帶進位右旋。回傳新的 al 與進位。
fn rcr(al: u8, carry: bool) -> (u8, bool) {
    ((al >> 1) | ((carry as u8) << 7), al & 1 != 0)
}

/// `rcl byte, 1`：帶進位左旋。回傳新的值與進位。
fn rcl(v: u8, carry: bool) -> (u8, bool) {
    ((v << 1) | carry as u8, v & 0x80 != 0)
}

/// 1167Bh：以 BIOS tick 低位元組與狀態混合出一個位元，移入 24 位元暫存器，最後的 al 存 ds:15A1h。
///
/// 每段 `mov ah, al; shr ah, 1` 只為取 al 的最低位元作進位，接著連續 `rcr al`；`xor` 清進位。
/// 最後一次 `rcr` 移出的位元取反後由 `rcl` 依序移入 159Eh、159Fh、15A0h。
pub fn step(g: &mut Game) -> Flow<()> {
    let tick = g.read(0x1167F, ReadKind::BiosTick)?[0] as u8;
    let s0 = g.ds8(ds::RNG_STATE);
    let s1 = g.ds8(ds::RNG_STATE + 1);
    let mut al = tick;
    for (rotations, mix) in [(4, s1), (2, s1), (1, s0)] {
        let mut carry = al & 1 != 0;
        for _ in 0..rotations {
            (al, carry) = rcr(al, carry);
        }
        al ^= mix;
    }
    let (out, dropped) = rcr(al, false);
    let mut carry = !dropped;
    for k in 0..3 {
        let (v, c) = rcl(g.ds8(ds::RNG_STATE + k), carry);
        g.set_ds8(ds::RNG_STATE + k, v);
        carry = c;
    }
    g.set_ds8(ds::RNG_OUTPUT, out);
    Ok(())
}
