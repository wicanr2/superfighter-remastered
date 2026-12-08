//! VGA mode 13h 的平台狀態：DAC 色盤、CRTC、序列器、圖形控制器。
//!
//! 只模擬 `SF.EXE` 實際寫入的暫存器與 BIOS 設模式的效果。畫面記憶體在
//! [`crate::memory::Memory`] 的 A0000h 線性區（mode 13h 鏈結定址）。
//! 設模式的行為依對拍基準 dosgolem：mode 13h 只載入 DAC 前 16 色，不清 A0000h。

pub const DAC_WRITE_INDEX: u16 = 0x3C8;
pub const DAC_READ_INDEX: u16 = 0x3C7;
pub const DAC_DATA: u16 = 0x3C9;
pub const CRTC_INDEX: u16 = 0x3D4;
pub const CRTC_DATA: u16 = 0x3D5;
pub const INPUT_STATUS_1: u16 = 0x3DA;
pub const SEQ_INDEX: u16 = 0x3C4;
pub const SEQ_DATA: u16 = 0x3C5;
pub const GC_INDEX: u16 = 0x3CE;
pub const GC_DATA: u16 = 0x3CF;

/// VGA BIOS mode 13h 預設 DAC 前 16 色（6 位元值）。
const MODE13_DEFAULT_16: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00], [0x00, 0x00, 0x2A], [0x00, 0x2A, 0x00], [0x00, 0x2A, 0x2A],
    [0x2A, 0x00, 0x00], [0x2A, 0x00, 0x2A], [0x2A, 0x15, 0x00], [0x2A, 0x2A, 0x2A],
    [0x15, 0x15, 0x15], [0x15, 0x15, 0x3F], [0x15, 0x3F, 0x15], [0x15, 0x3F, 0x3F],
    [0x3F, 0x15, 0x15], [0x3F, 0x15, 0x3F], [0x3F, 0x3F, 0x15], [0x3F, 0x3F, 0x3F],
];

#[derive(Clone)]
pub struct Vga {
    pub mode: u8,
    /// 256 色 × RGB，各 6 位元。
    pub dac: [u8; 768],
    dac_write: u16,
    dac_read: u16,
    pub crtc: [u8; 32],
    crtc_index: u8,
    pub seq: [u8; 8],
    seq_index: u8,
    pub gc: [u8; 16],
    gc_index: u8,
    /// 遊戲透過 INT 10h AX=1200h／1201h 切換的畫面更新（BL=36h）。
    pub refresh_enabled: bool,
    /// INT 10h AX=1001h 設定的邊框色（屬性控制器 11h）。不在對拍比較域。
    pub overscan: u8,
}

impl Default for Vga {
    fn default() -> Self {
        Self::new()
    }
}

impl Vga {
    /// 開機狀態，依 dosgolem `resetMode(0)`：CRTC 17h=E3h、18h=FFh、07h bit4、09h bit6，
    /// 序列器 01h=01h、02h=0Fh，圖形控制器 08h=FFh。
    pub fn new() -> Self {
        let mut crtc = [0u8; 32];
        crtc[0x17] = 0xE3;
        crtc[0x18] = 0xFF;
        crtc[0x07] |= 0x10;
        crtc[0x09] |= 0x40;
        let mut seq = [0u8; 8];
        seq[1] = 0x01;
        seq[2] = 0x0F;
        let mut gc = [0u8; 16];
        gc[8] = 0xFF;
        Vga {
            mode: 3,
            dac: [0; 768],
            dac_write: 0,
            dac_read: 0,
            crtc,
            crtc_index: 0,
            seq,
            seq_index: 0,
            gc,
            gc_index: 0,
            refresh_enabled: true,
            overscan: 0,
        }
    }

