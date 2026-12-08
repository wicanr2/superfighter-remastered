//! 《快打至尊》Rust 重寫版的平台模型。
//!
//! 這一層不認識遊戲規則：它提供原版程式看得到的記憶體佈局、VGA 暫存器與
//! DOS 服務，讓 `sf-game` 以原版的資料佈局執行。數值依對拍基準 dosgolem 的
//! 開機探針（`workplace/rust-remake/oracle/boot-v1`）：PSP 01A9h、載入段 01B9h。

pub mod domain;
pub mod draw;
pub mod dos;
pub mod hash;
pub mod host;
pub mod memory;
pub mod mz;
pub mod sha256;
pub mod vga;

use std::path::Path;

pub use draw::{DrawEvent, DrawKind, Ink, Painter, Raster, Sprite, SpritePart};
pub use host::{AudioRequest, Event, Flow, Halt, Host, ReadKind, TrainingState};
pub use memory::{linear, Memory};

/// `SF.EXE` 的 SHA-256。不同版本的位址與資料表不同，不接受其他檔案。
pub const SF_EXE_SHA256: &str = "24b23d41c5fe6015d211b601e44b4e030677363f7232adcf9999c9ddd80d8300";
/// 程式 PSP 的段（dosgolem 正常啟動鏈：NOKEY → SF.COM → SF.EXE）。
pub const PSP: u16 = 0x01A9;
/// 映像載入段；IDA 線性 10000h 對應這一段的位移 0。
pub const LOAD_SEG: u16 = 0x01B9;
/// IDA 線性位址換 runtime 段:位移時減去的映像基底。
pub const IDA_IMAGE_BASE: u32 = 0x10000;

/// IDA 段基底（段落）換 runtime 段值。
pub const fn ida_para(para: u16) -> u16 {
    para - 0x1000 + LOAD_SEG
}

/// 資料段 seg002（IDA 段落 1A41h）的 runtime 段值 0BFAh。
pub const DATA_SEG: u16 = ida_para(0x1A41);
/// seg001（IDA 段落 1829h）的 runtime 段值。
pub const SEG001: u16 = ida_para(0x1829);
/// 堆疊段 seg003（IDA 段落 1EB2h）。
pub const STACK_SEG: u16 = ida_para(0x1EB2);
pub const VRAM_SEG: u16 = 0xA000;

#[derive(Clone)]
pub struct Machine {
    pub mem: Memory,
    pub vga: vga::Vga,
    pub dos: dos::Dos,
    pub image: mz::MzImage,
    pub mouse: Mouse,
    /// INT 9 處理常式（IDA 線性位址）。`None` 表示仍是 BIOS；遊戲在對戰迴圈以
    /// INT 21h AH=25h 換成自己的 1524Ch（1522Ah），結束時直接寫回向量表（15370h）。
    pub int9: Option<u32>,
}

impl Machine {
    /// 讀玩家自備的原版目錄，核對 `SF.EXE` 身分後放到原版的載入位置。
    pub fn new(original_dir: &Path, write_dir: &Path) -> Result<Machine, String> {
        let exe = dos::read_original(original_dir, "SF.EXE").map_err(|e| format!("讀不到 SF.EXE：{e}"))?;
        let sum = sha256::hex(&sha256::sha256(&exe));
        if sum != SF_EXE_SHA256 {
            return Err(format!("SF.EXE 版本不符：{sum}"));
        }
        let image = mz::MzImage::parse(&exe)?;
        let mut mem = Memory::new();
        image.load(&mut mem, LOAD_SEG);
        Ok(Machine {
            mem,
            vga: vga::Vga::new(),
            dos: dos::Dos::new(PSP, original_dir, write_dir),
            image,
            mouse: Mouse::default(),
            int9: None,
        })
    }

    /// 硬體埠寫入。VGA 由模型處理；計時器、喇叭、中斷控制器與 MPU-401 屬音效／
    /// 平台時序，不在對拍比較域，回傳 false 表示未模擬。
    pub fn out8(&mut self, port: u16, v: u8) -> bool {
        self.vga.out(port, v)
    }
}

/// INT 33h 滑鼠驅動程式的狀態：遊戲登記的回呼與游標範圍。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mouse {
    /// AX=000Ch 登記的事件遮罩與回呼位址（IDA 線性）。
    pub handler: Option<(u16, u32)>,
    pub x_range: (u16, u16),
    pub y_range: (u16, u16),
}
