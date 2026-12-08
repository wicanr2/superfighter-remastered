//! 對戰畫面：背景、影子、角色圖、飛行道具、介面疊圖、計時、回合字樣與送顯示。
//!
//! 畫面先組在 ds:0Eh 段（每列 320 byte），13E5Ch 再整段複製到 A000h。背景在 ds:0Ch 段
//! （每列 480 byte），介面疊圖在 ds:0Ch + 1000h 段的 8000h。
//!
//! 每次寫畫面緩衝或 A000h 之前，以 [`Game::draw`] 送出繪製事件（規格 053 D）：語意種類加上
//! 這次迴圈的實際參數（[`Raster`]）。回合字樣的來源圖（134E7h 組圖、13570h 換第二張）寫在
//! 畫面緩衝開頭的不可見列，屬來源準備，不送事件。

use crate::fighter::{self, Side, P1, P2};
use crate::{audio, ds, load, Game};
use sf_machine::{DrawKind, Flow, Ink, Raster, Sprite, SpritePart, DATA_SEG, LOAD_SEG, VRAM_SEG};

/// 每列 `count` byte 的光柵。來源與目的位移連續（來源每列再加 `src_skip`）、目的段每列加
/// `dst_seg_step`；其他欄位由呼叫端改。
fn raster(src: (u16, u16), dst: (u16, u16), count: u32, rows: u32, ink: Ink) -> Raster {
    Raster { src, src_skip: 0, src_seg_step: 0, dst, dst_row: 0, dst_seg_step: 0x14, step: 1, count, rows, ink }
}

/// `loop` 式的列數：8 位元計數為 0 時跑 256 次。
fn rows8(n: u8) -> u32 {
    if n == 0 { 0x100 } else { n as u32 }
}

/// `rep`／`dec cx; jnz` 式的 byte 數：16 位元計數為 0 時跑 65536 次。
fn count16(n: u16) -> u32 {
    if n == 0 { 0x10000 } else { n as u32 }
}

/// 背景複製：每列 movsw A0h 次；來源段每列加 1Eh（480 byte）、位移不變；目的位移接續。
fn background(src: (u16, u16), dst: (u16, u16), rows: u32) -> Raster {
    Raster {
        src,
        src_skip: 0x140u16.wrapping_neg(),
        src_seg_step: 0x1E,
        dst,
        dst_row: 0x140,
        dst_seg_step: 0,
        step: 1,
        count: 0x140,
        rows,
        ink: Ink::Copy,
    }
}

/// 畫面垂直位移（ds:1334h，byte），12h 起算以 8 為單位隨兩人的高度上移。〔強推論〕
pub const SCROLL_Y: u16 = 0x1334;
/// 13E5Ch 算出的顯示起點（ds:1330h）。〔已證實〕
pub const DISPLAY_START: u16 = 0x1330;
/// 先畫哪一方（ds:1335h）：0 時先畫 P2。〔強推論〕
pub const DRAW_ORDER: u16 = 0x1335;
/// 兩名角色圖的上緣（字組，ds:16DEh、16E0h），129C9h 算出。〔強推論〕
pub const TOP: u16 = 0x16DE;
/// 0-9.XBB 的位移表（ds:2F12h）與資料（ds:2F28h）。〔已證實〕
pub const DIGIT_INDEX: u16 = 0x2F12;
pub const DIGITS: u16 = 0x2F28;
/// 影子圖（ds:1346h，SHADOW.XLP）。〔已證實〕
pub const SHADOW: u16 = 0x1346;
/// 影子繪製的暫存（ds:2h 起點、ds:4h 每列寬度），原版借用資料段開頭兩個字組。〔已證實〕
const SCRATCH_DI: u16 = 0x0002;
const SCRATCH_CX: u16 = 0x0004;

fn back(g: &Game) -> u16 {
    g.ds16(ds::LOAD_BUF_SEG)
}

fn board(g: &Game) -> u16 {
    g.ds16(ds::SCREEN_BUF_SEG).wrapping_add(0x1000)
}

/// 13E09h：背景依鏡頭 x（ds:1332h）與垂直位移複製到畫面，192 列。
pub fn copy_background(g: &mut Game) -> Flow<()> {
    g.sync(0x13E09)?;
    let scroll = g.ds8(SCROLL_Y) as u16;
    let mut di = scroll.wrapping_mul(0x140);
    let si = scroll.wrapping_mul(0x1E0).wrapping_add(g.ds16(fighter::CAMERA_X));
    let es = back(g);
    let mut src = g.ds16(ds::SCREEN_BUF_SEG);
    let camera = g.ds16(fighter::CAMERA_X);
    g.draw(DrawKind::Background { camera, scroll: Some(scroll as u8) }, background((src, si), (es, di), 0xC0));
    for _ in 0..0xC0 {
        di = g.m.mem.movsw(es, di, src, si, 0xA0).1;
        src = src.wrapping_add(0x1E);
    }
    Ok(())
}

