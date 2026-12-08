//! 檔案載入與致命錯誤。原版以 INT 21h 讀檔；Rust 版經 [`sf_machine::dos`] 模型，
//! 原版目錄唯讀。

use crate::{audio, ds, Game};
use sf_machine::{Flow, Halt, ReadKind, DATA_SEG};

pub(crate) fn dos_failure(what: &str, err: sf_machine::dos::DosError) -> Halt {
    Halt::Exit(format!("{what}：DOS 錯誤 {}", err.0))
}

/// 100B9h：讀檔失敗。重設滑鼠、關閉 driver、釋放記憶體、回文字模式、印訊息後結束。
/// 正常啟動鏈中 `SF.COM` 把 100BCh 改成跳到 100DDh 的 `retn`，此函式變成直接返回；
/// 只有補丁寫入之前（校準結束前）才會真的結束程式。
pub fn fatal_error(g: &mut Game) -> Flow<()> {
    if g.launcher.patched() {
        return Ok(());
    }
    audio::stop_music(g)?; // 184ADh 關閉 driver 時先停止音樂。
    let seg = g.ds16(ds::SCREEN_BUF_SEG);
    let _ = g.m.dos.free(seg);
    g.m.vga.set_mode(3);
    Err(Halt::Exit(g.ds_dollar(ds::MSG_FILE_ERROR)))
}

/// 100DEh（far）：依檔名表第 `si` 項開檔，每次 2000h byte 讀到 `es:0000` 起的連續段，
/// 每讀一次段值加 200h。累計長度存 ds:14h。
pub fn load_file(g: &mut Game, si: u16, es: u16) -> Flow<()> {
    g.set_ds16(ds::FILE_SIZE, 0);
    let name_ptr = g.ds16(ds::FILE_NAME_TABLE.wrapping_add(si.wrapping_shl(1)));
    let name = g.ds_asciiz(name_ptr);
    let handle = match g.m.dos.open(&name, 0) {
        Ok(h) => h,
        Err(_) => {
            // 補丁後錯誤不再結束程式，原版以錯誤碼當 handle 繼續；此路徑尚未翻譯。
            fatal_error(g)?;
            return Err(Halt::Unported(0x100F4));
        }
    };
    g.set_ds16(ds::FILE_HANDLE, handle);
    let mut seg = es;
    loop {
        let data = g.m.dos.read(handle, 0x2000).map_err(|e| dos_failure(&name, e))?;
        if data.is_empty() {
            break;
        }
        let at = sf_machine::linear(seg, 0);
        g.m.mem.slice_mut(at, data.len()).copy_from_slice(&data);
        let size = g.ds16(ds::FILE_SIZE).wrapping_add(data.len() as u16);
        g.set_ds16(ds::FILE_SIZE, size);
        seg = seg.wrapping_add(0x200);
    }
    g.m.dos.close(g.ds16(ds::FILE_HANDLE)).map_err(|e| dos_failure(&name, e))
}

/// 10181h：從音樂檔讀第 `si` 首到 ds:12h 段。偏移表為 32 位元，長度表為 16 位元。
pub fn load_music(g: &mut Game, si: u16) -> Flow<()> {
    let name = g.ds_asciiz(ds::MUSIC_FILE_NAME);
    let handle = match g.m.dos.open(&name, 0) {
        Ok(h) => h,
        Err(_) => {
            // 補丁後錯誤不再結束程式，原版以錯誤碼當 handle 繼續；此路徑尚未翻譯。
            fatal_error(g)?;
            return Err(Halt::Unported(0x1018F));
        }
    };
    g.set_ds16(ds::FILE_HANDLE, handle);
    // les dx, [si*4+784h]：dx 為低字、es 為高字，作為 CX:DX。
    let entry = ds::MUSIC_OFFSETS.wrapping_add(si.wrapping_shl(2));
    let (high, low) = g.m.mem.far_ptr(DATA_SEG, entry);
    let offset = (high as u32) << 16 | low as u32;
    g.m.dos.seek(handle, 0, offset as i32).map_err(|e| dos_failure(&name, e))?;
    let count = g.ds16(ds::MUSIC_LENGTHS.wrapping_add(si.wrapping_shl(1)));
    let data = g.m.dos.read(handle, count).map_err(|e| dos_failure(&name, e))?;
    let at = sf_machine::linear(g.ds16(ds::DATA_BUF_SEG), 0);
    g.m.mem.slice_mut(at, data.len()).copy_from_slice(&data);
    g.m.dos.close(g.ds16(ds::FILE_HANDLE)).map_err(|e| dos_failure(&name, e))
}

/// 101C9h：播放 ds:12h:0000 的曲子。
pub fn play_loaded_music(g: &mut Game) -> Flow<()> {
    let seg = g.ds16(ds::DATA_BUF_SEG);
    audio::play_music(g, seg, 0)
}

/// 101D6h：等 driver 的 PCM 播完，再把檔名表第 `si + 0Ch` 項讀到 ds:12h + `dx` + 3C0h 段。
pub fn load_sample(g: &mut Game, si: u16, dx: u16) -> Flow<()> {
    // 19817h 回傳 cs:word_1979Ch 低位元組；非零時重試（test ax, 0FFFFh）。
    while g.read(0x101D6, ReadKind::PcmBusy)?[0] != 0 {}
    let seg = dx.wrapping_add(g.ds16(ds::DATA_BUF_SEG)).wrapping_add(0x3C0);
    load_file(g, si.wrapping_add(0x0C), seg)
}
