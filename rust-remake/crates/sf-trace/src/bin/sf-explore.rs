//! 單打探索：從 dosgolem 錄到某一回合開頭的 trace，替 P1 逐段挑選按鍵打完這一回合，
//! 把選出的按鍵接在原腳本後面寫成新腳本。只用來挑輸入；新腳本要再由 dosgolem 錄製、
//! sf-replay 對拍。
//!
//! 用法：sf-explore <原版目錄> <trace.txt> <原腳本> <輸出腳本> [段長 前瞻 種子]
//!
//! 每段 `段長` 格，從快照試每一種動作，接著「不按鍵」或「重複同一動作」到 `前瞻` 格，
//! 以兩方血量差評分（回合結束時以勝負評分），選最好的一種寫入，再從段尾快照繼續。
//! P1 的鍵：A 左、Z 左下、X 下、C 右下、D 右、E 右上、W 上、Q 左上（一次只認一個方向鍵），
//! Tab 拳、左 Shift 腳。

use std::path::PathBuf;
use std::process::ExitCode;

use sf_machine::domain::Domain;
use sf_machine::{Machine, DATA_SEG};
use sf_trace::explore::{format_action, parse_input, simulate, snapshot_at_end, Action, Outcome, Plan, Snapshot, FRAME_SITE};
use sf_trace::Trace;

const HEALTH: u16 = 0x169C;
const PENDING: u16 = 0x16A0;
const ROUND_WINS: u16 = 0x131E;
const X: u16 = 0x133E;
/// P1 鍵盤 ISR：按住的方向鍵（ds:3EF2h）與按鍵值（ds:3EF4h）。
const P1_HELD: u16 = 0x3EF2;
const P1_VALUE: u16 = 0x3EF4;
const PUNCH: u8 = 0x0F;
const KICK: u8 = 0x2A;

/// P1 某一格按住的鍵。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Keys {
    dir: u8,
    punch: bool,
    kick: bool,
}

/// 方向：右、左各一組（toward 依目前相對位置換算）。
#[derive(Clone, Copy)]
enum Dir {
    Neutral,
    Toward,
    Away,
    Up,
    UpToward,
    UpAway,
    Down,
    DownToward,
    DownAway,
}

fn key_of(d: Dir, right: bool) -> u8 {
    let (t, a, ut, ua, dt, da) = if right { (0x20, 0x1E, 0x12, 0x10, 0x2E, 0x2C) } else { (0x1E, 0x20, 0x10, 0x12, 0x2C, 0x2E) };
    match d {
        Dir::Neutral => 0,
        Dir::Toward => t,
        Dir::Away => a,
        Dir::Up => 0x11,
        Dir::UpToward => ut,
        Dir::UpAway => ua,
        Dir::Down => 0x2D,
        Dir::DownToward => dt,
        Dir::DownAway => da,
    }
}

/// 一種動作：每格的 (方向, 拳, 腳)。超出長度的格維持最後一格。
struct Move {
    name: &'static str,
    steps: &'static [(Dir, bool, bool)],
}

