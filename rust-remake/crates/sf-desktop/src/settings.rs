//! 前端設定（規格 053 A、B）：兩名玩家的鍵盤綁定與各角色四格快捷，存成 `settings.json`。
//!
//! 格式與規則照 Go 版 v.1.0.3 的 `internal/controls`（規格 035、002）：版本 1；`players`
//! 兩名玩家各一張「角色 → 四格招式編號」表，0 表示空格；`keyboard` 兩名玩家各 14 欄鍵名，
//! 空字串表示未綁定。兩版寫出的檔案格式相同，可以互相讀取。
//!
//! 壞檔不覆寫：讀取失敗時回傳預設值與錯誤，呼叫端把本次變更留在記憶體（Go 版相同）。

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;

use crate::keyboard::Scan;
use crate::keymap;

/// 一名角色：設定用的代號、中文名與招式名（招式編號從 1 起）。
pub struct Character {
    pub id: &'static str,
    pub name: &'static str,
    pub moves: &'static [&'static str],
}

/// 依原版角色編號（ds:12ACh 的值）排列的十一名角色。
pub const CATALOG: [Character; 11] = [
    Character { id: "jaan", name: "斬", moves: &["天雷斬", "旋風腿", "鐵頭功", "過肩摔"] },
    Character { id: "sarkov", name: "薩爾可夫", moves: &["碎頭捶", "空抓", "折腰摔", "迴旋拋"] },
    Character { id: "bullet", name: "子彈", moves: &["蜻蜓點水", "連環踢", "滾踢", "碎頭摔"] },
    Character { id: "phoenix", name: "鳳凰", moves: &["火鳳凰", "迴旋腳刀", "倒掛金鉤", "蠍子尾", "反身摔"] },
    Character { id: "frank", name: "法蘭克", moves: &["氣動拳", "旋風拳", "翔龍拳", "空旋摔"] },
    Character { id: "onimaru", name: "鬼丸", moves: &["旋風忍術", "龜忍術", "空摔", "鬼啃頭"] },
    Character { id: "lan", name: "嵐", moves: &["劈掛掌", "龍捲風", "雙截踢", "大佛腳", "大車輪"] },
    Character { id: "kim", name: "金太極", moves: &["太極刀光", "太極波", "疾刺", "八卦掌", "空拋"] },
    Character { id: "spider", name: "蜘蛛女", moves: &["鞭擊", "後空摔"] },
    Character { id: "clown", name: "小丑", moves: &["蝦蟆功", "人肉戰車", "金剛陀螺", "辮子鞭", "辮子功"] },
    Character { id: "joe", name: "印第安喬", moves: &["強力迫擊波", "旋轉衝擊", "無影腳", "擒拿摔"] },
];

/// 手把的四個快捷鍵。
pub const SLOTS: [&str; 4] = ["R1", "R2", "L1", "L2"];

/// 鍵盤的 14 欄：八方向、拳、腳、四格快捷。
pub const KEYBOARD_ACTIONS: [&str; 14] =
    ["左上", "上", "右上", "左", "右", "左下", "下", "右下", "拳", "腳", "快捷 1", "快捷 2", "快捷 3", "快捷 4"];

/// 前十欄在原版的掃描碼（規格 004 已證實：鍵表 ds:3F16h、3F1Eh 與拳、腳）。
pub const KEYBOARD_SCANS: [[u8; 10]; 2] = [
    [0x10, 0x11, 0x12, 0x1E, 0x20, 0x2C, 0x2D, 0x2E, 0x0F, 0x2A],
    [0x47, 0x48, 0x49, 0x4B, 0x4D, 0x4F, 0x50, 0x51, 0x1C, 0x36],
];