/// 13FAAh：介面疊圖。ds:0Ch + 1000h 段 8000h 起的 2800h byte，非 0 的 byte 加上 A0h
/// 寫到畫面第 `ds:1334h` 列起。
pub fn draw_board(g: &mut Game) -> Flow<()> {
    g.sync(0x13FAA)?;
    let es = back(g);
    let mut di = (g.ds8(SCROLL_Y) as u16).wrapping_mul(0x140);
    let src = board(g);
    g.draw(DrawKind::Board, raster((src, 0x8000), (es, di), 0x2800, 1, Ink::Or(0xA0)));
    for k in 0..0x2800u16 {
        let v = g.m.mem.r8(src, 0x8000 + k);
        if v != 0 {
            g.m.mem.w8(es, di, v | 0xA0);
        }
        di = di.wrapping_add(1);
    }
    Ok(())
}

/// 13E5Ch：顯示起點設為 `ds:1334h × 50h`（CRTC 0Ch、0Dh），再把畫面複製到 A000h。
pub fn present(g: &mut Game) -> Flow<()> {
    g.sync(0x13E5C)?;
    let start = (g.ds8(SCROLL_Y) as u16).wrapping_mul(0x50);
    g.set_ds16(DISPLAY_START, start);
    g.out8(0x3D4, 0x0C);
    g.out8(0x3D5, (start >> 8) as u8);
    g.out8(0x3D4, 0x0D);
    g.out8(0x3D5, start as u8);
    let src = back(g);
    g.draw(DrawKind::Present { start }, raster((src, 0), (VRAM_SEG, 0), 0x10000, 1, Ink::Copy));
    g.m.mem.movsw(VRAM_SEG, 0, src, 0, 0x8000);
    Ok(())
}

/// 畫一個 0-9.XBB 的 14×15 數字到介面疊圖。
fn draw_digit(g: &mut Game, digit: u8, di: u16) {
    let mut si = g.ds16(DIGIT_INDEX.wrapping_add((digit as u16) << 1)).wrapping_add(DIGITS);
    let mut es = board(g);
    for _ in 0..0x0F {
        si = g.m.mem.movsb(es, di, DATA_SEG, si, 0x0E).0;
        es = es.wrapping_add(0x14);
    }
}

/// 13F29h：每 8 格（補丁後每 16 格，`ds:1Ah` 低位元為 7 時）倒數一次並重畫兩位數。
pub fn tick_timer(g: &mut Game) -> Flow<()> {
    g.sync(0x13F29)?;
    // 13F2Ch `and ax, imm16`：SF.COM 把立即值 7 改成 0Fh（規格 052），這裡讀程式碼本身。
    let mask = g.m.mem.r16(LOAD_SEG, 0x3F2D);
    if g.ds16(ds::FRAME_COUNTER) & mask != 7 {
        return Ok(());
    }
    let t = g.ds16(crate::battle::ROUND_TIMER);
    if t != 0 {
        g.set_ds16(crate::battle::ROUND_TIMER, t - 1);
    }
    // 13F41h `mov ax, [000Ch]` 之前：練習模式在這裡恢復凍結的計時。
    crate::training::hold_timer(g);
    // aam：只看低 byte。
    let al = g.ds16(crate::battle::ROUND_TIMER) as u8;
    draw_digit(g, al / 10, 0x8BD1);
    draw_digit(g, al % 10, 0x8BE1);
    Ok(())
}

