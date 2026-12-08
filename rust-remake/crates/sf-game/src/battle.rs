//! 對戰。

use crate::Game;
use sf_machine::{Flow, Halt};

/// 15D16h：對戰迴圈。尚未翻譯；入口是對拍檢查點。
pub fn round_loop(g: &mut Game) -> Flow<()> {
    g.sync(0x15D16)?;
    Err(Halt::Unported(0x15D16))
}
