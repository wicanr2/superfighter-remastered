//! Rust 版與 dosgolem trace 的 lockstep：每個同步點的比較域雜湊相同，讀取、按鍵與滑鼠事件逐筆對上。
//! 需要原版（SF_ORIG）與 $SF_WORK/oracle/<名稱>/trace.txt；缺一就略過該測試。
//! 錄製命令見 rust-remake/README.md。

use std::path::{Path, PathBuf};

use sf_machine::domain::Domain;
use sf_machine::Halt;
use sf_trace::{replay, Rec, Trace};

/// 重播一份 trace，要求停在 trace 結尾且全部同步點與按鍵都已交付。
fn lockstep(name: &str) {
    let (Ok(orig), Ok(work)) = (std::env::var("SF_ORIG"), std::env::var("SF_WORK")) else {
        eprintln!("略過：缺 SF_ORIG 或 SF_WORK");
        return;
    };
    let path = Path::new(&work).join("oracle").join(name).join("trace.txt");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("略過：缺 {}", path.display());
        return;
    };
    let trace = Trace::parse(&text, Domain::standard().include.len()).expect("trace 格式");
    let syncs = trace.records.iter().filter(|r| matches!(r, Rec::Sync { .. })).count() as u32;
    let keys = trace.records.iter().filter(|r| matches!(r, Rec::Key { .. })).count() as u32;
    let mouse = trace.records.iter().filter(|r| matches!(r, Rec::Mouse { .. })).count() as u32;
    let scratch = std::env::temp_dir().join(format!("sf-lockstep-{name}"));
    // 寫入層必須從空的開始（排行榜會寫回 FIGHT.CFG）；這個目錄只屬於本測試。
    let _ = std::fs::remove_dir_all(&scratch);
    let r = replay(&PathBuf::from(orig), &scratch, trace, None).expect("載入");
    assert_eq!(r.halt, Halt::TraceEnd, "停在 {:?}，已相符 {} 個同步點", r.halt, r.syncs_matched);
    assert_eq!(r.syncs_matched, syncs);
    assert_eq!(r.keys_delivered, keys);
    assert_eq!(r.mouse_delivered, mouse);
    // 繪製事件的重組在每次同步、讀取與送顯示時核對；不符時上面的 halt 就是 Mismatch。
    eprintln!(
        "{name}：繪製事件 {}、送顯示 {}、顯示核對 {} 次、共 {} 點",
        r.draw_events, r.presents, r.screens, r.pixels_checked
    );
}

/// 開機到標題選單入口。
#[test]
fn boot_reaches_title() {
    lockstep("trace-boot-v2");
}

/// 標題選單無輸入 161 輪後逾時，分派到 ds:18h = 4 的入口。
#[test]
fn title_idles_into_demo() {
    lockstep("trace-title-idle-v1");
}

/// 標題選單以 BIOS 鍵盤右、右、空白、左、Enter，分派到 ds:18h = 1 的入口。
#[test]
fn title_keys_select_versus() {
    lockstep("trace-title-keys-v2");
}

/// 雙打選角：P1 經越界的第 8–10 格繞回選 1 號，P2 選 7 號，到對戰迴圈入口。
#[test]
fn select_versus() {
    lockstep("trace-select-versus-v1");
}

/// 單打選角：P1 選 1 號，P2 由電腦（1102Dh）代選，到對戰迴圈入口。
#[test]
fn select_single_cpu_opponent() {
    lockstep("trace-select-single-v1");
}

/// 雙打選角密技：Shift＋SUPER FIGHT 之後按 1、3 直接選 8、10 號。
#[test]
fn select_cheat_bosses() {
    lockstep("trace-select-cheat-v1");
}

/// 標題與單打選角都以滑鼠移到框外與各框改選（INT 33h 回呼 104D1h 重畫游標），按左鍵選定，
/// 到對戰迴圈入口。
#[test]
fn title_select_mouse() {
    lockstep("trace-title-select-mouse-v1");
}

/// 標題閒置進展示，電腦代為選角（10F9Dh），到對戰迴圈入口。
#[test]
fn select_demo() {
    lockstep("trace-select-demo-v1");
}

/// 雙打對戰：選角同 select_versus，兩人以 tools/gen_battle_input.py 的按鍵打兩回合，
/// 經收場、勝負字樣到整場結束還原顯示（114B5h）。
#[test]
fn battle_versus() {
    lockstep("trace-battle-versus-v1");
}

/// 單打對戰：選角同 select_single_cpu_opponent，P2 由電腦（11AD2h）控制，打兩回合到整場結束。
#[test]
fn battle_single_cpu() {
    lockstep("trace-battle-single-v1");
}

/// 單打對戰：P1 按住右連打拳，贏下一回合，走到計分畫面（13A40h）；共三回合。
#[test]
fn battle_single_round_win_tally() {
    lockstep("trace-battle-single-rush-v1");
}

/// 展示對戰：標題閒置進展示，兩邊都由電腦（11988h、11AD2h）控制；第一回合結束即結束整場。
#[test]
fn battle_demo() {
    lockstep("trace-battle-demo-v1");
}

/// 雙打結果：P1 按住右連打拳、P2 不按鍵打完整場，結果報紙（160AAh）不按鍵等滿 360 tick，
/// 回到標題選單。
#[test]
fn result_versus_to_title() {
    lockstep("trace-result-versus-v1");
}

/// 單打落敗：對戰同 battle_single_cpu，結果報紙按 Enter，接關選單選再戰，回到選角，
/// 選定後進第二場對戰入口（15D16h）。
#[test]
fn result_single_continue() {
    lockstep("trace-result-single-continue-v1");
}

