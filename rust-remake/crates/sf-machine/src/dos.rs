//! DOS 服務的平台模型：記憶體配置與檔案。
//!
//! 只實作 `SF.EXE` 呼叫的 INT 21h 功能。回傳值（段、檔案代號、讀取量）會存進遊戲
//! 變數，所以語意依 DOS 規格與對拍基準 dosgolem：記憶體 first fit、檔案代號取
//! 5 以上最小的空號。原版目錄唯讀；遊戲寫入的檔案落在另一個可寫目錄。

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// 640 KiB 頂端的段。
pub const MEMORY_TOP: u16 = 0xA000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// MCB 所在段；資料從 `mcb + 1` 開始。
    pub mcb: u16,
    pub paras: u16,
    /// 0 為空閒。
    pub owner: u16,
}

/// DOS 錯誤碼（INT 21h 失敗時 CF=1、AX=碼）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DosError(pub u16);

pub const ERR_FILE_NOT_FOUND: DosError = DosError(2);
pub const ERR_TOO_MANY_OPEN: DosError = DosError(4);
pub const ERR_INVALID_HANDLE: DosError = DosError(6);
pub const ERR_INSUFFICIENT_MEMORY: DosError = DosError(8);
pub const ERR_INVALID_BLOCK: DosError = DosError(9);

/// 除法例外的 MS-DOS 預設處理印出的訊息。〔已證實（原始碼）〕
///
/// 出處：MS-DOS 4.0 原始碼（github.com/microsoft/MS-DOS，commit 2d04cacc，MIT）。
/// `v4.0/src/DOS/MSINIT.ASM` 開機時把 INT 0 設為 `DIVOV`；`v4.0/src/DOS/CTRLC.ASM` 的 `DIVOV`
/// 經主控台印出 `DIVMES`（`MSDOS.SKL`：`13,10,"Divide overflow",13,10`），再跳 `ctrlc_abort`，
/// 以 EXIT（AL=0）結束程式。規格 054。
pub const DIVIDE_OVERFLOW: &str = "\r\nDivide overflow\r\n";

/// 8086 除法例外（商超過目的寬度或除數為 0），且程式沒有裝自己的 INT 0 處理常式：
/// 照 MS-DOS 的預設處理印出 [`DIVIDE_OVERFLOW`] 並結束程式。結束碼（0）與結束類型
/// （Ctrl-C 中止）不帶在 [`Halt::Exit`] 裡。
pub fn divide_overflow() -> crate::Halt {
    crate::Halt::Exit(DIVIDE_OVERFLOW.into())
}


#[derive(Clone)]
struct OpenFile {
    name: String,
    data: Vec<u8>,
    pos: u32,
    writable: bool,
    dirty: bool,
}

#[derive(Clone)]
pub struct Dos {
    blocks: Vec<Block>,
    original_dir: PathBuf,
    write_dir: PathBuf,
    files: BTreeMap<u16, OpenFile>,
}

