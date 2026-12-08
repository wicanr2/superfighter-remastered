//! MZ 執行檔載入：把映像放到載入段並套用重定位，與 DOS 載入器相同。
//! 只負責放資料；程式碼由 Rust 重寫，不執行原版指令。

use crate::memory::{linear, Memory};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MzImage {
    pub header_bytes: usize,
    pub image: Vec<u8>,
    pub relocations: Vec<(u16, u16)>,
    pub init_cs: u16,
    pub init_ip: u16,
    pub init_ss: u16,
    pub init_sp: u16,
    pub min_alloc: u16,
}

fn word(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

impl MzImage {
    pub fn parse(file: &[u8]) -> Result<MzImage, String> {
        if file.len() < 0x1C || &file[0..2] != b"MZ" {
            return Err("不是 MZ 執行檔".into());
        }
        let last = word(file, 2) as usize;
        let pages = word(file, 4) as usize;
        let relocs = word(file, 6) as usize;
        let header = word(file, 8) as usize * 16;
        let size = if last == 0 { pages * 512 } else { (pages - 1) * 512 + last };
        if size > file.len() || header > size {
            return Err("MZ 大小欄位超出檔案".into());
        }
        let table = word(file, 0x18) as usize;
        let relocations = (0..relocs).map(|i| (word(file, table + i * 4 + 2), word(file, table + i * 4))).collect();
        Ok(MzImage {
            header_bytes: header,
            image: file[header..size].to_vec(),
            relocations,
            init_ss: word(file, 0x0E),
            init_sp: word(file, 0x10),
            init_ip: word(file, 0x14),
            init_cs: word(file, 0x16),
            min_alloc: word(file, 0x0A),
        })
    }

    /// 放到 `load_seg`，每個重定位字組加上載入段。
    pub fn load(&self, mem: &mut Memory, load_seg: u16) {
        let base = linear(load_seg, 0);
        mem.slice_mut(base, self.image.len()).copy_from_slice(&self.image);
        for &(seg, off) in &self.relocations {
            let s = load_seg.wrapping_add(seg);
            let v = mem.r16(s, off).wrapping_add(load_seg);
            mem.w16(s, off, v);
        }
    }
}
