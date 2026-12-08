//! 對戰迴圈 15D16h：讀檔、開場、每格處理、回合結束與整場結束。
//!
//! 每格的開頭與結尾是 `SF.COM` 補丁後的 10059h（讀 BIOS tick 存 ds:22h、ds:1Ah 加一）與
//! 10064h（等 BIOS tick 改變）。開場與收場的迴圈沒有等待，速度取決於 CPU。

use crate::fighter::{self, P1, P2};
use crate::{audio, combat, draw, ds, files, gfx, input, kbd, launcher, load, physics, rng, score, Game};
use sf_machine::{Flow, ReadKind, VRAM_SEG};

/// 開場／收場進度（ds:131Ah），到 FFFFh 時迴圈結束。〔強推論〕
pub const PHASE: u16 = 0x131A;
/// 開場／收場的計數（ds:131Ch）。〔假說〕
pub const PHASE_STEP: u16 = 0x131C;
/// 回合剩餘時間（ds:2F26h），每回合從 64h 起算。〔強推論〕
pub const ROUND_TIMER: u16 = 0x2F26;
/// 兩名角色的體力（ds:169Ch、169Eh），滿值 7Ch。〔強推論〕
pub const HEALTH_P1: u16 = 0x169C;
pub const HEALTH_P2: u16 = 0x169E;
/// 兩名角色的朝向（ds:16B4h、16B5h）。〔假說〕
pub const FACING_P1: u16 = 0x16B4;
pub const FACING_P2: u16 = 0x16B5;
/// 本回合勝方（ds:1322h）：P1 勝為 P1 角色編號，P2 勝為 P2 角色編號加 8000h。回合結束後
/// 15E9Dh 改寫成 0／1 表示整場由哪一方結束。〔強推論〕
pub const WINNER: u16 = 0x1322;
/// P2 贏下的回合（ds:1324h），第 n 回合為位元 n−1。〔強推論〕
pub const P2_ROUNDS: u16 = 0x1324;

/// 15D16h：對戰迴圈，打完整場（或展示被中止）後返回。
pub fn round_loop(g: &mut Game) -> Flow<()> {
    g.sync(0x15D16)?;
    load::loading_screen(g)?;
    load::set_banks(g)?;
    reset_match(g)?;
    kbd::install(g)?;
    loop {
        start_round(g)?;
        if !fight(g)? {
            break;
        }
        if !finish_round(g)? {
            break;
        }
    }
    // 15EC5h
    gfx::wait_ticks(g, 0x12)?;
    kbd::restore(g)?;
    gfx::fade(g, 1)?;
    restore_display(g)
}

/// 114B5h：圖形控制器 06h = 01h，CRTC 12h = 8Fh，顯示起點歸 0。
fn restore_display(g: &mut Game) -> Flow<()> {
    g.sync(0x114B5)?;
    g.out8(0x3CE, 6);
    g.out8(0x3CF, 1);
    g.out8(0x3D4, 0x12);
    g.out8(0x3D5, 0x8F);
    g.out8(0x3D4, 0x0C);
    g.out8(0x3D5, 0);
    g.out8(0x3D4, 0x0D);
    g.out8(0x3D5, 0);
    Ok(())
}

/// 15D22h：每回合重讀資料、畫好介面並播完開場字樣。
fn start_round(g: &mut Game) -> Flow<()> {
    load::load_ai(g)?;
    load::load_stage(g)?;
    load::draw_names(g)?;
    load::load_shadow(g)?;
    load::load_fighters(g)?;
    audio::stop_music(g)?;
    let tune = 4u16.wrapping_add(g.ds16(ds::FIGHTER_P2));
    files::load_music(g, tune)?;
    files::play_loaded_music(g)?;
    g.set_ds16(0x3F5C, 0);
    files::load_sample(g, 1, 0)?;
    gfx::fade(g, 1)?;
    // INT 10h AX=1201h BL=36h：關閉畫面更新。
    launcher::int10(g, 0x1201, 0x36, 0x5D5B);
    g.m.vga.refresh_enabled = false;
    set_display(g)?;
    reset_round(g)?;
    place_fighters(g)?;
    g.set_ds16(PHASE_STEP, 4);
    g.set_ds16(PHASE, 0);
    load::set_dac(g)?;
    draw::tick_timer(g)?;
    intro_step(g)?;
    // INT 10h AX=1200h BL=36h：恢復畫面更新。
    launcher::int10(g, 0x1200, 0x36, 0x5D80);
    g.m.vga.refresh_enabled = true;
    audio::play_effect(g, 0);
    loop {
        intro_step(g)?;
        if g.ds16(PHASE) == 0xFFFF {
            break;
        }
    }
    g.set_ds16(PHASE, 0);
    g.set_ds16(PHASE_STEP, 0);
    load_voices(g)
}

