//! 正常啟動鏈中常駐程式對 `SF.EXE` 的影響。
//!
//! `PLAY.BAT` 先執行 `NOKEY /y`，再執行 `SF`；`SF.COM` 解密自身、掛上 INT 10h 與 INT 62h，
//! 然後 EXEC `SF.EXE`。證據與推論等級見 `docs/spec/052-launcher-chain.md`。
//!
//! - `NOKEY.EXE` 的 INT 21h 掛勾只在開檔返回位址為 00E9h、且 CS:80E5h／80E7h 為
//!   01BBh／A000h 時改寫遊戲。本版開檔返回位址為 00EFh，CS:80E5h 是程式碼 9E74h，
//!   條件恆不成立，因此不建模。〔已證實：靜態 bytes 與 dosgolem 寫入監看〕
//! - `SF.COM` 的 INT 10h 掛勾在遊戲第一次以 AX=1200h、BL=36h 恢復畫面更新時，
//!   確認版本後把補丁寫進 `SF.EXE` 程式段，然後停用自己。補丁 bytes 由玩家提供的
//!   `SF.COM` 解密取得，不收進本專案。〔已證實：解密結果與執行時常駐記憶體相同〕

use std::path::Path;

use sf_machine::memory::Memory;
use sf_machine::{dos, sha256, DATA_SEG, LOAD_SEG};

use crate::Game;

pub const SF_COM_SHA256: &str = "f194ff7cce7975aabff3f8ec5f92a8b0ca2db0368c33ed29aba7bd7b70f6392e";

/// `SF.COM` 常駐部分。
#[derive(Clone)]
pub struct SfCom {
    /// 解密後的 COM 映像；索引 0 是偏移 100h。
    image: Vec<u8>,
    /// 0159:0204h 的 `jmp short` 是否仍跳進檢查碼。補丁寫完後原版把位移改成 0。
    armed: bool,
    /// 補丁是否已寫入。
    patched: bool,
}

/// 0111h–0130h：以 0100h–0130h 的 49 byte 為金鑰，從 046Bh 往下逐 byte XOR 到 0131h；
/// 金鑰索引從 0130h 往下走，每 31h byte 重新開始。進入時 CH=0（DOS 啟動 COM 時 CX=00FFh）。
pub fn decrypt(file: &[u8]) -> Vec<u8> {
    let mut img = file.to_vec();
    let at = |off: usize| off - 0x100;
    let mut di = 0x46Busize;
    'pass: loop {
        let mut si = 0x130usize;
        for _ in 0..0x31 {
            if di == 0x130 {
                break 'pass;
            }
            img[at(di)] ^= img[at(si)];
            si -= 1;
            di -= 1;
        }
    }
    img
}

impl SfCom {
    pub fn load(original_dir: &Path) -> Result<SfCom, String> {
        let bytes = dos::read_original(original_dir, "SF.COM").map_err(|e| format!("讀不到 SF.COM：{e}"))?;
        let got = sha256::hex(&sha256::sha256(&bytes));
        if got != SF_COM_SHA256 {
            return Err(format!("SF.COM 的 SHA-256 為 {got}，不是已驗證的版本"));
        }
        if bytes.len() != 0x36C {
            return Err("SF.COM 長度不符".into());
        }
        Ok(SfCom { image: decrypt(&bytes), armed: true, patched: false })
    }

    fn bytes(&self, off: u16, len: u16) -> &[u8] {
        let i = off as usize - 0x100;
        &self.image[i..i + len as usize]
    }

    fn word(&self, off: u16) -> u16 {
        let b = self.bytes(off, 2);
        u16::from_le_bytes([b[0], b[1]])
    }

    fn set_word(&mut self, off: u16, v: u16) {
        let i = off as usize - 0x100;
        self.image[i..i + 2].copy_from_slice(&v.to_le_bytes());
    }

    pub fn patched(&self) -> bool {
        self.patched
    }
}

