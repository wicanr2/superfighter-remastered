//! 《快打至尊》`SF.EXE` 遊戲邏輯的可讀 Rust 重寫。
//!
//! 每個函式對應原版一個 IDA 函式，標註線性位址；DS 位移的語意與證據等級在 [`ds`]。
//! 資料一律放在 [`sf_machine::Machine`] 的原版記憶體佈局，讓對拍可以逐 byte 比較。
//! 翻譯順序與閘門見 `docs/spec/051-rust-native-core.md`。

pub mod ai;
pub mod assist;
pub mod audio;
pub mod battle;
pub mod boot;
pub mod combat;
pub mod config;
pub mod draw;
pub mod ds;
pub mod ending;
pub mod fighter;
pub mod files;
pub mod gfx;
pub mod hiscore;
pub mod input;
pub mod kbd;
pub mod launcher;
pub mod load;
pub mod modes;
pub mod mouse;
pub mod physics;
pub mod result;
pub mod rng;
pub mod score;
pub mod select;
pub mod title;
pub mod training;

pub use sf_machine;

use sf_machine::{DrawEvent, DrawKind, Event, Flow, Halt, Host, Machine, Raster, ReadKind, DATA_SEG};

/// 執行中的遊戲：原版記憶體佈局、外界介面與音效 driver 模型。
pub struct Game<'h> {
    pub m: Machine,
    pub host: &'h mut dyn Host,
    pub audio: audio::Driver,
    /// 正常啟動鏈的 `SF.COM` 常駐部分。
    pub launcher: launcher::SfCom,
    /// 練習模式（原版沒有）。預設關閉，只由宿主的 [`Event::Training`] 開啟。
    pub training: training::Training,
    /// 通關輔助（規格 055，原版沒有）。預設關閉，只由對拍宿主依 trace 設定。
    pub assist: assist::Assist,
}

impl<'h> Game<'h> {
    pub fn new(m: Machine, host: &'h mut dyn Host, launcher: launcher::SfCom) -> Self {
        Game { m, host, audio: audio::Driver::new(), launcher, training: training::Training::default(), assist: assist::Assist::default() }
    }

    /// 繪製事件（規格 053 D）：在寫入之前交給宿主。
    pub fn draw(&mut self, kind: DrawKind, raster: Raster) {
        self.host.draw_event(&DrawEvent { kind, raster }, &self.m);
    }

    pub fn ds8(&self, off: u16) -> u8 {
        self.m.mem.r8(DATA_SEG, off)
    }

    pub fn ds16(&self, off: u16) -> u16 {
        self.m.mem.r16(DATA_SEG, off)
    }

    pub fn set_ds8(&mut self, off: u16, v: u8) {
        self.m.mem.w8(DATA_SEG, off, v);
    }

    pub fn set_ds16(&mut self, off: u16, v: u16) {
        self.m.mem.w16(DATA_SEG, off, v);
    }

    /// DS 中以 0 結尾的字串（DOS 檔名）。
    pub fn ds_asciiz(&self, off: u16) -> String {
        let mut s = String::new();
        let mut at = off;
        loop {
            let b = self.ds8(at);
            if b == 0 {
                return s;
            }
            s.push(b as char);
            at = at.wrapping_add(1);
        }
    }

    /// DS 中以 '$' 結尾的字串（INT 21h AH=09h）。
    pub fn ds_dollar(&self, off: u16) -> String {
        let mut bytes = Vec::new();
        let mut at = off;
        loop {
            let b = self.ds8(at);
            if b == b'$' {
                return String::from_utf8_lossy(&bytes).into_owned();
            }
            bytes.push(b);
            at = at.wrapping_add(1);
        }
    }

    /// 同步點：原版在此等硬體。送達的事件依原版中斷處理常式執行。
    pub fn sync(&mut self, site: u32) -> Flow<()> {
        let events = self.host.sync(site, &self.m)?;
        for e in events {
            match e {
                Event::Scancode(code) => match self.m.int9 {
                    None => self.host.bios_key(code),
                    Some(kbd::ISR) => kbd::isr(self, code),
                    Some(isr) => return Err(Halt::Unported(isr)),
                },
                Event::Mouse(mask) => match self.m.mouse.handler {
                    Some((want, 0x104D1)) if want & mask != 0 => mouse::draw_cursor(self)?,
                    Some((want, handler)) if want & mask != 0 => return Err(Halt::Unported(handler)),
                    _ => {}
                },
                Event::Training(on) => training::request(self, on),
            }
        }
        Ok(())
    }

    /// 環境讀取。
    pub fn read(&mut self, site: u32, kind: ReadKind) -> Flow<[u16; 4]> {
        self.host.read(site, kind, &self.m)
    }

    pub fn out8(&mut self, port: u16, v: u8) {
        self.m.out8(port, v);
    }
}
