//! 通關輔助（規格 055）：使用者授權、只供 trace 錄製加速通關探索的規則改動，原版沒有。
//! 桌面版不提供；對拍時由 trace 的 `meta assist` 決定，dosgolem 錄製端（`trace_rec -assist`）
//! 在同一個位置改同一個暫存器。
//!
//! 介入點與練習模式相同：15C95h（受擊方 P1）／15C1Ch（P2）`add cx, [16A0h／16A2h]` 之前，
//! 暈眩已用原傷害累加。兩條規則都對同一個 `cx` 冪等：dosgolem 在中斷搶先時會在同一位址再觸發
//! 一次掛鉤，套兩次的結果必須相同。

use crate::fighter::{Side, P1, P2};
use crate::Game;

/// 預設全部關閉；關閉時 [`damage`] 原樣回傳。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Assist {
    /// `lock-p1`：P1 受到的傷害清零（鎖血）。
    pub lock_p1: bool,
    /// `p2-min=N`：P2 受到的非零傷害至少為 N。0 表示不改。
    pub p2_min: u16,
}

impl Assist {
    /// 解析 `lock-p1,p2-min=124` 這類以逗號分隔的設定。空字串是全部關閉。
    pub fn parse(spec: &str) -> Result<Assist, String> {
        let mut a = Assist::default();
        for item in spec.split(',').filter(|s| !s.is_empty()) {
            match item.split_once('=') {
                None if item == "lock-p1" => a.lock_p1 = true,
                Some(("p2-min", n)) => {
                    a.p2_min = n.parse().ok().filter(|&v| v > 0).ok_or_else(|| format!("通關輔助 p2-min 不對：{item}"))?
                }
                _ => return Err(format!("未知的通關輔助設定：{item}")),
            }
        }
        Ok(a)
    }

    pub fn is_on(&self) -> bool {
        *self != Assist::default()
    }
}

/// 15C95h／15C1Ch：受擊方 `victim` 這次的傷害 `cx`（暈眩已累加）。
pub fn damage(g: &Game, victim: Side, cx: u16) -> u16 {
    let a = g.assist;
    if cx == 0 {
        cx
    } else if victim == P1 && a.lock_p1 {
        0
    } else if victim == P2 && cx < a.p2_min {
        a.p2_min
    } else {
        cx
    }
}

#[cfg(test)]
mod tests {
    use super::Assist;

    #[test]
    fn parse_spec() {
        assert_eq!(Assist::parse("").unwrap(), Assist::default());
        assert_eq!(Assist::parse("lock-p1,p2-min=124").unwrap(), Assist { lock_p1: true, p2_min: 124 });
        assert!(Assist::parse("p2-min=0").is_err());
        assert!(Assist::parse("lock-p2").is_err());
    }
}