/// 13570h：回合字樣的開合動畫，ds:131Ah 為階段、131Ch 為半寬。
pub fn round_banner(g: &mut Game) -> Flow<()> {
    g.sync(0x13570)?;
    let step = g.ds16(crate::battle::PHASE_STEP);
    let (si, count) = match 0x30u16.checked_sub(step) {
        Some(bx) => (bx, step.wrapping_shl(1)),
        None => (0, 0x60),
    };
    let phase = g.ds16(crate::battle::PHASE);
    banner_rows(g, si, 0x4670u16.wrapping_add(si), count, DrawKind::RoundBanner { phase, step });
    let set_step = |g: &mut Game, v: u16| g.set_ds16(crate::battle::PHASE_STEP, v);
    match phase {
        0 => {
            set_step(g, step.wrapping_add(4));
            if step.wrapping_add(4) > 0x40 {
                let n = g.ds16(load::ROUND_NUMBER).wrapping_add(1);
                audio::play_sample(g, n, 1, 1);
                g.set_ds16(crate::battle::PHASE, 1);
            }
        }
        1 => {
            let s = step.wrapping_sub(4);
            set_step(g, s);
            if s == 0 {
                set_step(g, 4);
                g.set_ds16(crate::battle::PHASE, 2);
                // 換成第二張字樣（ds:0Eh:05A2h，134E7h 放的 NAME.XBB 第 0Dh 張）。
                let buf = back(g);
                g.m.mem.movsb(buf, 0, buf, 0x5A2, 0x5A2);
            }
        }
        2 => {
            set_step(g, step.wrapping_add(4));
            if step.wrapping_add(4) > 0x40 {
                audio::play_sample(g, 0x0A, 1, 1);
                g.set_ds16(crate::battle::PHASE, 3);
            }
        }
        _ => {
            let s = step.wrapping_sub(4);
            set_step(g, s);
            if s == 0 {
                g.set_ds16(crate::battle::PHASE, 0xFFFF);
            }
        }
    }
    Ok(())
}

/// 13635h：從畫面段開頭的字樣圖（每列 96 byte，略過 2 byte 表頭）取 15 列、每列 `count`
/// byte，非 0 加 A0h 畫到畫面 `di`。`count` 為 0 時 `dec cx; jnz` 跑 65536 次。
fn banner_rows(g: &mut Game, si: u16, di: u16, count: u16, kind: DrawKind) {
    let buf = back(g);
    let n = count16(count);
    let (mut src, mut dst) = (buf, buf);
    let si = si.wrapping_add(2);
    let mut r = raster((buf, si), (buf, di), n, 0x0F, Ink::Or(0xA0));
    // 來源每列回到同一位移、段加 6（96 byte）。
    r.src_skip = (n as u16).wrapping_neg();
    r.src_seg_step = 6;
    g.draw(kind, r);
    for _ in 0..0x0F {
        let (mut s, mut d) = (si, di);
        for _ in 0..n {
            let v = g.m.mem.r8(src, s);
            s = s.wrapping_add(1);
            if v != 0 {
                g.m.mem.w8(dst, d, v | 0xA0);
            }
            d = d.wrapping_add(1);
        }
        dst = dst.wrapping_add(0x14);
        src = src.wrapping_add(6);
    }
}

/// 1411Eh：兩人的影子畫在第 178 列（畫面 DE80h）。
pub fn draw_shadows(g: &mut Game) -> Flow<()> {
    g.sync(0x1411E)?;
    for s in [P1, P2] {
        let base = if g.ds8(s.b(fighter::FACING)) != 0 {
            g.ds16(s.w(fighter::RIGHT)).wrapping_sub(0x3D)
        } else {
            g.ds16(s.w(fighter::X))
        };
        let x = base.wrapping_add(g.ds8(s.frame(fighter::F_DX0)) as u16);
        draw_shadow(g, s, x);
    }
    Ok(())
}

/// 14167h：影子。超出鏡頭左右的部分裁掉；非 0 的 byte 加 A0h。
fn draw_shadow(g: &mut Game, s: Side, x: u16) {
    let camera = g.ds16(fighter::CAMERA_X);
    let (mut bl, mut bh) = (0u8, 0u8);
    let mut d = x.wrapping_sub(camera);
    if d & 0x8000 != 0 {
        bl = d.wrapping_neg() as u8;
        d = 0;
    }
    let di = 0xDE80u16.wrapping_add(d);
    g.set_ds16(SCRATCH_DI, di);
    let right = x.wrapping_add(0x3D);
    let limit = camera.wrapping_add(0x13F);
    if limit < right {
        bh = right.wrapping_sub(limit) as u8;
    }
    let header = g.ds16(SHADOW);
    let width = header as u8;
    let mut rows = (header >> 8) as u8;
    let (c1, borrow) = width.overflowing_sub(bl);
    let cl = c1.wrapping_sub(bh).wrapping_sub(borrow as u8);
    if cl & 0x80 != 0 {
        return;
    }
    let mut si = SHADOW + 2 + bl as u16;
    let skip = bl as u16 + bh as u16;
    g.set_ds16(SCRATCH_CX, cl as u16);
    let n = count16(cl as u16);
    let mut es = back(g);
    let mut r = raster((DATA_SEG, si), (es, di), n, rows8(rows), Ink::Or(0xA0));
    r.src_skip = skip;
    g.draw(DrawKind::Shadow { side: s.0 as u8, x }, r);
    loop {
        let mut d = g.ds16(SCRATCH_DI);
        for _ in 0..n {
            let v = g.ds8(si);
            si = si.wrapping_add(1);
            if v != 0 {
                g.m.mem.w8(es, d, v | 0xA0);
            }
            d = d.wrapping_add(1);
        }
        si = si.wrapping_add(skip);
        es = es.wrapping_add(0x14);
        rows = rows.wrapping_sub(1);
        if rows == 0 {
            return;
        }
    }
}

