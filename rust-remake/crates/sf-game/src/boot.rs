//! 進入點與開機：記憶體配置、洗牌、CPU 校準、音效與滑鼠初始化、主迴圈分派。

use crate::{audio, config, ds, files, gfx, launcher, modes, mouse, title, Game};
use sf_machine::{Flow, Halt, ReadKind, DATA_SEG, PSP};

/// 10793h：SF.EXE 進入點。
pub fn start(g: &mut Game) -> Flow<()> {
    g.sync(0x10793)?;
    // 進入時 DS = PSP；切到資料段前存起來。
    g.set_ds16(ds::PSP_SEG, PSP);
    if !setup_memory(g) {
        return exit_program(g, g.ds_dollar(ds::MSG_NO_MEMORY));
    }
    shuffle_digits(g);
    g.m.vga.set_mode(0x13);
    calibrate(g)?;
    init_sound(g)?;
    g.set_ds16(ds::MOUSE_CURSOR_ON, 0);
    init_mouse(g)?;
    loop {
        // 107C0h
        flush_keyboard(g)?;
        g.set_ds16(ds::FRAME_COUNTER, 0);
        g.set_ds16(ds::FIGHTER_P1, 0);
        g.set_ds16(ds::FIGHTER_P2, 0);
        files::load_music(g, 1)?;
        files::play_loaded_music(g)?;
        files::load_sample(g, 3, 0)?;
        title::title(g)?;
        match g.ds16(ds::TOP_MODE) {
            0 => modes::single(g)?,
            1 => modes::versus(g)?,
            2 => {
                mouse::hide_cursor(g);
                config::config(g)?
            }
            4 => modes::demo(g)?,
            3 => return quit(g),
            _ => {}
        }
    }
}

/// ds:854h：離開時印在文字模式第 0 列的 80 字版權字串，以 `$` 結尾。
const MSG_BANNER: u16 = 0x0854;

/// 10826h：標題選單第 3 項，離開。
///
/// 淡出、回文字模式、以 INT 21h AH=49h 釋放 ds:0Ch 的配置區塊（不檢查結果）、
/// 1060Fh 以 INT 10h AH=2／AH=9 把 ds:854h 逐字印在第 0 列（屬性 1Fh）、INT 33h AX=0
/// 重設滑鼠、184ADh 關閉音效 driver，再以 INT 21h AH=4Ch 結束。結束碼是 184ADh 返回時的
/// AL：driver 已安裝時為 08h，否則是滑鼠重設回傳的 AL。
///
/// 文字模式的畫面記憶體不在比較域，Rust 不畫，字串放進 [`Halt::Exit`]。
fn quit(g: &mut Game) -> Flow<()> {
    gfx::fade(g, 1)?;
    g.m.vga.set_mode(3);
    let seg = g.ds16(ds::SCREEN_BUF_SEG);
    let _ = g.m.dos.free(seg);
    let banner = g.ds_dollar(MSG_BANNER);
    exit_program(g, banner)
}

/// 1083Dh：INT 33h AX=0 重設滑鼠（登記的回呼一併清掉）、184ADh 關閉 driver、以
/// INT 21h AH=4Ch 結束。記憶體配置失敗時從進入點直接跳來，這時 driver 還沒安裝。
/// `message` 是結束前印在畫面上的字串。
fn exit_program(g: &mut Game, message: String) -> Flow<()> {
    let ax = g.read(0x10840, ReadKind::MouseReset)?[0];
    g.m.mouse.handler = None;
    audio::shutdown(g, ax as u8)?;
    g.sync(0x10847)?;
    Err(Halt::Exit(message))
}

/// 10010h：把程式區塊縮成 1000h 段，再配置 7E2Ah 段，切成四個子區段。
/// 失敗時回文字模式並印 ds:756h 的訊息（呼叫端隨後結束）。
fn setup_memory(g: &mut Game) -> bool {
    let psp = g.ds16(ds::PSP_SEG);
    let ok = g.m.dos.resize(psp, 0x1000).is_ok();
    let seg = if ok { g.m.dos.allocate(0x7E2A, PSP).ok() } else { None };
    let Some(seg) = seg else {
        g.m.vga.set_mode(3);
        return false;
    };
    g.set_ds16(ds::SCREEN_BUF_SEG, seg);
    let data = seg.wrapping_add(0x1A80);
    g.set_ds16(ds::DATA_BUF_SEG, data);
    let load = data.wrapping_add(0x0A00);
    g.set_ds16(ds::LOAD_BUF_SEG, load);
    g.set_ds16(ds::SEG_10, load.wrapping_add(0x1010));
    true
}