impl Dos {
    /// `psp` 是程式 PSP 的段。載入 EXE 時 DOS 把最大可用記憶體給程式，
    /// 之後程式自己以 4Ah 縮小。
    pub fn new(psp: u16, original_dir: &Path, write_dir: &Path) -> Self {
        Dos {
            blocks: vec![Block { mcb: psp - 1, paras: MEMORY_TOP - psp, owner: psp }],
            original_dir: original_dir.to_path_buf(),
            write_dir: write_dir.to_path_buf(),
            files: BTreeMap::new(),
        }
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    fn merge_free(&mut self) {
        let mut i = 0;
        while i + 1 < self.blocks.len() {
            if self.blocks[i].owner == 0 && self.blocks[i + 1].owner == 0 {
                self.blocks[i].paras += 1 + self.blocks[i + 1].paras;
                self.blocks.remove(i + 1);
            } else {
                i += 1;
            }
        }
    }

    /// INT 21h AH=48h。成功回傳資料段，失敗回傳最大可配置段數。
    pub fn allocate(&mut self, paras: u16, owner: u16) -> Result<u16, (DosError, u16)> {
        self.merge_free();
        for i in 0..self.blocks.len() {
            let b = self.blocks[i];
            if b.owner != 0 || b.paras < paras {
                continue;
            }
            if b.paras > paras {
                let rest = Block { mcb: b.mcb + 1 + paras, paras: b.paras - paras - 1, owner: 0 };
                self.blocks.insert(i + 1, rest);
            }
            self.blocks[i] = Block { mcb: b.mcb, paras, owner };
            return Ok(b.mcb + 1);
        }
        let largest = self.blocks.iter().filter(|b| b.owner == 0).map(|b| b.paras).max().unwrap_or(0);
        Err((ERR_INSUFFICIENT_MEMORY, largest))
    }

    /// INT 21h AH=49h。
    pub fn free(&mut self, seg: u16) -> Result<(), DosError> {
        let b = self.blocks.iter_mut().find(|b| b.mcb + 1 == seg && b.owner != 0).ok_or(ERR_INVALID_BLOCK)?;
        b.owner = 0;
        self.merge_free();
        Ok(())
    }

    /// INT 21h AH=4Ah。
    pub fn resize(&mut self, seg: u16, paras: u16) -> Result<(), (DosError, u16)> {
        self.merge_free();
        let i = self.blocks.iter().position(|b| b.mcb + 1 == seg && b.owner != 0).ok_or((ERR_INVALID_BLOCK, 0))?;
        let b = self.blocks[i];
        if paras <= b.paras {
            if paras < b.paras {
                let rest = Block { mcb: b.mcb + 1 + paras, paras: b.paras - paras - 1, owner: 0 };
                self.blocks.insert(i + 1, rest);
                self.merge_free();
            }
            self.blocks[i].paras = paras;
            return Ok(());
        }
        let next_free = self.blocks.get(i + 1).filter(|n| n.owner == 0).map(|n| n.paras + 1).unwrap_or(0);
        if b.paras + next_free < paras {
            return Err((ERR_INSUFFICIENT_MEMORY, b.paras + next_free));
        }
        let total = b.paras + next_free;
        self.blocks.remove(i + 1);
        self.blocks[i].paras = paras;
        if total > paras {
            self.blocks.insert(i + 1, Block { mcb: b.mcb + 1 + paras, paras: total - paras - 1, owner: 0 });
        }
        Ok(())
    }

    fn find_original(&self, name: &str) -> Option<PathBuf> {
        let want = name.to_ascii_uppercase();
        for dir in [&self.write_dir, &self.original_dir] {
            if let Ok(entries) = fs::read_dir(dir) {
                for e in entries.flatten() {
                    if e.file_name().to_string_lossy().to_ascii_uppercase() == want {
                        return Some(e.path());
                    }
                }
            }
        }
        None
    }

    fn next_handle(&self) -> Result<u16, DosError> {
        (5u16..20).find(|h| !self.files.contains_key(h)).ok_or(ERR_TOO_MANY_OPEN)
    }

    /// INT 21h AH=3Dh。`mode` 為 AL 的存取模式。
    pub fn open(&mut self, name: &str, mode: u8) -> Result<u16, DosError> {
        let path = self.find_original(name).ok_or(ERR_FILE_NOT_FOUND)?;
        let data = fs::read(&path).map_err(|_| ERR_FILE_NOT_FOUND)?;
        let h = self.next_handle()?;
        self.files.insert(h, OpenFile { name: name.to_string(), data, pos: 0, writable: mode & 3 != 0, dirty: false });
        Ok(h)
    }

    /// INT 21h AH=3Ch：建立或截斷，寫入落在可寫目錄。
    pub fn create(&mut self, name: &str) -> Result<u16, DosError> {
        let h = self.next_handle()?;
        self.files.insert(h, OpenFile { name: name.to_string(), data: Vec::new(), pos: 0, writable: true, dirty: true });
        Ok(h)
    }

    /// INT 21h AH=3Fh。回傳讀到的資料（長度就是 AX）。
    pub fn read(&mut self, h: u16, count: u16) -> Result<Vec<u8>, DosError> {
        let f = self.files.get_mut(&h).ok_or(ERR_INVALID_HANDLE)?;
        let start = (f.pos as usize).min(f.data.len());
        let end = (start + count as usize).min(f.data.len());
        f.pos += (end - start) as u32;
        Ok(f.data[start..end].to_vec())
    }

    /// INT 21h AH=40h。
    pub fn write(&mut self, h: u16, bytes: &[u8]) -> Result<u16, DosError> {
        let f = self.files.get_mut(&h).ok_or(ERR_INVALID_HANDLE)?;
        if !f.writable {
            return Err(DosError(5));
        }
        let pos = f.pos as usize;
        if f.data.len() < pos + bytes.len() {
            f.data.resize(pos + bytes.len(), 0);
        }
        f.data[pos..pos + bytes.len()].copy_from_slice(bytes);
        f.pos += bytes.len() as u32;
        f.dirty = true;
        Ok(bytes.len() as u16)
    }

    /// INT 21h AH=42h。回傳新位置。
    pub fn seek(&mut self, h: u16, whence: u8, offset: i32) -> Result<u32, DosError> {
        let f = self.files.get_mut(&h).ok_or(ERR_INVALID_HANDLE)?;
        let base: i64 = match whence {
            0 => 0,
            1 => f.pos as i64,
            2 => f.data.len() as i64,
            _ => return Err(DosError(1)),
        };
        // 從檔頭起算時 CX:DX 是無號位置；其餘兩種是有號位移。
        let pos = if whence == 0 { offset as u32 as i64 } else { base + offset as i64 };
        if pos < 0 {
            return Err(DosError(0x19));
        }
        f.pos = pos as u32;
        Ok(f.pos)
    }

    /// INT 21h AH=3Eh。寫過的檔案存到可寫目錄，原版目錄不動。
    pub fn close(&mut self, h: u16) -> Result<(), DosError> {
        let f = self.files.remove(&h).ok_or(ERR_INVALID_HANDLE)?;
        if f.dirty {
            let _ = fs::create_dir_all(&self.write_dir);
            let path = self.write_dir.join(f.name.to_ascii_uppercase());
            fs::write(path, &f.data).map_err(|_| DosError(5))?;
        }
        Ok(())
    }

    pub fn original_dir(&self) -> &Path {
        &self.original_dir
    }
}

/// 讀取原版目錄中的檔案（不分大小寫）。
pub fn read_original(dir: &Path, name: &str) -> io::Result<Vec<u8>> {
    let want = name.to_ascii_uppercase();
    for e in fs::read_dir(dir)?.flatten() {
        if e.file_name().to_string_lossy().to_ascii_uppercase() == want {
            return fs::read(e.path());
        }
    }
    Err(io::Error::new(io::ErrorKind::NotFound, name.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setblock_then_allocate_matches_the_original_run() {
        // dosgolem 開機探針：PSP 01A9、SETBLOCK 1000h 後配置 7E2Ah 段得到 11AAh。
        let mut d = Dos::new(0x01A9, Path::new("/nonexistent"), Path::new("/nonexistent"));
        d.resize(0x01A9, 0x1000).unwrap();
        assert_eq!(d.allocate(0x7E2A, 0x01A9), Ok(0x11AA));
        d.free(0x11AA).unwrap();
        assert_eq!(d.allocate(0x10, 0x01A9), Ok(0x11AA));
    }

    #[test]
    fn allocation_failure_reports_largest_block() {
        let mut d = Dos::new(0x01A9, Path::new("/x"), Path::new("/x"));
        d.resize(0x01A9, 0x1000).unwrap();
        let err = d.allocate(0xF000, 0x01A9).unwrap_err();
        assert_eq!(err.0, ERR_INSUFFICIENT_MEMORY);
        assert_eq!(err.1, MEMORY_TOP - 0x11AA);
    }
}