/// 圖的繪製方式：bit 6 左右翻轉，bit 7 上下翻轉（動作格的格數欄位高 2 位元，
/// 再以朝向的 bit 6 反轉左右）。
#[derive(Clone, Copy)]
struct Blit {
    src: u16,
    si: u16,
    di: u16,
    /// 上方裁掉的列數。
    top: u8,
    /// 左、右裁掉的像素。
    left: u8,
    right: u8,
    /// 色號基底（C0h、D0h、E0h、F0h）。
    colour: u8,
    /// 繪製事件的語意部分。
    info: Sprite,
}

/// 依 `flags` 選 14665h、146E8h、1477Eh、1480Ah。
fn blit(g: &mut Game, b: Blit, flags: u8) {
    match (flags & 0x40 != 0, flags & 0x80 != 0) {
        (false, false) => blit_normal(g, b),
        (false, true) => blit_vflip(g, b),
        (true, false) => blit_hflip(g, b),
        (true, true) => blit_hvflip(g, b),
    }
}

/// 每列的 byte 數與跳過量的共同計算（`inc bl; shr bl,1` 等）。回傳裁切後每列 byte 數，
/// 0 或負值表示不畫。
fn clip_bytes(cl: u8, bl: u8, bh: u8) -> Option<(u8, u8, u8)> {
    let bl = bl.wrapping_add(1) >> 1;
    let bh = bh.wrapping_add(1) >> 1;
    let (c1, borrow) = cl.overflowing_sub(bl);
    let n = c1.wrapping_sub(bh).wrapping_sub(borrow as u8);
    if n == 0 || n & 0x80 != 0 {
        return None;
    }
    Some((n, bl, bh))
}

/// 逐列畫 4 位元圖：每 byte 高半位元在前，0 為透明，其他加色號基底。
/// `step` 是同列內的方向，`row` 是換列時的段位移（14h 或 -14h）。
#[allow(clippy::too_many_arguments)]
fn draw_rows(g: &mut Game, b: Blit, mut si: u16, di: u16, n: u8, rows: u8, skip: u16, step: u16, row: u16) {
    let mut es = back(g);
    let mut r = raster((b.src, si), (es, di), n as u32, rows8(rows), Ink::Packed(b.colour));
    r.src_skip = skip;
    r.step = step;
    r.dst_seg_step = row;
    g.draw(DrawKind::Sprite(b.info), r);
    let mut rows = rows;
    loop {
        let mut d = di;
        for _ in 0..n {
            let v = g.m.mem.r8(b.src, si);
            si = si.wrapping_add(1);
            if v == 0 {
                d = d.wrapping_add(step).wrapping_add(step);
                continue;
            }
            if v & 0xF0 != 0 {
                g.m.mem.w8(es, d, v >> 4 | b.colour);
            }
            d = d.wrapping_add(step);
            if v & 0x0F != 0 {
                g.m.mem.w8(es, d, v & 0x0F | b.colour);
            }
            d = d.wrapping_add(step);
        }
        si = si.wrapping_add(skip);
        es = es.wrapping_add(row);
        rows = rows.wrapping_sub(1);
        if rows == 0 {
            return;
        }
    }
}

/// 14665h：不翻轉。
fn blit_normal(g: &mut Game, b: Blit) {
    let header = g.m.mem.r16(b.src, b.si);
    let mut si = b.si.wrapping_add(2);
    let cl = (header as u8).wrapping_add(1) >> 1;
    let mut rows = (header >> 8) as u8;
    if b.top != 0 {
        let Some(r) = rows.checked_sub(b.top) else { return };
        rows = r;
        si = si.wrapping_add(cl as u16 * b.top as u16);
    }
    let Some((n, bl, bh)) = clip_bytes(cl, b.left, b.right) else { return };
    si = si.wrapping_add(bl as u16);
    draw_rows(g, b, si, b.di, n, rows, bl as u16 + bh as u16, 1, 0x14);
}

