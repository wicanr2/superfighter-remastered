//! 單打打完全部對手後的結局（174FEh）。
//!
//! 難度 0：製作群捲動（173FFh）加結尾圖 more3.fig（1720Eh）。
//! 難度 1：P1 角色的結局動畫（17494h）、製作群、over.fig（17294h）、more3.fig。
//! 難度 2：角色結局、city3.fig（17251h）、製作群、over.fig、six.fig（172E5h）。
//!
//! 一般通關 trace 有 1 號難度 0、0 號與 5 號難度 1、1 號難度 2，角色結局走過 0、1、5 號；2、3、4、6 號的
//! 角色結局由通關輔助的錄製走過（規格 055）。7 號的結局只依 IDA 翻譯〔強推論〕，由通關輔助的錄製補。

use crate::{audio, ds, files, gfx, launcher, load, Game};
use sf_machine::{Flow, Halt, ReadKind, DATA_SEG, VRAM_SEG};

/// 結局檔名表：29 個 ASCIIZ 指標（b_a.xbb 到 b_i.xbb、z0.fig 到 z18.fig、city3.fig 等）。
const FILE_NAMES: u16 = 0x426B;
/// 164D0h 開檔的 handle。
const FILE_HANDLE: u16 = 0x425B;
/// 製作群畫面的色號 0、1（3 byte 一色，原值 00 00 00 FF FF FF）。
const CREDIT_COLOURS: u16 = 0x425D;
/// 17494h 以角色號（未乘 2）取字的音樂表，原值 09 0C 05 0C 0B 0D 0A 07。
const ENDING_MUSIC: u16 = 0x4263;
/// 角色結局動畫帶的來源位置：低位元組是段內位移，高位元組乘 16 加到段值。
const STRIP: u16 = 0x4252;
/// 色盤旋轉時暫存被擠出的一色（字＋位元組）。
const ROTATE_SAVED: u16 = 0x4254;
/// 製作群各頁的檔名表索引：z0.fig，以及 z1.fig 到 z12.fig 共 16 頁。
const CREDIT_PAGES: [u16; 16] = [0x1B, 8, 9, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16];

/// 174FEh：依電腦難度 ds:1232h 播結局。
pub fn ending(g: &mut Game) -> Flow<()> {
    g.sync(0x174FE)?;
    match g.ds16(load::AI_LEVEL) {
        0 => {
            credits(g)?;
            final_picture(g, 0x1A, &WAIT_1720E)
        }
        1 => {
            fighter_ending(g)?;
            credits(g)?;
            game_over(g)?;
            final_picture(g, 0x1A, &WAIT_1720E)
        }
        _ => {
            fighter_ending(g)?;
            final_picture(g, 0x17, &WAIT_17251)?;
            credits(g)?;
            game_over(g)?;
            six(g)
        }
    }
}

// ---------------------------------------------------------------------------
// 製作群與結尾圖

/// 173FFh：製作群。停止音樂，播第 1 首，清畫面；把 CRTC 垂直顯示終點（索引 12h）低位元組
/// 改成 2，逐頁捲動 16 頁，清畫面後還原原值。
fn credits(g: &mut Game) -> Flow<()> {
    audio::stop_music(g)?;
    files::load_music(g, 1)?;
    files::play_loaded_music(g)?;
    clear_screen(g);
    g.out8(0x3D4, 0x12);
    let saved = g.m.vga.crtc_data();
    g.out8(0x3D5, 2);
    for page in CREDIT_PAGES {
        credit_page(g, page)?;
    }
    clear_screen(g);
    g.out8(0x3D4, 0x12);
    g.out8(0x3D5, saved);
    Ok(())
}

