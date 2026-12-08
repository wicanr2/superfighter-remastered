//! 真實模式 1 MiB 位址空間。
//!
//! 原版以段:位移存取記憶體，段值本身也會存進遊戲變數，所以 Rust 版保留同樣的
//! 位址空間與佈局，讓段值、指標與資料逐 byte 可比。線性位址以 20 位元環繞，
//! 與 dosgolem 在 A20 關閉時的行為相同。

pub const SIZE: usize = 0x10_0000;
const MASK: u32 = 0xF_FFFF;

/// 段:位移 換線性位址（20 位元環繞）。
#[inline]
pub fn linear(seg: u16, off: u16) -> u32 {
    ((seg as u32) << 4).wrapping_add(off as u32) & MASK
}

#[derive(Clone)]
pub struct Memory {
    bytes: Box<[u8]>,
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

impl Memory {
    pub fn new() -> Self {
        Memory { bytes: vec![0u8; SIZE].into_boxed_slice() }
    }

    #[inline]
    pub fn r8(&self, seg: u16, off: u16) -> u8 {
        self.bytes[linear(seg, off) as usize]
    }

    /// 16 位元讀取。位移在段內環繞：off=FFFFh 的高位元組在 seg:0000。
    #[inline]
    pub fn r16(&self, seg: u16, off: u16) -> u16 {
        let lo = self.r8(seg, off) as u16;
        let hi = self.r8(seg, off.wrapping_add(1)) as u16;
        lo | hi << 8
    }

    #[inline]
    pub fn w8(&mut self, seg: u16, off: u16, v: u8) {
        self.bytes[linear(seg, off) as usize] = v;
    }

    #[inline]
    pub fn w16(&mut self, seg: u16, off: u16, v: u16) {
        self.w8(seg, off, v as u8);
        self.w8(seg, off.wrapping_add(1), (v >> 8) as u8);
    }

    /// 讀遠指標（位移在前、段在後），對應 `les`／`lds`。
    pub fn far_ptr(&self, seg: u16, off: u16) -> (u16, u16) {
        (self.r16(seg, off.wrapping_add(2)), self.r16(seg, off))
    }

    pub fn linear_r8(&self, lin: u32) -> u8 {
        self.bytes[(lin & MASK) as usize]
    }

    pub fn linear_w8(&mut self, lin: u32, v: u8) {
        self.bytes[(lin & MASK) as usize] = v;
    }

    /// 線性範圍的唯讀切片（不環繞，越界時 panic）。
    pub fn slice(&self, lin: u32, len: usize) -> &[u8] {
        &self.bytes[lin as usize..lin as usize + len]
    }

    pub fn slice_mut(&mut self, lin: u32, len: usize) -> &mut [u8] {
        &mut self.bytes[lin as usize..lin as usize + len]
    }

    /// `rep movsb`，方向旗標清除。來源與目的位移各自在段內環繞，逐 byte 複製，
    /// 重疊時的結果與原版逐次執行相同。回傳執行後的 (SI, DI)。
    pub fn movsb(&mut self, dst_seg: u16, di: u16, src_seg: u16, si: u16, count: u16) -> (u16, u16) {
        let (mut si, mut di) = (si, di);
        for _ in 0..count {
            let v = self.r8(src_seg, si);
            self.w8(dst_seg, di, v);
            si = si.wrapping_add(1);
            di = di.wrapping_add(1);
        }
        (si, di)
    }

    /// `rep movsw`，方向旗標清除。回傳執行後的 (SI, DI)。
    pub fn movsw(&mut self, dst_seg: u16, di: u16, src_seg: u16, si: u16, count: u16) -> (u16, u16) {
        let (mut si, mut di) = (si, di);
        for _ in 0..count {
            let v = self.r16(src_seg, si);
            self.w16(dst_seg, di, v);
            si = si.wrapping_add(2);
            di = di.wrapping_add(2);
        }
        (si, di)
    }

    /// `rep stosb`。回傳執行後的 DI。
    pub fn stosb(&mut self, dst_seg: u16, di: u16, v: u8, count: u16) -> u16 {
        let mut di = di;
        for _ in 0..count {
            self.w8(dst_seg, di, v);
            di = di.wrapping_add(1);
        }
        di
    }

    /// `rep stosw`。回傳執行後的 DI。
    pub fn stosw(&mut self, dst_seg: u16, di: u16, v: u16, count: u16) -> u16 {
        let mut di = di;
        for _ in 0..count {
            self.w16(dst_seg, di, v);
            di = di.wrapping_add(2);
        }
        di
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_access_wraps_inside_segment() {
        let mut m = Memory::new();
        m.w16(0x1000, 0xFFFF, 0xBEEF);
        assert_eq!(m.r8(0x1000, 0xFFFF), 0xEF);
        assert_eq!(m.r8(0x1000, 0x0000), 0xBE);
        assert_eq!(m.r16(0x1000, 0xFFFF), 0xBEEF);
    }

    #[test]
    fn linear_wraps_at_one_megabyte() {
        assert_eq!(linear(0xFFFF, 0x0010), 0);
        assert_eq!(linear(0x01B9, 0x0793), 0x2323);
    }

    #[test]
    fn overlapping_movsb_repeats_like_the_cpu() {
        let mut m = Memory::new();
        m.w8(0, 0x100, 7);
        m.movsb(0, 0x101, 0, 0x100, 4);
        assert_eq!(m.slice(0x100, 5), &[7, 7, 7, 7, 7]);
    }
}