/// 可以綁定的鍵名與實體鍵。Esc、F9–F12 留給前端；其他未列的鍵不接受。
const KEY_NAMES: &[(&str, KeyCode)] = {
    use KeyCode::*;
    &[
        ("Tab", Tab),
        ("Enter", Enter),
        ("NumpadEnter", NumpadEnter),
        ("Space", Space),
        ("ShiftLeft", ShiftLeft),
        ("ShiftRight", ShiftRight),
        ("ControlLeft", ControlLeft),
        ("ControlRight", ControlRight),
        ("ArrowLeft", ArrowLeft),
        ("ArrowRight", ArrowRight),
        ("ArrowUp", ArrowUp),
        ("ArrowDown", ArrowDown),
        ("Home", Home),
        ("End", End),
        ("PageUp", PageUp),
        ("PageDown", PageDown),
        ("Insert", Insert),
        ("Minus", Minus),
        ("Equal", Equal),
        ("BracketLeft", BracketLeft),
        ("BracketRight", BracketRight),
        ("Backslash", Backslash),
        ("Semicolon", Semicolon),
        ("Quote", Quote),
        ("Comma", Comma),
        ("Period", Period),
        ("Slash", Slash),
        ("Backquote", Backquote),
        ("NumpadAdd", NumpadAdd),
        ("NumpadSubtract", NumpadSubtract),
        ("NumpadMultiply", NumpadMultiply),
        ("NumpadDivide", NumpadDivide),
        ("NumpadDecimal", NumpadDecimal),
        ("A", KeyA),
        ("B", KeyB),
        ("C", KeyC),
        ("D", KeyD),
        ("E", KeyE),
        ("F", KeyF),
        ("G", KeyG),
        ("H", KeyH),
        ("I", KeyI),
        ("J", KeyJ),
        ("K", KeyK),
        ("L", KeyL),
        ("M", KeyM),
        ("N", KeyN),
        ("O", KeyO),
        ("P", KeyP),
        ("Q", KeyQ),
        ("R", KeyR),
        ("S", KeyS),
        ("T", KeyT),
        ("U", KeyU),
        ("V", KeyV),
        ("W", KeyW),
        ("X", KeyX),
        ("Y", KeyY),
        ("Z", KeyZ),
        ("Digit0", Digit0),
        ("Digit1", Digit1),
        ("Digit2", Digit2),
        ("Digit3", Digit3),
        ("Digit4", Digit4),
        ("Digit5", Digit5),
        ("Digit6", Digit6),
        ("Digit7", Digit7),
        ("Digit8", Digit8),
        ("Digit9", Digit9),
        ("Numpad0", Numpad0),
        ("Numpad1", Numpad1),
        ("Numpad2", Numpad2),
        ("Numpad3", Numpad3),
        ("Numpad4", Numpad4),
        ("Numpad5", Numpad5),
        ("Numpad6", Numpad6),
        ("Numpad7", Numpad7),
        ("Numpad8", Numpad8),
        ("Numpad9", Numpad9),
        ("F1", F1),
        ("F2", F2),
        ("F3", F3),
        ("F4", F4),
        ("F5", F5),
        ("F6", F6),
        ("F7", F7),
        ("F8", F8),
    ]
};

pub fn keyboard_defaults() -> Vec<Vec<String>> {
    let rows: [[&str; 14]; 2] = [
        ["Q", "W", "E", "A", "D", "Z", "X", "C", "Tab", "ShiftLeft", "Digit1", "Digit2", "Digit3", "Digit4"],
        [
            "Numpad7", "Numpad8", "Numpad9", "Numpad4", "Numpad6", "Numpad1", "Numpad2", "Numpad3", "Enter", "ShiftRight",
            "Digit7", "Digit8", "Digit9", "Digit0",
        ],
    ];
    rows.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect()
}

/// 鍵名對應的實體鍵。不在可綁定清單的鍵名回傳 `None`。
pub fn key_code(name: &str) -> Option<KeyCode> {
    KEY_NAMES.iter().find(|(n, _)| *n == name).map(|&(_, k)| k)
}

/// 實體鍵對應的鍵名（重綁時用）。不能綁定的鍵回傳 `None`。
pub fn key_name(code: KeyCode) -> Option<&'static str> {
    KEY_NAMES.iter().find(|(_, k)| *k == code).map(|&(n, _)| n)
}

/// 實體鍵（掃描碼）對應的鍵名，重綁時用。不能綁定的鍵（Esc、F9–F12、Delete 等）回傳 `None`。
pub fn scan_name(scan: Scan) -> Option<&'static str> {
    KEY_NAMES.iter().find(|&&(_, k)| keymap::scan(k) == Some(scan)).map(|&(n, _)| n)
}

/// 綁定一個鍵名時實際生效的鍵：Enter 同時包含數字鍵盤的 Enter（原版 P2 的拳兩者都是 1Ch）。
pub fn key_aliases(name: &str) -> &[&str] {
    match name {
        "" => &[],
        "Enter" => &["Enter", "NumpadEnter"],
        _ => KEY_NAMES.iter().find(|(n, _)| *n == name).map(|(n, _)| std::slice::from_ref(n)).unwrap_or(&[]),
    }
}

/// 鍵名生效的實體鍵（掃描碼第 1 組，含 E0h 前綴）。
pub fn key_scans(name: &str) -> Vec<Scan> {
    key_aliases(name).iter().filter_map(|n| key_code(n).and_then(keymap::scan)).collect()
}

