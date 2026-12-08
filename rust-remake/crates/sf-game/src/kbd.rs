//! 對戰期間的鍵盤：1522Ah 把 INT 9 換成遊戲自己的 1524Ch，15370h 還原。
//!
//! 1524Ch 讀 60h 埠的掃描碼，依兩張 8 項的鍵表更新兩名玩家的按鍵值 ds:3EF4h、3EF5h。
//! 向量表不在對拍比較域；Rust 版以 [`sf_machine::Machine::int9`] 記錄目前的擁有者，
//! 由 [`Game::sync`] 在同步點把送達的掃描碼交給 [`isr`]。

use crate::{ds, Game};
use sf_machine::Flow;

/// 1524Ch 的 IDA 線性位址。
pub const ISR: u32 = 0x1524C;

/// 對戰狀態旗標 ds:3EF1h。位元 2 是暫停（Esc 切換），位元 7 是展示中止（展示時任何鍵）。
/// 位元 0 的來源尚未查明（15CCAh、15DFEh 讀）。〔強推論〕
pub const BATTLE_FLAGS: u16 = 0x3EF1;
/// 兩名角色的倒地旗標 ds:169Ah、169Bh；兩者皆 0 時 Esc 才能暫停，合併為 80h 時回合結束（15DDEh），
/// 收場等倒地者為 80h（136AFh）。〔強推論〕
pub const KO_P1: u16 = 0x169A;
pub const KO_P2: u16 = 0x169B;
/// 鍵盤整理後的按鍵值（ds:3EF4h，P2 在 3EF5h），對戰每格由 11962h 讀取。〔已證實〕
pub const KEY_VALUE: u16 = 0x3EF4;

/// 每名玩家的鍵盤設定。
struct Side {
    /// 8 個掃描碼的鍵表；同一位置在 ds:3F26h 的值是要設的位元。
    table: u16,
    /// 目前按住的表內鍵（掃描碼），0 表示沒有。
    held: u16,
    /// 按鍵值：低 4 位元是表內鍵，位元 4、5 是兩個獨立的鍵。
    value: u16,
    /// 位元 4 的鍵（按下、放開掃描碼）。
    bit4: (u8, u8),
    /// 位元 5 的鍵。
    bit5: (u8, u8),
}

/// 15296h：P1。Tab 為位元 4，左 Shift 為位元 5。
const P1: Side = Side { table: 0x3F16, held: 0x3EF2, value: 0x3EF4, bit4: (0x0F, 0x8F), bit5: (0x2A, 0xAA) };
/// 15303h：P2。Enter 為位元 4，右 Shift 為位元 5。
const P2: Side = Side { table: 0x3F1E, held: 0x3EF3, value: 0x3EF5, bit4: (0x1C, 0x9C), bit5: (0x36, 0xB6) };
/// 鍵表各項對應的位元值（兩名玩家共用）。
const KEY_BITS: u16 = 0x3F26;

/// 1522Ah：以 INT 21h AH=35h 取舊 INT 9，存到 INT 60h，再把 INT 9 設成 1524Ch。
pub fn install(g: &mut Game) -> Flow<()> {
    g.sync(0x1522A)?;
    g.m.int9 = Some(ISR);
    Ok(())
}

/// 15370h：把 INT 60h 保存的舊向量直接寫回向量表的 INT 9。
pub fn restore(g: &mut Game) -> Flow<()> {
    g.sync(0x15370)?;
    g.m.int9 = None;
    Ok(())
}

/// 1524Ch：鍵盤中斷。`code` 是 60h 埠的掃描碼。
pub fn isr(g: &mut Game, code: u8) {
    if code == 0x01 && g.ds8(KO_P1) | g.ds8(KO_P2) == 0 {
        g.set_ds8(BATTLE_FLAGS, g.ds8(BATTLE_FLAGS) ^ 0x04);
    }
    if g.ds16(ds::TOP_MODE) == 4 {
        g.set_ds8(BATTLE_FLAGS, 0x80);
    }
    side_key(g, &P1, code);
    side_key(g, &P2, code);
}

/// 15296h／15303h。
fn side_key(g: &mut Game, s: &Side, code: u8) {
    if let Some(i) = (0..8u16).find(|&i| g.ds8(s.table + i) == code) {
        g.set_ds8(s.held, code);
        let v = g.ds8(s.value) & 0xF0 | g.ds8(KEY_BITS + i);
        g.set_ds8(s.value, v);
        return;
    }
    let v = g.ds8(s.value);
    if code == s.bit4.0 {
        g.set_ds8(s.value, v | 0x10);
    } else if code == s.bit4.1 {
        g.set_ds8(s.value, v & 0xEF);
    } else if code == s.bit5.0 {
        g.set_ds8(s.value, v | 0x20);
    } else if code == s.bit5.1 {
        g.set_ds8(s.value, v & 0xDF);
    } else if code & 0x80 != 0 {
        // 放開：掃描碼含有按住鍵的全部位元時清掉表內鍵。放開碼是按下碼加 80h，
        // 所以按住鍵自己的放開碼一定成立；其他放開碼只要位元是超集合也會成立。
        let held = g.ds8(s.held);
        if code & held == held {
            g.set_ds8(s.value, v & 0xF0);
            g.set_ds8(s.held, 0);
        }
    }
}
