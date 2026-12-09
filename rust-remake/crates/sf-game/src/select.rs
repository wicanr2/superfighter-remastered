//! 選角畫面：113E4h 與選角迴圈 110E0h。
//!
//! 畫面下方 8 格角色，游標以左右鍵或滑鼠移動，Enter 或按滑鼠選定。P1 選定後同一迴圈重來一次
//! 給 P2。控制方式為電腦（4）時由 1102Dh 送出模擬按鍵；展示模式由 10F9Dh 代為選角。
//!
//! 游標可以右移到 10。肖像檔（檔名表第 4 項 BIGFIG.XBB，95579 byte）正好 11 張，第 8–10 張是
//! 正常肖像；格框表只有 8 項，第 8–10 格的框讀到表後的變數，原版照樣畫，這裡也照樣算。

use crate::{audio, boot, ds, files, gfx, mouse, rng, title, Game};
use sf_machine::{Flow, ReadKind, VRAM_SEG};

/// 格框色號：一般格。
const BOX_IDLE: u8 = 0xF0;
/// 格框色號：游標所在格，每輪閃爍。
const BOX_CURSOR: u8 = 0xF1;
/// P1 肖像在 A000h 的位移（第 15 列第 11 行）。
const PORTRAIT_P1: u16 = 0x12CB;
/// P2 肖像在 A000h 的位移（第 15 列第 213 行）。
const PORTRAIT_P2: u16 = 0x1395;
/// 控制方式：電腦。
const CPU: u16 = 4;
/// 每張肖像在肖像檔內占的 byte 數：300h byte 的檔頭（前 60h byte 是 32 色色盤），再接 89×89 點。
const PORTRAIT_STRIDE: u32 = 0x21F1;
const PORTRAIT_SIZE: u16 = 0x59;

/// 選角迴圈每輪的去向。
enum Next {
    /// 回到 110E0h 開頭：重畫游標格與肖像（P1 選定後換 P2 也走這裡）。
    Restart,
    /// 離開選角。
    Exit,
    /// 進下一輪（11100h）。
    Frame,
}

/// `loop` 指令的次數：cx 為 0 時 65536 次。
fn loop_count(cx: u16) -> u32 {
    if cx == 0 {
        0x10000
    } else {
        cx as u32
    }
}

/// 10DA6h：以色號 `colour` 畫第 `index` 格的框。
///
/// 框座標取自 ds:12D7h + index × 8。上緣自左向右寫 x1 − x0 點；右緣從 (x1, y0) 往下寫
/// y1 − y0 點；再反向（std）寫下緣 x1 − x0 點與左緣 y1 − y0 點。`rep` 次數為 0 時不寫，
/// `loop` 次數為 0 時寫 65536 次（第 8 格之後全為 0 的框就是這樣）。
fn draw_box(g: &mut Game, colour: u8, index: u16) {
    let b = ds::SELECT_BOXES.wrapping_add(index << 3);
    let x0 = g.ds16(b);
    let y0 = g.ds16(b.wrapping_add(2));
    let x1 = g.ds16(b.wrapping_add(4));
    let y1 = g.ds16(b.wrapping_add(6));
    let width = x1.wrapping_sub(x0);
    let height = y1.wrapping_sub(y0);
    let mut di = y0.wrapping_mul(0x140).wrapping_add(x0);
    di = g.m.mem.stosb(VRAM_SEG, di, colour, width);
    for _ in 0..loop_count(height) {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_add(1).wrapping_add(0x13F);
    }
    for _ in 0..width {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_sub(1);
    }
    for _ in 0..loop_count(height) {
        g.m.mem.w8(VRAM_SEG, di, colour);
        di = di.wrapping_sub(1).wrapping_sub(0x13F);
    }
}