/// 15D9Fh–15E3Ch：每格一次，直到時間到或有人倒地（回傳真），展示被中止時回傳假。
pub fn fight(g: &mut Game) -> Flow<bool> {
    loop {
        // 15D9Fh 補丁為 `call 10059h`：記下 BIOS tick，格數加一。
        g.sync(0x15D9F)?;
        crate::training::frame(g);
        let tick = g.read(0x1005C, ReadKind::BiosTick)?[0] as u16;
        g.set_ds16(ds::DELAY_COUNT, tick);
        g.set_ds16(ds::FRAME_COUNTER, g.ds16(ds::FRAME_COUNTER).wrapping_add(1));
        rng::step(g)?;
        input::read_controls(g)?;
        combat::resolve_hits(g)?;
        combat::special_moves(g)?;
        fighter::choose_action(g, P1)?;
        fighter::choose_action(g, P2)?;
        combat::drain_health(g)?;
        fighter::advance(g)?;
        physics::resolve(g)?;
        draw::copy_background_full(g)?;
        draw::draw_shadows(g)?;
        draw::draw_fighters(g)?;
        draw::draw_effects(g)?;
        draw::tick_timer(g)?;
        draw::draw_board(g)?;
        draw::present(g)?;
        combat::hit_pause(g)?;
        if g.ds16(ROUND_TIMER) == 0 || g.ds8(kbd::KO_P1) | g.ds8(kbd::KO_P2) == 0x80 {
            return Ok(true);
        }
        let flags = g.ds8(kbd::BATTLE_FLAGS);
        if flags & 0x84 != 0 {
            // 15DF0h：暫停中原地輪詢，等鍵盤中斷在再按 Esc 時清掉位元 2。原版只要位元 2 或 7
            // 有一個設起就經過這裡一次。按鍵在同步點交付，ISR 在下一次檢查之前跑完。
            loop {
                g.sync(0x15DF0)?;
                if g.ds8(kbd::BATTLE_FLAGS) & 4 == 0 {
                    break;
                }
            }
            if flags & 0x80 != 0 {
                return Ok(false);
            }
        }
        // 位元 0–3（含剛解除的暫停位元）：兩方各回 1 點血，都滿時清倒地旗標與狀態旗標。
        if flags & 0x0F != 0 {
            for s in [P1, P2] {
                let h = g.ds16(s.w(combat::HEALTH));
                if h != 0x7C {
                    g.set_ds16(s.w(combat::HEALTH), h.wrapping_add(1));
                }
            }
            combat::refill_marks(g)?;
            if g.ds16(HEALTH_P1) & g.ds16(HEALTH_P2) == 0x7C {
                g.set_ds8(kbd::KO_P1, 0);
                g.set_ds8(kbd::KO_P2, 0);
                g.set_ds8(kbd::BATTLE_FLAGS, 0);
            }
        }
        // 15E36h 補丁為 `call 10064h`：等 BIOS tick 改變。
        g.sync(0x1006D)?;
    }
}

