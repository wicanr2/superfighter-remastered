//! 對戰前的讀檔與畫面準備（15D16h 開頭的一串呼叫）。
//!
//! 開檔失敗時原版以 INT 21h AH=9 印 ds:3F3Eh 的 "Cannot open file"，再跳過該檔繼續；
//! 這條路徑在 mode 13h 下會把文字寫進畫面，尚未翻譯，遇到時回報 [`Halt::Unported`]。

use crate::fighter::{self, Side, P1};
use crate::{audio, ds, files, gfx, Game};
use sf_machine::{linear, Flow, Halt, DATA_SEG, VRAM_SEG};

/// 對戰讀檔共用的 handle（ds:1326h）。〔已證實〕
pub const HANDLE: u16 = 0x1326;
/// 兩個角色檔的載入段（ds:132Ah、132Ch）。13277h 設為 ds:10h 與 ds:10h + 24B5h；
/// 13C38h 把角色檔讀完表頭後的其餘內容讀到這兩段。133F4h 先借 P1 段放介面圖檔。〔已證實〕
pub const BANK_P1: u16 = 0x132A;
pub const BANK_P2: u16 = 0x132C;
/// 場景編號（ds:1338h），15206h 取 P2 的角色編號；13284h 以它選場景圖檔。〔已證實〕
pub const STAGE: u16 = 0x1338;
/// 本場已打的回合數（ds:1318h）。15206h 清零，每回合結束加一，到 9 結束整場。〔強推論〕
pub const ROUND_NUMBER: u16 = 0x1318;
/// 電腦難度（ds:1232h），13377h 以它選 AIDATA.DAT 的第幾段 C0h byte；展示固定用 1。〔強推論〕
pub const AI_LEVEL: u16 = 0x1232;
/// AIDATA.DAT 讀入的位置（C0h byte）。〔已證實〕
pub const AI_DATA: u16 = 0x15DA;

/// 開檔（INT 21h AX=3D00h），handle 存 ds:1326h。`fail` 是原版開檔失敗時跳到的位址。
fn open(g: &mut Game, name: u16, fail: u32) -> Flow<u16> {
    let name = g.ds_asciiz(name);
    match g.m.dos.open(&name, 0) {
        Ok(h) => {
            g.set_ds16(HANDLE, h);
            Ok(h)
        }
        Err(_) => Err(Halt::Unported(fail)),
    }
}

/// INT 21h AH=3Fh：讀 `count` byte 到 `seg:off`，回傳實際讀到的長度（AX）。
fn read(g: &mut Game, h: u16, seg: u16, off: u16, count: u16) -> Flow<u16> {
    let data = g.m.dos.read(h, count).map_err(|e| files::dos_failure("讀檔", e))?;
    g.m.mem.slice_mut(linear(seg, off), data.len()).copy_from_slice(&data);
    Ok(data.len() as u16)
}

/// 從 `seg:0000` 起每次讀 `chunk` byte，段值每次加 `step`，讀到 0 byte 為止。回傳累計長度。
fn read_all(g: &mut Game, h: u16, seg: u16, chunk: u16, step: u16) -> Flow<u16> {
    let (mut seg, mut total) = (seg, 0u16);
    loop {
        let n = read(g, h, seg, 0, chunk)?;
        if n == 0 {
            return Ok(total);
        }
        total = total.wrapping_add(n);
        seg = seg.wrapping_add(step);
    }
}

/// INT 21h AH=3Eh：關閉 ds:1326h。
fn close(g: &mut Game) -> Flow<()> {
    g.m.dos.close(g.ds16(HANDLE)).map_err(|e| files::dos_failure("關檔", e))
}

/// 11631h：讀取畫面。非展示且 ds:650h（補丁前為 64Eh）為 0 時先呼叫 1814Ah；
/// 接著淡出、讀檔名表第 0Bh 項到 ds:0Ch 段，解碼到 ds:0Eh 段並直接顯示。
pub fn loading_screen(g: &mut Game) -> Flow<()> {
    g.sync(0x11631)?;
    // SF.COM 把 11639h 的 si 由 2 改成 4，旗標由 ds:64Eh 換成 ds:650h（規格 052）。
    let flag = if g.launcher.patched() { 0x650 } else { 0x64E };
    if g.ds16(ds::TOP_MODE) != 4 && g.ds8(flag) == 0 {
        g.sync(0x1814A)?;
        return Err(Halt::Unported(0x1814A));
    }
    gfx::fade(g, 1)?;
    let src = g.ds16(ds::SCREEN_BUF_SEG);
    files::load_file(g, 0x0B, src)?;
    let out = g.ds16(ds::LOAD_BUF_SEG);
    let len = g.ds16(ds::FILE_SIZE);
    gfx::decode_rle(g, src, 0, len, DATA_SEG, ds::PALETTE, out, 0);
    gfx::dac_black(g);
    copy_back_buffer(g);
    set_dac(g)
}

