//! 手把（規格 053 B）：gilrs 在自己的執行緒讀手把，換算成 [`Pad`] 送給遊戲執行緒。
//!
//! - 只指派有標準按鍵配置的手把（SDL 對應表或驅動提供）。沒有配置時按鍵位置不可靠。
//! - 指派：連上的手把依序給還沒有手把的第 1、2 人，斷線就空出位置。Go 版是在設定面板手動
//!   指派；Rust 版先自動指派。
//! - 方向：十字鍵優先；沒按時，左搖桿離中心超過 0.30 就取最近的八方向。中立：搖桿在 0.25
//!   以內而且沒有任何鍵按著。兩個數值沿用 Go 版，規格 002 列為待實測。
//! - 按鍵：West 拳、South 腳（對戰外當 Enter）、R1／R2／L1／L2 快捷 1–4、Start 暫停。

use std::f32::consts::FRAC_PI_4;
use std::sync::mpsc::Sender;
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

/// 啟動手把執行緒。打不開時只印一次原因，鍵盤照常可用。
pub fn spawn(tx: Sender<Input>) {
    let _ = std::thread::Builder::new().name("gamepad".into()).spawn(move || run(tx));
}

fn run(tx: Sender<Input>) {
    let mut gilrs = match Gilrs::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("手把無法使用：{e}");
            return;
        }
    };
    let mut players: [Option<GamepadId>; 2] = [None, None];
    let mut last: [Option<Pad>; 2] = [None, None];
    loop {
        for (id, g) in gilrs.gamepads() {
            if players.contains(&Some(id)) || g.mapping_source() == MappingSource::None {
                continue;
            }
            if let Some(p) = players.iter().position(|p| p.is_none()) {
                players[p] = Some(id);
                eprintln!("第 {} 人手把：{}", p + 1, g.name());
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
        // 等下一個事件；gilrs 在取出事件時更新各手把的狀態。
        let _ = gilrs.next_event_blocking(Some(Duration::from_millis(50)));
        while gilrs.next_event().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