/// 15E3Fh：回合結束。展示模式直接結束整場；否則播收場、判定下一回合。回傳是否再打一回合。
fn finish_round(g: &mut Game) -> Flow<bool> {
    crate::training::stop_round(g);
    if g.ds16(ds::TOP_MODE) == 4 {
        return Ok(false);
    }
    loop {
        outro(g)?;
        combat::drain_health(g)?;
        fighter::advance(g)?;
        physics::resolve(g)?;
        draw::copy_background_full(g)?;
        draw::draw_shadows(g)?;
        draw::draw_fighters(g)?;
        draw::draw_board(g)?;
        draw::present(g)?;
        if g.ds16(PHASE) == 0xFFFF {
            break;
        }
    }
    files::load_sample(g, 3, 0)?;
    load::draw_names(g)?;
    draw::draw_board(g)?;
    draw::present(g)?;
    announce(g)?;
    // 15E80h–15E9Bh：ds:652h 為 0 或不等於 ds:64Eh 時呼叫 100B9h（補丁後直接返回），
    // 再以 `loop $` 空轉 65535 次。兩者都不改記憶體。
    g.set_ds16(load::ROUND_NUMBER, g.ds16(load::ROUND_NUMBER).wrapping_add(1));
    g.set_ds16(WINNER, 0);
    if g.ds16(ds::ROUND_WINS_P1) >= 2 {
        return Ok(false);
    }
    g.set_ds16(WINNER, 1);
    if g.ds16(ds::ROUND_WINS_P2) >= 2 {
        return Ok(false);
    }
    Ok(g.ds16(load::ROUND_NUMBER) < 9)
}

/// 136AFh：收場一格。第一次清掉兩方輸入；等兩方都停下（倒地者血量歸 0 且倒地旗標為 80h，
/// 未倒地者回到動作 0）後判定本回合勝負：扣掉待扣血量後較多者勝，相同為平手。之後等勝方
/// 動作格旗標位元 6，進度設 FFFFh 結束收場。
fn outro(g: &mut Game) -> Flow<()> {
    g.sync(0x136AF)?;
    if g.ds16(PHASE) == 0 {
        g.set_ds8(input::HELD, 0);
        g.set_ds8(input::HELD + 1, 0);
        g.set_ds16(PHASE, 1);
    }
    if g.ds16(PHASE) & 0x8000 != 0 {
        let done = (g.ds16(ds::ROUND_WINS_P1) != 0 && g.ds8(P1.frame(fighter::F_FLAGS)) & 0x40 != 0)
            || (g.ds16(ds::ROUND_WINS_P2) != 0 && g.ds8(P2.frame(fighter::F_FLAGS)) & 0x40 != 0);
        if done {
            g.set_ds16(PHASE, 0xFFFF);
        }
        return Ok(());
    }
    for s in [P1, P2] {
        let ko = g.ds8(s.b(fighter::KO));
        let settled = if ko != 0 {
            g.ds16(s.w(combat::HEALTH)) & 0xFF == 0 && ko == 0x80
        } else {
            g.ds8(s.b(fighter::ACTION)) == 0
        };
        if !settled {
            return Ok(());
        }
    }
    g.set_ds16(PHASE, 0x8000);
    for s in [P1, P2] {
        g.set_ds8(s.proj(fighter::PR_ACTIVE), 0);
    }
    let a = g.ds16(HEALTH_P1).wrapping_sub(g.ds16(P1.w(combat::PENDING)));
    let b = g.ds16(HEALTH_P2).wrapping_sub(g.ds16(P2.w(combat::PENDING)));
    if a == b {
        g.set_ds16(PHASE, 0xFFFF);
    } else if a > b {
        g.set_ds16(ds::ROUND_WINS_P1, g.ds16(ds::ROUND_WINS_P1).wrapping_add(1));
        load::load_victory(g, P1)?;
        g.set_ds16(WINNER, g.ds16(ds::FIGHTER_P1));
    } else {
        g.set_ds16(ds::ROUND_WINS_P2, g.ds16(ds::ROUND_WINS_P2).wrapping_add(1));
        load::load_victory(g, P2)?;
        g.set_ds16(WINNER, g.ds16(ds::FIGHTER_P2) | 0x8000);
        // P2 每勝一回合在 ds:1324h 記一個位元（第幾回合）。
        let n = g.ds16(ds::ROUND_WINS_P2).wrapping_add(g.ds16(ds::ROUND_WINS_P1)).wrapping_sub(1);
        let bit = if n >= 16 { 0 } else { 1u16 << n };
        g.set_ds16(P2_ROUNDS, g.ds16(P2_ROUNDS).wrapping_add(bit));
    }
    Ok(())
}