/// 13E44h：把 ds:0Eh 段 64 KiB 複製到 A000h。
pub fn copy_back_buffer(g: &mut Game) {
    let src = g.ds16(ds::LOAD_BUF_SEG);
    g.m.mem.movsw(VRAM_SEG, 0, src, 0, 0x8000);
}

/// 13DCEh：不等回掃，把 ds:48h 的 256 色直接寫進 DAC。
pub fn set_dac(g: &mut Game) -> Flow<()> {
    g.sync(0x13DCE)?;
    g.out8(0x3C8, 0);
    for i in 0..0x300 {
        let v = g.ds8(ds::PALETTE + i);
        g.out8(0x3C9, v);
    }
    Ok(())
}

/// 13277h：兩個角色載入段。
pub fn set_banks(g: &mut Game) -> Flow<()> {
    g.sync(0x13277)?;
    let base = g.ds16(ds::SEG_10);
    g.set_ds16(BANK_P1, base);
    g.set_ds16(BANK_P2, base.wrapping_add(0x24B5));
    Ok(())
}

/// 13377h：讀 AIDATA.DAT（ds:4015h）第 `ds:1232h` 段（展示用第 1 段）的 C0h byte 到 ds:15DAh。
pub fn load_ai(g: &mut Game) -> Flow<()> {
    g.sync(0x13377)?;
    let h = open(g, 0x4015, 0x133BD)?;
    let level = if g.ds16(ds::TOP_MODE) == 4 { 1 } else { g.ds16(AI_LEVEL) };
    let offset = level as u32 * 0xC0;
    g.m.dos.seek(h, 0, offset as i32).map_err(|e| files::dos_failure("AIDATA.DAT", e))?;
    read(g, h, DATA_SEG, AI_DATA, 0xC0)?;
    close(g)
}

/// 13284h：場景與介面。場景圖檔（ds:4020h 表第 `ds:1338h` 項）每次 8000h byte 讀到
/// ds:10h 段（段值每次加 800h），長度累計在 ds:14h，再解碼到 ds:0Ch 段、色盤到 ds:48h。
/// 之後 BOARD.XBB 的 2800h byte 到 ds:0Ch + 1000h 段的 8000h，0-9.XBB 的 834h byte 到
/// ds:2F28h，STAR.XBB 的 745h byte 到 ds:3766h。
pub fn load_stage(g: &mut Game) -> Flow<()> {
    g.sync(0x13284)?;
    let name = g.ds16(0x4020u16.wrapping_add(g.ds16(STAGE).wrapping_shl(1)));
    let h = open(g, name, 0x1336F)?;
    g.set_ds16(ds::FILE_SIZE, 0);
    let seg = g.ds16(ds::SEG_10);
    let total = read_all(g, h, seg, 0x8000, 0x800)?;
    g.set_ds16(ds::FILE_SIZE, total);
    close(g)?;
    let out = g.ds16(ds::SCREEN_BUF_SEG);
    gfx::decode_rle(g, seg, 0, total, DATA_SEG, ds::PALETTE, out, 0);

    let h = open(g, 0x3FC2, 0x1336F)?;
    read(g, h, out.wrapping_add(0x1000), 0x8000, 0x2800)?;
    close(g)?;
    let h = open(g, 0x3FD7, 0x1336F)?;
    read(g, h, DATA_SEG, 0x2F28, 0x834)?;
    close(g)?;
    let h = open(g, 0x3FDF, 0x1336F)?;
    read(g, h, DATA_SEG, 0x3766, 0x745)?;
    close(g)
}

/// 13667h：畫一張圖。圖的第一個字組低 byte 是寬、高 byte 是列數（0 為 256），
/// 每列複製寬度個 byte 到 `dst:di`，換列時目的段加 `stride`（段落）。回傳來源的新 si。
fn blit(g: &mut Game, src: u16, si: u16, dst: u16, di: u16, stride: u16) -> u16 {
    let header = g.m.mem.r16(src, si);
    let mut si = si.wrapping_add(2);
    let width = header & 0xFF;
    let mut rows = (header >> 8) as u8;
    let mut dst = dst;
    loop {
        si = g.m.mem.movsb(dst, di, src, si, width).0;
        dst = dst.wrapping_add(stride);
        rows = rows.wrapping_sub(1);
        if rows == 0 {
            return si;
        }
    }
}