    /// INT 10h AH=00h。依 dosgolem：非平面模式寫入 BIOS 時序表，mode 13h 另設鏈結定址、
    /// 起點、列距並載入 DAC 前 16 色；不清 A0000h。
    pub fn set_mode(&mut self, mode: u8) {
        let mode = mode & 0x7F;
        self.mode = mode;
        if matches!(mode, 0x0D | 0x13) {
            // 320×200（400 掃描線）的 BIOS 時序值。
            self.crtc[0x00] = 0x5F;
            self.crtc[0x01] = 0x27;
            self.crtc[0x06] = 0xBF;
            self.crtc[0x07] = 0x1F;
            self.crtc[0x10] = 0x9C;
            self.crtc[0x12] = 0x8F;
            self.crtc[0x15] = 0x96;
            self.crtc[0x09] = (self.crtc[0x09] & 0xE0) | 0x01;
        }
        if mode == 0x13 {
            self.seq[4] = 0x0E;
            self.crtc[0x0C] = 0;
            self.crtc[0x0D] = 0;
            self.crtc[0x13] = 0x28;
            self.crtc[0x14] = 0x40;
            self.crtc[0x17] = 0xA3;
            for (i, rgb) in MODE13_DEFAULT_16.iter().enumerate() {
                self.dac[i * 3..i * 3 + 3].copy_from_slice(rgb);
            }
        }
    }

    pub fn out(&mut self, port: u16, v: u8) -> bool {
        match port {
            DAC_WRITE_INDEX => self.dac_write = (v as u16) * 3,
            DAC_READ_INDEX => self.dac_read = (v as u16) * 3,
            DAC_DATA => {
                self.dac[self.dac_write as usize] = v & 0x3F;
                self.dac_write = (self.dac_write + 1) % 768;
            }
            CRTC_INDEX => self.crtc_index = v & 0x1F,
            CRTC_DATA => self.crtc[self.crtc_index as usize] = v,
            SEQ_INDEX => self.seq_index = v & 7,
            SEQ_DATA => self.seq[self.seq_index as usize] = v,
            GC_INDEX => self.gc_index = v & 15,
            GC_DATA => self.gc[self.gc_index as usize] = v,
            _ => return false,
        }
        true
    }

    pub fn read_dac(&mut self) -> u8 {
        let v = self.dac[self.dac_read as usize];
        self.dac_read = (self.dac_read + 1) % 768;
        v
    }

    pub fn crtc_data(&self) -> u8 {
        self.crtc[self.crtc_index as usize]
    }

    /// 顯示起點（CRTC 0Ch／0Dh），單位為位元組。
    pub fn display_start(&self) -> u16 {
        (self.crtc[0x0C] as u16) << 8 | self.crtc[0x0D] as u16
    }

    /// 顯示幾何（起點、列距、高度，單位 byte／像素列），公式同 dosgolem `LinearScanout`；
    /// 不是可支援的鏈結 mode 13h 設定時回傳 None。
    pub fn geometry(&self) -> Option<(u16, u16, u16)> {
        let c = &self.crtc;
        if self.mode != 0x13 || self.seq[4] & 0x08 == 0 {
            return None;
        }
        if c[1] != 0x27 || c[0x14] & 0x60 != 0x40 || c[0x17] & 0x8B != 0x83 {
            return None;
        }
        if c[8] & 0x7F != 0 || c[9] & 0x80 != 0 || self.seq[1] & 0x20 != 0 || self.gc[6] & 0x0C > 4 {
            return None;
        }
        let scans_per_row = (c[9] & 31) as u32 + 1;
        let scans = (c[0x12] as u32 | ((c[7] & 2) as u32) << 7 | ((c[7] & 0x40) as u32) << 3) + 1;
        let line_compare = c[0x18] as u32 | ((c[7] & 0x10) as u32) << 4 | ((c[9] & 0x40) as u32) << 3;
        if scans % scans_per_row != 0 || line_compare < scans - 1 {
            return None;
        }
        let start = ((c[0x0C] as u32) << 8 | c[0x0D] as u32) * 4;
        let pitch = c[0x13] as u32 * 8;
        let height = scans / scans_per_row;
        if height < 1 || pitch < 320 || start + (height - 1) * pitch + 320 > 65536 {
            return None;
        }
        Some((start as u16, pitch as u16, height as u16))
    }

    /// 對拍用的顯示狀態：[模式, 有效, 起點, 列距, 高度]（後三者 little endian）。
    pub fn display_bytes(&self) -> [u8; 8] {
        let mut out = [self.mode, 0, 0, 0, 0, 0, 0, 0];
        if let Some((start, pitch, height)) = self.geometry() {
            out[1] = 1;
            out[2..4].copy_from_slice(&start.to_le_bytes());
            out[4..6].copy_from_slice(&pitch.to_le_bytes());
            out[6..8].copy_from_slice(&height.to_le_bytes());
        }
        out
    }
}
