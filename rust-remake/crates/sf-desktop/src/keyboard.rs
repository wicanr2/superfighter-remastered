//! 鍵盤硬體：實體按鍵的按下、放開換成掃描碼第 1 組的位元組流，含自動重複。
//!
//! 依 IBM PC/AT 鍵盤的公開規格：
//! - 灰色鍵（方向鍵、Insert 等六鍵、右 Ctrl、右 Alt、數字鍵盤 Enter 與斜線）前加 E0h。
//! - 放開碼是按下碼加 80h。
//! - 最後按下的鍵在 500 ms 後以每秒 10.9 次重複按下碼；放開它就停止，其他仍按住的鍵不接著重複。
//!
//! 灰色鍵在 NumLock 開啟或按住 Shift 時另送的假 Shift（E0 2A、E0 AA 等）不產生。遊戲的鍵盤
//! 中斷會把其中的 2Ah、AAh 當成左 Shift，見規格 051「已知差異」。Pause 與 Print Screen 不送。

/// 一個實體鍵：掃描碼第 1 組的按下碼與是否帶 E0h 前綴。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scan {
    pub code: u8,
    pub ext: bool,
}

impl Scan {
    pub const fn new(code: u8) -> Self {
        Scan { code, ext: false }
    }

    pub const fn ext(code: u8) -> Self {
        Scan { code, ext: true }
    }

    fn bytes(self, up: bool, out: &mut Vec<u8>) {
        if self.ext {
            out.push(0xE0);
        }
        out.push(if up { self.code | 0x80 } else { self.code });
    }
}

/// 自動重複的延遲與間隔（微秒）。
pub const REPEAT_DELAY: u64 = 500_000;
pub const REPEAT_PERIOD: u64 = 91_743; // 1 / 10.9 秒

#[derive(Clone, Debug, Default)]
pub struct Keyboard {
    held: Vec<Scan>,
    /// 正在重複的鍵與下一次送出的時刻。
    repeat: Option<(Scan, u64)>,
}

impl Keyboard {
    /// 按下。已按住的鍵（作業系統的自動重複）不再送；重複由本模組產生。
    pub fn down(&mut self, key: Scan, now: u64, out: &mut Vec<u8>) {
        if self.held.contains(&key) {
            return;
        }
        self.held.push(key);
        self.repeat = Some((key, now + REPEAT_DELAY));
        key.bytes(false, out);
    }

    pub fn up(&mut self, key: Scan, out: &mut Vec<u8>) {
        let Some(i) = self.held.iter().position(|&k| k == key) else { return };
        self.held.remove(i);
        if matches!(self.repeat, Some((k, _)) if k == key) {
            self.repeat = None;
        }
        key.bytes(true, out);
    }

    /// 把按住的鍵改成 `want`：不在其中的先放開，新的依 `want` 的順序按下。
    pub fn set(&mut self, want: &[Scan], now: u64, out: &mut Vec<u8>) {
        let gone: Vec<Scan> = self.held.iter().copied().filter(|k| !want.contains(k)).collect();
        for k in gone {
            self.up(k, out);
        }
        for &k in want {
            self.down(k, now, out);
        }
    }

    /// 放開全部按住的鍵（視窗失焦）。
    pub fn release_all(&mut self, out: &mut Vec<u8>) {
        for key in std::mem::take(&mut self.held) {
            key.bytes(true, out);
        }
        self.repeat = None;
    }

    /// 送出 `now` 之前到期的重複。
    pub fn due(&mut self, now: u64, out: &mut Vec<u8>) {
        while let Some((key, at)) = self.repeat {
            if at > now {
                break;
            }
            key.bytes(false, out);
            self.repeat = Some((key, at + REPEAT_PERIOD));
        }
    }

    /// 下一次重複的時刻。
    pub fn next_due(&self) -> Option<u64> {
        self.repeat.map(|(_, at)| at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn make_break_and_typematic() {
        let mut k = Keyboard::default();
        let mut out = Vec::new();
        let a = Scan::new(0x1E);
        let up = Scan::ext(0x48);
        k.down(a, 0, &mut out);
        k.down(a, 10, &mut out); // 作業系統重複，忽略
        k.due(REPEAT_DELAY - 1, &mut out);
        assert_eq!(out, [0x1E]);
        k.due(REPEAT_DELAY + REPEAT_PERIOD, &mut out);
        assert_eq!(out, [0x1E, 0x1E, 0x1E]);
        // 按下第二鍵後改由它重複，放開它後不回到第一鍵。
        k.down(up, 600_000, &mut out);
        k.up(up, &mut out);
        k.due(10_000_000, &mut out);
        assert_eq!(out, [0x1E, 0x1E, 0x1E, 0xE0, 0x48, 0xE0, 0xC8]);
        k.release_all(&mut out);
        assert_eq!(&out[7..], [0x9E]);
        assert_eq!(k.next_due(), None);
    }
}
