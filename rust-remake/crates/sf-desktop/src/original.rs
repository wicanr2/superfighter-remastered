//! 玩家自備原版目錄的身分核對（規格 036、053 F）。
//!
//! 清單與 Go 版資料匯入共用 `internal/gamefiles/source-manifest.json`：125 個檔案的名稱、大小與
//! SHA-256，是本專案對拍與驗證用的版本。啟動前逐檔核對，缺檔或內容不同就不啟動遊戲，改在視窗
//! 中說明。目錄中多出的檔案（例如 jsdos 的 `.jsdos/`）不影響。

use std::path::Path;

use serde::Deserialize;

static MANIFEST: &str = include_str!("../../../../internal/gamefiles/source-manifest.json");

#[derive(Deserialize)]
struct Entry {
    name: String,
    sha256: String,
    bytes: u64,
}

fn manifest() -> Vec<Entry> {
    serde_json::from_str(MANIFEST).expect("內嵌的原檔清單無法解析")
}

/// 清單中的檔案數。
pub fn count() -> usize {
    manifest().len()
}

/// 清單中的檔名，依清單順序（Android 從 APK 解出內附的原版時用）。
pub fn names() -> Vec<String> {
    manifest().into_iter().map(|e| e.name).collect()
}

/// 一個不符的檔案。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Missing(String),
    Size { name: String, bytes: u64, expected: u64 },
    Content(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::Missing(n) => write!(f, "缺 {n}"),
            Problem::Size { name, bytes, expected } => write!(f, "{name} 有 {bytes} bytes，應為 {expected}"),
            Problem::Content(n) => write!(f, "{n} 的內容不是已驗證的版本"),
        }
    }
}

/// 逐檔核對 `dir`。檔名依清單的大小寫，找不到時再以不分大小寫比對（Linux 上解開的 DOS 檔名）。
pub fn check(dir: &Path) -> Vec<Problem> {
    let listing: Vec<String> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    let mut problems = Vec::new();
    for e in manifest() {
        let path = if dir.join(&e.name).is_file() {
            dir.join(&e.name)
        } else if let Some(n) = listing.iter().find(|n| n.eq_ignore_ascii_case(&e.name)) {
            dir.join(n)
        } else {
            problems.push(Problem::Missing(e.name));
            continue;
        };
        let Ok(bytes) = std::fs::read(&path) else {
            problems.push(Problem::Missing(e.name));
            continue;
        };
        if bytes.len() as u64 != e.bytes {
            problems.push(Problem::Size { name: e.name, bytes: bytes.len() as u64, expected: e.bytes });
        } else if sf_machine::sha256::hex(&sf_machine::sha256::sha256(&bytes)) != e.sha256 {
            problems.push(Problem::Content(e.name));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_lists_the_launch_chain() {
        let m = manifest();
        assert_eq!(m.len(), 125);
        for name in ["SF.COM", "SF.EXE", "NOKEY.EXE", "PLAY.BAT", "FIGHT.CFG"] {
            assert!(m.iter().any(|e| e.name == name), "{name}");
        }
        assert!(m.iter().all(|e| e.sha256.len() == 64 && !e.name.contains(['/', '\\'])));
    }

    #[test]
    fn empty_directory_misses_every_file() {
        let dir = std::env::temp_dir().join("sf-desktop-original-empty");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = check(&dir);
        assert_eq!(p.len(), 125);
        assert!(p.iter().all(|p| matches!(p, Problem::Missing(_))));
    }

    #[test]
    fn wrong_size_and_content_are_reported() {
        let dir = std::env::temp_dir().join("sf-desktop-original-wrong");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let m = manifest();
        let e = m.iter().find(|e| e.name == "PLAY.BAT").unwrap();
        std::fs::write(dir.join("play.bat"), vec![b'x'; e.bytes as usize]).unwrap();
        std::fs::write(dir.join("SF.COM"), b"x").unwrap();
        let p = check(&dir);
        assert!(p.contains(&Problem::Content("PLAY.BAT".into())), "{p:?}");
        assert!(p.iter().any(|p| matches!(p, Problem::Size { name, .. } if name == "SF.COM")), "{p:?}");
        assert_eq!(p.len(), 125);
    }

    #[test]
    fn player_original_passes() {
        let Ok(orig) = std::env::var("SF_ORIG") else {
            eprintln!("略過：缺 SF_ORIG");
            return;
        };
        assert_eq!(check(Path::new(&orig)), Vec::new());
    }
}