/// 17326h：一頁製作群。
///
/// 關閉畫面更新，把第 `si` 項圖檔解碼到 ds:10h 段（色盤寫 ds:48h，但這裡不用），等回掃後
/// 只設色號 0、1。從 ds:10h:0000 複製 320×60 到 A000:A280h（第 130 列）起，在初始顯示之外。
/// 接著 60 次回掃把顯示起點從第 0 列推到第 59 列，等 36 tick，再 60 次回掃退回第 0 列。
/// 第一次推進時恢復畫面更新。
fn credit_page(g: &mut Game, si: u16) -> Flow<()> {
    // INT 10h AX=1201h BL=36h：關閉畫面更新。
    launcher::int10(g, 0x1201, 0x36, 0x732D);
    g.m.vga.refresh_enabled = false;
    load_picture(g, si)?;
    g.sync(0x17359)?;
    g.out8(0x3C8, 0);
    for i in 0..6 {
        let v = g.ds8(CREDIT_COLOURS + i);
        g.out8(0x3C9, v);
    }
    let src = g.ds16(ds::SEG_10);
    copy_rows(g, src, 0, VRAM_SEG, 0xA280, 0x140, 0x3C);
    for cl in 0..0x3Cu16 {
        g.sync(0x1739F)?;
        set_start(g, cl.wrapping_mul(0x50));
        // INT 10h AX=1200h BL=36h：恢復畫面更新。
        launcher::int10(g, 0x1200, 0x36, 0x73C3);
        g.m.vga.refresh_enabled = true;
    }
    gfx::wait_ticks(g, 0x24)?;
    for cl in (1..=0x3Cu16).rev() {
        g.sync(0x173DC)?;
        set_start(g, (cl - 1).wrapping_mul(0x50));
    }
    Ok(())
}

/// CRTC 顯示起點：索引 0Dh 寫低位元組，0Ch 寫高位元組。
fn set_start(g: &mut Game, start: u16) {
    g.out8(0x3D4, 0x0D);
    g.out8(0x3D5, start as u8);
    g.out8(0x3D4, 0x0C);
    g.out8(0x3D5, (start >> 8) as u8);
}

/// 1720Eh、17251h：結尾圖。載入第 `si` 項圖檔，DAC 全黑後整張複製到畫面，淡入，等 18 tick，
/// 清掉鍵盤緩衝，再等到有按鍵或滑鼠按鈕。
fn final_picture(g: &mut Game, si: u16, wait: &KeyWait) -> Flow<()> {
    load_picture(g, si)?;
    gfx::dac_black(g);
    copy_picture(g);
    gfx::fade(g, 0)?;
    gfx::wait_ticks(g, 0x12)?;
    close_ending(g, wait)
}

/// 17294h：停止音樂、播第 8 首，接著與 1720Eh 相同的步驟顯示 over.fig（第 18h 項）。
fn game_over(g: &mut Game) -> Flow<()> {
    audio::stop_music(g)?;
    files::load_music(g, 8)?;
    files::play_loaded_music(g)?;
    final_picture(g, 0x18, &WAIT_17294)
}

/// 172E5h：清畫面，six.fig（第 19h 項）整張複製後直接以 ds:48h 設 DAC（不淡入），
/// 等 18 tick 後等按鍵。
fn six(g: &mut Game) -> Flow<()> {
    clear_screen(g);
    load_picture(g, 0x19)?;
    copy_picture(g);
    set_dac(g);
    gfx::wait_ticks(g, 0x12)?;
    close_ending(g, &WAIT_172E5)
}

// ---------------------------------------------------------------------------
// 等按鍵

/// 等按鍵或滑鼠按鈕的迴圈：讀 BIOS 鍵盤緩衝頭尾，不同就以 INT 16h 讀一鍵後離開（INT 16h
/// 經 IRET 返回，旗標保留比較的結果）；否則以 INT 33h AX=3 讀按鈕，非 0 就離開。
/// 原版多數這種迴圈不等硬體；`head` 是加在迴圈開頭讓按鍵在此交付的同步點。
struct KeyWait {
    head: Option<u32>,
    buffer: u32,
    key: u32,
    mouse: u32,
}

