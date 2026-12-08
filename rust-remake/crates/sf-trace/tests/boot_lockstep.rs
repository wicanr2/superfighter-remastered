//! 開機到標題選單的 lockstep：Rust 版每個同步點的比較域雜湊與 dosgolem trace 相同。
//! 需要原版（SF_ORIG）與 $SF_WORK/oracle/trace-boot-v2/trace.txt；缺一就略過。

use std::path::{Path, PathBuf};

use sf_machine::domain::Domain;
use sf_machine::Halt;
use sf_trace::{replay, Trace};

#[test]
fn boot_reaches_title_in_lockstep() {
    let (Ok(orig), Ok(work)) = (std::env::var("SF_ORIG"), std::env::var("SF_WORK")) else {
        eprintln!("略過：缺 SF_ORIG 或 SF_WORK");
        return;
    };
    let path = Path::new(&work).join("oracle/trace-boot-v2/trace.txt");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("略過：缺 {}", path.display());
        return;
    };
    let trace = Trace::parse(&text, Domain::standard().include.len()).expect("trace 格式");
    let syncs = trace.records.iter().filter(|r| matches!(r, sf_trace::Rec::Sync { .. })).count() as u32;
    let r = replay(&PathBuf::from(orig), &std::env::temp_dir().join("sf-boot-lockstep"), trace, None).expect("載入");
    assert_eq!(r.halt, Halt::TraceEnd, "停在 {:?}，已相符 {} 個同步點", r.halt, r.syncs_matched);
    assert_eq!(r.syncs_matched, syncs);
}
