//! PC 平台的兩個時鐘：BIOS tick 與 VGA 垂直回掃（規格 051「速度模型」）。
//!
//! 時間以微秒計，從宿主啟動時起算。換算全用整數，長時間執行不累積誤差。

/// PIT 輸入頻率（Hz）。PC 平台公開規格。
pub const PIT_HZ: u64 = 1_193_182;
/// BIOS tick 的 PIT 除數（INT 8 的 18.2065 Hz）。音效 driver 改除數時每 16 次轉交一次，
/// BIOS tick 頻率不變。
pub const TICK_DIVISOR: u64 = 65_536;
/// VGA mode 13h 的點時脈 25.175 MHz，每列 800 點、每幀 449 列，約 70.086 Hz。
pub const DOT_HZ: u64 = 25_175_000;
pub const DOTS_PER_FRAME: u64 = 800 * 449;
/// 一天的 BIOS tick 數（0040:006Ch 在午夜歸零）。
pub const TICKS_PER_DAY: u64 = 0x1800B0;

const US: u64 = 1_000_000;

/// `us` 微秒時已經過的 BIOS tick 數。
pub fn ticks_at(us: u64) -> u64 {
    (us as u128 * PIT_HZ as u128 / (TICK_DIVISOR as u128 * US as u128)) as u64
}

/// 第 `n` 個 BIOS tick 發生的時刻（微秒，向上取整）。
pub fn tick_time(n: u64) -> u64 {
    let num = n as u128 * TICK_DIVISOR as u128 * US as u128;
    num.div_ceil(PIT_HZ as u128) as u64
}

/// `us` 微秒時已經過的垂直回掃次數。
pub fn retraces_at(us: u64) -> u64 {
    (us as u128 * DOT_HZ as u128 / (DOTS_PER_FRAME as u128 * US as u128)) as u64
}

/// 第 `n` 次垂直回掃開始的時刻（微秒，向上取整）。
pub fn retrace_time(n: u64) -> u64 {
    let num = n as u128 * DOTS_PER_FRAME as u128 * US as u128;
    num.div_ceil(DOT_HZ as u128) as u64
}

/// 從午夜起的秒數換成 BIOS tick 計數。
pub fn ticks_since_midnight(seconds: u64) -> u64 {
    // 0x1800B0 個 tick 比 86400 秒短約 0.1 秒，BIOS 在計數到它時歸零。
    ticks_at(seconds % 86_400 * US).min(TICKS_PER_DAY - 1)
}

/// BIOS tick 計數換成 INT 21h AH=2Ch 的 [CX 時:分, DX 秒:百分之一秒]。
pub fn dos_time(ticks: u64) -> [u16; 2] {
    let ticks = ticks % TICKS_PER_DAY;
    let cs = (ticks as u128 * TICK_DIVISOR as u128 * 100 / PIT_HZ as u128) as u64;
    let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
    [(h << 8 | m) as u16, (s << 8 | c) as u16]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_rate_is_pit_over_65536() {
        // 一小時 65543 個 tick（1193182 × 3600 / 65536 = 65543.6）。
        assert_eq!(ticks_at(3600 * US), 65_543);
        assert_eq!(ticks_at(0), 0);
        for n in [1u64, 2, 18, 1000, 1_573_040] {
            let t = tick_time(n);
            assert_eq!(ticks_at(t), n);
            assert_eq!(ticks_at(t - 1), n - 1);
        }
    }

    #[test]
    fn retrace_rate_is_about_70hz() {
        assert_eq!(retraces_at(US), 70);
        assert_eq!(retraces_at(1000 * US), 70_086);
        for n in [1u64, 70, 4206] {
            let t = retrace_time(n);
            assert_eq!(retraces_at(t), n);
            assert_eq!(retraces_at(t - 1), n - 1);
        }
    }

    #[test]
    fn day_wraps_and_dos_time() {
        assert_eq!(ticks_since_midnight(0), 0);
        assert_eq!(ticks_since_midnight(86_400), 0);
        // 正午：tick 向下取整，DOS 時間落在正午之前不到一個 tick（5.5 百分之一秒）。
        let [cx, dx] = dos_time(ticks_since_midnight(12 * 3600));
        let cs = |cx: u16, dx: u16| ((cx >> 8) as u64 * 60 + (cx & 0xFF) as u64) * 6000 + (dx >> 8) as u64 * 100 + (dx & 0xFF) as u64;
        let noon = cs(0x0C00, 0);
        assert!(noon - cs(cx, dx) < 6, "{cx:04X} {dx:04X}");
    }
}
