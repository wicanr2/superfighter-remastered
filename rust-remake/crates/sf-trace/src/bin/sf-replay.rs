//! 以 dosgolem trace 重播 Rust 版並報告第一個不符處。
//! 用法：sf-replay <原版目錄> <trace.txt> [--dump-at 序號 輸出目錄]

use std::path::PathBuf;
use std::process::ExitCode;

use sf_machine::domain::Domain;
use sf_machine::Halt;
use sf_trace::{replay, Trace};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法：sf-replay <原版目錄> <trace.txt> [--dump-at 序號 輸出目錄]");
        return ExitCode::from(2);
    }
    let orig = PathBuf::from(&args[1]);
    let text = match std::fs::read_to_string(&args[2]) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("讀不到 trace：{e}");
            return ExitCode::from(2);
        }
    };
    let (dump_at, dump_dir) = match args.get(3).map(String::as_str) {
        Some("--dump-at") => (args.get(4).and_then(|s| s.parse().ok()), args.get(5).map(PathBuf::from)),
        _ => (None, None),
    };
    let regions = Domain::standard().include.len();
    let trace = match Trace::parse(&text, regions) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let scratch = std::env::temp_dir().join("sf-replay-write");
    match replay(&orig, &scratch, trace, dump_at) {
        Ok(r) => {
            println!(
                "同步點相符 {}、讀取 {}、按鍵 {}（BIOS {}）、滑鼠 {}、trace 記錄 {}",
                r.syncs_matched, r.reads_served, r.keys_delivered, r.bios_keys, r.mouse_delivered, r.records
            );
            println!(
                "繪製事件 {}、送顯示 {}、顯示核對 {} 次、共 {} 點",
                r.draw_events, r.presents, r.screens, r.pixels_checked
            );
            println!("停止：{:?}", r.halt);
            if let Some(dir) = dump_dir {
                let _ = std::fs::create_dir_all(&dir);
                for (name, bytes) in &r.dumped {
                    let path = dir.join(format!("rust-{}-{name}.bin", dump_at.unwrap_or(0)));
                    if let Err(e) = std::fs::write(&path, bytes) {
                        eprintln!("寫入 {}：{e}", path.display());
                    }
                }
            }
            if r.halt == Halt::TraceEnd {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