/// 146E8h：左右翻轉。起點 di 加 `寬 + 1 - 左裁` 再減 `右裁 + 1`（皆為 8 位元運算），
/// 來源每列先跳過右裁的 byte 數。
fn blit_hflip(g: &mut Game, b: Blit) {
    let header = g.m.mem.r16(b.src, b.si);
    let mut si = b.si.wrapping_add(2);
    let w1 = (header as u8).wrapping_add(1);
    let mut di = b.di.wrapping_add(w1.wrapping_sub(b.left) as u16);
    let cl = w1 >> 1;
    let mut rows = (header >> 8) as u8;
    if b.top != 0 {
        let Some(r) = rows.checked_sub(b.top) else { return };
        rows = r;
        si = si.wrapping_add(cl as u16 * b.top as u16);
    }
    let bh1 = b.right.wrapping_add(1);
    di = di.wrapping_sub(bh1 as u16);
    let bl = b.left.wrapping_add(1) >> 1;
    let bh = bh1 >> 1;
    let (c1, borrow) = cl.overflowing_sub(bl);
    let n = c1.wrapping_sub(bh).wrapping_sub(borrow as u8);
    if n == 0 || n & 0x80 != 0 {
        return;
    }
    si = si.wrapping_add(bh as u16);
    draw_rows(g, b, si, di, n, rows, bl as u16 + bh as u16, 0xFFFF, 0x14);
}

/// 1477Eh：上下翻轉。上裁只減列數、不跳來源；起點下移 `列數 × 320`，逐列往上。
fn blit_vflip(g: &mut Game, b: Blit) {
    let header = g.m.mem.r16(b.src, b.si);
    let mut si = b.si.wrapping_add(2);
    let cl = (header as u8).wrapping_add(1) >> 1;
    let mut rows = (header >> 8) as u8;
    if b.top != 0 {
        let Some(r) = rows.checked_sub(b.top) else { return };
        rows = r;
    }
    let di = b.di.wrapping_add((rows as u16).wrapping_mul(0x140));
    let Some((n, bl, bh)) = clip_bytes(cl, b.left, b.right) else { return };
    si = si.wrapping_add(bl as u16);
    draw_rows(g, b, si, di, n, rows, bl as u16 + bh as u16, 1, 0x14u16.wrapping_neg());
}

/// 1480Ah：上下左右都翻轉。來源每列先跳過左裁的 byte 數（與 146E8h 不同）。
fn blit_hvflip(g: &mut Game, b: Blit) {
    let header = g.m.mem.r16(b.src, b.si);
    let mut si = b.si.wrapping_add(2);
    let w1 = (header as u8).wrapping_add(1);
    let mut di = b.di.wrapping_add(w1.wrapping_sub(b.left) as u16);
    let cl = w1 >> 1;
    let mut rows = (header >> 8) as u8;
    if b.top != 0 {
        let Some(r) = rows.checked_sub(b.top) else { return };
        rows = r;
    }
    di = di.wrapping_add((rows as u16).wrapping_mul(0x140));
    let bh1 = b.right.wrapping_add(1);
    di = di.wrapping_sub(bh1 as u16);
    let bl = b.left.wrapping_add(1) >> 1;
    let bh = bh1 >> 1;
    let (c1, borrow) = cl.overflowing_sub(bl);
    let n = c1.wrapping_sub(bh).wrapping_sub(borrow as u8);
    if n == 0 || n & 0x80 != 0 {
        return;
    }
    si = si.wrapping_add(bl as u16);
    draw_rows(g, b, si, di, n, rows, bl as u16 + bh as u16, 0xFFFF, 0x14u16.wrapping_neg());
}

/// 圖號 `sprite` 在角色 `s` 圖檔中的段與位移。
fn sprite_source(g: &Game, s: Side, sprite: u8) -> (u16, u16) {
    let bx = (sprite as u16) << 2;
    let index = fighter::SPRITE_INDEX + 0x120 * s.0;
    let seg = g.ds16(index.wrapping_add(bx)).wrapping_add(g.ds16(s.w(load::BANK_P1)));
    (seg, g.ds16(index.wrapping_add(bx).wrapping_add(2)))
}

/// 色號基底：P1 C0h、P2 E0h，旗標 bit 4 再加 10h。
fn colour(s: Side, flags: u8) -> u8 {
    (flags & 0x10).wrapping_add(0xC0 + 0x20 * s.0 as u8)
}

/// 141E0h：`ds:1335h` 為 0 時先畫 P2 再畫 P1，否則相反；最後畫飛行道具。
pub fn draw_fighters(g: &mut Game) -> Flow<()> {
    g.sync(0x141E0)?;
    let order = if g.ds8(DRAW_ORDER) == 0 { [P2, P1] } else { [P1, P2] };
    for s in order {
        draw_fighter(g, s);
    }
    draw_projectiles(g);
    Ok(())
}

