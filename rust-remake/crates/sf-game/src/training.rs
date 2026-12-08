//! 練習模式（Go 版規格 032；Rust 版見規格 053 C）：使用者授權的規則擴充，原版沒有這個模式。
//! 雙方補滿並鎖住 124 血、計時停在啟用時的數字、電腦的決策輸入清為中立。
//!
//! - 宿主以 [`Event::Training`](sf_machine::Event::Training) 送開關，只改「要求」；在下一個
//!   可操作回合的 15D9Fh 才補血並啟用（[`frame`]）。狀態變化以 [`Host::training`](sf_machine::Host::training) 回報。
//! - 介入點都在原版的位置，寫在各自的呼叫處：
//!   - 15C95h／15C1Ch：[`crate::combat::damage`] 暈眩已累加、傷害加到待扣之前，傷害清零（[`block_damage`]）。
//!   - 118F2h／11927h：[`crate::input::read_controls`] 抄入當前輸入之前，電腦的輸入清零（[`neutral_cpu`]）。
//!   - 13F41h：[`crate::draw::tick_timer`] 倒數之後、畫數字之前，恢復凍結值（[`hold_timer`]）。仍由原版畫數字。
//!   - 15E3Fh：回合結束，停止介入，不把既成的勝負改回（[`stop_round`]）。
//! - 預設關閉，關閉時每個介入點都不改任何東西；對拍的 Host 不送開關，所以與原版逐點相同。
//! - Go 版在寫入前另核對 SF.COM 補丁後的實際指令；Rust 版的這些位置就是翻譯後的程式本身。

use sf_machine::memory::linear;
use sf_machine::{dos, sha256, TrainingState};

use crate::fighter::{Side, P1, P2};
use crate::{battle, combat, ds, fighter, input, Game};

/// BOARD.XBB：320×32 的對戰介面點陣。滿血條從這裡取（Go 版規格 032 的審查）。
const BOARD_SHA256: &str = "a1b789d9187f77c70b28a5dfe782af258f6a84c6260ac4b20e55817e0c00b7ff";
const BOARD_LEN: usize = 320 * 32;
/// 兩條生命條內部的左上角與大小（Go 版規格 010、032）。
const BAR_X: [usize; 2] = [19, 177];
const BAR_TOP: usize = 13;
const BAR_ROWS: usize = 6;
const BAR_W: usize = 124;
/// 1160Fh：生命初值。
pub const FULL_HEALTH: u16 = 124;

const WAIT_ROUND: &str = "等待可操作回合";
const BAD_SOURCE: &str = "滿血介面來源不符，無法啟用練習";

#[derive(Clone, Debug, Default)]
pub struct Training {
    pub state: TrainingState,
    /// 上次回報給宿主的狀態。
    reported: TrainingState,
    /// BOARD.XBB 的兩條滿血條，各 6 列 × 124 bytes。`None` 表示還沒讀；讀不到或不符時是空的。
    bars: Option<Vec<u8>>,
}

fn load_bars(g: &Game) -> Vec<u8> {
    match dos::read_original(g.m.dos.original_dir(), "BOARD.XBB") {
        Ok(b) if b.len() == BOARD_LEN && sha256::hex(&sha256::sha256(&b)) == BOARD_SHA256 => {
            let mut bars = Vec::with_capacity(2 * BAR_ROWS * BAR_W);
            for x in BAR_X {
                for y in BAR_TOP..BAR_TOP + BAR_ROWS {
                    bars.extend_from_slice(&b[y * 320 + x..y * 320 + x + BAR_W]);
                }
            }
            bars
        }
        _ => Vec::new(),
    }
}

fn report(g: &mut Game) {
    if g.training.state != g.training.reported {
        g.training.reported = g.training.state;
        g.host.training(&g.training.state);
    }
}

fn active(g: &Game) -> bool {
    g.training.state.requested && g.training.state.active
}