/// 13963h：在畫面中央寫勝負字樣。平手寫 NAME.XBB 第 10h 項；有電腦一方時寫 0Eh（P1 勝）或
/// 0Fh 項，P1 勝時再進入計分（13A40h）；雙打寫勝方名字加第 11h 項。字圖直接寫到 A000h。
fn announce(g: &mut Game) -> Flow<()> {
    g.sync(0x13963)?;
    let bank = g.ds16(load::BANK_P1);
    let entry = |g: &Game, bx: u16| g.m.mem.r16(bank, bx);
    if g.ds16(HEALTH_P1) == g.ds16(HEALTH_P2) {
        let si = entry(g, 0x20);
        draw::glyph(g, bank, si, VRAM_SEG, 0x43EE, 0xA0);
        return Ok(());
    }
    if g.ds8(ds::CONTROL_P1) == input::CPU || g.ds8(ds::CONTROL_P2) == input::CPU {
        let p1_won = g.ds16(WINNER) == g.ds16(ds::FIGHTER_P1);
        let si = entry(g, if p1_won { 0x1C } else { 0x1E });
        let half = (g.m.mem.r16(bank, si) & 0xFF) >> 1;
        draw::glyph(g, bank, si, VRAM_SEG, 0x4380u16.wrapping_add(0xA0u16.wrapping_sub(half)), 0xA0);
        if p1_won {
            score::tally(g)?;
        }
        return Ok(());
    }
    let si = entry(g, (g.ds16(WINNER) & 0xFF) << 1);
    let width = g.m.mem.r16(bank, si) & 0xFF;
    let cx = 0xA0u16.wrapping_sub(width.wrapping_add(0x28) >> 1);
    g.set_ds16(0x0002, cx.wrapping_add(width).wrapping_add(9));
    draw::glyph(g, bank, si, VRAM_SEG, 0x4380u16.wrapping_add(cx), 0xA0);
    let si = entry(g, 0x22);
    let di = 0x4380u16.wrapping_add(g.ds16(0x0002));
    draw::glyph(g, bank, si, VRAM_SEG, di, 0xA0);
    Ok(())
}

/// 15CFDh：開場一格。推進動作、推擠、背景、影子、角色、介面、回合字樣，再送顯示。
fn intro_step(g: &mut Game) -> Flow<()> {
    g.sync(0x15CFD)?;
    fighter::advance(g)?;
    physics::resolve(g)?;
    draw::copy_background(g)?;
    draw::draw_shadows(g)?;
    draw::draw_fighters(g)?;
    draw::draw_board(g)?;
    draw::round_banner(g)?;
    draw::present(g)
}

/// 11C14h：讀入共用音效（第 0 項）與兩名角色的語音（第 6 + 角色編號項）。
fn load_voices(g: &mut Game) -> Flow<()> {
    g.sync(0x11C14)?;
    files::load_sample(g, 0, 0)?;
    let p1 = g.ds16(ds::FIGHTER_P1).wrapping_add(6);
    files::load_sample(g, p1, 0x3C0)?;
    let p2 = g.ds16(ds::FIGHTER_P2).wrapping_add(6);
    files::load_sample(g, p2, 0x500)
}

/// 15206h：整場開始。場景取 P2 的角色編號，勝場、回合數與開場狀態清零。
fn reset_match(g: &mut Game) -> Flow<()> {
    g.sync(0x15206)?;
    g.set_ds16(load::STAGE, g.ds16(ds::FIGHTER_P2));
    for off in [ds::ROUND_WINS_P1, ds::ROUND_WINS_P2, load::ROUND_NUMBER, WINNER, PHASE_STEP, PHASE, P2_ROUNDS] {
        g.set_ds16(off, 0);
    }
    g.set_ds8(0x16B8, 0);
    g.set_ds8(0x16BB, 0);
    Ok(())
}

