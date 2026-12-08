//! 手把（規格 053 B）：gilrs 在自己的執行緒讀手把，換算成 [`Pad`] 送給遊戲執行緒。
//!
//! - 只指派有標準按鍵配置的手把（SDL 對應表或驅動提供）。沒有配置時按鍵位置不可靠。
//! - 指派：手把連上時自動給還沒有手把的第 1、2 人，斷線就空出位置；之後在設定面板
//!   （F10）以左右鍵改指派，候選是「未指派」與另一人沒用的手把（Go 版只有手動指派）。
//! - 方向：十字鍵優先；沒按時，左搖桿離中心超過 0.30 就取最近的八方向。中立：搖桿在 0.25
//!   以內而且沒有任何鍵按著。兩個數值沿用 Go 版，規格 002 列為待實測。
//! - 按鍵：West 拳、South 腳（對戰外當 Enter）、R1／R2／L1／L2 快捷 1–4、Start 暫停。

use std::f32::consts::FRAC_PI_4;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gilrs::{Axis, Button, Gamepad, GamepadId, Gilrs, MappingSource};

use crate::host::Input;
use crate::router::Pad;

const BUTTONS: [Button; 19] = [
    Button::South,
    Button::East,
    Button::North,
    Button::West,
    Button::C,
    Button::Z,
    Button::LeftTrigger,
    Button::LeftTrigger2,
    Button::RightTrigger,
    Button::RightTrigger2,
    Button::Select,
    Button::Start,
    Button::Mode,
    Button::LeftThumb,
    Button::RightThumb,
    Button::DPadUp,
    Button::DPadDown,
    Button::DPadLeft,
    Button::DPadRight,
];

/// 左搖桿（`y` 向下為正）的八方向。
pub fn stick_direction(x: f32, y: f32) -> Option<(i8, i8)> {
    if x.hypot(y) <= 0.30 {
        return None;
    }
    const DIRS: [(i8, i8); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
    let n = (y.atan2(x) / FRAC_PI_4).round() as i32;
    Some(DIRS[n.rem_euclid(8) as usize])
}

pub fn snapshot(g: &Gamepad) -> Pad {
    let on = |b| g.is_pressed(b);
    // gilrs 的 Y 軸向上為正。
    let (x, y) = (g.value(Axis::LeftStickX), -g.value(Axis::LeftStickY));
    let mut dx = on(Button::DPadRight) as i8 - on(Button::DPadLeft) as i8;
    let mut dy = on(Button::DPadDown) as i8 - on(Button::DPadUp) as i8;
    if (dx, dy) == (0, 0) {
        (dx, dy) = stick_direction(x, y).unwrap_or((0, 0));
    }
    Pad {
        dx,
        dy,
        punch: on(Button::West),
        kick: on(Button::South),
        quick: [on(Button::RightTrigger), on(Button::RightTrigger2), on(Button::LeftTrigger), on(Button::LeftTrigger2)],
        start: on(Button::Start),
        neutral: x.hypot(y) < 0.25 && !BUTTONS.iter().any(|&b| on(b)),
    }
}

/// 兩名玩家目前指派的手把名稱（`None` 為未指派），設定面板顯示用。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PadInfo {
    pub assigned: [Option<String>; 2],
}

/// 設定面板對手把執行緒的命令。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadCommand {
    /// 第 `player` 人改用下一支（`delta` 為 1）或上一支（-1）手把，含「未指派」。
    Cycle { player: usize, delta: i32 },
}

/// 遊戲執行緒與手把執行緒的連線。
pub struct PadLink {
    pub info: Arc<Mutex<PadInfo>>,
    pub commands: Sender<PadCommand>,
}

/// 啟動手把執行緒。打不開時只印一次原因，鍵盤照常可用。
pub fn spawn(tx: Sender<Input>) -> PadLink {
    let info = Arc::new(Mutex::new(PadInfo::default()));
    let (commands, rx) = mpsc::channel();
    let shared = info.clone();
    let _ = std::thread::Builder::new().name("gamepad".into()).spawn(move || run(tx, rx, shared));
    PadLink { info, commands }
}