use Dir::*;
const N: (Dir, bool, bool) = (Neutral, false, false);
const MOVES: &[Move] = &[
    Move { name: "idle", steps: &[N] },
    Move { name: "walk", steps: &[(Toward, false, false)] },
    Move { name: "back", steps: &[(Away, false, false)] },
    Move { name: "crouch", steps: &[(Down, false, false)] },
    Move { name: "crouch-back", steps: &[(DownAway, false, false)] },
    Move { name: "punch", steps: &[(Neutral, true, false), (Neutral, true, false), N] },
    Move { name: "kick", steps: &[(Neutral, false, true), (Neutral, false, true), N] },
    Move { name: "walk-punch", steps: &[(Toward, false, false), (Toward, true, false), (Toward, true, false), (Toward, false, false)] },
    Move { name: "walk-kick", steps: &[(Toward, false, false), (Toward, false, true), (Toward, false, true), (Toward, false, false)] },
    Move { name: "low-punch", steps: &[(Down, false, false), (Down, true, false), (Down, true, false), (Down, false, false)] },
    Move { name: "low-kick", steps: &[(Down, false, false), (Down, false, true), (Down, false, true), (Down, false, false)] },
    Move { name: "jump", steps: &[(Up, false, false), (Up, false, false), N] },
    Move { name: "jump-toward", steps: &[(UpToward, false, false), (UpToward, false, false), N] },
    Move { name: "jump-away", steps: &[(UpAway, false, false), (UpAway, false, false), N] },
    Move {
        name: "jump-kick",
        steps: &[(UpToward, false, false), (UpToward, false, false), N, N, (Neutral, false, true), (Neutral, false, true), N],
    },
    Move {
        name: "jump-punch",
        steps: &[(UpToward, false, false), (UpToward, false, false), N, N, (Neutral, true, false), (Neutral, true, false), N],
    },
    Move {
        name: "qcf-punch",
        steps: &[(Down, false, false), (DownToward, false, false), (Toward, true, false), (Toward, true, false), N],
    },
    Move {
        name: "qcf-kick",
        steps: &[(Down, false, false), (DownToward, false, false), (Toward, false, true), (Toward, false, true), N],
    },
    Move {
        name: "dp-punch",
        steps: &[(Toward, false, false), (Down, false, false), (DownToward, true, false), (DownToward, true, false), N],
    },
    Move {
        name: "qcb-punch",
        steps: &[(Down, false, false), (DownAway, false, false), (Away, true, false), (Away, true, false), N],
    },
    Move {
        name: "qcb-kick",
        steps: &[(Down, false, false), (DownAway, false, false), (Away, false, true), (Away, false, true), N],
    },
    Move {
        name: "back-toward-punch",
        steps: &[(Away, false, false), (Away, false, false), (Toward, true, false), (Toward, true, false), N],
    },
    Move {
        name: "down-up-kick",
        steps: &[(Down, false, false), (Down, false, false), (Up, false, true), (Up, false, true), N],
    },
];

fn keys_at(m: &Move, r: usize, right: bool) -> Keys {
    let (d, p, k) = m.steps[r.min(m.steps.len() - 1)];
    Keys { dir: key_of(d, right), punch: p, kick: k }
}

/// 從 `prev` 換到 `next` 要送的掃描碼：先放開舊方向再按新方向，避免放開碼誤清新鍵。
fn diff(prev: Keys, next: Keys, out: &mut Vec<u8>) {
    if prev.dir != next.dir {
        if prev.dir != 0 {
            out.push(prev.dir | 0x80);
        }
        if next.dir != 0 {
            out.push(next.dir);
        }
    }
    if prev.punch != next.punch {
        out.push(if next.punch { PUNCH } else { PUNCH | 0x80 });
    }
    if prev.kick != next.kick {
        out.push(if next.kick { KICK } else { KICK | 0x80 });
    }
}

fn current_keys(s: &Snapshot) -> Keys {
    let v = s.ds8(P1_VALUE);
    Keys { dir: s.ds8(P1_HELD), punch: v & 0x10 != 0, kick: v & 0x20 != 0 }
}

/// 從 `start` 格起依序套用每格的鍵，產生計畫。
fn plan_of(prev: Keys, start: u32, keys: &[Keys]) -> Plan {
    let mut plan = Plan::new();
    let mut last = prev;
    for (i, k) in keys.iter().enumerate() {
        let mut ev = Vec::new();
        diff(last, *k, &mut ev);
        if !ev.is_empty() {
            plan.insert(start + i as u32, ev);
        }
        last = *k;
    }
    plan
}

fn ds16(m: &Machine, off: u16) -> u16 {
    m.mem.r16(DATA_SEG, off)
}

/// 兩方剩餘血量（扣掉待扣）。
fn life(m: &Machine, side: u16) -> i32 {
    ds16(m, HEALTH + 2 * side) as i32 - (ds16(m, PENDING + 2 * side) & 0xFF) as i32
}

struct Base {
    life: [i32; 2],
}