/// 10E86h：畫第 `index` 號角色的肖像到 A000:`pos`，並把它的 32 色寫進 DAC 與 ds:48h 色盤。
///
/// 肖像檔在 ds:10h 段，第 `index` 張從 index × 21F1h byte 處開始（換成段加位移）。
/// P1（ds:12B4h = 12CBh）用色號 A0h 起、正向畫；P2 用色號 C0h 起、左右鏡像畫在 pos+1 到 pos+59h。
/// P2 分支以 `std` 結束返回；之後的字串指令前都有 `cld`，所以不影響結果。
fn draw_portrait(g: &mut Game, index: u16, pos: u16) {
    let at = PORTRAIT_STRIDE * index as u32;
    let src = ((at >> 4) as u16).wrapping_add(g.ds16(ds::SEG_10));
    let base = (at & 0xF) as u16;
    let left = g.ds16(ds::PORTRAIT_POS) == PORTRAIT_P1;
    let first: u8 = if left { 0xA0 } else { 0xC0 };
    g.out8(0x3C8, first);
    for k in 0..0x60 {
        let v = g.m.mem.r8(src, base.wrapping_add(k));
        g.out8(0x3C9, v);
    }
    let pal = ds::PALETTE + first as u16 * 3;
    for k in 0..0x60 {
        let v = g.m.mem.r8(src, base.wrapping_add(k));
        g.set_ds8(pal + k, v);
    }
    // 第二個 lodsb 迴圈結束時 si 已前進 60h，再加 2A0h（10EE3h），點陣從 +300h 開始。
    let mut si = base.wrapping_add(0x300);
    let mut row = if left { pos } else { pos.wrapping_add(PORTRAIT_SIZE) };
    for _ in 0..PORTRAIT_SIZE {
        let mut di = row;
        for _ in 0..PORTRAIT_SIZE {
            let v = g.m.mem.r8(src, si).wrapping_add(first);
            si = si.wrapping_add(1);
            g.m.mem.w8(VRAM_SEG, di, v);
            di = if left { di.wrapping_add(1) } else { di.wrapping_sub(1) };
        }
        row = row.wrapping_add(0x140);
    }
}

/// 10F50h：ds:12B6h 低 8 位元中為 0 的角色，把色盤 ds:48h 裡對應的 16 色改成灰階。
///
/// 第 i 位元對應色號 20h + 16i 起 16 色。灰階 = (30r + 59g + 11b) / 100，三分量都寫成它。
fn grey_unavailable(g: &mut Game) {
    let mut si = ds::PALETTE + 0x60;
    let mut mask = g.ds16(ds::ROSTER);
    for _ in 0..8 {
        if mask & 1 == 0 {
            for _ in 0..16 {
                let r = g.ds8(si) as u16 * 0x1E;
                let gr = g.ds8(si + 1) as u16 * 0x3B;
                let b = g.ds8(si + 2) as u16 * 0x0B;
                let grey = (r.wrapping_add(gr).wrapping_add(b) / 100) as u8;
                for k in 0..3 {
                    g.set_ds8(si + k, grey);
                }
                si += 3;
            }
        } else {
            si += 0x30;
        }
        mask >>= 1;
    }
}

/// 游標移到 ds:12B0h 後重畫：收起滑鼠游標、舊格改回一般框、新格畫亮框、畫新肖像、允許游標重畫。
/// 對應 11273h–1129Bh、112BEh–112E6h 與 10E48h–10E70h 三段相同的序列。
fn move_cursor(g: &mut Game) {
    mouse::hide_cursor(g);
    let prev = g.ds16(ds::SELECT_PREV);
    draw_box(g, BOX_IDLE, prev);
    let cur = g.ds16(ds::SELECT_CURSOR);
    draw_box(g, BOX_CURSOR, cur);
    g.set_ds16(ds::SELECT_PREV, cur);
    let pos = g.ds16(ds::PORTRAIT_POS);
    draw_portrait(g, cur, pos);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
}

