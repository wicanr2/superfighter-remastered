//! Android 手把（規格 056 A3）：裝置事件換成 [`Pad`]，並照桌面版的方式指派兩名玩家。
//!
//! gilrs 不支援 Android，改由 winit 補丁（`vendor/winit`）把手把的按鍵與搖桿軸送成裝置事件：
//! 按鍵是 Android 按鍵碼，軸號是 Android 的 `AXIS_*`。本模組不碰平台 API，宿主另外提供目前連著的
//! 手把清單。
//!
//! - 按鍵與桌面版 gilrs 同位置：X（West）拳、A（South）腳，R1／R2／L1／L2 快捷 1–4，Start 暫停。
//! - 方向：HAT 十字鍵優先，再來是 DPAD 按鍵；都沒按時，左搖桿照桌面版的 0.30 取八方向。
//! - 類比扳機：`LTRIGGER`／`BRAKE` 當 L2，`RTRIGGER`／`GAS` 當 R2；到 0.75 算按下、退到 0.65 放開，
//!   與 gilrs 的預設相同。
//! - 中立：左搖桿在 0.25 以內、十字鍵沒按、扳機放開，而且沒有任何鍵按著。
//! - 指派：手把連上時給還沒有手把的第 1、2 人，斷線就空出位置，重連時再補位。

use std::collections::{HashMap, HashSet};

use crate::pad::{cycle, stick_direction};
use crate::router::Pad;

/// Android `MotionEvent.AXIS_*`。
pub mod axis {
    pub const X: u32 = 0;
    pub const Y: u32 = 1;
    pub const HAT_X: u32 = 15;
    pub const HAT_Y: u32 = 16;
    pub const LTRIGGER: u32 = 17;
    pub const RTRIGGER: u32 = 18;
    pub const GAS: u32 = 22;
    pub const BRAKE: u32 = 23;
}

/// Android `KeyEvent.KEYCODE_*`。
pub mod key {
    pub const DPAD_UP: u32 = 19;
    pub const DPAD_DOWN: u32 = 20;
    pub const DPAD_LEFT: u32 = 21;
    pub const DPAD_RIGHT: u32 = 22;
    pub const BUTTON_A: u32 = 96;
    pub const BUTTON_X: u32 = 99;
    pub const BUTTON_L1: u32 = 102;
    pub const BUTTON_R1: u32 = 103;
    pub const BUTTON_L2: u32 = 104;
    pub const BUTTON_R2: u32 = 105;
    pub const BUTTON_START: u32 = 108;
}

const TRIGGER_PRESSED: f32 = 0.75;
const TRIGGER_RELEASED: f32 = 0.65;

/// 一支手把目前的按鍵與軸。
#[derive(Clone, Debug, Default)]
struct Device {
    keys: HashSet<u32>,
    axes: HashMap<u32, f32>,
    /// 類比扳機（L2、R2）目前算不算按下，有遲滯。
    triggers: [bool; 2],
}

impl Device {
    fn axis(&self, a: u32) -> f32 {
        self.axes.get(&a).copied().unwrap_or(0.0)
    }

    fn set_axis(&mut self, a: u32, value: f32) {
        self.axes.insert(a, value);
        for (i, (x, y)) in [(axis::LTRIGGER, axis::BRAKE), (axis::RTRIGGER, axis::GAS)].into_iter().enumerate() {
            if a == x || a == y {
                let v = self.axis(x).max(self.axis(y));
                if v >= TRIGGER_PRESSED {
                    self.triggers[i] = true;
                } else if v <= TRIGGER_RELEASED {
                    self.triggers[i] = false;
                }
            }
        }
    }

    fn pad(&self) -> Pad {
        let on = |k| self.keys.contains(&k);
        let hat = |a| {
            let v = self.axis(a);
            (v > 0.5) as i8 - (v < -0.5) as i8
        };
        let (x, y) = (self.axis(axis::X), self.axis(axis::Y));
        let (hx, hy) = (hat(axis::HAT_X), hat(axis::HAT_Y));
        let mut d = (hx, hy);
        if d == (0, 0) {
            d = (on(key::DPAD_RIGHT) as i8 - on(key::DPAD_LEFT) as i8, on(key::DPAD_DOWN) as i8 - on(key::DPAD_UP) as i8);
        }
        if d == (0, 0) {
            // Android 搖桿的 Y 軸向下為正，與 Pad 相同。
            d = stick_direction(x, y).unwrap_or((0, 0));
        }
        let [l2, r2] = self.triggers;
        Pad {
            dx: d.0,
            dy: d.1,
            punch: on(key::BUTTON_X),
            kick: on(key::BUTTON_A),
            quick: [on(key::BUTTON_R1), on(key::BUTTON_R2) || r2, on(key::BUTTON_L1), on(key::BUTTON_L2) || l2],
            start: on(key::BUTTON_START),
            neutral: x.hypot(y) < 0.25 && (hx, hy) == (0, 0) && !l2 && !r2 && self.keys.is_empty(),
        }
    }
}