pub fn key_label(name: &str) -> String {
    match name {
        "" => "未綁定".into(),
        "Enter" => "Enter／NumEnter".into(),
        "ShiftLeft" => "左 Shift".into(),
        "ShiftRight" => "右 Shift".into(),
        _ => name.strip_prefix("Digit").filter(|d| d.len() == 1).unwrap_or(name).into(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub version: i64,
    pub players: [BTreeMap<String, [i64; 4]>; 2],
    pub keyboard: Vec<Vec<String>>,
}

/// 讀檔用：鍵盤欄位可以沒有（早於規格 035 的檔案），玩家表可以是 null（之後驗證不過）。
#[derive(Deserialize)]
struct Stored {
    version: i64,
    players: [Option<BTreeMap<String, [i64; 4]>>; 2],
    keyboard: Option<Vec<Vec<String>>>,
}

impl Default for Settings {
    fn default() -> Self {
        let table = || {
            CATALOG
                .iter()
                .map(|c| {
                    let mut slots = [0; 4];
                    for (i, s) in slots.iter_mut().enumerate() {
                        if i < c.moves.len() {
                            *s = i as i64 + 1;
                        }
                    }
                    (c.id.to_string(), slots)
                })
                .collect()
        };
        Settings { version: 1, players: [table(), table()], keyboard: keyboard_defaults() }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("設定版本不支援：{}", self.version));
        }
        validate_keyboard(&self.keyboard)?;
        for p in &self.players {
            for c in &CATALOG {
                let slots = p.get(c.id).ok_or_else(|| format!("缺少角色設定：{}", c.id))?;
                if slots.iter().any(|&m| m < 0 || m > c.moves.len() as i64) {
                    return Err(format!("角色招式超出範圍：{}", c.id));
                }
            }
        }
        Ok(())
    }

    /// 讀取。檔案不存在時回傳預設值；讀不了或驗證不過時回傳預設值與錯誤，檔案不動。
    pub fn load(path: &Path) -> (Settings, Option<String>) {
        let defaults = Settings::default();
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (defaults, None),
            Err(e) => return (defaults, Some(e.to_string())),
        };
        let stored: Stored = match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(e) => return (defaults, Some(e.to_string())),
        };
        let mut players = [BTreeMap::new(), BTreeMap::new()];
        for (p, table) in stored.players.into_iter().enumerate() {
            let Some(mut table) = table else {
                return (defaults, Some(format!("缺少第 {} 人的角色設定", p + 1)));
            };
            // 版本 1 的舊八人設定只補三名新角色；不補壞掉的既有角色。
            for c in &CATALOG[8..] {
                if !table.contains_key(c.id) {
                    table.insert(c.id.to_string(), defaults.players[p][c.id]);
                }
            }
            players[p] = table;
        }
        let s = Settings {
            version: stored.version,
            players,
            keyboard: stored.keyboard.unwrap_or_else(keyboard_defaults),
        };
        match s.validate() {
            Ok(()) => (s, None),
            Err(e) => (defaults, Some(e)),
        }
    }

    /// 驗證後原子寫入：同目錄暫存檔寫完、同步後改名。
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let dir = path.parent().ok_or("設定路徑沒有目錄")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        text.push('\n');
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let tmp = dir.join(format!(".settings-{}-{stamp}.json", std::process::id()));
        let result = (|| {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map_err(|e| e.to_string())
    }

    /// 重綁一欄。衝突或不能用的鍵不覆寫，回傳原因。
    pub fn bind_key(&mut self, player: usize, action: usize, key: &str) -> Result<(), String> {
        if player >= 2 || action >= KEYBOARD_ACTIONS.len() {
            return Err("鍵盤欄位錯誤".into());
        }
        self.validate()?;
        let old = std::mem::replace(&mut self.keyboard[player][action], key.to_string());
        if let Err(e) = self.validate() {
            self.keyboard[player][action] = old;
            return Err(e);
        }
        Ok(())
    }

    /// 某名玩家某角色的第 `slot` 格招式編號（0 為空）。角色編號超出範圍時為 0。
    pub fn quick_move(&self, player: usize, fighter: usize, slot: usize) -> i64 {
        CATALOG.get(fighter).and_then(|c| self.players[player].get(c.id)).map_or(0, |s| s[slot])
    }
}

