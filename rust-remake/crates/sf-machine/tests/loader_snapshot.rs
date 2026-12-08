//! 載入結果與 dosgolem 開機探針在 SF.EXE 進入點（01B9:0793）的記憶體快照比對。
//! 需要玩家自備原版（SF_ORIG）與本機探針輸出（$SF_WORK/oracle/boot-v1）；缺一就略過。

use std::path::{Path, PathBuf};

use sf_machine::{linear, Machine, LOAD_SEG, PSP};

fn inputs() -> Option<(PathBuf, Vec<u8>)> {
    let orig = PathBuf::from(std::env::var("SF_ORIG").ok()?);
    let snap = Path::new(&std::env::var("SF_WORK").ok()?).join("oracle/boot-v1/start_10793.mem");
    let mem = std::fs::read(snap).ok()?;
    Some((orig, mem))
}

#[test]
fn image_matches_oracle_at_entry() {
    let Some((orig, snap)) = inputs() else {
        eprintln!("略過：缺 SF_ORIG 或開機探針快照");
        return;
    };
    let scratch = std::env::temp_dir().join("sf-loader-test");
    let m = Machine::new(&orig, &scratch).expect("載入 SF.EXE");
    let start = linear(LOAD_SEG, 0) as usize;
    let len = m.image.image.len();
    let ours = m.mem.slice(start as u32, len);
    let theirs = &snap[start..start + len];
    let diffs: Vec<usize> = (0..len).filter(|&i| ours[i] != theirs[i]).collect();
    if let Some(&first) = diffs.first() {
        panic!(
            "映像有 {} byte 不同，第一個在線性 {:05X}：ours {:02X} oracle {:02X}",
            diffs.len(),
            start + first,
            ours[first],
            theirs[first]
        );
    }
    // 映像之後到程式區塊結尾（SETBLOCK 之前）是未初始化區；記錄其內容供平台模型參考。
    let psp = linear(PSP, 0) as usize;
    eprintln!("PSP 前 0x80 byte：{:02X?}", &snap[psp..psp + 0x80]);
    eprintln!("映像 {len} byte 與 oracle 一致");
}
