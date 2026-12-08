//! INT 9 仍是 BIOS 時的鍵盤：掃描碼換成 INT 16h AH=00h 的鍵值，放進 0040:001Eh 的環形緩衝。
//!
//! 依 IBM PC/AT BIOS 的公開鍵盤表（美式鍵盤、掃描碼第 1 組）。只收 AH=00h 會傳回的鍵；
//! F11、F12 等只有 AH=10h 才傳回的鍵與 Pause、Print Screen 不放進緩衝。E0 前綴的灰色鍵
//! 在 AH=00h 下與數字鍵盤同值（ASCII 0），灰色 Enter、斜線與主鍵盤相同。
//!
//! 緩衝的頭尾是 BDA 內的位移 1Eh–3Ch，每鍵 2 byte，16 格中最多存 15 鍵，滿時丟棄新鍵。

/// 環形緩衝起點與終點（0040:001Eh–003Dh）。
const START: u16 = 0x1E;
const END: u16 = 0x3E;

#[derive(Clone, Debug, Default)]
pub struct BiosKeyboard {
    buffer: [u16; 16],
    head: u16,
    tail: u16,
    shift_l: bool,
    shift_r: bool,
    ctrl: bool,
    alt: bool,
    caps: bool,
    num: bool,
    /// 上一個 byte 是 E0 前綴。
    extended: bool,
}

impl BiosKeyboard {
    pub fn new() -> Self {
        BiosKeyboard { head: START, tail: START, ..Default::default() }
    }

    /// [`sf_machine::ReadKind::KeyBuffer`] 的值：[頭, 尾]。
    pub fn pointers(&self) -> [u16; 2] {
        [self.head, self.tail]
    }

    pub fn is_empty(&self) -> bool {
        self.head == self.tail
    }

    /// INT 16h AH=00h：取出一鍵。緩衝空時回 `None`（原版在此等待）。
    pub fn pop(&mut self) -> Option<u16> {
        if self.is_empty() {
            return None;
        }
        let v = self.buffer[((self.head - START) / 2) as usize];
        self.head = next(self.head);
        Some(v)
    }

    fn push(&mut self, v: u16) {
        let t = next(self.tail);
        if t == self.head {
            return; // 緩衝滿，BIOS 只嗶一聲
        }
        self.buffer[((self.tail - START) / 2) as usize] = v;
        self.tail = t;
    }

    /// INT 9：處理一個掃描碼 byte。
    pub fn scancode(&mut self, code: u8) {
        if code == 0xE0 {
            self.extended = true;
            return;
        }
        let ext = std::mem::take(&mut self.extended);
        let up = code & 0x80 != 0;
        let key = code & 0x7F;
        match key {
            // E0 2A／E0 AA 是灰色鍵附帶的假 Shift，BIOS 略過。
            0x2A if ext => {}
            0x2A => self.shift_l = !up,
            0x36 => self.shift_r = !up,
            0x1D => self.ctrl = !up,
            0x38 => self.alt = !up,
            0x3A if !up => self.caps = !self.caps,
            0x45 if !up => self.num = !self.num,
            _ if up => {}
            _ => {
                if let Some(v) = self.value(key, ext) {
                    self.push(v);
                }
            }
        }
    }

    fn value(&self, key: u8, ext: bool) -> Option<u16> {
        let shift = self.shift_l || self.shift_r;
        let k = key as u16;
        if (0x47..=0x53).contains(&key) && key != 0x4A && key != 0x4E {
            return self.keypad(key, ext, shift);
        }
        if self.alt {
            return alt(key);
        }
        if self.ctrl {
            return ctrl(key);
        }
        if (0x3B..=0x44).contains(&key) {
            return Some((k + if shift { 0x19 } else { 0 }) << 8);
        }
        let (lower, upper) = *KEYS.get(key as usize)?;
        if lower == 0 {
            return None;
        }
        let letter = lower.is_ascii_lowercase();
        let up = if letter { shift ^ self.caps } else { shift };
        let ch = if up { upper } else { lower };
        if key == 0x0F && shift {
            return Some(0x0F00); // Shift-Tab
        }
        Some(k << 8 | ch as u16)
    }

    /// 數字鍵盤 47h–53h（不含 4Ah、4Eh）：NumLock 與 Shift 互斥時是數字，否則是游標鍵。
    /// 灰色鍵（E0 前綴）一律是游標鍵。
    fn keypad(&self, key: u8, ext: bool, shift: bool) -> Option<u16> {
        let k = key as u16;
        if self.alt {
            return None;
        }
        if self.ctrl {
            let v = match key {
                0x47 => 0x77,
                0x48 => return None,
                0x49 => 0x84,
                0x4B => 0x73,
                0x4D => 0x74,
                0x4F => 0x75,
                0x50 => return None,
                0x51 => 0x76,
                _ => return None,
            };
            return Some(v << 8);
        }
        if !ext && (self.num ^ shift) {
            const DIGITS: &[u8; 13] = b"789-456+1230.";
            return Some(k << 8 | DIGITS[(key - 0x47) as usize] as u16);
        }
        if key == 0x4C {
            return None; // 數字鍵盤 5 在游標模式不產生鍵值
        }
        Some(k << 8)
    }
}

fn next(p: u16) -> u16 {
    if p + 2 >= END {
        START
    } else {
        p + 2
    }
}

