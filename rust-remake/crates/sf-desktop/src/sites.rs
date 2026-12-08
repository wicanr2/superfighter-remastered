//! 同步點在桌面版要等什麼。依 `re/sites.json` 各點的 `what`（與 Go 錄製器共用的清單）。

use std::collections::HashMap;

const SITES_JSON: &str = include_str!("../../../re/sites.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// 檢查點：原版在此不等硬體。
    None,
    /// 等垂直回掃開始（已在回掃中就不等）。
    Retrace,
    /// 等 BIOS tick 改變。
    Tick,
    /// 對戰每格結尾（10064h）：等 BIOS tick 低位字組不等於 ds:22h。
    FrameTick,
    /// 原版在此忙碌輪詢、不等硬體。桌面版讓出一小段時間，避免佔滿處理器。
    Spin,
    /// 回合開場一格（15CFDh）與收場一格（136AFh）：原版不等硬體，速度取決於處理器。桌面版
    /// 每格等到下一次回掃開始（一定前進），每格顯示一次。dosgolem 的開場每格 13.6–18.0 萬道
    /// 指令、收場每格 13.3–16.4 萬道，依它的計時（每 636,085 道指令一個 tick）是 11.5–15.6 ms，
    /// 與一次回掃的 14.3 ms 相近（`tools/loop_steps.py`）。
    Frame,
}

fn classify(what: &str) -> Wait {
    match what {
        "wait_retrace" => Wait::Retrace,
        "wait_tick" => Wait::Tick,
        "frame_wait" => Wait::FrameTick,
        "joystick_wait" | "pause_wait" | "ending_wait" | "name_entry" | "table_wait" => Wait::Spin,
        // 136AFh 在 sites.json 沒有語意名（與錄製器共用，不改名）。
        "round_intro_step" | "sub_136AF" => Wait::Frame,
        _ => Wait::None,
    }
}

/// 從 sites.json 的 `sync` 陣列取出 `site` 與 `what`。檔案由專案維護，格式固定為每個物件
/// 先 `site` 後 `what`。
pub fn table() -> HashMap<u32, Wait> {
    let sync = &SITES_JSON[SITES_JSON.find("\"sync\"").expect("sites.json 缺 sync")..];
    let sync = &sync[..sync.find("\"reads\"").unwrap_or(sync.len())];
    let mut out = HashMap::new();
    let mut rest = sync;
    while let Some(i) = rest.find("\"site\": \"") {
        rest = &rest[i + 9..];
        let site = u32::from_str_radix(&rest[..rest.find('"').unwrap()], 16).expect("site 不是十六進位");
        let j = rest.find("\"what\": \"").expect("site 之後缺 what");
        rest = &rest[j + 9..];
        let what = &rest[..rest.find('"').unwrap()];
        out.insert(site, classify(what));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_sites() {
        let t = table();
        assert_eq!(t.len(), 84);
        assert_eq!(t[&0x102D5], Wait::Retrace);
        assert_eq!(t[&0x1A2A1], Wait::Tick);
        assert_eq!(t[&0x1006D], Wait::FrameTick);
        assert_eq!(t[&0x15D9F], Wait::None);
        assert_eq!(t[&0x15DF0], Wait::Spin);
        assert_eq!(t[&0x17228], Wait::Spin);
        assert_eq!(t[&0x15CFD], Wait::Frame);
        assert_eq!(t[&0x136AF], Wait::Frame);
        assert_eq!(t.values().filter(|&&w| w == Wait::Retrace).count(), 12);
        assert_eq!(t.values().filter(|&&w| w == Wait::Tick).count(), 4);
    }
}