/// 10DF6h：滑鼠落在哪一格。`cx`、`dx` 是 INT 33h 的座標（橫座標除以 2 後比較），框為左上含、
/// 右下不含，只查前 8 格。落在非游標格時移動游標並重畫滑鼠游標。
///
/// 回傳原版返回時的 bx：展示模式、電腦選角已取初值（ds:1Ah 低位元組非零）或滑鼠游標不在畫面上
/// （ds:648h 非零）時原樣傳回呼叫端的 bx（INT 33h 的按鍵狀態）；落在第 i 格時為 i；都不在時為 8。
fn hover(g: &mut Game, bx: u16, cx: u16, dx: u16) -> Flow<u16> {
    if g.ds16(ds::TOP_MODE) == 4
        || g.ds16(ds::FRAME_COUNTER) & 0xFF != 0
        || g.ds16(ds::CURSOR_HIDDEN) != 0
    {
        return Ok(bx);
    }
    let x = cx >> 1;
    for i in 0..8u16 {
        let b = ds::SELECT_BOXES + i * 8;
        let inside = g.ds16(b) <= x
            && g.ds16(b + 2) <= dx
            && g.ds16(b + 4) > x
            && g.ds16(b + 6) > dx;
        if !inside {
            continue;
        }
        if i != g.ds16(ds::SELECT_CURSOR) {
            g.set_ds16(ds::SELECT_CURSOR, i);
            move_cursor(g);
            mouse::draw_cursor(g)?;
        }
        return Ok(i);
    }
    Ok(8)
}

/// 10F9Dh：展示模式代為選角，回傳模擬按鍵（4B00h 左、4D00h 右、0Dh Enter）。
///
/// ds:1Ah 為 0 時取初值：停 (ds:159Eh & 3) + 1 次，每次移動 ds:159Fh & 0Fh 的低 3 位元
/// 不為 7 時才移。等 9 tick 後，玩家按鍵或按滑鼠時設 ds:1Ah = FFFFh 讓展示結束。
fn demo_move(g: &mut Game) -> Flow<u16> {
    let init = |g: &mut Game| {
        g.set_ds8(ds::AI_STOPS, (g.ds8(ds::RNG_STATE) & 3) + 1);
        g.set_ds8(ds::AI_MOVES, g.ds8(ds::RNG_STATE + 1) & 0x0F);
        let n = g.ds16(ds::FRAME_COUNTER).wrapping_add(1);
        g.set_ds16(ds::FRAME_COUNTER, n);
    };
    if g.ds16(ds::FRAME_COUNTER) == 0 {
        init(g);
    }
    let key = loop {
        // 10FBCh
        if g.ds8(ds::AI_MOVES) & 7 != 7 {
            let moves = g.ds8(ds::AI_MOVES).wrapping_sub(1);
            g.set_ds8(ds::AI_MOVES, moves);
            break if moves & 0x10 != 0 { 0x4B00 } else { 0x4D00 };
        }
        // 10FD9h
        if g.ds8(ds::AI_STOPS) == 0 {
            init(g);
            continue;
        }
        let stops = g.ds8(ds::AI_STOPS) - 1;
        g.set_ds8(ds::AI_STOPS, stops);
        if stops == 0 {
            break 0x0D;
        }
        g.set_ds8(ds::AI_MOVES, g.ds8(ds::RNG_STATE + 1) & 0x0F);
    };
    // 10FF7h
    gfx::wait_ticks(g, 9)?;
    let buf = g.read(0x11002, ReadKind::KeyBuffer)?;
    let quit = if buf[0] as u8 != buf[1] as u8 {
        g.read(0x11011, ReadKind::KeyRead)?;
        true
    } else {
        g.read(0x1101D, ReadKind::MouseState)?[0] & 7 != 0
    };
    if quit {
        g.set_ds16(ds::FRAME_COUNTER, 0xFFFF);
    }
    Ok(key)
}

