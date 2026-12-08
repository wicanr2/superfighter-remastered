//! 主迴圈分派的三種遊戲模式入口：單打（106B8h）、雙打（1072Bh）、展示（10752h）。
//!
//! 入口是對拍檢查點。單打打完全部對手的結局見 [`crate::ending`]。

use crate::{battle, ds, hiscore, mouse, result, score, select, Game};
use sf_machine::Flow;

/// 控制方式：電腦。
const CPU: u8 = 4;

/// 106B8h：單打。P2 由電腦控制，ds:12B6h 設 FFFFh（全部角色可選）。
///
/// 選角、對戰、結果報紙（160AAh）之後以 1070Ah 判斷：打完全部對手（174FEh）或在接關選單
/// 選放棄時結束，否則從 106E6h 回到選角（勝場欄位的清零在迴圈之前）。結束時以 dx:ax = 總分
/// 呼叫 17538h，名單恢復全滿。
pub fn single(g: &mut Game) -> Flow<()> {
    g.sync(0x106B8)?;
    mouse::hide_cursor(g);
    g.set_ds16(score::SCORE, 0);
    g.set_ds16(score::SCORE + 2, 0);
    g.set_ds16(ds::ROSTER, 0xFFFF);
    g.set_ds8(ds::CONTROL_P1, g.ds8(ds::CONTROL_CONFIG));
    g.set_ds8(ds::CONTROL_P2, CPU);
    g.set_ds16(ds::ROUND_WINS_P1, 0);
    g.set_ds16(ds::ROUND_WINS_P2, 0);
    loop {
        select::select(g)?;
        battle::round_loop(g)?;
        let choice = result::show(g)?;
        if result::single_finished(g, choice)? != 0 {
            break;
        }
    }
    let total = g.ds16(score::SCORE) as u32 | (g.ds16(score::SCORE + 2) as u32) << 16;
    hiscore::show(g, total)?;
    g.set_ds16(ds::ROSTER, 0xFFFF);
    Ok(())
}

/// 1072Bh：雙打。兩邊的控制方式取自 ds:1230h、1231h。對戰後顯示結果報紙，返回標題。
pub fn versus(g: &mut Game) -> Flow<()> {
    g.sync(0x1072B)?;
    mouse::hide_cursor(g);
    g.set_ds16(ds::ROUND_WINS_P1, 0);
    g.set_ds16(ds::ROUND_WINS_P2, 0);
    g.set_ds8(ds::CONTROL_P1, g.ds8(ds::CONTROL_CONFIG));
    g.set_ds8(ds::CONTROL_P2, g.ds8(ds::CONTROL_CONFIG + 1));
    select::select(g)?;
    battle::round_loop(g)?;
    result::show(g)?;
    Ok(())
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