/// 掃描碼 00h–39h 的 [小寫或無 Shift 字元, Shift 字元]；0 表示不產生字元。
const KEYS: [(u8, u8); 0x3A] = [
    (0, 0), (0x1B, 0x1B), (b'1', b'!'), (b'2', b'@'), (b'3', b'#'), (b'4', b'$'), (b'5', b'%'), (b'6', b'^'),
    (b'7', b'&'), (b'8', b'*'), (b'9', b'('), (b'0', b')'), (b'-', b'_'), (b'=', b'+'), (0x08, 0x08), (0x09, 0x09),
    (b'q', b'Q'), (b'w', b'W'), (b'e', b'E'), (b'r', b'R'), (b't', b'T'), (b'y', b'Y'), (b'u', b'U'), (b'i', b'I'),
    (b'o', b'O'), (b'p', b'P'), (b'[', b'{'), (b']', b'}'), (0x0D, 0x0D), (0, 0), (b'a', b'A'), (b's', b'S'),
    (b'd', b'D'), (b'f', b'F'), (b'g', b'G'), (b'h', b'H'), (b'j', b'J'), (b'k', b'K'), (b'l', b'L'), (b';', b':'),
    (b'\'', b'"'), (b'`', b'~'), (0, 0), (b'\\', b'|'), (b'z', b'Z'), (b'x', b'X'), (b'c', b'C'), (b'v', b'V'),
    (b'b', b'B'), (b'n', b'N'), (b'm', b'M'), (b',', b'<'), (b'.', b'>'), (b'/', b'?'), (0, 0), (b'*', b'*'),
    (0, 0), (b' ', b' '),
];

/// Alt：字母與數字列傳回掃描碼加 ASCII 0（數字列 78h–83h），F1–F10 為 68h–71h。
fn alt(key: u8) -> Option<u16> {
    let k = key as u16;
    match key {
        0x02..=0x0D => Some((k + 0x76) << 8),
        0x10..=0x19 | 0x1E..=0x26 | 0x2C..=0x32 => Some(k << 8),
        0x3B..=0x44 => Some((k + 0x2D) << 8),
        _ => None,
    }
}

/// Ctrl：字母為 ASCII 1–26，另有幾個控制字元；F1–F10 為 5Eh–67h。
fn ctrl(key: u8) -> Option<u16> {
    let k = key as u16;
    let (lower, _) = *KEYS.get(key as usize).unwrap_or(&(0, 0));
    if lower.is_ascii_lowercase() {
        return Some(k << 8 | (lower - b'a' + 1) as u16);
    }
    let ch = match key {
        0x01 => 0x1B,
        0x03 => 0x00,
        0x07 => 0x1E,
        0x0C => 0x1F,
        0x0E => 0x7F,
        0x1A => 0x1B,
        0x1B => 0x1D,
        0x1C => 0x0A,
        0x2B => 0x1C,
        0x39 => 0x20,
        0x3B..=0x44 => return Some((k + 0x23) << 8),
        _ => return None,
    };
    Some(k << 8 | ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(kb: &mut BiosKeyboard, codes: &[u8]) {
        for &c in codes {
            kb.scancode(c);
        }
    }

    #[test]
    fn plain_and_shifted_keys() {
        let mut kb = BiosKeyboard::new();
        press(&mut kb, &[0x1E, 0x9E, 0x2A, 0x1E, 0x9E, 0x02, 0xAA, 0x02, 0x1C, 0x01, 0x39, 0x0E]);
        let got: Vec<u16> = std::iter::from_fn(|| kb.pop()).collect();
        assert_eq!(got, [0x1E61, 0x1E41, 0x0221, 0x0231, 0x1C0D, 0x011B, 0x3920, 0x0E08]);
        assert_eq!(kb.pointers(), [0x2E, 0x2E]);
    }

    #[test]
    fn arrows_from_keypad_and_gray_keys() {
        let mut kb = BiosKeyboard::new();
        // 數字鍵盤的上、灰色左（含假 Shift）、灰色 Enter；NumLock 後數字鍵盤 8 是 '8'，灰色上仍是游標。
        press(&mut kb, &[0x48, 0xC8, 0xE0, 0x2A, 0xE0, 0x4B, 0xE0, 0xCB, 0xE0, 0xAA, 0xE0, 0x1C, 0x45, 0x48, 0xE0, 0x48]);
        let got: Vec<u16> = std::iter::from_fn(|| kb.pop()).collect();
        assert_eq!(got, [0x4800, 0x4B00, 0x1C0D, 0x4838, 0x4800]);
    }

    #[test]
    fn caps_ctrl_alt_and_function_keys() {
        let mut kb = BiosKeyboard::new();
        press(&mut kb, &[0x3A, 0xBA, 0x10, 0x2A, 0x10, 0xAA, 0x1D, 0x2E, 0x9D, 0x38, 0x1E, 0x02, 0xB8, 0x3B, 0x36, 0x44]);
        let got: Vec<u16> = std::iter::from_fn(|| kb.pop()).collect();
        assert_eq!(got, [0x1051, 0x1071, 0x2E03, 0x1E00, 0x7800, 0x3B00, 0x5D00]);
    }

    #[test]
    fn ring_buffer_holds_fifteen_keys() {
        let mut kb = BiosKeyboard::new();
        for _ in 0..20 {
            press(&mut kb, &[0x39]);
        }
        let n = std::iter::from_fn(|| kb.pop()).count();
        assert_eq!(n, 15);
        assert!(kb.is_empty());
        // 頭尾繞回後仍在 1Eh–3Ch 之間。
        let [h, t] = kb.pointers();
        assert!((START..END).contains(&h) && h == t && h % 2 == 0);
    }
}