/// 0159:0204h（sub_1794）：INT 10h 掛勾。`ret_ip` 是遊戲 INT 10h 指令之後的位址（CS 為
/// 01B9h）。符合條件時寫入補丁；之後原版一律轉交 BIOS，這裡由呼叫端自行處理 BIOS 部分。
pub fn int10(g: &mut Game, ax: u16, bl: u8, ret_ip: u16) {
    if !g.launcher.armed || bl != 0x36 || ax != 0x1200 {
        return;
    }
    let cs = LOAD_SEG;
    let mem = &mut g.m.mem;
    // 兩處招式比對碼的 `cmp al,[bx+di]`（3A 01）相對返回位址的位置要對。
    if mem.r16(cs, ret_ip.wrapping_add(0x2874)) != 0x013A || mem.r16(cs, ret_ip.wrapping_add(0x28F2)) != 0x013A {
        return;
    }
    // 兩個 SF.EXE 版本：校準函式開頭 `mov bl,36h`（B3 36）在 004Ah 或 0050h。
    let bx: u16 = if mem.r16(cs, 0x4A) == 0x36B3 {
        0
    } else if mem.r16(cs, 0x50) == 0x36B3 {
        6
    } else {
        return;
    };
    let com = &mut g.launcher;
    // 補丁片段內三個 DS 位移依版本調整（cs:2DBh、2DFh、2E7h）。
    for off in [0x2DB, 0x2DF, 0x2E7] {
        let v = com.word(off).wrapping_sub(bx);
        com.set_word(off, v);
    }
    // sub_1888：11 byte 寫到兩處招式比對碼。
    for rel in [0x2871u16, 0x28EF] {
        put(mem, cs, ret_ip.wrapping_add(rel), com.bytes(0x2C3, 11));
    }
    put(mem, cs, 0x4A + bx, com.bytes(0x2CE, 0x1E));
    put(mem, cs, 0x5D99 + bx, com.bytes(0x2EC, 4));
    put(mem, cs, 0x5E30 + bx, com.bytes(0x2F0, 6));
    put(mem, cs, 0x3F27 + bx, com.bytes(0x2F6, 1));
    put(mem, cs, 0x1633 + bx, com.bytes(0x2F7, 1));
    mem.w16(cs, 0xB6 + bx, 0x1FEB);
    com.armed = false;
    com.patched = true;
}

fn put(mem: &mut Memory, seg: u16, off: u16, bytes: &[u8]) {
    for (i, b) in bytes.iter().enumerate() {
        mem.w8(seg, off.wrapping_add(i as u16), *b);
    }
}

/// 0159:030Eh（sub_189E）：INT 62h，補丁後的招式比對碼以 `AL`=實際輸入、
/// `DS:[BX+DI]`=期待輸入呼叫。期待值為 5 或 6 且實際輸入等於下一個期待值時，
/// 跳過一筆歷史（SI 加一）並視為符合。回傳 `(AL, SI)`：0 不符；符合時 SI 為 0 得 1，否則 2。
pub fn int62(mem: &Memory, al: u8, bx: u16, di: u16, si: u16) -> (u8, u16) {
    let at = bx.wrapping_add(di);
    let want = mem.r8(DATA_SEG, at);
    let mut si = si;
    let matched = if al == 0xFF || al == want {
        true
    } else if (want == 6 || want == 5) && al == mem.r8(DATA_SEG, at.wrapping_add(1)) {
        si = si.wrapping_add(1);
        true
    } else {
        false
    };
    if !matched {
        return (0, si);
    }
    (if si == 0 { 1 } else { 2 }, si)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn int62_follows_resident_code() {
        let mut m = Memory::new();
        m.w8(DATA_SEG, 0x100, 6);
        m.w8(DATA_SEG, 0x101, 3);
        assert_eq!(int62(&m, 6, 0x100, 0, 5), (2, 5));
        assert_eq!(int62(&m, 3, 0x100, 0, 5), (2, 6));
        assert_eq!(int62(&m, 3, 0x100, 0, 0xFFFF), (1, 0));
        assert_eq!(int62(&m, 2, 0x100, 0, 5), (0, 5));
        assert_eq!(int62(&m, 0xFF, 0x100, 0, 0), (1, 0));
    }

    #[test]
    fn decrypt_keeps_key_and_header() {
        let file: Vec<u8> = (0..0x36Cu32).map(|i| (i * 7 + 3) as u8).collect();
        let img = decrypt(&file);
        assert_eq!(&img[..0x31], &file[..0x31]);
        assert_eq!(img[0x46B - 0x100], file[0x46B - 0x100] ^ file[0x130 - 0x100]);
        assert_eq!(img[0x46B - 0x100 - 0x31], file[0x46B - 0x100 - 0x31] ^ file[0x130 - 0x100]);
    }
}