/// 宿主的開關。只改要求，原版狀態到下一個可操作回合的邊界才寫入。
pub fn request(g: &mut Game, on: bool) {
    if g.training.state.requested == on {
        return;
    }
    if on && g.training.bars.is_none() {
        g.training.bars = Some(load_bars(g));
    }
    let s = &mut g.training.state;
    s.requested = on;
    s.active = false;
    s.timer = 0;
    s.reason = if on { WAIT_ROUND } else { "" };
    report(g);
}

/// 15D9Fh：可操作回合的邊界。要求開啟、回合還沒分出勝負時，補滿兩人的血、清掉待扣傷害、
/// 把介面緩衝的生命條畫回滿格，記下計時並啟用。
pub fn frame(g: &mut Game) {
    if !g.training.state.requested || g.training.state.active {
        return;
    }
    let reason = ready(g);
    g.training.state.reason = reason;
    if reason.is_empty() {
        let bars = g.training.bars.take().unwrap_or_default();
        let seg = g.ds16(ds::SCREEN_BUF_SEG).wrapping_add(0x1000);
        for (p, s) in [P1, P2].into_iter().enumerate() {
            g.set_ds16(s.w(combat::HEALTH), FULL_HEALTH);
            g.set_ds16(s.w(combat::PENDING), 0);
            for row in 0..BAR_ROWS {
                let off = 0x8000 + ((BAR_TOP + row) * 320 + BAR_X[p]) as u16;
                let src = &bars[(p * BAR_ROWS + row) * BAR_W..][..BAR_W];
                g.m.mem.slice_mut(linear(seg, off), BAR_W).copy_from_slice(src);
            }
        }
        g.training.bars = Some(bars);
        let timer = g.ds16(battle::ROUND_TIMER);
        let s = &mut g.training.state;
        s.timer = timer;
        s.active = true;
        s.modified = true;
    }
    report(g);
}

/// 可以啟用時回傳空字串，否則回傳原因。
fn ready(g: &Game) -> &'static str {
    if g.training.bars.as_ref().is_none_or(|b| b.is_empty()) {
        return BAD_SOURCE;
    }
    let timer = g.ds16(battle::ROUND_TIMER);
    if g.ds16(ds::TOP_MODE) > 1 || timer == 0 || timer > 99 {
        return WAIT_ROUND;
    }
    for s in [P1, P2] {
        let health = g.ds16(s.w(combat::HEALTH));
        let pending = g.ds16(s.w(combat::PENDING));
        if health == 0 || health > FULL_HEALTH || pending >= health || g.ds8(s.b(fighter::KO)) != 0 {
            return "回合勝負已成立，等待下一回合";
        }
    }
    let seg = g.ds16(ds::SCREEN_BUF_SEG);
    if seg == 0 || seg > 0x8FFF {
        return "介面記憶體未就緒";
    }
    ""
}

/// 15E3Fh：回合已結束，不再介入。要求仍在時等下一回合。
pub fn stop_round(g: &mut Game) {
    let s = &mut g.training.state;
    s.active = false;
    s.timer = 0;
    if s.requested {
        s.reason = "等待下一個可操作回合";
    }
    report(g);
}

/// 15C95h（受擊方 P1）／15C1Ch（P2）：`cx` 是這次的傷害，暈眩已累加。練習中擋下並計數。
pub fn block_damage(g: &mut Game, victim: Side, cx: u16) -> u16 {
    if !active(g) || cx == 0 {
        return cx;
    }
    g.training.state.blocked[victim.0 as usize] += 1;
    report(g);
    0
}

/// 118F2h（P1）／11927h（P2）：電腦的決策已算出、還沒抄入當前輸入。練習中清為中立。
pub fn neutral_cpu(g: &mut Game, control: u8) {
    if active(g) && control == input::CPU {
        g.set_ds8(input::RAW, 0);
    }
}

/// 13F41h：倒數之後、畫數字之前。練習中恢復啟用時的計時。
pub fn hold_timer(g: &mut Game) {
    if active(g) {
        g.set_ds16(battle::ROUND_TIMER, g.training.state.timer);
    }
}