/// `Cycle` 的下一個指派：候選是「未指派」加上另一名玩家沒用的標準配置手把，依 gilrs 列出的順序。
pub fn cycle<T: Copy + PartialEq>(current: Option<T>, other: Option<T>, connected: &[T], delta: i32) -> Option<T> {
    let mut options: Vec<Option<T>> = vec![None];
    options.extend(connected.iter().copied().filter(|&id| Some(id) != other).map(Some));
    let i = options.iter().position(|&o| o == current).unwrap_or(0) as i32;
    options[(i + delta).rem_euclid(options.len() as i32) as usize]
}

fn run(tx: Sender<Input>, commands: Receiver<PadCommand>, info: Arc<Mutex<PadInfo>>) {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("手把無法使用：{e}");
            return;
        }
    };
    let mut players: [Option<GamepadId>; 2] = [None, None];
    let mut last: [Option<Pad>; 2] = [None, None];
    // 這次連線期間看過的手把：只在連上時自動指派一次，之後由面板手動改。斷線就移除，重連（gilrs
    // 可能沿用同一個 id）時再自動補位。
    let mut seen: HashSet<GamepadId> = HashSet::new();
    loop {
        let usable: Vec<GamepadId> = gilrs
            .gamepads()
            .filter(|(_, g)| g.mapping_source() != MappingSource::None)
            .map(|(id, _)| id)
            .collect();
        seen.retain(|id| usable.contains(id));
        for &id in &usable {
            if seen.insert(id) && !players.contains(&Some(id)) {
                if let Some(p) = players.iter().position(|p| p.is_none()) {
                    players[p] = Some(id);
                    eprintln!("第 {} 人手把：{}", p + 1, gilrs.gamepad(id).name());
                }
            }
        }
        while let Ok(PadCommand::Cycle { player, delta }) = commands.try_recv() {
            if player < 2 {
                players[player] = cycle(players[player], players[1 - player], &usable, delta);
            }
        }
        for p in 0..2 {
            let state = players[p].and_then(|id| {
                let g = gilrs.gamepad(id);
                g.is_connected().then(|| snapshot(&g))
            });
            if state.is_none() && players[p].take().is_some() {
                eprintln!("第 {} 人手把斷線", p + 1);
            }
            if state != last[p] {
                last[p] = state;
                if tx.send(Input::Pad { player: p as u8, state }).is_err() {
                    return;
                }
            }
        }
        let names = players.map(|id| id.map(|id| gilrs.gamepad(id).name().to_string()));
        if let Ok(mut i) = info.lock() {
            i.assigned = names;
        }
        // 等下一個事件；gilrs 在取出事件時更新各手把的狀態。
        let _ = gilrs.next_event_blocking(Some(Duration::from_millis(50)));
        while gilrs.next_event().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_skips_the_other_players_pad() {
        // 連著 7、3、5；第 2 人用 5。
        let ids = [7, 3, 5];
        assert_eq!(cycle(None, Some(5), &ids, 1), Some(7));
        assert_eq!(cycle(Some(7), Some(5), &ids, 1), Some(3));
        assert_eq!(cycle(Some(3), Some(5), &ids, 1), None);
        assert_eq!(cycle(None, Some(5), &ids, -1), Some(3));
        // 目前的手把已斷線：從「未指派」起算。
        assert_eq!(cycle(Some(9), None, &ids, 1), Some(7));
        assert_eq!(cycle::<u32>(None, None, &[], 1), None);
    }

    #[test]
    fn stick_eight_ways() {
        assert_eq!(stick_direction(0.2, 0.2), None);
        assert_eq!(stick_direction(1.0, 0.0), Some((1, 0)));
        assert_eq!(stick_direction(0.0, 1.0), Some((0, 1)));
        assert_eq!(stick_direction(-0.7, -0.7), Some((-1, -1)));
        assert_eq!(stick_direction(-1.0, 0.1), Some((-1, 0)));
        assert_eq!(stick_direction(0.9, -0.5), Some((1, -1)));
    }
}