/// 141FAh／1439Bh：角色本體，接著畫附帶的圖（發射參數第 4 byte 非 0 時）。
fn draw_fighter(g: &mut Game, s: Side) {
    let camera = g.ds16(fighter::CAMERA_X);
    let (mut top, mut left, mut right) = (0u8, 0u8, 0u8);
    let mut y = g.ds16(s.w(TOP));
    if y & 0x8000 != 0 {
        top = y.wrapping_neg() as u8;
        y = 0;
    }
    let mut di = y.wrapping_mul(0x140);
    let edge = g.ds16(s.w(fighter::LEFT));
    let mut d = edge.wrapping_sub(camera);
    if d & 0x8000 != 0 {
        left = d.wrapping_neg() as u8;
        d = 0;
    }
    di = di.wrapping_add(d);
    let r = edge.wrapping_add(g.ds8(s.b(fighter::WIDTH)) as u16);
    let limit = camera.wrapping_add(0x13F);
    if limit < r {
        right = r.wrapping_sub(limit) as u8;
    }
    let sprite = g.ds8(s.frame(fighter::F_SPRITE));
    let (src, si) = sprite_source(g, s, sprite);
    let flags = g.ds8(s.b(fighter::TIMER_RAW)) ^ (g.ds8(s.b(fighter::FACING)) & 0x40);
    let colour = colour(s, g.ds8(s.frame(fighter::F_FLAGS)));
    let y = g.ds16(s.w(TOP)) as i16;
    let part = SpritePart::Body;
    let info = Sprite { side: s.0 as u8, part, sprite, image: (src, si), x: edge, y, origin: di, camera, flags, top, left, right, colour };
    blit(g, Blit { src, si, di, top, left, right, colour, info }, flags);
    if g.ds8(s.spawn(4)) != 0 {
        if g.ds8(s.frame(fighter::F_FLAGS)) & 8 == 0 {
            g.set_ds8(s.spawn(4), 0);
        } else {
            draw_attached(g, s);
        }
    }
}

/// 142C0h／14461h：依發射參數畫在角色身上的附帶圖。
fn draw_attached(g: &mut Game, s: Side) {
    let camera = g.ds16(fighter::CAMERA_X);
    let (mut top, mut left, mut right) = (0u8, 0u8, 0u8);
    let mut y = (g.ds8(s.spawn(2)) as u16).wrapping_sub(g.ds16(s.w(fighter::HEIGHT)));
    let y0 = y as i16;
    if (g.ds8(s.spawn(2)) as u16) < g.ds16(s.w(fighter::HEIGHT)) {
        top = y.wrapping_neg() as u8;
        y = 0;
    }
    let mut di = y.wrapping_mul(0x140);
    let off = g.ds8(s.spawn(1));
    let width = g.ds8(s.spawn(5));
    let x = if g.ds8(s.b(fighter::FACING)) == 0 {
        g.ds16(s.w(fighter::X)).wrapping_add(off as u16)
    } else {
        let x = ((g.ds8(s.frame(fighter::F_DX0)) as u16) << 1).wrapping_add(g.ds16(s.w(fighter::RIGHT)));
        x.wrapping_sub(off as u16).wrapping_sub(width as u16)
    };
    let mut d = x.wrapping_sub(camera);
    if x < camera || d & 0x8000 != 0 {
        left = d.wrapping_neg() as u8;
        d = 0;
    }
    di = di.wrapping_add(d);
    let r = x.wrapping_add(width as u16);
    let limit = camera.wrapping_add(0x13F);
    if limit < r {
        right = r.wrapping_sub(limit) as u8;
    }
    let sprite = g.ds8(s.spawn(4));
    let (src, si) = sprite_source(g, s, sprite);
    let flags = g.ds8(s.spawn(3)) ^ (g.ds8(s.b(fighter::FACING)) & 0x40);
    let colour = colour(s, g.ds8(s.spawn(0)));
    let part = SpritePart::Attached;
    let info = Sprite { side: s.0 as u8, part, sprite, image: (src, si), x, y: y0, origin: di, camera, flags, top, left, right, colour };
    blit(g, Blit { src, si, di, top, left, right, colour, info }, flags);
}

