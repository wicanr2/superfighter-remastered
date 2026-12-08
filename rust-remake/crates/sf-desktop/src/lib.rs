//! 《快打至尊》Rust 重寫版的桌面宿主（規格 051 R5）。
//!
//! 遊戲邏輯在 `sf-game`，本 crate 提供它看得到的外界：依真實時間推進的 BIOS tick 與垂直
//! 回掃、BIOS 鍵盤、INT 33h 滑鼠、把原版畫面記憶體掃成 RGB 畫格，以及依音效請求發出原曲與
//! 原 PCM（[`sound`]）。視窗與音訊裝置另由 [`host::Platform`] 的實作與 [`audio_out`] 提供。

pub mod audio_out;
pub mod bios_kbd;
pub mod clock;
pub mod hd;
pub mod host;
pub mod keymap;
pub mod keyboard;
pub mod mouse;
pub mod pad;
pub mod panel;
pub mod real_platform;
pub mod router;
pub mod screen;
pub mod settings;
pub mod sites;
pub mod sound;
pub mod text;
pub mod virtual_platform;

use std::path::Path;

use sf_game::Game;
use sf_machine::{Halt, Host, Machine};

pub use host::{Desktop, Input, Platform};

/// 進入點前空閒記憶體的殘值（runtime 線性位址與 bytes）。遊戲在寫入前會讀到它們；
/// 值取自 dosgolem 正常啟動鏈在進入點的記憶體（全部 trace 的 `I` 記錄相同），
/// 真機的殘值未查證。規格 051「已知差異」。
pub const INITIAL_MEMORY: &[(u32, &[u8])] = &[(0x1158C, &[0x30, 0x01])];

/// 從原版目錄啟動，直到原版結束或宿主要求停止。`write_dir` 是遊戲寫檔的目錄
/// （排行榜寫回 FIGHT.CFG）；原版目錄只讀。
pub fn run(original: &Path, write_dir: &Path, host: &mut dyn Host) -> Result<Halt, String> {
    let mut m = Machine::new(original, write_dir)?;
    let launcher = sf_game::launcher::SfCom::load(original)?;
    for (lin, bytes) in INITIAL_MEMORY {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let mut g = Game::new(m, host, launcher);
    Ok(match sf_game::boot::start(&mut g) {
        Ok(()) => Halt::Exit(String::new()),
        Err(h) => h,
    })
}
