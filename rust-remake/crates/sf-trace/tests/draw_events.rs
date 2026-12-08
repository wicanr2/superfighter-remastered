//! 繪製事件（規格 053 D）的反向測試：竄改一個事件，重播的重組核對必須停下。
//! 正向核對在 lockstep 測試內：每份 trace 重播時都逐點比較重組與實際畫面。
//! 需要原版（SF_ORIG）與 $SF_WORK/oracle/trace-battle-demo-abort-v1/trace.txt；缺一就略過。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use sf_machine::domain::Domain;
use sf_machine::{AudioRequest, DrawEvent, DrawKind, Event, Flow, Halt, Host, Machine, ReadKind, SpritePart, TrainingState};
use sf_trace::{Replay, Trace};

const TRACE: &str = "trace-battle-demo-abort-v1";

/// 轉交給 [`Replay`]，途中依 `tamper` 改掉第一個它接受的事件，並統計事件種類。
struct Tamper<'a> {
    inner: Replay,
    tamper: &'a mut dyn FnMut(&mut DrawEvent) -> bool,
    done: bool,
    kinds: BTreeMap<String, u32>,
}

impl Host for Tamper<'_> {
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>> {
        self.inner.sync(site, m)
    }
    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]> {
        self.inner.read(site, kind, m)
    }
    fn bios_key(&mut self, code: u8) {
        self.inner.bios_key(code)
    }
    fn audio(&mut self, req: AudioRequest, m: &Machine) {
        self.inner.audio(req, m)
    }
    fn training(&mut self, state: &TrainingState) {
        self.inner.training(state)
    }
    fn draw_event(&mut self, e: &DrawEvent, m: &Machine) {
        let name = match e.kind {
            DrawKind::Sprite(s) => format!("Sprite/{:?}/{}", s.part, s.side),
            DrawKind::Shadow { side, .. } => format!("Shadow/{side}"),
            k => format!("{k:?}").split([' ', '{', '(']).next().unwrap_or_default().to_string(),
        };
        *self.kinds.entry(name).or_default() += 1;
        let mut e = *e;
        if !self.done {
            self.done = (self.tamper)(&mut e);
        }
        self.inner.draw_event(&e, m)
    }
}

/// 以 `tamper` 重播；回傳停止原因、是否真的改了事件與事件種類統計。
fn run(tamper: &mut dyn FnMut(&mut DrawEvent) -> bool) -> Option<(Halt, bool, BTreeMap<String, u32>)> {
    let (Ok(orig), Ok(work)) = (std::env::var("SF_ORIG"), std::env::var("SF_WORK")) else {
        eprintln!("略過：缺 SF_ORIG 或 SF_WORK");
        return None;
    };
    let path = Path::new(&work).join("oracle").join(TRACE).join("trace.txt");
    let Ok(text) = std::fs::read_to_string(&path) else {
        eprintln!("略過：缺 {}", path.display());
        return None;
    };
    let trace = Trace::parse(&text, Domain::standard().include.len()).expect("trace 格式");
    let orig = PathBuf::from(orig);
    let scratch = std::env::temp_dir().join(format!("sf-draw-events-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("寫入目錄");
    let mut m = Machine::new(&orig, &scratch).expect("載入");
    let launcher = sf_game::launcher::SfCom::load(&orig).expect("SF.COM");
    for (lin, bytes) in &trace.initial {
        for (i, b) in bytes.iter().enumerate() {
            m.mem.linear_w8(lin + i as u32, *b);
        }
    }
    let mut host = Tamper { inner: Replay::new(trace, Domain::standard()), tamper, done: false, kinds: BTreeMap::new() };
    let halt = {
        let mut g = sf_game::Game::new(m, &mut host, launcher);
        match sf_game::boot::start(&mut g) {
            Ok(()) => Halt::Exit("start 正常返回".into()),
            Err(h) => h,
        }
    };
    let _ = std::fs::remove_dir_all(&scratch);
    Some((halt, host.done, host.kinds))
}

fn expect_caught(what: &str, tamper: &mut dyn FnMut(&mut DrawEvent) -> bool) {
    let Some((halt, done, _)) = run(tamper) else { return };
    assert!(done, "{what}：trace 裡沒有可竄改的事件");
    match halt {
        Halt::Mismatch(msg) if msg.starts_with("繪製事件") => eprintln!("{what}：{msg}"),
        h => panic!("{what}：竄改後沒有被重組核對攔下，停在 {h:?}"),
    }
}

/// 不竄改時停在 trace 結尾，且對戰畫面的每一種繪製都出現過、兩名角色各有本體與影子。
#[test]
fn untouched_covers_battle_kinds() {
    let Some((halt, _, kinds)) = run(&mut |_| false) else { return };
    assert_eq!(halt, Halt::TraceEnd);
    eprintln!("{kinds:?}");
    for k in ["Background", "Board", "Present", "Shadow/0", "Shadow/1", "Sprite/Body/0", "Sprite/Body/1"] {
        assert!(kinds.get(k).copied().unwrap_or(0) > 0, "沒有 {k} 事件");
    }
}

/// 角色圖的目的地偏一點。
#[test]
fn shifted_sprite_is_caught() {
    expect_caught("角色圖右移一點", &mut |e| match &mut e.kind {
        DrawKind::Sprite(s) if s.part == SpritePart::Body => {
            e.raster.dst.1 = e.raster.dst.1.wrapping_add(1);
            true
        }
        _ => false,
    });
}

/// 角色圖的翻轉方向相反（左右翻轉的事件改成正向）。
#[test]
fn wrong_flip_is_caught() {
    expect_caught("角色圖翻轉方向相反", &mut |e| match e.kind {
        DrawKind::Sprite(_) if e.raster.step == 0xFFFF => {
            e.raster.step = 1;
            true
        }
        _ => false,
    });
}

/// 介面疊圖的透明 byte 也寫上去。
#[test]
fn opaque_board_is_caught() {
    expect_caught("介面疊圖不透明", &mut |e| match e.kind {
        DrawKind::Board => {
            e.raster.ink = sf_machine::Ink::Copy;
            true
        }
        _ => false,
    });
}

/// 影子少畫最後一列：事件寫的都對，但送顯示前的畫面緩衝核對會發現那一列與重組不同。
#[test]
fn short_shadow_is_caught() {
    expect_caught("影子少一列", &mut |e| match e.kind {
        DrawKind::Shadow { .. } if e.raster.rows > 1 => {
            e.raster.rows -= 1;
            true
        }
        _ => false,
    });
}