/// 單打放棄：接關選單切到放棄，總分扣到未進榜，排行榜（17538h）按 Enter 略過等待，回到標題。
#[test]
fn result_single_giveup_table() {
    lockstep("trace-result-single-giveup-v1");
}

/// 單打放棄並進榜：對戰同 battle_single_round_win_tally，放棄後打出祝賀文字、輸入名字
/// （含倒退），寫回 FIGHT.CFG，排行榜按 Enter 略過等待，回到標題。
#[test]
fn result_single_name_entry() {
    lockstep("trace-result-single-name-v1");
}

/// 單打難度 0 通關：P1 按鍵由 sf-explore 逐回合產生，贏下全部對手後播結局（製作群與結尾圖），
/// 進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn clear_easy() {
    lockstep("trace-clear-easy-v1");
}

/// 單打難度 2 通關：設定畫面選難度 2，P1 為 1 號，按鍵由 sf-explore 逐回合產生，贏下十一名
/// 對手（含三名魔王）。結局依序為 1 號的角色結局、city3、製作群、over、six，接著進榜輸入
/// 名字，排行榜按 Enter 回到標題。
#[test]
fn clear_hard() {
    lockstep("trace-clear-hard-v1");
}

/// 單打難度 1 通關：P1 為 0 號，按鍵由 sf-explore 逐回合產生（`workplace/rust-remake/clear-runs/queue.sh`）。
/// 結局依序為 0 號的角色結局、製作群、over、more3，接著進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn clear_d1c0() {
    lockstep("trace-clear-d1c0-v1");
}

/// 單打難度 1 通關：P1 為 5 號，按鍵由 sf-explore 逐回合產生，未用通關輔助。電腦依序選 0、7、8、5、6、
/// 9、10、1、2、3、4。結局依序為 5 號的角色結局、製作群、over、more3，接著進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn clear_d1c5() {
    lockstep("trace-clear-d1c5-v1");
}

/// 單打難度 1 通關，P1 為 2 號，以通關輔助錄製（規格 055：P1 鎖血、P2 一擊倒地，不算正常玩家路徑）。
/// trace 的 `meta assist` 讓重播套同一份規則。電腦依序選 6、5、7、2、4、8、9、3、10、1、0；結局依序為
/// 2 號的角色結局、製作群、over、more3，接著進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn assist_d1c2() {
    lockstep("trace-assist-d1c2-v1");
}

/// 同上，P1 為 3 號。電腦依序選 5、7、4、3、6、8、9、2、10、0、1；結局依序為 3 號的角色結局、製作群、
/// over、more3，接著進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn assist_d1c3() {
    lockstep("trace-assist-d1c3-v1");
}

/// 同上，P1 為 4 號。電腦依序選 4、7、3、5、8、9、10、6、0、2、1；結局依序為 4 號的角色結局（等鍵迴圈沒有
/// 自己的同步點，第一次讀緩衝 16D8Ch 之前經 1A2A1h 4302 次）、製作群、over、more3，接著進榜輸入名字，
/// 排行榜按 Enter 回到標題。
#[test]
fn assist_d1c4() {
    lockstep("trace-assist-d1c4-v1");
}

/// 同上，P1 為 6 號。電腦依序選 0、3、5、7、8、6、4、2、9、10、1；結局依序為 6 號的角色結局（等鍵迴圈
/// 沒有自己的同步點，第一次讀緩衝 17091h 之前經 1A2A1h 4281 次）、製作群、over、more3，接著進榜輸入名字，
/// 排行榜按 Enter 回到標題。
#[test]
fn assist_d1c6() {
    lockstep("trace-assist-d1c6-v1");
}

/// 同上，P1 為 7 號。電腦依序選 6、3、7、8、9、10、0、5、1、2、4；結局依序為 7 號的角色結局（等鍵點 171C0h）、
/// 製作群、over、more3，接著進榜輸入名字，排行榜按 Enter 回到標題。
#[test]
fn assist_d1c7() {
    lockstep("trace-assist-d1c7-v1");
}

/// 單打難度 1、P1 為 2 號：電腦提早選了 10 號，名單用完後一直重打 10 號，總分超過 655359 時
/// 計分畫面在 13C17h 除法溢位，DOS 印出 Divide overflow 並結束程式（規格 054）。
/// 錄製用補丁版 dosgolem；重播以 Rust 的結束訊息對 trace `END` 的主控台結尾。
#[test]
fn divide_overflow_d1c2() {
    lockstep("trace-clear-d1c2-overflow-v1");
}

/// 標題選單第 2 項操作設定：兩次搖桿校準以 Esc 放棄、兩種擠位、三種難度、方向鍵循環，
/// 在離開框按 Enter；再進一次以 Esc 離開；最後選第 3 項離開程式。
#[test]
fn title_config_quit() {
    lockstep("trace-title-config-quit-v1");
}

/// 對戰暫停：雙打第 100 格按 Esc，15DF0h 迴圈跑 4 輪（中間按放 P1 拳），再按 Esc 解除。
#[test]
fn battle_pause() {
    lockstep("trace-battle-pause-v1");
}

/// 展示中止：展示對戰第 100 格按空白鍵，該格結束後整場結束，回到標題選單。
#[test]
fn battle_demo_abort() {
    lockstep("trace-battle-demo-abort-v1");
}

/// 平手：雙打兩邊都不按鍵，時間到時血量相同，寫平手字樣後進第 2 回合。
#[test]
fn battle_draw() {
    lockstep("trace-battle-draw-v1");
}