/// 連著的手把、各自的狀態與兩名玩家的指派。
#[derive(Debug, Default)]
pub struct DevicePads {
    /// 宿主最近一次查到的手把（裝置編號、名稱），依連上的順序。
    connected: Vec<(i32, String)>,
    devices: HashMap<i32, Device>,
    players: [Option<i32>; 2],
    /// 這次連線期間看過的手把：只在連上時自動指派一次，之後由面板手動改。
    seen: HashSet<i32>,
    /// 最後送給遊戲執行緒的狀態。
    last: [Option<Pad>; 2],
}

impl DevicePads {
    /// 軸的新值。回傳真表示這支手把不在清單裡，宿主應馬上重查一次。
    pub fn axis(&mut self, id: i32, axis: u32, value: f32) -> bool {
        self.devices.entry(id).or_default().set_axis(axis, value);
        !self.is_connected(id)
    }

    /// 按鍵按下或放開。回傳值同 [`Self::axis`]。
    pub fn button(&mut self, id: i32, code: u32, down: bool) -> bool {
        let keys = &mut self.devices.entry(id).or_default().keys;
        if down {
            keys.insert(code);
        } else {
            keys.remove(&code);
        }
        !self.is_connected(id)
    }

    fn is_connected(&self, id: i32) -> bool {
        self.connected.iter().any(|(c, _)| *c == id)
    }

    /// 宿主查到的手把清單。新手把補進空位，不在清單裡的手把丟掉狀態並空出位置。
    pub fn set_connected(&mut self, list: Vec<(i32, String)>) {
        self.connected = list;
        let ids: Vec<i32> = self.connected.iter().map(|(id, _)| *id).collect();
        self.seen.retain(|id| ids.contains(id));
        self.devices.retain(|id, _| ids.contains(id));
        for p in 0..2 {
            if self.players[p].is_some_and(|id| !ids.contains(&id)) {
                self.players[p] = None;
                eprintln!("第 {} 人手把斷線", p + 1);
            }
        }
        for &id in &ids {
            if self.seen.insert(id) && !self.players.contains(&Some(id)) {
                if let Some(p) = self.players.iter().position(|p| p.is_none()) {
                    self.players[p] = Some(id);
                    eprintln!("第 {} 人手把：{}", p + 1, self.name(id).unwrap_or_default());
                }
            }
        }
    }

    fn name(&self, id: i32) -> Option<String> {
        self.connected.iter().find(|(c, _)| *c == id).map(|(_, n)| n.clone())
    }

    /// 設定面板的改指派（[`crate::pad::PadCommand::Cycle`]）。
    pub fn cycle(&mut self, player: usize, delta: i32) {
        if player < 2 {
            let ids: Vec<i32> = self.connected.iter().map(|(id, _)| *id).collect();
            self.players[player] = cycle(self.players[player], self.players[1 - player], &ids, delta);
        }
    }

    /// 切到背景或失焦：之後的放開收不到，全部當作放開。
    pub fn release(&mut self) {
        for d in self.devices.values_mut() {
            *d = Device::default();
        }
    }

    /// 兩名玩家目前的手把名稱，給設定面板。
    pub fn names(&self) -> [Option<String>; 2] {
        self.players.map(|id| id.and_then(|id| self.name(id)))
    }