/// 1102Dh：控制方式為電腦的玩家選角，回傳模擬按鍵（4B00h 左、4D00h 右、0Dh Enter）。
///
/// 與 10F9Dh 相似：初值改為停 (ds:159Eh & 2) + 1 次；最後一次之前，游標所在角色在 ds:12B6h
/// 的位元為 0 時不停、繼續移動。選定時設 ds:1Ah = 8000h。等 6 tick 後返回。
fn cpu_move(g: &mut Game) -> Flow<u16> {
    if g.ds16(ds::FRAME_COUNTER) & 0xFF == 0 {
        g.set_ds8(ds::AI_STOPS, (g.ds8(ds::RNG_STATE) & 2) + 1);
        g.set_ds8(ds::AI_MOVES, g.ds8(ds::RNG_STATE + 1) & 0x0F);
        let n = g.ds16(ds::FRAME_COUNTER).wrapping_add(1);
        g.set_ds16(ds::FRAME_COUNTER, n);
    }
    let key = loop {
        // 1104Dh
        if g.ds8(ds::AI_MOVES) & 7 != 7 {
            let moves = g.ds8(ds::AI_MOVES).wrapping_sub(1);
            g.set_ds8(ds::AI_MOVES, moves);
            break if moves & 0x10 != 0 { 0x4B00 } else { 0x4D00 };
        }
        // 1106Ah
        if g.ds8(ds::AI_STOPS) == 1 {
            g.set_ds8(ds::AI_MOVES, g.ds8(ds::AI_MOVES).wrapping_add(1));
            // 1107Dh：ds:12B6h 右移 cursor + 1 次，最後移出的位元。
            let shifts = loop_count(g.ds16(ds::SELECT_CURSOR).wrapping_add(1));
            let roster = g.ds16(ds::ROSTER) as u32;
            let available = shifts <= 16 && (roster >> (shifts - 1)) & 1 != 0;
            if !available {
                continue;
            }
        }
        // 11085h
        let stops = g.ds8(ds::AI_STOPS).wrapping_sub(1);
        g.set_ds8(ds::AI_STOPS, stops);
        if stops != 0 {
            g.set_ds8(ds::AI_MOVES, g.ds8(ds::RNG_STATE + 1) & 0x0F);
            continue;
        }
        g.set_ds16(ds::FRAME_COUNTER, 0x8000);
        break 0x0D;
    };
    gfx::wait_ticks(g, 6)?;
    Ok(key)
}

/// 110ABh：直接指定角色 `who`。畫肖像、寫 ds:12AEh；正在選 P1 時另寫 ds:12ACh 並換 P2。
/// 回傳 0 表示換 P2（P1 剛選定），FFFFh 表示 P2 選定。
fn assign(g: &mut Game, who: u16) -> u16 {
    mouse::hide_cursor(g);
    let pos = g.ds16(ds::PORTRAIT_POS);
    draw_portrait(g, who, pos);
    g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
    g.set_ds16(ds::FIGHTER_P2, who);
    if g.ds16(ds::PORTRAIT_POS) == PORTRAIT_P2 {
        return 0xFFFF;
    }
    g.set_ds16(ds::FIGHTER_P1, who);
    g.set_ds16(ds::PORTRAIT_POS, PORTRAIT_P2);
    0
}

/// 11388h：密技。單打不比對，原樣傳回按鍵。
///
/// 其他模式逐字比對 ds:12C0h 的字串（ASCII，即 al），比對完播 1 號音效並設 ds:12B8h。之後按 1、2、3
/// 經 110ABh 直接選 8、9、10 號角色，回傳 110ABh 的結果（0 或 FFFFh）；其他按鍵原樣傳回。
fn cheat_key(g: &mut Game, key: u16) -> u16 {
    if g.ds16(ds::TOP_MODE) == 0 {
        return key;
    }
    let al = key as u8;
    let pos = g.ds16(ds::CHEAT_POS);
    let at = ds::CHEAT_CODE.wrapping_add(pos);
    if al == g.ds8(at) {
        g.set_ds16(ds::CHEAT_POS, pos.wrapping_add(1));
        if g.ds8(at.wrapping_add(1)) == 0 {
            audio::play_effect(g, 1);
            g.set_ds16(ds::CHEAT_ON, 1);
            return key;
        }
    } else {
        g.set_ds16(ds::CHEAT_POS, 0);
    }
    if g.ds16(ds::CHEAT_ON) == 0 {
        return key;
    }
    let who = match al {
        b'1' => 8,
        b'2' => 9,
        b'3' => 0x0A,
        _ => return key,
    };
    assign(g, who)
}

/// 選定游標所在格或滑鼠點的格 `who`（112EFh–1130Eh、11208h–11228h）。
fn choose(g: &mut Game, who: u16) -> Next {
    if g.ds16(ds::PORTRAIT_POS) == PORTRAIT_P2 {
        g.set_ds16(ds::FIGHTER_P2, who);
        return Next::Exit;
    }
    g.set_ds16(ds::FIGHTER_P1, who);
    g.set_ds16(ds::PORTRAIT_POS, PORTRAIT_P2);
    g.set_ds16(ds::FRAME_COUNTER, 0x8000);
    Next::Restart
}