fn score(base: &Base, m: &Machine, over: bool, frames: u32) -> f64 {
    let l = [life(m, 0), life(m, 1)];
    // 回合結束（時間到或倒地）後由 15E3Fh 的收場依剩餘血量判勝負。
    if over {
        return match l[0].cmp(&l[1]) {
            std::cmp::Ordering::Greater => 100000.0 - frames as f64,
            std::cmp::Ordering::Less => -100000.0,
            std::cmp::Ordering::Equal => -50000.0,
        };
    }
    let dealt = (base.life[1] - l[1]) as f64;
    let taken = (base.life[0] - l[0]) as f64;
    let dist = (ds16(m, X) as i16 as f64 - ds16(m, X + 2) as i16 as f64).abs();
    3.0 * dealt - 2.0 * taken - 0.01 * dist
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let check = args.len() == 4 && args[3] == "--check-clock";
    if !check && args.len() < 5 {
        eprintln!("用法：sf-explore <原版目錄> <trace.txt> <原腳本> <輸出腳本> [段長 前瞻]");
        eprintln!("      sf-explore <原版目錄> <trace.txt> --check-clock");
        return ExitCode::from(2);
    }
    let seg: u32 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(8);
    let ahead: u32 = args.get(6).and_then(|s| s.parse().ok()).unwrap_or(40);
    let orig = PathBuf::from(&args[1]);
    if check {
        let text = std::fs::read_to_string(&args[2]).expect("trace");
        let trace = Trace::parse(&text, Domain::standard().include.len()).expect("parse");
        let (n, misses) = sf_trace::explore::check_clock(&orig, &std::env::temp_dir().join("sf-explore-write"), &trace).expect("run");
        println!("BIOS tick 讀取 {n} 次，不符 {} 次", misses.len());
        for (site, want, got) in misses {
            println!("  {site:05X} 模型 {want:04X} 實際 {got:04X} 差 {}", got.wrapping_sub(want) as i16);
        }
        return ExitCode::SUCCESS;
    }
    let run = || -> Result<(), String> {
        let text = std::fs::read_to_string(&args[2]).map_err(|e| format!("讀不到 trace：{e}"))?;
        let trace = Trace::parse(&text, Domain::standard().include.len())?;
        let script_text = std::fs::read_to_string(&args[3]).map_err(|e| format!("讀不到腳本：{e}"))?;
        let script = parse_input(&script_text)?;
        let scratch = std::env::temp_dir().join("sf-explore-write");
        let _ = std::fs::remove_dir_all(&scratch);
        let (mut snap, driver) = snapshot_at_end(&orig, &scratch, &trace)?;
        println!(
            "前段：走到第 {} 格開頭；BIOS tick 讀取 {} 次，模型不符 {} 次 {:?}",
            snap.frame + 1,
            driver.tick_reads,
            driver.tick_misses.len(),
            &driver.tick_misses[..driver.tick_misses.len().min(8)]
        );
        let base = Base { life: [life(&snap.m, 0), life(&snap.m, 1)] };
        println!(
            "回合開始：血量 {:?}，勝場 {} {}，電腦難度 {}",
            base.life,
            snap.ds16(ROUND_WINS),
            snap.ds16(ROUND_WINS + 2),
            snap.ds16(sf_game::load::AI_LEVEL)
        );
        let first = snap.frame + 1;
        let mut chosen: Vec<Keys> = Vec::new();
        let mut names: Vec<&str> = Vec::new();
        let start_keys = current_keys(&snap);
        let end_frame;
        let winner;
        let wins_before = (snap.ds16(ROUND_WINS), snap.ds16(ROUND_WINS + 2));
        let roster = snap.ds16(sf_game::ds::ROSTER);
        let p2 = snap.ds16(sf_game::ds::FIGHTER_P2);
        loop {
            let f = snap.frame + 1;
            let right = (snap.ds16(X) as i16) < (snap.ds16(X + 2) as i16);
            let prev = chosen.last().copied().unwrap_or(start_keys);
            let mut best: Option<(f64, usize)> = None;
            for (i, mv) in MOVES.iter().enumerate() {
                for repeat in [false, true] {
                    let keys: Vec<Keys> = (0..ahead as usize)
                        .map(|r| {
                            if r < seg as usize || repeat {
                                keys_at(mv, r % (seg as usize).max(mv.steps.len()), right)
                            } else {
                                Keys::default()
                            }
                        })
                        .collect();
                    let plan = plan_of(prev, f, &keys);
                    let s = match simulate(&snap, &plan, f + ahead) {
                        Outcome::Reached(n) => score(&base, &n.m, false, 0),
                        Outcome::RoundOver(m, last) => score(&base, &m, true, last - first),
                        Outcome::Stopped(h) => return Err(format!("第 {f} 格試 {} 停止：{h:?}", mv.name)),
                    };
                    if best.map_or(true, |(b, _)| s > b) {
                        best = Some((s, i));
                    }
                }
            }
            let (s, i) = best.unwrap();
            let mv = &MOVES[i];
            let keys: Vec<Keys> = (0..seg as usize).map(|r| keys_at(mv, r, right)).collect();
            let plan = plan_of(prev, f, &keys);
            match simulate(&snap, &plan, f + seg) {
                Outcome::Reached(n) => {
                    chosen.extend(keys);
                    names.push(mv.name);
                    snap = n;
                    if names.len() % 10 == 0 {
                        println!(
                            "第 {} 格：血量 {} {}，P2 動作 {:02X} 倒地 {:02X} 暈眩 {} 距離 {}，評分 {s:.1}，最近 {:?}",
                            snap.frame + 1,
                            life(&snap.m, 0),
                            life(&snap.m, 1),
                            snap.ds8(0x16EB),
                            snap.ds8(0x169B),
                            snap.ds16(0x16A6),
                            (snap.ds16(X) as i16 - snap.ds16(X + 2) as i16).abs(),
                            &names[names.len() - 10..]
                        );
                    }
                }
                Outcome::RoundOver(m, last) => {
                    let used = (last + 1 - f) as usize;
                    chosen.extend(keys.into_iter().take(used));
                    names.push(mv.name);
                    end_frame = last;
                    winner = match life(&m, 0).cmp(&life(&m, 1)) {
                        std::cmp::Ordering::Greater => 1,
                        std::cmp::Ordering::Less => 2,
                        std::cmp::Ordering::Equal => 0,
                    };
                    println!(
                        "回合結束於第 {last} 格：血量 {} {}，勝場 {} {}",
                        life(&m, 0),
                        life(&m, 1),
                        ds16(&m, ROUND_WINS),
                        ds16(&m, ROUND_WINS + 2)
                    );
                    break;
                }
                Outcome::Stopped(h) => return Err(format!("第 {f} 格停止：{h:?}")),
            }
        }
        let plan = plan_of(start_keys, first, &chosen);
        let mut lines: Vec<Action> = script.iter().copied().filter(|a| !(a.site == FRAME_SITE && a.hit >= first)).collect();
        for (frame, codes) in &plan {
            for &code in codes {
                lines.push(Action { site: FRAME_SITE, hit: *frame, code });
            }
        }
        let mut out = String::new();
        for l in script_text.lines().take_while(|l| l.starts_with("sf-rust-input/1") || l.starts_with('#')) {
            out.push_str(l);
            out.push('\n');
        }
        out.push_str(&format!("# 第 {first}–{end_frame} 格由 sf-explore 產生（段長 {seg}、前瞻 {ahead}）。\n"));
        for a in &lines {
            out.push_str(&format_action(a));
            out.push('\n');
        }
        std::fs::write(&args[4], out).map_err(|e| format!("寫入 {}：{e}", args[4]))?;
        println!("下一回合第一格：{}（錄製用 -stop-at {FRAME_SITE:05X}:{}）", end_frame + 1, end_frame + 1);
        println!(
            "SUMMARY next={} winner={winner} wins_before={} {} roster={:04X} p2={} level={}",
            end_frame + 1,
            wins_before.0,
            wins_before.1,
            roster,
            p2,
            snap.ds16(sf_game::load::AI_LEVEL)
        );
        Ok(())
    };
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