/// 1149Ch：圖形控制器 06h = 01h（A000h 64 KiB 圖形模式），CRTC 12h（垂直顯示結束）= 7Fh。
fn set_display(g: &mut Game) -> Flow<()> {
    g.sync(0x1149C)?;
    g.out8(0x3CE, 6);
    g.out8(0x3CF, 1);
    g.out8(0x3D4, 0x12);
    g.out8(0x3D5, 0x7F);
    Ok(())
}

/// 115C7h：回合開始的狀態。體力 7Ch、時間 64h、ds:1Ah = 7。
fn reset_round(g: &mut Game) -> Flow<()> {
    g.sync(0x115C7)?;
    for off in [0x133A, 0x133C] {
        g.set_ds16(off, 0);
    }
    g.set_ds8(kbd::KO_P1, 0);
    g.set_ds8(kbd::KO_P2, 0);
    for off in [0x16A4, 0x16A8, 0x16A6, 0x16AA] {
        g.set_ds16(off, 0);
    }
    for off in [0x16F1, 0x16F9, 0x3EBB, 0x3EBC, 0x3EBD, 0x3EBE, 0x3EBF, 0x3EC0, 0x2EE3, 0x2EFA, kbd::BATTLE_FLAGS] {
        g.set_ds8(off, 0);
    }
    g.set_ds8(FACING_P1, 0);
    g.set_ds8(FACING_P2, 0xFF);
    g.set_ds16(HEALTH_P1, 0x7C);
    g.set_ds16(HEALTH_P2, 0x7C);
    g.set_ds16(0x1332, 0x50);
    g.set_ds16(ROUND_TIMER, 0x64);
    g.set_ds16(ds::FRAME_COUNTER, 7);
    g.set_ds16(0x133E, 0x50);
    Ok(())
}

/// 114EEh：以 BIOS tick 設亂數狀態低 16 位元，兩名角色回到動作 0，算出起始位置。
fn place_fighters(g: &mut Game) -> Flow<()> {
    g.sync(0x114EE)?;
    let tick = g.read(0x114F2, ReadKind::BiosTick)?[0];
    g.set_ds8(ds::RNG_STATE, tick as u8);
    g.set_ds8(ds::RNG_STATE + 1, (tick >> 8) as u8);
    for off in 0x16EA..=0x16ED {
        g.set_ds8(off, 0);
    }
    fighter::advance(g)?;
    // P2 站在畫面右側：右緣 = 場景左緣 + 140h - 2 × 動作格 x 位移。
    let dx0 = g.ds8(P2.frame(fighter::F_DX0)) as u16;
    let right = (0x140u16).wrapping_add(g.ds16(fighter::CAMERA_X)).wrapping_sub(dx0).wrapping_sub(dx0);
    g.set_ds16(P2.w(fighter::RIGHT), right);
    let x = right.wrapping_sub(g.ds8(P2.b(fighter::WIDTH)) as u16);
    g.set_ds16(P2.w(fighter::X), x);
    for s in [P1, P2] {
        g.set_ds8(s.b(fighter::PREV_DX), g.ds8(s.frame(fighter::F_DX0)));
    }
    load_hit_table(g);
    Ok(())
}

/// 11540h：兩名角色各 6 項（每項 0Ch byte，ds:2546h／2A0Eh 起）的第 1 byte 減 22h 當索引，
/// 把第 2 byte 的低 4 位元寫到 ds:15CEh／15D4h 起的表；遇到 0 停止。
fn load_hit_table(g: &mut Game) {
    for (src, dst) in [(0x2546u16, 0x15CEu16), (0x2A0E, 0x15D4)] {
        for k in 0..6 {
            let bx = src + 0x0C * k;
            let key = g.ds8(bx);
            if key == 0 {
                break;
            }
            let si = key.wrapping_sub(0x22) as u16;
            let v = g.ds8(bx + 1) & 0x0F;
            g.set_ds8(dst.wrapping_add(si), v);
        }
    }
}