/// 1453Ch：兩方的飛行道具，不做左右裁切。上裁取自 `y × 140h` 乘積的高字低 byte
/// （`mul di` 改寫 dx，原版沒有保存），y 為負時會變成很大的上裁。
/// 畫完後，P1 的飛行道具在前兩格且兩者 x 距離不超過 P1 道具寬時，雙方互相抵消。
fn draw_projectiles(g: &mut Game) {
    for s in [P1, P2] {
        if g.ds8(s.proj(fighter::PR_ACTIVE)) == 0 {
            continue;
        }
        let y = g.ds16(s.proj(fighter::PR_Y));
        let product = y as u32 * 0x140;
        let top = (product >> 16) as u8;
        let (x, camera) = (g.ds16(s.proj(fighter::PR_X)), g.ds16(fighter::CAMERA_X));
        let di = (product as u16).wrapping_add(x.wrapping_sub(camera));
        let sprite = g.ds8(s.proj(fighter::PR_FRAME + fighter::F_SPRITE));
        let (src, si) = sprite_source(g, s, sprite);
        let flags = g.ds8(s.proj(fighter::PR_TIMER_RAW)) ^ (g.ds8(s.proj(fighter::PR_FACING)) & 0x40);
        let colour = colour(s, g.ds8(s.proj(fighter::PR_FRAME)));
        let info = Sprite {
            side: s.0 as u8,
            part: SpritePart::Projectile,
            sprite,
            image: (src, si),
            x,
            y: y as i16,
            origin: di,
            camera,
            flags,
            top,
            left: 0,
            right: 0,
            colour,
        };
        blit(g, Blit { src, si, di, top, left: 0, right: 0, colour, info }, flags);
    }
    if g.ds8(P1.proj(fighter::PR_ACTIVE)) == 0 || g.ds8(P1.proj(fighter::PR_STEP)) >= 2 {
        return;
    }
    let d = g.ds16(P1.proj(fighter::PR_X)).wrapping_sub(g.ds16(P2.proj(fighter::PR_X))) as i16;
    if d.unsigned_abs() > g.ds16(P1.proj(fighter::PR_WIDTH)) {
        return;
    }
    for s in [P1, P2] {
        g.set_ds8(s.proj(fighter::PR_STEP), 2);
    }
    for s in [P1, P2] {
        g.set_ds8(s.proj(fighter::PR_FRAME + fighter::F_TIMER), 0);
    }
}

/// 13DE4h：背景依鏡頭 x 複製到畫面，不加垂直位移，204 列（開場用 13E09h）。
pub fn copy_background_full(g: &mut Game) -> Flow<()> {
    g.sync(0x13DE4)?;
    let es = back(g);
    let si = g.ds16(fighter::CAMERA_X);
    let mut src = g.ds16(ds::SCREEN_BUF_SEG);
    let mut di = 0u16;
    g.draw(DrawKind::Background { camera: si, scroll: None }, background((src, si), (es, di), 0xCC));
    for _ in 0..0xCC {
        di = g.m.mem.movsw(es, di, src, si, 0xA0).1;
        src = src.wrapping_add(0x1E);
    }
    Ok(())
}

/// 星星與火花的圖表（ds:375Ch，字組位移，加 3766h 為 STAR.XBB 內的位置）。〔已證實〕
const STAR_INDEX: u16 = 0x375C;
const STARS: u16 = 0x3766;
/// 火花的色號偏移（ds:0h，byte），P1 為 0、P2 為 4。〔已證實〕
const SPARK_COLOUR: u16 = 0x0000;

/// 11FEEh：暈眩中（動作 0Fh）畫頭上的星星，按鍵可縮短暈眩；接著畫兩方的命中火花，
/// 火花計數 1–5 後歸 0。
pub fn draw_effects(g: &mut Game) -> Flow<()> {
    g.sync(0x11FEE)?;
    for s in [P1, P2] {
        if g.ds8(s.b(fighter::ACTION)) != 0x0F {
            continue;
        }
        draw_stars(g, s);
        if g.ds8(s.b(crate::input::PRESSED)) != 0 && g.ds8(s.frame(fighter::F_TIMER)) != 0 {
            let t = g.ds8(s.frame(fighter::F_TIMER)) - 1;
            g.set_ds8(s.frame(fighter::F_TIMER), t);
            if t == 0 {
                g.set_ds8(s.b(fighter::STEP), g.ds8(s.b(fighter::STEP)).wrapping_add(1));
            }
        }
    }
    for s in [P1, P2] {
        let spark = crate::combat::spark(s);
        let n = g.ds16(spark);
        if n == 0 {
            continue;
        }
        let di = g.ds16(spark + 4).wrapping_mul(0x140);
        let x = g.ds16(spark + 2);
        g.set_ds8(SPARK_COLOUR, 4 * s.0 as u8);
        // 12179h：計數 1–5 對應圖 2、3、3、4、4。
        let image = g.ds16(STAR_INDEX + (((n >> 1) + 2) << 1)).wrapping_add(STARS);
        overlay(g, x, di, 0x11, 0x11, image, DrawKind::Spark { side: s.0 as u8, x, image });
        let n = n.wrapping_add(1);
        g.set_ds16(spark, if n > 5 { 0 } else { n });
    }
    Ok(())
}

