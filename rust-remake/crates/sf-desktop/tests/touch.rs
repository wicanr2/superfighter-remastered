//! 觸控層的遊戲狀態（規格 056 A2）：排行榜輸入名字（同步點 1774Bh）時要叫出軟鍵盤，雙打的對戰中
//! 觸控按鈕不採用。只在有觸控按鈕時（`touch_ui`）通知，而且只在改變時通知。需要原版（SF_ORIG）；
//! 缺少就略過。

use std::path::PathBuf;

use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{Desktop, TouchHint};
use sf_machine::{Host, Machine, DATA_SEG};

const NAME_ENTRY: u32 = 0x1774B;
/// 排行榜輸入名字之後的淡出（gfx::fade）。
const FADE: u32 = 0x1A373;
const BATTLE: u32 = 0x15D9F;

fn machine(name: &str) -> Option<Machine> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    let save = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&save);
    std::fs::create_dir_all(&save).unwrap();
    Some(Machine::new(&orig, &save).expect("建立機器"))
}

#[test]
fn hints_follow_name_entry_and_versus_battle() {
    let Some(mut m) = machine("sf-touch-hints") else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let hint = |live, text| TouchHint { live, text };

    // 沒有觸控按鈕：不通知。
    let mut plain = Desktop::new(VirtualPlatform::new(Vec::new()), 0);
    plain.sync(NAME_ENTRY, &m).unwrap();
    assert!(plain.platform.hints.is_empty());

    let mut d = Desktop::new(VirtualPlatform::new(Vec::new()), 0);
    d.touch_ui = true;
    // 預設狀態（觸控有作用、不輸入文字）不通知。
    d.sync(FADE, &m).unwrap();
    assert!(d.platform.hints.is_empty());
    // 輸入名字：每讀一次鍵經過一次，只通知一次；離開後關軟鍵盤。
    d.sync(NAME_ENTRY, &m).unwrap();
    d.sync(NAME_ENTRY, &m).unwrap();
    d.sync(FADE, &m).unwrap();
    assert_eq!(d.platform.hints, vec![hint(true, true), hint(true, false)]);

    // 對戰：INT 9 是遊戲的處理常式。單打照常採用觸控，雙打不採用。
    m.int9 = Some(0x1524C);
    m.mem.w16(DATA_SEG, 0x18, 0);
    d.sync(BATTLE, &m).unwrap();
    assert_eq!(d.platform.hints.len(), 2);
    m.mem.w16(DATA_SEG, 0x18, 1);
    d.sync(BATTLE, &m).unwrap();
    // 展示對戰（ds:18h=4）不是玩家操作的對戰。
    m.mem.w16(DATA_SEG, 0x18, 4);
    d.sync(BATTLE, &m).unwrap();
    assert_eq!(d.platform.hints[2..], [hint(false, false), hint(true, false)]);
}