const WAIT_1720E: KeyWait = KeyWait { head: Some(0x17228), buffer: 0x1722C, key: 0x1723B, mouse: 0x17247 };
const WAIT_17251: KeyWait = KeyWait { head: Some(0x1726B), buffer: 0x1726F, key: 0x1727E, mouse: 0x1728A };
const WAIT_17294: KeyWait = KeyWait { head: Some(0x172BC), buffer: 0x172C0, key: 0x172CF, mouse: 0x172DB };
const WAIT_172E5: KeyWait = KeyWait { head: Some(0x172FD), buffer: 0x17301, key: 0x17310, mouse: 0x1731C };

/// `each` 是每輪在讀鍵之前的動作（16CB4h、16FC4h 每輪等 2 tick 並轉色盤）。
fn wait_key(g: &mut Game, w: &KeyWait, mut each: impl FnMut(&mut Game) -> Flow<()>) -> Flow<()> {
    loop {
        if let Some(site) = w.head {
            g.sync(site)?;
        }
        each(g)?;
        let buf = g.read(w.buffer, ReadKind::KeyBuffer)?;
        if buf[0] as u8 != buf[1] as u8 {
            g.read(w.key, ReadKind::KeyRead)?;
            return Ok(());
        }
        if g.read(w.mouse, ReadKind::MouseState)?[0] != 0 {
            return Ok(());
        }
    }
}

/// 清鍵盤（16531h）後等按鍵。
fn close_ending(g: &mut Game, wait: &KeyWait) -> Flow<()> {
    flush_keyboard(g)?;
    wait_key(g, wait, |_| Ok(()))
}

/// 16531h：BIOS 鍵盤緩衝頭尾不同時以 INT 16h 讀掉一鍵，直到清空。與 15F06h 相同。
fn flush_keyboard(g: &mut Game) -> Flow<()> {
    loop {
        let r = g.read(0x16535, ReadKind::KeyBuffer)?;
        if r[0] as u8 == r[1] as u8 {
            return Ok(());
        }
        g.read(0x16544, ReadKind::KeyRead)?;
    }
}

// ---------------------------------------------------------------------------
// 角色結局

/// 17494h：停止音樂，以 `ds:[4263h + 角色號]` 的字當曲號載入並播放，再依 P1 角色號
/// （ds:12ACh）分派結局動畫；7 以上都走 17135h。
///
/// 表是 8 個 byte，取字時高位元組是下一項（角色 7 是檔名表的第一個 byte），所以曲號
/// 都超出範圍，10181h 以它乘 4、乘 2 取到資料段其他位置的偏移與長度。原版疑似 bug，照錄。
fn fighter_ending(g: &mut Game) -> Flow<()> {
    audio::stop_music(g)?;
    let who = g.ds16(ds::FIGHTER_P1);
    let si = g.ds16(ENDING_MUSIC.wrapping_add(who));
    files::load_music(g, si)?;
    files::play_loaded_music(g)?;
    match who {
        0 => ending_0(g),
        1 => ending_1(g),
        2 => ending_2(g),
        3 => ending_3(g),
        4 => ending_4(g),
        5 => ending_5(g),
        6 => ending_6(g),
        _ => ending_7(g),
    }
}

/// 從 ds:10h + `add` 段、位移 `si` 連續讀出，寫到 A000:`di` 起 `width`×`rows` 的矩形（16596h）。
struct Blit {
    add: u16,
    si: u16,
    di: u16,
    width: u16,
    rows: u16,
}

impl Blit {
    const fn new(si: u16, di: u16, width: u16, rows: u16) -> Blit {
        Blit { add: 0, si, di, width, rows }
    }
}

