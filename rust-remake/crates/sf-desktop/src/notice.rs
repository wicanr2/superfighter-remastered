//! 不能啟動遊戲時的說明畫面（規格 053 F）。Windows 發行版沒有主控台，錯誤只寫到標準錯誤
//! 玩家看不到，所以原版資料缺漏等問題改畫在視窗裡：黑底、內嵌字型的文字，Esc、Enter 或
//! 關閉視窗離開。

use std::sync::Arc;

use crate::screen::Frame;
use crate::text::{self, Overlay};

const TITLE: u32 = 0xFFF0_C040;
const BODY: u32 = 0xFFE8_E8E8;
const DETAIL: u32 = 0xFFA0_A0A0;

/// 一行說明。
pub enum Line {
    Title(String),
    Body(String),
    Detail(String),
    Gap,
}

/// 依版面寬度斷行：中日韓文字逐字可斷；英數字串整段不斷，路徑在分隔符之後可斷；
/// 單一段比整行還寬時逐字斷開。
fn wrap(size: f32, s: &str, width: f32) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut word = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':' | '(' | ')' | '/' | '\\') {
            word.push(c);
            if matches!(c, '/' | '\\') {
                pieces.push(std::mem::take(&mut word));
            }
        } else {
            if !word.is_empty() {
                pieces.push(std::mem::take(&mut word));
            }
            pieces.push(c.to_string());
        }
    }
    if !word.is_empty() {
        pieces.push(word);
    }
    let mut out = Vec::new();
    let mut line = String::new();
    for p in pieces {
        let parts: Vec<String> =
            if text::text_width(size, &p) > width { p.chars().map(|c| c.to_string()).collect() } else { vec![p] };
        for part in parts {
            let joined = format!("{line}{part}");
            if !line.is_empty() && text::text_width(size, &joined) > width {
                out.push(std::mem::take(&mut line).trim_end().to_string());
                line = part.trim_start().to_string();
            } else {
                line = joined;
            }
        }
    }
    if !line.trim().is_empty() {
        out.push(line);
    }
    out
}

/// 畫出說明畫格。超出畫面的行不畫，最後一行改成「……」。
pub fn frame(lines: &[Line]) -> Frame {
    let mut o = Overlay::default();
    let (left, width) = (48.0, text::W as f32 - 96.0);
    let mut y = 40.0;
    let bottom = text::H as f32 - 40.0;
    let mut cut = false;
    'lines: for l in lines {
        let (size, colour, s) = match l {
            Line::Title(s) => (34.0, TITLE, s.as_str()),
            Line::Body(s) => (24.0, BODY, s.as_str()),
            Line::Detail(s) => (20.0, DETAIL, s.as_str()),
            Line::Gap => {
                y += 14.0;
                continue;
            }
        };
        for part in wrap(size, s, width) {
            let step = size * 1.5;
            // 留一行給「……」。
            if y + step + 30.0 > bottom {
                cut = true;
                break 'lines;
            }
            o.text(left, y, size, &part, colour);
            y += step;
        }
    }
    if cut {
        o.text(left, y, 20.0, "……", DETAIL);
    }
    Frame { overlay: Some(Arc::new(o)), ..Frame::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_cjk_and_paths_within_width() {
        let s = "請把原版檔案放進 /home/player/games/superfighter/original 資料夾，再重新啟動程式。";
        let lines = wrap(24.0, s, 300.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| text::text_width(24.0, l) <= 300.0), "{lines:?}");
        assert_eq!(lines.concat().replace(' ', ""), s.replace(' ', ""));
        // 路徑只在分隔符之後斷開，檔名與資料夾名不拆。
        assert!(lines.iter().any(|l| l.contains("superfighter/")), "{lines:?}");
        // 很長的 Windows 路徑與沒有分隔符的長字串也收在寬度內。
        let long = r"Z:\work\package-smoke\v.2.0.0-20261209\patch\Superfighter-Rust-v.2.0.0-20261209-windows-x86_64\original";
        for s in [long, &"A".repeat(200)] {
            let lines = wrap(20.0, s, 864.0);
            assert!(lines.iter().all(|l| text::text_width(20.0, l) <= 864.0), "{lines:?}");
            assert_eq!(lines.concat(), s);
        }
    }

    #[test]
    fn frame_draws_text_and_marks_overflow() {
        let f = frame(&[Line::Title("快打至尊".into()), Line::Body("找不到原版資料".into())]);
        let o = f.overlay.as_ref().unwrap();
        assert!(o.pixels.iter().any(|&p| p >> 24 != 0));
        assert!(f.pixels.iter().all(|&p| p == 0));
        let many: Vec<Line> = (0..80).map(|i| Line::Detail(format!("缺 FILE{i}.DAT"))).collect();
        let f = frame(&many);
        let o = f.overlay.as_ref().unwrap();
        // 最後 40 列保持空白。
        assert!(o.pixels[(text::H - 30) * text::W..].iter().all(|&p| p >> 24 == 0));
    }
}