/// 120A3h／120CDh：星星畫在角色上緣上方 9 列，面向左時以右緣對齊。每兩格換圖。
fn draw_stars(g: &mut Game, s: Side) {
    let di = g.ds16(s.w(TOP)).wrapping_sub(9).wrapping_mul(0x140);
    let mut x = g.ds16(s.w(fighter::LEFT));
    if g.ds8(s.b(fighter::FACING)) != 0 {
        x = x.wrapping_add(g.ds8(s.b(fighter::WIDTH)) as u16).wrapping_sub(0x29);
    }
    let image = g.ds16(STAR_INDEX + (g.ds16(ds::FRAME_COUNTER) & 2)).wrapping_add(STARS);
    overlay(g, x, di, 0x29, 0x0C, image, DrawKind::Stars { side: s.0 as u8, x, image });
}

/// 120F4h／12179h：資料段 `image` 起、寬 `width` 的圖畫到畫面 `di` 加場景 x 減鏡頭處，
/// 超出鏡頭的左右兩側裁掉。星星以 `or A0h` 上色，火花（`kind` 為 Spark）以 `+ A0h + ds:0h`。
fn overlay(g: &mut Game, x: u16, di: u16, width: u8, rows: u16, image: u16, kind: DrawKind) {
    let spark = matches!(kind, DrawKind::Spark { .. });
    let camera = g.ds16(fighter::CAMERA_X);
    let (mut bl, mut bh) = (0u8, 0u8);
    let mut d = x.wrapping_sub(camera);
    if d & 0x8000 != 0 {
        bl = d.wrapping_neg() as u8;
        d = 0;
    }
    let start = di.wrapping_add(d);
    let (cx, borrow) = camera.wrapping_add(0x13F).overflowing_sub(x.wrapping_add(width as u16));
    if borrow {
        bh = cx.wrapping_neg() as u8;
    }
    g.set_ds16(SCRATCH_DI, rows);
    let (c1, b1) = width.overflowing_sub(bl);
    let cl = c1.wrapping_sub(bh).wrapping_sub(b1 as u8);
    if cl & 0x80 != 0 {
        return;
    }
    let mut si = image.wrapping_add(bl as u16);
    let skip = bl as u16 + bh as u16;
    g.set_ds16(SCRATCH_CX, cl as u16);
    let n = count16(cl as u16);
    let add = g.ds8(SPARK_COLOUR);
    let mut es = back(g);
    let ink = if spark { Ink::Add(0xA0u8.wrapping_add(add)) } else { Ink::Or(0xA0) };
    let mut r = raster((DATA_SEG, si), (es, start), n, rows as u32, ink);
    r.src_skip = skip;
    g.draw(kind, r);
    for _ in 0..rows {
        let mut d = start;
        for _ in 0..n {
            let v = g.ds8(si);
            si = si.wrapping_add(1);
            if v != 0 {
                let c = if spark { v.wrapping_add(0xA0).wrapping_add(add) } else { v | 0xA0 };
                g.m.mem.w8(es, d, c);
            }
            d = d.wrapping_add(1);
        }
        si = si.wrapping_add(skip);
        es = es.wrapping_add(0x14);
    }
    g.set_ds16(SCRATCH_DI, 0);
}

/// 13685h：NAME.XBB 式的字圖（表頭寬、高，每 byte 一點），低 4 位元非 0 的點以 `colour`
/// 覆蓋低 4 位元以外的位元後寫到 `es:di`。每列結束段值加 14h。
pub fn glyph(g: &mut Game, src: u16, si: u16, es: u16, di: u16, colour: u8) {
    let header = g.m.mem.r16(src, si);
    let entry = si;
    let mut si = si.wrapping_add(2);
    let width = header & 0xFF;
    let n = count16(width);
    let mut rows = (header >> 8) as u8;
    g.draw(DrawKind::Glyph { bank: src, entry }, raster((src, si), (es, di), n, rows8(rows), Ink::Glyph(colour)));
    let mut es = es;
    loop {
        let mut d = di;
        for _ in 0..n {
            let v = g.m.mem.r8(src, si);
            si = si.wrapping_add(1);
            if v & 0x0F != 0 {
                g.m.mem.w8(es, d, v | colour);
            }
            d = d.wrapping_add(1);
        }
        es = es.wrapping_add(0x14);
        rows = rows.wrapping_sub(1);
        if rows == 0 {
            return;
        }
    }
}