/// 動畫帶：來源段 = ds:10h + `add` + ds:4253h × 16，位移 = ds:4252h；寫到 A000:`di` 起
/// `width`×`rows` 的矩形。呼叫端每格把 ds:4252h 加減一列寬，形成上下捲動。
struct Strip {
    add: u16,
    di: u16,
    width: u16,
    rows: u16,
}

fn blit(g: &mut Game, b: &Blit) {
    let src = g.ds16(ds::SEG_10).wrapping_add(b.add);
    copy_rows(g, src, b.si, VRAM_SEG, b.di, b.width, b.rows);
}

fn strip(g: &mut Game, s: &Strip) {
    let p = g.ds16(STRIP);
    let src = ((p >> 8) << 4).wrapping_add(s.add).wrapping_add(g.ds16(ds::SEG_10));
    copy_rows(g, src, p & 0xFF, VRAM_SEG, s.di, s.width, s.rows);
}

fn advance(g: &mut Game, step: u16) {
    let p = g.ds16(STRIP).wrapping_add(step);
    g.set_ds16(STRIP, p);
}

/// 角色結局的色盤旋轉。
#[derive(Clone, Copy)]
enum Rotation {
    /// 1680Ah／167E8h：色號 61h–68h 往前轉一格，等回掃後送 8 色。
    Sweep,
    /// 16BE4h／16BC2h：色號 27h、28h 互換，等回掃後送色號 26h、27h。
    Pair,
    /// 16F06h／16EE4h：色號 15h–18h 往後轉一格，等回掃後送 4 色，播 0 號 PCM 段。
    Wheel,
}

/// 16 格捲動：每格等 1 tick、畫動畫帶、指標加 `step`。給定 `rotate` 時，迴圈計數（16 到 1）
/// 與 `mask` 的交集為 0 時再轉一次色盤。
fn scroll(g: &mut Game, s: &Strip, step: u16, rotate: Option<(u16, Rotation)>) -> Flow<()> {
    for cx in (1..=0x10u16).rev() {
        gfx::wait_ticks(g, 1)?;
        strip(g, s);
        advance(g, step);
        if let Some((mask, r)) = rotate {
            if cx & mask == 0 {
                rotate_palette(g, r)?;
            }
        }
    }
    Ok(())
}

/// `n` 次：每次等 `ticks` tick 後轉一次色盤。
fn spin(g: &mut Game, n: u16, ticks: u16, r: Rotation) -> Flow<()> {
    for _ in 0..n {
        gfx::wait_ticks(g, ticks)?;
        rotate_palette(g, r)?;
    }
    Ok(())
}

fn rotate_palette(g: &mut Game, r: Rotation) -> Flow<()> {
    match r {
        Rotation::Sweep => {
            // 1680Ah：存下 ds:16Bh 的一色，ds:16Eh 起 21 byte 往前移 3，再把存的色放到 ds:180h。
            rotate_forward(g, 0x16B, 0x15);
            upload(g, 0x167F0, 0x61, 0x123, 0x18)
        }
        Rotation::Pair => {
            // 16BE4h：同上，從 ds:BDh 起移 3 byte。
            rotate_forward(g, 0xBD, 3);
            upload(g, 0x16BCA, 0x26, 0x72, 6)
        }
        Rotation::Wheel => {
            // 16F06h：存下 ds:90h 的一色，ds:87h–8Fh 以 std 往後移 3，存的色放到 ds:87h。
            // 方向旗標留在設起狀態；之後最先執行的字串指令都在 cld 之後。
            let saved = g.ds16(0x90);
            g.set_ds16(ROTATE_SAVED, saved);
            let b = g.ds8(0x92);
            g.set_ds8(ROTATE_SAVED + 2, b);
            for i in 0..9u16 {
                let v = g.ds8(0x8F - i);
                g.set_ds8(0x92 - i, v);
            }
            for (off, from) in [(0x89u16, ROTATE_SAVED + 2), (0x88, ROTATE_SAVED + 1), (0x87, ROTATE_SAVED)] {
                let v = g.ds8(from);
                g.set_ds8(off, v);
            }
            upload(g, 0x16EEC, 0x15, 0x3F, 0x0C)?;
            audio::play_sample(g, 0, 4, 1);
            Ok(())
        }
    }
}