/// 111EEh–11238h：滑鼠。按鍵狀態有變而且有鍵按著時，以 10DF6h 的結果決定是否選定（< 8）；
/// 其他情形只跟隨游標。之後等 2 tick。
fn mouse_step(g: &mut Game) -> Flow<Next> {
    let r = g.read(0x111F1, ReadKind::MouseState)?;
    let (bx, cx, dx) = (r[0], r[1], r[2]);
    if bx != g.ds16(ds::MOUSE_BUTTONS) {
        g.set_ds16(ds::MOUSE_BUTTONS, bx);
        if bx & 7 != 0 {
            let who = hover(g, bx, cx, dx)?;
            if who < 8 {
                return Ok(choose(g, who));
            }
            gfx::wait_ticks(g, 2)?;
            return Ok(Next::Frame);
        }
    }
    hover(g, bx, cx, dx)?;
    gfx::wait_ticks(g, 2)?;
    Ok(Next::Frame)
}

/// 1124Eh–112ECh：處理按鍵（玩家或電腦）。Esc 離開，Enter 選定，左右移動游標，其他鍵略過；
/// 沒有離開時接著做滑鼠。
///
/// 左鍵：游標低 3 位元為 0 時先設 8，再減 1（0 → 7、8 → 7）。右鍵：10 → 0，其他加 1。
fn handle_key(g: &mut Game, key: u16) -> Flow<Next> {
    match key as u8 {
        0x1B => return Ok(Next::Exit),
        0x0D => {
            let who = g.ds16(ds::SELECT_CURSOR);
            return Ok(choose(g, who));
        }
        _ => {}
    }
    let cur = g.ds16(ds::SELECT_CURSOR);
    if key == 0x4B00 {
        let base = if cur & 7 == 0 { 8 } else { cur };
        g.set_ds16(ds::SELECT_CURSOR, base.wrapping_sub(1));
        move_cursor(g);
    } else if key == 0x4D00 {
        let next = if cur == 0x0A { 0 } else { cur.wrapping_add(1) };
        g.set_ds16(ds::SELECT_CURSOR, next);
        move_cursor(g);
    }
    mouse_step(g)
}

/// 11149h–1123Bh：決定這一輪的按鍵來源。
///
/// 展示模式由 10F9Dh 代選。P1 階段：ds:3EB7h 的字組為 4 時由電腦選；上一場 P1 回合勝數較多時
/// 沿用原角色並換 P2。P2 階段：P2 勝數較多時沿用原角色並離開；ds:12B6h 低位元組為 0 時直接
/// 指定魔王並離開；ds:3EB8h 的字組為 4 時由電腦選。其餘讀 BIOS 鍵盤，按鍵先經密技比對。
fn frame(g: &mut Game) -> Flow<Next> {
    let key = if g.ds16(ds::TOP_MODE) == 4 {
        let key = demo_move(g)?;
        if g.ds16(ds::FRAME_COUNTER) == 0xFFFF {
            return Ok(Next::Exit);
        }
        Some(key)
    } else if g.ds16(ds::FRAME_COUNTER) & 0x8000 == 0 {
        if g.ds16(ds::CONTROL_P1) == CPU {
            Some(cpu_move(g)?)
        } else if g.ds16(ds::ROUND_WINS_P1) > g.ds16(ds::ROUND_WINS_P2) {
            let who = g.ds16(ds::FIGHTER_P1);
            assign(g, who);
            g.set_ds16(ds::FRAME_COUNTER, 0x8000);
            return Ok(Next::Restart);
        } else {
            None
        }
    } else if g.ds16(ds::ROUND_WINS_P2) > g.ds16(ds::ROUND_WINS_P1) {
        let who = g.ds16(ds::FIGHTER_P2);
        assign(g, who);
        return Ok(Next::Exit);
    } else if g.ds16(ds::ROSTER) & 0xFF == 0 {
        // 111A0h：12B6h 高位元組低 3 位元的 1 個數為 n，P2 = 11 − n（`adc al, 7` 前的
        // `xor ah, ah` 已清進位）。算法假設魔王依 8、9、10 號的順序被打敗；電腦的游標（1102Dh）
        // 提早選了 9 或 10 號時，算出的是已劃掉的魔王，打贏也劃不掉剩下的位元，一直重打（規格 054）。
        let n = (g.ds16(ds::ROSTER) >> 8 & 7).count_ones() as u16;
        g.set_ds16(ds::FIGHTER_P2, 11 - n);
        let who = g.ds16(ds::FIGHTER_P2);
        assign(g, who);
        return Ok(Next::Exit);
    } else if g.ds16(ds::CONTROL_P2) == CPU {
        Some(cpu_move(g)?)
    } else {
        None
    };
    let key = match key {
        Some(key) => key,
        None => {
            // 111D2h
            let buf = g.read(0x111D6, ReadKind::KeyBuffer)?;
            if buf[0] as u8 == buf[1] as u8 {
                return mouse_step(g);
            }
            let raw = g.read(0x111E5, ReadKind::KeyRead)?[0];
            match cheat_key(g, raw) {
                0 => return Ok(Next::Restart),
                0xFFFF => return Ok(Next::Exit),
                key => key,
            }
        }
    };
    handle_key(g, key)
}