    /// 與上次送出時不同的玩家狀態；`None` 是沒有手把。
    pub fn changes(&mut self) -> Vec<(u8, Option<Pad>)> {
        let mut out = Vec::new();
        for p in 0..2 {
            let state = self.players[p].map(|id| self.devices.get(&id).map(Device::pad).unwrap_or_else(|| Device::default().pad()));
            if state != self.last[p] {
                self.last[p] = state;
                out.push((p as u8, state));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pads(ids: &[i32]) -> DevicePads {
        let mut d = DevicePads::default();
        d.set_connected(ids.iter().map(|&i| (i, format!("pad{i}"))).collect());
        d
    }

    fn only(d: &mut DevicePads, player: u8) -> Option<Pad> {
        let c = d.changes();
        assert_eq!(c.len(), 1, "{c:?}");
        assert_eq!(c[0].0, player);
        c[0].1
    }

    #[test]
    fn buttons_map_like_the_desktop_pad() {
        let mut d = pads(&[7]);
        let idle = only(&mut d, 0).unwrap();
        assert!(idle.neutral);
        for (code, want) in [
            (key::BUTTON_X, Pad { punch: true, ..Pad::default() }),
            (key::BUTTON_A, Pad { kick: true, ..Pad::default() }),
            (key::BUTTON_R1, Pad { quick: [true, false, false, false], ..Pad::default() }),
            (key::BUTTON_R2, Pad { quick: [false, true, false, false], ..Pad::default() }),
            (key::BUTTON_L1, Pad { quick: [false, false, true, false], ..Pad::default() }),
            (key::BUTTON_L2, Pad { quick: [false, false, false, true], ..Pad::default() }),
            (key::BUTTON_START, Pad { start: true, ..Pad::default() }),
            // 沒有對應的鍵只讓手把離開中立。
            (97, Pad::default()),
        ] {
            assert!(!d.button(7, code, true));
            assert_eq!(only(&mut d, 0), Some(want), "按鍵 {code}");
            d.button(7, code, false);
            assert_eq!(only(&mut d, 0), Some(idle));
        }
    }

    #[test]
    fn hat_before_dpad_keys_before_stick() {
        let mut d = pads(&[1]);
        d.changes();
        d.axis(1, axis::X, 0.9);
        d.axis(1, axis::Y, -0.9);
        let p = only(&mut d, 0).unwrap();
        assert_eq!((p.dx, p.dy, p.neutral), (1, -1, false));
        d.button(1, key::DPAD_LEFT, true);
        let p = only(&mut d, 0).unwrap();
        assert_eq!((p.dx, p.dy), (-1, 0));
        d.axis(1, axis::HAT_Y, 1.0);
        let p = only(&mut d, 0).unwrap();
        assert_eq!((p.dx, p.dy), (0, 1));
        d.axis(1, axis::HAT_Y, 0.0);
        d.button(1, key::DPAD_LEFT, false);
        d.axis(1, axis::X, 0.2);
        d.axis(1, axis::Y, 0.0);
        let p = only(&mut d, 0).unwrap();
        assert_eq!((p.dx, p.dy, p.neutral), (0, 0, true));
        // 0.25 到 0.30 之間：沒有方向，也不算中立。
        d.axis(1, axis::X, 0.27);
        let p = only(&mut d, 0).unwrap();
        assert_eq!((p.dx, p.dy, p.neutral), (0, 0, false));
    }

    #[test]
    fn analog_triggers_have_hysteresis() {
        let mut d = pads(&[1]);
        d.changes();
        // 扳機沒到按下門檻時仍算中立，與桌面版 gilrs 相同。
        d.axis(1, axis::RTRIGGER, 0.7);
        assert!(d.changes().is_empty(), "0.7 還沒到按下門檻");
        d.axis(1, axis::RTRIGGER, 0.8);
        assert!(only(&mut d, 0).unwrap().quick[1]);
        d.axis(1, axis::RTRIGGER, 0.7);
        assert!(d.changes().is_empty(), "0.7 在遲滯區內，維持按下");
        d.axis(1, axis::RTRIGGER, 0.6);
        let p = only(&mut d, 0).unwrap();
        assert!(!p.quick[1] && p.neutral);
        // BRAKE 與 LTRIGGER 取大者。
        d.axis(1, axis::BRAKE, 1.0);
        assert!(only(&mut d, 0).unwrap().quick[3]);
        d.axis(1, axis::LTRIGGER, 0.0);
        assert!(d.changes().is_empty());
        d.axis(1, axis::BRAKE, 0.0);
        assert!(!only(&mut d, 0).unwrap().quick[3]);
    }

    #[test]
    fn assignment_follows_connection_and_frees_on_disconnect() {
        let mut d = pads(&[5, 9]);
        assert_eq!(d.names(), [Some("pad5".into()), Some("pad9".into())]);
        assert_eq!(d.changes().len(), 2);
        d.button(9, key::BUTTON_A, true);
        assert!(only(&mut d, 1).unwrap().kick);
        // 第 2 人的手把拔掉：送出 None，按住的鍵不留。
        d.set_connected(vec![(5, "pad5".into())]);
        assert_eq!(only(&mut d, 1), None);
        assert_eq!(d.names(), [Some("pad5".into()), None]);
        // 重連拿到新編號，補回第 2 人，從中立開始。
        d.set_connected(vec![(5, "pad5".into()), (12, "pad12".into())]);
        let p = only(&mut d, 1).unwrap();
        assert!(p.neutral && !p.kick);
        // 第三支手把沒有空位。
        d.set_connected(vec![(5, "pad5".into()), (12, "pad12".into()), (13, "pad13".into())]);
        assert_eq!(d.names(), [Some("pad5".into()), Some("pad12".into())]);
        assert!(d.changes().is_empty());
    }

    #[test]
    fn unknown_device_asks_for_a_lookup_and_is_ignored_until_listed() {
        let mut d = pads(&[]);
        assert!(d.button(3, key::BUTTON_A, true));
        assert!(d.changes().is_empty());
        d.set_connected(vec![(3, "pad3".into())]);
        // 連上前按住的鍵保留：查到清單時手把已經在送事件。
        assert!(only(&mut d, 0).unwrap().kick);
        assert!(!d.button(3, key::BUTTON_A, false));
    }

    #[test]
    fn release_drops_held_input() {
        let mut d = pads(&[1]);
        d.changes();
        d.button(1, key::BUTTON_X, true);
        d.axis(1, axis::HAT_X, -1.0);
        let p = only(&mut d, 0).unwrap();
        assert!(p.punch && p.dx == -1);
        d.release();
        assert!(only(&mut d, 0).unwrap().neutral);
    }

    #[test]
    fn cycle_uses_the_connected_list() {
        let mut d = pads(&[4, 6, 8]);
        d.cycle(0, 1);
        // 第 1 人原本是 4，第 2 人是 6：下一個候選是 8。
        assert_eq!(d.names()[0].as_deref(), Some("pad8"));
        d.cycle(0, 1);
        assert_eq!(d.names()[0], None);
    }
}
