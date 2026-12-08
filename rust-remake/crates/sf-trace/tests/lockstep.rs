//! Rust 版與 dosgolem trace 的 lockstep：每個同步點的比較域雜湊相同，讀取與按鍵逐筆對上。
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
    let scratch = std::env::temp_dir().join(format!("sf-lockstep-{name}"));
    let r = replay(&PathBuf::from(orig), &scratch, trace, None).expect("載入");
    assert_eq!(r.halt, Halt::TraceEnd, "停在 {:?}，已相符 {} 個同步點", r.halt, r.syncs_matched);
    assert_eq!(r.syncs_matched, syncs);
    assert_eq!(r.keys_delivered, keys);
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

/// 標題閒置進展示，電腦代為選角（10F9Dh），到對戰迴圈入口。
#[test]
fn select_demo() {
    lockstep("trace-select-demo-v1");
}