/// 110E0h：選角迴圈。
///
/// 開頭畫游標格亮框與目前玩家的肖像；每輪更新亂數、等垂直回掃、讓色號 F1h 依 ds:1Ch 閃爍，
/// 再依 [`frame`] 取按鍵並處理。離開前播 1 號音效。
fn select_loop(g: &mut Game) -> Flow<()> {
    'restart: loop {
        let cur = g.ds16(ds::SELECT_CURSOR);
        draw_box(g, BOX_CURSOR, cur);
        g.set_ds16(ds::SELECT_PREV, cur);
        let pos = g.ds16(ds::PORTRAIT_POS);
        draw_portrait(g, cur, pos);
        g.set_ds16(ds::MOUSE_CURSOR_ON, 1);
        loop {
            // 11100h
            rng::step(g)?;
            g.sync(0x1110B)?;
            title::blink(g, BOX_CURSOR);
            match frame(g)? {
                Next::Frame => {}
                Next::Restart => continue 'restart,
                Next::Exit => break 'restart,
            }
        }
    }
    audio::play_effect(g, 1);
    Ok(())
}

/// 113E4h：選角畫面。單打、雙打、展示共用。
///
/// 以 BIOS tick 設亂數種子，換選角音樂與音效，載入並淡入選角背景（檔名表第 3 項），把未開放
/// 的角色改成灰階，載入肖像檔（第 4 項）到 ds:10h 段，清鍵盤後進選角迴圈。單打時游標從上次的
/// P1 角色開始（小於 8 時）。
pub fn select(g: &mut Game) -> Flow<()> {
    let tick = g.read(0x113E8, ReadKind::BiosTick)?[0];
    g.set_ds8(ds::RNG_STATE, tick as u8);
    g.set_ds8(ds::RNG_STATE + 1, (tick >> 8) as u8);
    g.set_ds16(ds::FRAME_COUNTER, 0);
    g.set_ds16(ds::CHEAT_POS, 0);
    g.set_ds16(ds::CHEAT_POS_2, 0);
    g.set_ds16(ds::CHEAT_POS_3, 0);
    audio::stop_music(g)?;
    files::load_music(g, 2)?;
    files::play_loaded_music(g)?;
    files::load_sample(g, 3, 0)?;
    g.set_ds16(ds::SELECT_CURSOR, 0);
    if g.ds16(ds::TOP_MODE) == 0 {
        let p1 = g.ds16(ds::FIGHTER_P1);
        if p1 < 8 {
            g.set_ds16(ds::SELECT_CURSOR, p1);
        }
    }
    g.set_ds16(ds::PORTRAIT_POS, PORTRAIT_P1);
    title::load_picture(g, 3)?;
    gfx::dac_black(g);
    gfx::copy_screen(g);
    let cur = g.ds16(ds::SELECT_CURSOR);
    draw_box(g, BOX_CURSOR, cur);
    g.set_ds16(ds::SELECT_PREV, cur);
    grey_unavailable(g);
    gfx::fade(g, 0)?;
    let seg = g.ds16(ds::SEG_10);
    files::load_file(g, 4, seg)?;
    boot::flush_keyboard(g)?;
    select_loop(g)?;
    mouse::hide_cursor(g);
    Ok(())
}