/// 101FFh：以 ds:64Ch 為被除數，把 ds:34h 的 10 byte 陣列逐步旋轉（長度 10 遞減到 1），
/// 再把前四個值當十六進位數字組成 ds:650h。
fn shuffle_digits(g: &mut Game) {
    g.set_ds16(ds::SHUFFLE_LEN, 10);
    for _ in 0..10 {
        let n = g.ds16(ds::SHUFFLE_LEN);
        g.m.mem.movsb(DATA_SEG, ds::SHUFFLE_TEMP, DATA_SEG, ds::SHUFFLE_ARRAY, n);
        let rem = g.ds16(ds::SHUFFLE_SEED) % n;
        g.set_ds16(ds::SHUFFLE_REM, rem);
        g.m.mem.movsb(DATA_SEG, ds::SHUFFLE_ARRAY, DATA_SEG, ds::SHUFFLE_TEMP.wrapping_add(rem), n.wrapping_sub(rem));
        // 第三次 movsb 接著上一次的 di。
        let di = ds::SHUFFLE_ARRAY.wrapping_add(n.wrapping_sub(rem));
        g.m.mem.movsb(DATA_SEG, di, DATA_SEG, ds::SHUFFLE_TEMP, rem);
        g.set_ds16(ds::SHUFFLE_LEN, n.wrapping_sub(1));
    }
    // imul ax, 10h 取低 16 位元；add al 只加低位元組，不進位到 ah。
    let mut ax: u16 = g.ds8(0x37) as u16;
    for off in [0x36u16, 0x35, 0x34] {
        ax = ax.wrapping_mul(0x10);
        let al = (ax as u8).wrapping_add(g.ds8(off));
        ax = (ax & 0xFF00) | al as u16;
    }
    g.set_ds16(ds::SHUFFLE_VALUE, ax);
}

/// 10050h：關閉畫面更新，最多 40 次整屏複製並讀 BIOS tick，量出 18 tick 內完成幾次，
/// 換算延遲常數存 ds:22h。之後 DAC 全黑、恢復畫面更新。
/// 恢復畫面更新的 INT 10h（100B6h）會先經過 `SF.COM` 掛勾，正常啟動鏈在此寫入補丁，
/// 之後 10050h 開頭被換成讀 tick 的小函式，本函式不再被呼叫。
fn calibrate(g: &mut Game) -> Flow<()> {
    g.m.vga.refresh_enabled = false;
    let t0 = g.read(0x1005B, ReadKind::BiosTick)?[0];
    g.set_ds16(ds::DELAY_COUNT, t0);
    let elapsed = |g: &Game, now: u16| (now.wrapping_sub(g.ds16(ds::DELAY_COUNT)) as i16).wrapping_abs() as u16;
    for _ in 0..0x28 {
        gfx::copy_screen(g);
        let now = g.read(0x1006E, ReadKind::BiosTick)?[0];
        if elapsed(g, now) >= 0x12 {
            break;
        }
    }
    let now = g.read(0x10086, ReadKind::BiosTick)?[0];
    let e = elapsed(g, now);
    g.set_ds16(ds::DELAY_COUNT, 1);
    if e < 0x12 {
        let v = (0x12u16 - e).wrapping_mul(0x800).wrapping_add(0x3000);
        g.set_ds16(ds::DELAY_COUNT, v);
    }
    gfx::dac_black(g);
    launcher::int10(g, 0x1200, 0x36, 0x00B8);
    g.m.vga.refresh_enabled = true;
    Ok(())
}

/// 10152h：讀 FIGHT.CFG（檔名表 1Dh）到 ds:12h 段，依其位移 20h、21h 初始化音效。
fn init_sound(g: &mut Game) -> Flow<()> {
    let data = g.ds16(ds::DATA_BUF_SEG);
    files::load_file(g, 0x1D, data)?;
    let midi = g.m.mem.r16(data, 0x20);
    audio::init_midi(g, midi)?;
    let digital = g.m.mem.r16(data, 0x21);
    audio::init_digital(g, digital, data.wrapping_add(0x3C0))
}

/// 105DAh：重設滑鼠，登記移動回呼 104D1h，游標範圍 x 0–260h、y 0–B8h。
fn init_mouse(g: &mut Game) -> Flow<()> {
    let r = g.read(0x105DD, ReadKind::MouseReset)?;
    g.set_ds16(ds::MOUSE_PRESENT, r[0]);
    g.m.mouse.handler = Some((1, 0x104D1));
    g.m.mouse.x_range = (0, 0x260);
    g.m.mouse.y_range = (0, 0xB8);
    Ok(())
}

/// 15F06h：BIOS 鍵盤緩衝頭尾不同時以 INT 16h 讀掉一鍵，直到清空。
pub fn flush_keyboard(g: &mut Game) -> Flow<()> {
    loop {
        let r = g.read(0x15F0A, ReadKind::KeyBuffer)?;
        let (head, tail) = (r[0] as u8, r[1] as u8);
        if tail == head {
            return Ok(());
        }
        g.read(0x15F19, ReadKind::KeyRead)?;
    }
}