/// NAME.XBB 內第 `i` 張圖的位移（ds:132Ah 段開頭的字組表）。
fn name_entry(g: &Game, i: u16) -> u16 {
    g.m.mem.r16(g.ds16(BANK_P1), i.wrapping_shl(1))
}

/// 133F4h：讀 NAME.XBB（ds:400Ch）到 ds:132Ah 段（每次 400h byte、段值加 40h），
/// 把兩名角色的名字與已得勝場畫到介面緩衝 ds:0Ch + 1000h 段，最後由 134E7h 做回合字樣。
pub fn draw_names(g: &mut Game) -> Flow<()> {
    g.sync(0x133F4)?;
    let h = open(g, 0x400C, 0x133FF)?;
    let bank = g.ds16(BANK_P1);
    read_all(g, h, bank, 0x400, 0x40)?;
    close(g)?;

    let board = g.ds16(ds::SCREEN_BUF_SEG).wrapping_add(0x1000);
    let p1 = g.ds16(ds::FIGHTER_P1);
    let si = name_entry(g, p1);
    blit(g, bank, si, board, 0x9A52, 0x14);
    // 勝場：第 0Bh 張圖，P1 由 8006h 往右、P2 由 8130h 往左，每個間隔 0Ch。
    let wins = g.ds16(ds::ROUND_WINS_P1);
    if wins != 0 {
        let mut n: u16 = 1;
        loop {
            let si = name_entry(g, 0x0B);
            blit(g, bank, si, board, 0x8006 + 0x0C * (n & 0xFF), 0x14);
            if n >= g.ds16(ds::ROUND_WINS_P1) {
                break;
            }
            n += 1;
        }
    }
    // P2 的名字靠右對齊 9B6Eh。
    let p2 = g.ds16(ds::FIGHTER_P2);
    let si = name_entry(g, p2);
    let width = g.m.mem.r16(bank, si) & 0xFF;
    blit(g, bank, si, board, 0x9B6Eu16.wrapping_sub(width), 0x14);
    let wins = g.ds16(ds::ROUND_WINS_P2);
    if wins != 0 {
        let mut n: u16 = 1;
        loop {
            let si = name_entry(g, 0x0B);
            blit(g, bank, si, board, 0x8130u16.wrapping_sub(0x0C * (n & 0xFF)), 0x14);
            if n >= g.ds16(ds::ROUND_WINS_P2) {
                break;
            }
            n += 1;
        }
    }
    round_banner(g);
    Ok(())
}

/// 134E7h：在 ds:0Eh 段開頭組一張 96×15 的回合字樣圖（表頭 0F60h），內容是 NAME.XBB 第
/// 0Ch 張圖，位移 53h 處再放 0-9.XBB 的回合數字（第 ds:1318h + 1 個，14×15）。
/// NAME.XBB 第 0Dh 張圖的 5A2h byte 原樣複製到 ds:0Eh:05A2h。
fn round_banner(g: &mut Game) {
    let buf = g.ds16(ds::LOAD_BUF_SEG);
    let bank = g.ds16(BANK_P1);
    g.m.mem.stosb(buf, 0, 0, 0x5A2);
    g.m.mem.w16(buf, 0, 0x0F60);
    let si = name_entry(g, 0x0C);
    blit(g, bank, si, buf, 2, 6);

    let digit = g.ds16(ROUND_NUMBER).wrapping_add(1).wrapping_shl(1);
    let mut si = g.ds16(0x2F12u16.wrapping_add(digit)).wrapping_add(0x2F28);
    let mut seg = buf;
    for _ in 0..0x0F {
        si = g.m.mem.movsb(seg, 0x53, DATA_SEG, si, 0x0E).0;
        seg = seg.wrapping_add(6);
    }

    let si = name_entry(g, 0x0D);
    g.m.mem.movsb(buf, 0x5A2, bank, si, 0x5A2);
}

/// 133C5h：讀 SHADOW.XLP（ds:3FCCh）的 227h byte 到 ds:1346h。
pub fn load_shadow(g: &mut Game) -> Flow<()> {
    g.sync(0x133C5)?;
    let h = open(g, 0x3FCC, 0x133EC)?;
    read(g, h, DATA_SEG, 0x1346, 0x227)?;
    close(g)
}

/// 每名角色檔讀入的位置。
struct FighterFile {
    /// 角色編號所在的 DS 位移。
    id: u16,
    /// 動作表 600h byte。
    actions: u16,
    /// 4C8h byte。
    table: u16,
    /// 32 色色盤寫到 ds:48h 的位置。
    palette: u16,
    /// 120h byte。
    extra: u16,
    /// 其餘內容的載入段所在的 DS 位移。
    bank: u16,
    /// 開檔失敗時跳到的位址。
    fail: u32,
}

