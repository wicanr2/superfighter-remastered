//! 主迴圈分派的三種遊戲模式入口：單打（106B8h）、雙打（1072Bh）、展示（10752h）。
//!
//! 入口是對拍檢查點。對戰迴圈 15D16h 之後的部分尚未翻譯。

use crate::{battle, ds, mouse, select, Game};
use sf_machine::{Flow, Halt};

/// 控制方式：電腦。
const CPU: u8 = 4;

/// 106B8h：單打。P2 由電腦控制，ds:12B6h 設 FFFFh（全部角色可選）。
///
/// 原版在選角、對戰、160AAh 之後以 1070Ah 判斷是否結束，否則回到選角；結束時呼叫 17538h。
/// 對戰以後尚未翻譯。
pub fn single(g: &mut Game) -> Flow<()> {
    g.sync(0x106B8)?;
    mouse::hide_cursor(g);
    g.set_ds16(0x24, 0);
    g.set_ds16(0x26, 0);
    g.set_ds16(ds::ROSTER, 0xFFFF);
    g.set_ds8(ds::CONTROL_P1, g.ds8(ds::CONTROL_CONFIG));
    g.set_ds8(ds::CONTROL_P2, CPU);
    g.set_ds16(ds::ROUND_WINS_P1, 0);
    g.set_ds16(ds::ROUND_WINS_P2, 0);
    select::select(g)?;
    battle::round_loop(g)?;
    Err(Halt::Unported(0x106EC))
}

/// 1072Bh：雙打。兩邊的控制方式取自 ds:1230h、1231h。對戰以後（160AAh）尚未翻譯。
pub fn versus(g: &mut Game) -> Flow<()> {
    g.sync(0x1072B)?;
    mouse::hide_cursor(g);
    g.set_ds16(ds::ROUND_WINS_P1, 0);
    g.set_ds16(ds::ROUND_WINS_P2, 0);
    g.set_ds8(ds::CONTROL_P1, g.ds8(ds::CONTROL_CONFIG));
    g.set_ds8(ds::CONTROL_P2, g.ds8(ds::CONTROL_CONFIG + 1));
    select::select(g)?;
    battle::round_loop(g)?;
    Err(Halt::Unported(0x1074E))
}

/// 10752h：展示。兩邊都由電腦控制、電腦代為選角；選角時玩家按鍵或按滑鼠（ds:1Ah = FFFFh）
/// 就不進對戰。結束時 ds:18h 歸零，回到標題。
pub fn demo(g: &mut Game) -> Flow<()> {
    g.sync(0x10752)?;
    mouse::hide_cursor(g);
    g.set_ds8(ds::CONTROL_P1, CPU);
    g.set_ds8(ds::CONTROL_P2, CPU);
    g.set_ds16(ds::ROUND_WINS_P1, 0);
    g.set_ds16(ds::ROUND_WINS_P2, 0);
    g.set_ds16(ds::FIGHTER_P1, 0);
    g.set_ds16(ds::FIGHTER_P2, 0);
    select::select(g)?;
    if g.ds16(ds::FRAME_COUNTER) != 0xFFFF {
        battle::round_loop(g)?;
    }
    g.set_ds16(ds::TOP_MODE, 0);
    g.set_ds16(ds::FIGHTER_P1, 0);
    Ok(())
}
