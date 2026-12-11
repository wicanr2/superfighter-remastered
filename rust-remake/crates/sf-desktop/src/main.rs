#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! 《快打至尊》Rust 重寫版的桌面程式（原貌，可切換 HD）。
//!
//! 用法：`sf-desktop [--training] [--hd=HD 素材目錄] [--hd-on] [原版目錄] [存檔目錄]`，
//! `sf-desktop --version` 印出版號。
//!
//! - 原版目錄：玩家自備、含 `SF.EXE` 等原檔的目錄，只讀。省略時依序找環境變數 `SF_ORIG`、
//!   執行檔旁（macOS `.app` 另找 `Contents/Resources`）的 `original/`、存檔目錄的 `original/`。
//!   啟動前以 125 個檔案的清單核對（[`sf_desktop::original`]）；找不到或不符時在視窗中說明，不啟動遊戲。
//! - 存檔目錄：遊戲寫回的檔案（排行榜的 FIGHT.CFG）放這裡。省略時用作業系統的使用者資料目錄。
//!
//! - 存檔目錄的 `settings.json` 是兩名玩家的鍵盤綁定與快捷（與 Go 版同格式），讀不了時用預設。
//! - 對戰中 Esc 或手把 Start 暫停，再按一次繼續；視窗失焦也暫停。F11 切換全螢幕。關閉視窗即結束。
//! - F9 或 `--training` 開練習模式：雙方鎖滿血、停止倒數、電腦中立，下一個可操作回合生效。
//! - F10 開關設定面板：手把指派、各角色四格快捷與兩人鍵盤重綁，變更立即存進 `settings.json`。
//! - HD 素材目錄（Go 版同一套 `assets/hd`）：`--hd=目錄`、環境變數 `SF_HD`、執行檔旁（macOS
//!   `.app` 另找 `Contents/Resources`）的 `assets/hd`。
//!   素材與原檔核對通過才可用；預設原貌，F12 或 `--hd-on` 開 HD（規格 053 E）。

use std::path::PathBuf;
use std::process::ExitCode;

use sf_desktop::app::{self, Options, Outcome, UserEvent};
use sf_desktop::{resource_dirs, version};
use sf_machine::Halt;
use winit::event_loop::EventLoop;

/// 原版目錄的候選：第一個參數、環境變數 `SF_ORIG`；都沒有時依序為附帶檔案目錄的 `original/`、
/// 存檔目錄的 `original/`。[`app::launch`] 取第一個存在的目錄，找不到時全部寫在說明畫面上。
fn original_dirs(arg: Option<String>, save: &std::path::Path) -> Vec<PathBuf> {
    let given = arg.map(PathBuf::from).or_else(|| std::env::var_os("SF_ORIG").map(PathBuf::from));
    match given {
        Some(d) => vec![d],
        None => resource_dirs().into_iter().map(|d| d.join("original")).chain([save.join("original")]).collect(),
    }
}

/// HD 素材目錄：`--hd=目錄`、環境變數 `SF_HD`、附帶檔案目錄的 `assets/hd`，依序取第一個。
fn hd_dir(arg: Option<PathBuf>) -> Option<PathBuf> {
    if arg.is_some() {
        return arg;
    }
    if let Some(a) = std::env::var_os("SF_HD") {
        return Some(PathBuf::from(a));
    }
    resource_dirs().into_iter().map(|d| d.join("assets/hd")).find(|d| d.is_dir())
}

/// 作業系統的使用者資料目錄下的 `superfighter-rust`。
fn save_dir(arg: Option<String>) -> Option<PathBuf> {
    if let Some(a) = arg {
        return Some(PathBuf::from(a));
    }
    let base = if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if let Some(x) = std::env::var_os("XDG_DATA_HOME") {
        PathBuf::from(x)
    } else {
        PathBuf::from(std::env::var_os("HOME")?).join(".local/share")
    };
    Some(base.join("superfighter-rust"))
}

fn main() -> ExitCode {
    let (flags, rest): (Vec<String>, Vec<String>) = std::env::args().skip(1).partition(|a| a.starts_with("--"));
    if flags.iter().any(|a| a == "--version") {
        println!("{}", version());
        return ExitCode::SUCCESS;
    }
    let training = flags.iter().any(|a| a == "--training");
    let hd_on = flags.iter().any(|a| a == "--hd-on");
    let hd_arg = flags.iter().find_map(|a| a.strip_prefix("--hd=")).map(PathBuf::from);
    if let Some(bad) = flags.iter().find(|a| *a != "--training" && *a != "--hd-on" && !a.starts_with("--hd=")) {
        eprintln!("不認得的選項：{bad}");
        return ExitCode::from(2);
    }
    let mut args = rest.into_iter();
    let orig_arg = args.next();
    let Some(save) = save_dir(args.next()) else {
        eprintln!("找不到使用者資料目錄：請以第二個參數指定存檔目錄");
        return ExitCode::from(2);
    };
    if let Err(e) = std::fs::create_dir_all(&save) {
        eprintln!("無法建立存檔目錄 {}：{e}", save.display());
        return ExitCode::from(2);
    }
    let options = Options {
        original: original_dirs(orig_arg, &save),
        original_hint: Some("也可以在命令列以第一個參數指定原版目錄。".into()),
        leave_hint: "按 Esc 或關閉視窗離開。".into(),
        hd: hd_dir(hd_arg),
        hd_on,
        training,
        soundfont: None,
        touch: false,
        soft_keyboard: None,
        gamepads: None,
        perf_report: false,
        save,
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法啟動視窗系統：{e}");
            return ExitCode::from(1);
        }
    };
    match app::launch(event_loop, options) {
        Outcome::Notice => ExitCode::from(2),
        Outcome::Game(Some(Ok(Halt::Exit(msg)))) => {
            if !msg.is_empty() {
                println!("{msg}");
            }
            ExitCode::SUCCESS
        }
        Outcome::Game(Some(Ok(Halt::Quit))) => ExitCode::SUCCESS,
        Outcome::Game(Some(Ok(h))) => {
            eprintln!("遊戲停止：{h:?}");
            ExitCode::from(1)
        }
        Outcome::Game(Some(Err(e))) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
        Outcome::Game(None) => {
            eprintln!("遊戲執行緒沒有在 3 秒內結束");
            ExitCode::from(1)
        }
    }
}