/// 存下 `di` 的一色到 ds:4254h，`di + 3` 起 `count` byte 往前移 3（rep movsb），再把存的色寫回尾端。
fn rotate_forward(g: &mut Game, di: u16, count: u16) {
    let saved = g.ds16(di);
    g.set_ds16(ROTATE_SAVED, saved);
    let b = g.ds8(di + 2);
    g.set_ds8(ROTATE_SAVED + 2, b);
    g.m.mem.movsb(DATA_SEG, di, DATA_SEG, di + 3, count);
    let end = di + count;
    let w = g.ds16(ROTATE_SAVED);
    g.set_ds16(end, w);
    let b = g.ds8(ROTATE_SAVED + 2);
    g.set_ds8(end + 2, b);
}

/// 等垂直回掃（同步點 `site`）後，從色號 `index` 起送 ds:48h + `off` 的 `count` byte。
fn upload(g: &mut Game, site: u32, index: u8, off: u16, count: u16) -> Flow<()> {
    g.sync(site)?;
    g.out8(0x3C8, index);
    for i in 0..count {
        let v = g.ds8(ds::PALETTE + off + i);
        g.out8(0x3C9, v);
    }
    Ok(())
}

/// 角色結局共同的開頭：載入第 `si` 項原始圖檔到 ds:10h 段（`sample` 時接著以 101D6h 讀第
/// 4 段 PCM），DAC 全黑、清畫面、畫底圖，從檔頭 768 byte 取色盤（1654Eh），淡入。
fn open_ending(g: &mut Game, si: u16, sample: bool, base: &Blit) -> Flow<()> {
    let seg = g.ds16(ds::SEG_10);
    load_file(g, si, seg)?;
    if sample {
        files::load_sample(g, 4, 0)?;
    }
    gfx::dac_black(g);
    clear_screen(g);
    blit(g, base);
    palette_from_file(g);
    gfx::fade(g, 0)
}

/// 1668Bh：角色 0 的結局（b_a.xbb）。
fn ending_0(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0x1000, di: 0xC480, width: 0xE9, rows: 0x20 }; // 16653h
    const A: Blit = Blit::new(0x300, 0x4644, 0xB8, 0x59); // 165BCh
    const B: Blit = Blit::new(0x42FA, 0x4644, 0xB8, 0x59); // 165E1h
    const C: Blit = Blit::new(0x82F4, 0x4644, 0xB9, 0x59); // 16606h
    const D: Blit = Blit { add: 0x0C00, si: 0x347, di: 0x4644, width: 0xB9, rows: 0x59 }; // 1662Bh
    open_ending(g, 0, true, &A)?;
    g.set_ds16(STRIP, 0x122A);
    scroll(g, &S, 0xE9, None)?;
    gfx::wait_ticks(g, 0x24)?;
    blit(g, &B);
    audio::play_effect(g, 2);
    scroll(g, &S, 0xE9, None)?;
    gfx::wait_ticks(g, 0x0C)?;
    blit(g, &A);
    gfx::wait_ticks(g, 0x18)?;
    blit(g, &C);
    for _ in 0..2 {
        short_scroll(g, &S)?;
        blit(g, &D);
        short_scroll(g, &S)?;
        audio::play_sample(g, 1, 4, 1);
        blit(g, &C);
    }
    for _ in 0..4 {
        gfx::wait_ticks(g, 4)?;
        audio::play_sample(g, 1, 4, 1);
        blit(g, &D);
        gfx::wait_ticks(g, 4)?;
        audio::play_sample(g, 1, 4, 1);
        blit(g, &C);
    }
    close_ending(g, &KeyWait { head: Some(0x167BF), buffer: 0x167C3, key: 0x167D2, mouse: 0x167DE })
}

