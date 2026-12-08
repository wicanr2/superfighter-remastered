//! INT 33h 滑鼠驅動程式在宿主這一側的狀態：位置、按鍵與待交付的回呼事件。
//!
//! 遊戲登記的回呼與游標範圍在 [`sf_machine::Mouse`]。座標是驅動程式的虛擬座標：mode 13h
//! 為 640×200，橫座標是像素的兩倍（遊戲以 `cx >> 1` 換回像素）。
//!
//! AX=0000h 重設把游標放到畫面中央 (320, 100)，依 Microsoft Mouse 的公開規格〔強推論：
//! 未以實機驅動程式查證〕。dosgolem 重設不移動游標，對拍時初值為 (0, 0)。

use sf_machine::Mouse as Driver;

/// 驅動程式在 mode 13h 的預設範圍。
const DEFAULT_X: (u16, u16) = (0, 639);
const DEFAULT_Y: (u16, u16) = (0, 199);

/// 回呼事件遮罩的位元。
pub const MOVED: u16 = 1;

#[derive(Clone, Debug, Default)]
pub struct MouseState {
    pub x: u16,
    pub y: u16,
    /// 位元 0 左鍵、位元 1 右鍵。
    pub buttons: u16,
}

impl MouseState {
    pub fn reset(&mut self) {
        *self = MouseState { x: 320, y: 100, buttons: 0 };
    }

    /// 移到畫面像素 (`px`, `py`)，依遊戲設定的範圍夾住。回傳回呼遮罩（位置有變為 1）。
    pub fn move_to(&mut self, px: u16, py: u16, d: &Driver) -> u16 {
        let (x, y) = clamp(px.saturating_mul(2), py, d);
        let moved = (x, y) != (self.x, self.y);
        self.x = x;
        self.y = y;
        if moved {
            MOVED
        } else {
            0
        }
    }

    /// 第 `n` 鍵（0 左、1 右）按下或放開。回傳回呼遮罩：按下 `1 << (1 + 2n)`、放開 `1 << (2 + 2n)`。
    pub fn button(&mut self, n: u8, down: bool) -> u16 {
        if n > 1 {
            return 0;
        }
        let bit = 1 << n;
        let was = self.buttons & bit != 0;
        if was == down {
            return 0;
        }
        self.buttons ^= bit;
        1 << (1 + 2 * n as u16 + if down { 0 } else { 1 })
    }

    /// AX=0003h 的 [BX, CX, DX]。範圍在讀取時夾住：遊戲設定範圍（AX=0007h、0008h）時
    /// 驅動程式會把目前位置移進範圍內。
    pub fn read(&self, d: &Driver) -> [u16; 3] {
        let (x, y) = clamp(self.x, self.y, d);
        [self.buttons, x, y]
    }
}

fn clamp(x: u16, y: u16, d: &Driver) -> (u16, u16) {
    let xr = if d.x_range == (0, 0) { DEFAULT_X } else { d.x_range };
    let yr = if d.y_range == (0, 0) { DEFAULT_Y } else { d.y_range };
    (x.clamp(xr.0, xr.1), y.clamp(yr.0, yr.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_and_masks() {
        let d = Driver { handler: Some((1, 0x104D1)), x_range: (0, 0x260), y_range: (0, 0xB8) };
        let mut m = MouseState::default();
        m.reset();
        assert_eq!(m.read(&d), [0, 320, 100]);
        assert_eq!(m.move_to(319, 199, &d), MOVED);
        assert_eq!(m.read(&d), [0, 0x260, 0xB8]);
        assert_eq!(m.move_to(319, 199, &d), 0);
        assert_eq!(m.button(0, true), 2);
        assert_eq!(m.button(0, true), 0);
        assert_eq!(m.button(1, true), 8);
        assert_eq!(m.button(0, false), 4);
        assert_eq!(m.button(1, false), 0x10);
        assert_eq!(m.read(&d)[0], 0);
    }
}