const FIGHTER_FILES: [FighterFile; 2] = [
    FighterFile { id: ds::FIGHTER_P1, actions: 0x1946, table: 0x2546, palette: 0x240, extra: 0x1706, bank: BANK_P1, fail: 0x13CBB },
    FighterFile { id: ds::FIGHTER_P2, actions: 0x1F46, table: 0x2A0E, palette: 0x2A0, extra: 0x1826, bank: BANK_P2, fail: 0x13D45 },
];

/// 13C38h：讀兩名角色的 SFMANxx.DAT（ds:4036h 表）。依序 600h、4C8h、60h（色盤）、120h，
/// 其餘每次 2000h byte 讀到載入段（段值加 200h）。之後讀 BOARD.COL 的 60h byte 到
/// 色盤 A0h–BFh；兩邊同一角色時，P2 色盤前 16 色改用 MAN.COL 第 `角色編號` 段 30h byte。
pub fn load_fighters(g: &mut Game) -> Flow<()> {
    g.sync(0x13C38)?;
    for f in &FIGHTER_FILES {
        let name = g.ds16(0x4036u16.wrapping_add(g.ds16(f.id).wrapping_shl(1)));
        let h = open(g, name, f.fail)?;
        read(g, h, DATA_SEG, f.actions, 0x600)?;
        read(g, h, DATA_SEG, f.table, 0x4C8)?;
        read(g, h, DATA_SEG, ds::PALETTE + f.palette, 0x60)?;
        read(g, h, DATA_SEG, f.extra, 0x120)?;
        let bank = g.ds16(f.bank);
        read_all(g, h, bank, 0x2000, 0x200)?;
        close(g)?;
    }
    let h = open(g, 0x3FF0, 0x13D75)?;
    read(g, h, DATA_SEG, ds::PALETTE + 0x1E0, 0x60)?;
    close(g)?;
    if g.ds16(ds::FIGHTER_P1) == g.ds16(ds::FIGHTER_P2) {
        let h = open(g, 0x3FE8, 0x13DC6)?;
        let offset = g.ds16(ds::FIGHTER_P1) as u32 * 0x30;
        g.m.dos.seek(h, 0, offset as i32).map_err(|e| files::dos_failure("MAN.COL", e))?;
        read(g, h, DATA_SEG, ds::PALETTE + 0x2A0, 0x30)?;
        close(g)?;
    }
    Ok(())
}

/// 137A3h（P1）／13883h（P2）：勝方換成勝利動作。依角色編號查 ds:404Ch 表的檔名，自 60h
/// 起讀 120h byte 圖檔索引與其餘圖（每次 2000h byte，段值加 200h）到該方的載入段；再依
/// ds:4062h 表讀 600h byte 動作表。動作設為亂數 ds:15A1h 的位元 0，讀入勝利音效（第 2 + 0Ch
/// 項），角色有勝利語音（ds:3F69h 非 0）時播放。
pub fn load_victory(g: &mut Game, s: Side) -> Flow<()> {
    let id = g.ds16(s.w(ds::FIGHTER_P1));
    let name = g.ds16(0x404Cu16.wrapping_add(id.wrapping_shl(1)));
    let h = open(g, name, if s == P1 { 0x13807 } else { 0x138E7 })?;
    g.m.dos.seek(h, 0, 0x60).map_err(|e| files::dos_failure("WIN", e))?;
    read(g, h, DATA_SEG, fighter::SPRITE_INDEX + 0x120 * s.0, 0x120)?;
    let bank = g.ds16(s.w(BANK_P1));
    read_all(g, h, bank, 0x2000, 0x200)?;
    close(g)?;
    let name = g.ds16(0x4062u16.wrapping_add(id.wrapping_shl(1)));
    let h = open(g, name, if s == P1 { 0x1383B } else { 0x1391B })?;
    read(g, h, DATA_SEG, s.actions(), 0x600)?;
    close(g)?;
    g.set_ds8(s.b(fighter::ACTION), g.ds8(0x15A1) & 1);
    g.set_ds8(s.frame(fighter::F_TIMER), 0);
    g.set_ds8(s.b(fighter::STEP), 0);
    g.set_ds16(0x3F5C, 2);
    files::load_sample(g, 2, 0)?;
    let voice = g.ds8(0x3F69u16.wrapping_add(id));
    if voice != 0 {
        let cl = g.ds8(0x3F74u16.wrapping_add(id));
        audio::play_sample(g, voice as u16 - 1, 3, cl as u16);
    }
    Ok(())
}