/// 1668Bh 的 4 格捲動（16739h、16755h）。
fn short_scroll(g: &mut Game, s: &Strip) -> Flow<()> {
    for _ in 0..4 {
        gfx::wait_ticks(g, 1)?;
        strip(g, s);
        advance(g, 0xE9);
    }
    Ok(())
}

/// 168B5h：角色 1 的結局（b_b.xbb）。
fn ending_1(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0x800, di: 0xD100, width: 0xCE, rows: 0x20 }; // 1687Dh
    open_ending(g, 1, false, &Blit::new(0x300, 0x3384, 0xB9, 0x76))?; // 16833h
    g.set_ds16(STRIP, 0x3A70);
    for _ in 0..2 {
        scroll(g, &S, 0xCE, Some((3, Rotation::Sweep)))?;
        spin(g, 9, 4, Rotation::Sweep)?;
    }
    blit(g, &Blit::new(0x5848, 0x3384, 0xB9, 0x76)); // 16858h
    for _ in 0..2 {
        scroll(g, &S, 0xCE, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    close_ending(g, &KeyWait { head: Some(0x16956), buffer: 0x1695A, key: 0x16969, mouse: 0x16975 })
}

/// 169FEh：角色 2 的結局（b_c.xbb）。
fn ending_2(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0, di: 0xC480, width: 0xC2, rows: 0x20 }; // 169C9h
    open_ending(g, 2, false, &Blit::new(0x300, 0x4644, 0xB9, 0x59))?; // 1697Fh
    g.set_ds16(STRIP, 0x8FC6);
    for _ in 0..3 {
        scroll(g, &S, 0xC2, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    blit(g, &Blit::new(0x4353, 0x4644, 0xB9, 0x59)); // 169A4h
    for _ in 0..2 {
        scroll(g, &S, 0xC2, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    close_ending(g, &KeyWait { head: Some(0x16A89), buffer: 0x16A8D, key: 0x16A9C, mouse: 0x16AA8 })
}

/// 16B1Fh：角色 3 的結局（b_e.xbb）。底圖是 185×128 的動畫帶，淡入後不等待地往上捲 236 次。
fn ending_3(g: &mut Game) -> Flow<()> {
    const TALL: Strip = Strip { add: 0, di: 0x1A84, width: 0xB9, rows: 0x80 }; // 16AB2h
    const S: Strip = Strip { add: 0x1000, di: 0xC200, width: 0xC1, rows: 0x20 }; // 16AE7h
    let seg = g.ds16(ds::SEG_10);
    load_file(g, 3, seg)?;
    gfx::dac_black(g);
    clear_screen(g);
    g.set_ds16(STRIP, 0xAD8C);
    strip(g, &TALL);
    palette_from_file(g);
    gfx::fade(g, 0)?;
    for _ in 0..0xEC {
        let p = g.ds16(STRIP).wrapping_sub(0xB9);
        g.set_ds16(STRIP, p);
        strip(g, &TALL);
    }
    g.set_ds16(STRIP, 0x1900);
    for _ in 0..5 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    close_ending(g, &KeyWait { head: Some(0x16B99), buffer: 0x16B9D, key: 0x16BAC, mouse: 0x16BB8 })
}

/// 16CB4h：角色 4 的結局（b_f.xbb）。最後的等按鍵每輪等 2 tick 並轉色盤，沒有另加同步點。
fn ending_4(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0x800, di: 0xC200, width: 0xC1, rows: 0x20 }; // 16C7Ch
    open_ending(g, 4, false, &Blit::new(0x300, 0x4644, 0xB9, 0x59))?; // 16C0Dh
    g.set_ds16(STRIP, 0x5003);
    scroll(g, &S, 0xC1, None)?;
    gfx::wait_ticks(g, 0x24)?;
    blit(g, &Blit::new(0x4351, 0x4644, 0xB9, 0x59)); // 16C32h
    for _ in 0..2 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    blit(g, &Blit::new(0x83A2, 0x4644, 0xB9, 0x59)); // 16C57h
    scroll(g, &S, 0xC1, Some((1, Rotation::Pair)))?;
    spin(g, 9, 2, Rotation::Pair)?;
    flush_keyboard(g)?;
    let w = KeyWait { head: None, buffer: 0x16D8C, key: 0x16D9B, mouse: 0x16DA7 };
    wait_key(g, &w, |g| spin(g, 1, 2, Rotation::Pair))
}

/// 16E30h：角色 5 的結局（b_g.xbb）。
fn ending_5(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0, di: 0xC200, width: 0xC1, rows: 0x20 }; // 16DFBh
    open_ending(g, 5, false, &Blit::new(0x300, 0x4644, 0xB9, 0x59))?; // 16DB1h
    g.set_ds16(STRIP, 0x97BB);
    for _ in 0..2 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    blit(g, &Blit::new(0x4353, 0x427E, 0xC5, 0x5E)); // 16DD6h
    for _ in 0..2 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    close_ending(g, &KeyWait { head: Some(0x16EBB), buffer: 0x16EBF, key: 0x16ECE, mouse: 0x16EDA })
}

/// 16FC4h：角色 6 的結局（b_h.xbb）。最後的等按鍵每輪等 2 tick 並轉色盤。
fn ending_6(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0x800, di: 0xBF80, width: 0xC7, rows: 0x20 }; // 16F8Ch
    open_ending(g, 6, true, &Blit::new(0x300, 0x4644, 0xB9, 0x59))?; // 16F42h
    g.set_ds16(STRIP, 0x3D1C);
    for _ in 0..2 {
        scroll(g, &S, 0xC7, Some((1, Rotation::Wheel)))?;
        spin(g, 9, 2, Rotation::Wheel)?;
    }
    blit(g, &Blit::new(0x4351, 0x1434, 0xD9, 0x81)); // 16F67h
    scroll(g, &S, 0xC7, Some((1, Rotation::Wheel)))?;
    spin(g, 9, 2, Rotation::Wheel)?;
    flush_keyboard(g)?;
    let w = KeyWait { head: None, buffer: 0x17091, key: 0x170A0, mouse: 0x170AC };
    wait_key(g, &w, |g| spin(g, 1, 2, Rotation::Wheel))
}

/// 17135h：角色 7 以上的結局（b_i.xbb）。
fn ending_7(g: &mut Game) -> Flow<()> {
    const S: Strip = Strip { add: 0, di: 0xBF80, width: 0xC1, rows: 0x20 }; // 17100h
    open_ending(g, 7, false, &Blit::new(0x300, 0x4644, 0xB9, 0x59))?; // 170B6h
    g.set_ds16(STRIP, 0x8FB6);
    for _ in 0..4 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    blit(g, &Blit::new(0x4353, 0x4644, 0xB9, 0x59)); // 170DBh
    for _ in 0..2 {
        scroll(g, &S, 0xC1, None)?;
        gfx::wait_ticks(g, 0x24)?;
    }
    close_ending(g, &KeyWait { head: Some(0x171C0), buffer: 0x171C4, key: 0x171D3, mouse: 0x171DF })
}

// ---------------------------------------------------------------------------
// 共用的低階函式

/// 171E9h：以 164D0h 把第 `si` 項讀到 ds:0Ch 段，解碼到 ds:10h:0000，色盤寫 ds:48h。
/// 17326h 開頭有相同的一段。
fn load_picture(g: &mut Game, si: u16) -> Flow<()> {
    let load = g.ds16(ds::SCREEN_BUF_SEG);
    load_file(g, si, load)?;
    let out = g.ds16(ds::SEG_10);
    let len = g.ds16(ds::FILE_SIZE);
    // 164D0h 返回時 es 換成遊戲資料段，di = 48h，所以色盤落在 ds:48h。
    gfx::decode_rle(g, load, 0, len, DATA_SEG, ds::PALETTE, out, 0);
    Ok(())
}

/// 164D0h（far）：依結局檔名表第 `si` 項開檔，每次 2000h byte 讀到 `es:0000` 起的連續段，
/// 每讀一次段值加 200h，累計長度存 ds:14h。與 100DEh 同樣做法，但檔名表與 handle 位置不同，
/// 也不檢查開檔結果。
fn load_file(g: &mut Game, si: u16, es: u16) -> Flow<()> {
    g.set_ds16(ds::FILE_SIZE, 0);
    let name_ptr = g.ds16(FILE_NAMES.wrapping_add(si.wrapping_shl(1)));
    let name = g.ds_asciiz(name_ptr);
    // 開檔失敗時原版把錯誤碼當 handle：讀檔回 CF 與非零錯誤碼，`cmp ax, 0` 不成立，
    // 於是把錯誤碼當長度累加並一直重讀。這條路徑不翻譯。
    let handle = g.m.dos.open(&name, 0).map_err(|_| Halt::Unported(0x164E1))?;
    g.set_ds16(FILE_HANDLE, handle);
    let mut seg = es;
    loop {
        let data = g.m.dos.read(handle, 0x2000).map_err(|e| files::dos_failure(&name, e))?;
        if data.is_empty() {
            break;
        }
        let at = sf_machine::linear(seg, 0);
        g.m.mem.slice_mut(at, data.len()).copy_from_slice(&data);
        let size = g.ds16(ds::FILE_SIZE).wrapping_add(data.len() as u16);
        g.set_ds16(ds::FILE_SIZE, size);
        seg = seg.wrapping_add(0x200);
    }
    g.m.dos.close(g.ds16(FILE_HANDLE)).map_err(|e| files::dos_failure(&name, e))
}

/// 1654Eh：ds:10h:0000 的 768 byte（180h 字）複製到 ds:48h。原版這裡沒有 cld；呼叫前的
/// 1656Bh、16596h 都已清方向旗標。
fn palette_from_file(g: &mut Game) {
    let src = g.ds16(ds::SEG_10);
    g.m.mem.movsw(DATA_SEG, ds::PALETTE, src, 0, 0x180);
}

/// 1657Ch：DAC 256 色直接設為 ds:48h。
fn set_dac(g: &mut Game) {
    g.out8(0x3C8, 0);
    for i in 0..0x300 {
        let v = g.ds8(ds::PALETTE + i);
        g.out8(0x3C9, v);
    }
}

/// 16519h：把 ds:10h 段的 64 KiB 複製到 A000h（rep movsw 8000h 次）。
fn copy_picture(g: &mut Game) {
    let src = g.ds16(ds::SEG_10);
    g.m.mem.movsw(VRAM_SEG, 0, src, 0, 0x8000);
}

/// 1656Bh：A000:0000 起 7D00h 個字清為 0（320×200）。
fn clear_screen(g: &mut Game) {
    g.m.mem.stosw(VRAM_SEG, 0, 0, 0x7D00);
}

/// 16596h：從 `src_seg:si` 連續讀出 `rows` 列、每列 `width` byte，寫到 `dst_seg:di` 起的矩形。
/// 每列重新從參數載入 di，目的段加 14h（320 byte），來源位移一路前進。
fn copy_rows(g: &mut Game, src_seg: u16, si: u16, dst_seg: u16, di: u16, width: u16, rows: u16) {
    let (mut si, mut es) = (si, dst_seg);
    for _ in 0..rows {
        (si, _) = g.m.mem.movsb(es, di, src_seg, si, width);
        es = es.wrapping_add(0x14);
    }
}