fn validate_keyboard(rows: &[Vec<String>]) -> Result<(), String> {
    if rows.len() != 2 {
        return Err("鍵盤設定必須有兩名玩家".into());
    }
    let mut used: BTreeMap<&str, String> = BTreeMap::new();
    for (p, row) in rows.iter().enumerate() {
        if row.len() != KEYBOARD_ACTIONS.len() {
            return Err(format!("第 {} 人鍵盤欄位數錯誤", p + 1));
        }
        for (action, name) in row.iter().enumerate() {
            if !name.is_empty() && key_code(name).is_none() {
                return Err(format!("不支援或保留的按鍵：{name}"));
            }
            for &key in key_aliases(name) {
                if let Some(owner) = used.get(key) {
                    return Err(format!("{} 已綁定{owner}", key_label(key)));
                }
                used.insert(key, format!("第 {} 人{}", p + 1, KEYBOARD_ACTIONS[action]));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("sf-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("settings.json")
    }

    #[test]
    fn every_name_is_a_distinct_key() {
        let mut seen = Vec::new();
        for (name, _) in KEY_NAMES {
            let s = key_scans(name);
            assert!(!s.is_empty(), "{name} 沒有掃描碼");
            if *name != "Enter" {
                assert_eq!(s.len(), 1);
                assert!(!seen.contains(&s[0]), "{name} 重複");
                assert_eq!(scan_name(s[0]), Some(*name));
                seen.push(s[0]);
            }
        }
        // 預設綁定的前十欄就是原版的掃描碼。
        for p in 0..2 {
            for a in 0..10 {
                assert_eq!(key_scans(&keyboard_defaults()[p][a])[0], Scan::new(KEYBOARD_SCANS[p][a]));
            }
        }
    }

    #[test]
    fn legacy_file_keeps_moves_and_is_not_rewritten() {
        let path = temp("legacy");
        let mut s = Settings::default();
        s.players[0].insert("phoenix".into(), [5, 0, 2, 1]);
        s.players[0].insert("jaan".into(), [4, 0, 2, 1]);
        for p in 0..2 {
            for id in ["spider", "clown", "joe"] {
                s.players[p].remove(id);
            }
        }
        let text = format!(r#"{{"version":1,"players":{}}}"#, serde_json::to_string(&s.players).unwrap());
        std::fs::write(&path, &text).unwrap();
        let (mut loaded, err) = Settings::load(&path);
        assert_eq!(err, None);
        assert_eq!(loaded.keyboard, keyboard_defaults());
        assert_eq!(loaded.players[0]["phoenix"], [5, 0, 2, 1]);
        assert_eq!(loaded.players[0]["jaan"], [4, 0, 2, 1]);
        assert_eq!(loaded.players[0]["spider"], [1, 2, 0, 0]);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

        loaded.bind_key(0, 4, "L").unwrap();
        loaded.bind_key(0, 10, "F5").unwrap();
        loaded.players[1].insert("clown".into(), [5, 0, 3, 1]);
        loaded.save(&path).unwrap();
        let (restored, err) = Settings::load(&path);
        assert_eq!(err, None);
        assert_eq!(restored, loaded);
    }

    #[test]
    fn bad_files_are_reported_and_kept() {
        let path = temp("bad");
        let mut s = Settings::default();
        s.players[0].remove("jaan");
        let missing = serde_json::to_string(&s).unwrap();
        for text in [missing.as_str(), r#"{"version":99,"players":[{},{}]}"#, "{", r#"{"version":1,"players":[null,{}]}"#] {
            std::fs::write(&path, text).unwrap();
            let (loaded, err) = Settings::load(&path);
            assert!(err.is_some(), "{text}");
            assert_eq!(loaded, Settings::default());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        let mut s = Settings::default();
        s.players[0].insert("jaan".into(), [5, 0, 0, 0]);
        assert!(s.save(&path).is_err());
    }

    #[test]
    fn conflicts_and_reserved_keys_are_rejected() {
        let mut s = Settings::default();
        for key in ["Q", "NumpadEnter", "Escape", "F9", "F10", "F11", "F12", "nonsense"] {
            assert!(s.bind_key(0, 10, key).is_err(), "{key}");
            assert_eq!(s.keyboard[0][10], "Digit1");
        }
        s.bind_key(0, 10, "").unwrap();
        s.bind_key(1, 10, "Digit1").unwrap();
        s.keyboard[0].truncate(13);
        assert!(s.validate().is_err());
    }

    #[test]
    fn output_matches_go_layout() {
        // Go 的 json.MarshalIndent(s, "", "  ") 加換行：鍵依字母排序，陣列每項一行。
        let text = serde_json::to_string_pretty(&Settings::default()).unwrap();
        assert!(text.starts_with("{\n  \"version\": 1,\n  \"players\": [\n    {\n      \"bullet\": [\n        1,\n"));
        assert!(text.ends_with("      \"Digit0\"\n    ]\n  ]\n}"));
    }
}
