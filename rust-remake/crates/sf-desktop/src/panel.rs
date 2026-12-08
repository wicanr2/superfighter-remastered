//! F10 設定面板（規格 053 A，照 Go 版 `internal/desktop` 的設定畫面）。面板開著時遊戲前端暫停，
//! 按鍵只給面板，不進遊戲。
//!
//! - 兩頁，F8 切換：「手把／角色四格」（每人：手把指派、要編輯的角色、四格快捷）與「鍵盤組態」
//!   （每人 14 欄，最後一欄是兩人還原預設）。
//! - Tab、↓ 下一欄，↑ 上一欄；←、→、Enter 變更。鍵盤欄位按 Enter 進入重綁：先放開所有鍵，
//!   再按新鍵；Delete 或 Backspace 清空；Esc 取消。衝突或不能用的鍵不覆寫，顯示原因。
//! - Esc（不在重綁時）或 F10 關閉。變更立即交給呼叫端保存（[`Effect::Save`]）。
//!
//! 本模組只管狀態與畫面；保存、手把命令與暫停由 [`crate::host::Desktop`] 處理。

use crate::keyboard::Scan;
use crate::settings::{key_label, keyboard_defaults, scan_name, Settings, CATALOG, KEYBOARD_ACTIONS, SLOTS};
use crate::text::{Overlay, H, W};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Pads,
    Keyboard,
}

/// 面板要呼叫端做的事。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Close,
    /// 保存並套用新的設定。
    Save(Settings),
    /// 第 `player` 人換手把。
    CyclePad { player: usize, delta: i32 },
    Notice(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Pad(usize),
    Character(usize),
    Slot(usize, usize),
    Key(usize, usize),
    ResetKeyboard,
}

const ESC: Scan = Scan::new(0x01);
const TAB: Scan = Scan::new(0x0F);
const ENTER: Scan = Scan::new(0x1C);
const PAD_ENTER: Scan = Scan::ext(0x1C);
const BACKSPACE: Scan = Scan::new(0x0E);
const DELETE: Scan = Scan::ext(0x53);
const F8: Scan = Scan::new(0x42);
const UP: Scan = Scan::ext(0x48);
const DOWN: Scan = Scan::ext(0x50);
const LEFT: Scan = Scan::ext(0x4B);
const RIGHT: Scan = Scan::ext(0x4D);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub open: bool,
    pub page: Page,
    pub focus: usize,
    /// 兩人各自正在編輯四格的角色（CATALOG 的索引）。
    pub editing: [usize; 2],
    /// 重綁中的欄位（玩家、欄）與是否已放開所有鍵。
    binding: Option<(usize, usize)>,
    binding_armed: bool,
    /// 面板開著時按住的鍵。
    held: Vec<Scan>,
}

impl Default for Panel {
    fn default() -> Self {
        Panel { open: false, page: Page::Pads, focus: 0, editing: [0, 0], binding: None, binding_armed: false, held: Vec::new() }
    }
}

impl Panel {
    /// 開啟。`fighters` 是對戰中兩人的角色編號；在範圍內就預設編輯那名角色（Go 版相同）。
    pub fn open(&mut self, fighters: Option<[u16; 2]>) {
        self.open = true;
        self.binding = None;
        self.held.clear();
        if let Some(f) = fighters {
            for p in 0..2 {
                if (f[p] as usize) < CATALOG.len() {
                    self.editing[p] = f[p] as usize;
                }
            }
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.binding = None;
    }

    pub fn binding(&self) -> bool {
        self.binding.is_some()
    }

    /// 失去焦點：取消重綁。
    pub fn focus_lost(&mut self) -> Option<Effect> {
        self.held.clear();
        self.binding.take().map(|_| Effect::Notice("失去焦點，已取消重綁。".into()))
    }

    fn fields(&self) -> Vec<Field> {
        let mut out = Vec::new();
        match self.page {
            Page::Pads => {
                for p in 0..2 {
                    out.push(Field::Pad(p));
                    out.push(Field::Character(p));
                    out.extend((0..4).map(|s| Field::Slot(p, s)));
                }
            }
            Page::Keyboard => {
                for p in 0..2 {
                    out.extend((0..KEYBOARD_ACTIONS.len()).map(|a| Field::Key(p, a)));
                }
                out.push(Field::ResetKeyboard);
            }
        }
        out
    }

    /// 面板開著時的按鍵。`settings` 是目前生效的設定。
    pub fn key(&mut self, key: Scan, down: bool, settings: &Settings) -> Vec<Effect> {
        if !down {
            self.held.retain(|&k| k != key);
            if self.binding.is_some() && self.held.is_empty() {
                self.binding_armed = true;
            }
            return Vec::new();
        }
        if !self.held.contains(&key) {
            self.held.push(key);
        }
        if let Some((player, action)) = self.binding {
            if !self.binding_armed {
                return Vec::new();
            }
            if key == ESC {
                self.binding = None;
                return vec![Effect::Notice("已取消，保留原鍵位。".into())];
            }
            let name = if key == DELETE || key == BACKSPACE {
                ""
            } else {
                match scan_name(key) {
                    Some(n) => n,
                    None => return vec![Effect::Notice("此鍵為前端保留鍵或不支援，請換一個鍵。".into())],
                }
            };
            let mut s = settings.clone();
            return match s.bind_key(player, action, name) {
                Ok(()) => {
                    self.binding = None;
                    vec![Effect::Save(s)]
                }
                Err(e) => vec![Effect::Notice(e)],
            };
        }
        let count = self.fields().len();
        match key {
            ESC => return vec![Effect::Close],
            F8 => {
                self.page = if self.page == Page::Pads { Page::Keyboard } else { Page::Pads };
                self.focus = 0;
            }
            TAB | DOWN => self.focus = (self.focus + 1) % count,
            UP => self.focus = (self.focus + count - 1) % count,
            LEFT => return self.change(-1, settings),
            RIGHT | ENTER | PAD_ENTER => return self.change(1, settings),
            _ => {}
        }
        Vec::new()
    }

    fn change(&mut self, delta: i32, settings: &Settings) -> Vec<Effect> {
        let Some(&field) = self.fields().get(self.focus) else { return Vec::new() };
        match field {
            Field::Pad(player) => vec![Effect::CyclePad { player, delta }],
            Field::Character(p) => {
                let n = CATALOG.len() as i32;
                self.editing[p] = (self.editing[p] as i32 + delta).rem_euclid(n) as usize;
                Vec::new()
            }
            Field::Slot(p, slot) => {
                let c = &CATALOG[self.editing[p]];
                let mut s = settings.clone();
                let Some(v) = s.players[p].get_mut(c.id) else { return Vec::new() };
                let n = c.moves.len() as i64 + 1;
                v[slot] = (v[slot] + delta as i64).rem_euclid(n);
                vec![Effect::Save(s)]
            }
            Field::Key(p, a) => {
                self.binding = Some((p, a));
                // 觸發的鍵還按著：全部放開後才收新鍵。
                self.binding_armed = self.held.is_empty();
                vec![Effect::Notice(format!("第 {} 人{}：按新鍵，Delete 清空，Esc 取消。", p + 1, KEYBOARD_ACTIONS[a]))]
            }
            Field::ResetKeyboard => {
                let mut s = settings.clone();
                s.keyboard = keyboard_defaults();
                self.binding = None;
                vec![Effect::Save(s), Effect::Notice("兩人鍵盤已還原預設。".into())]
            }
        }
    }

    /// 畫面板。`pads` 是兩人目前的手把名稱。
    pub fn draw(&self, o: &mut Overlay, settings: &Settings, pads: &[Option<String>; 2], notice: Option<&str>) {
        const WHITE: u32 = 0xFFFF_FFFF;
        const DIM: u32 = 0xFFB0_B8C8;
        const GOLD: u32 = 0xFFFF_D45A;
        o.rect(0, 0, W as i32, H as i32, 0xD810_141C);
        o.text(40.0, 22.0, 30.0, "控制與快捷設定", WHITE);
        let tabs = [(Page::Pads, "手把／角色四格"), (Page::Keyboard, "鍵盤組態")];
        let mut x = 330.0;
        for (page, label) in tabs {
            let w = crate::text::text_width(22.0, label) + 28.0;
            if self.page == page {
                o.rect(x as i32, 24, w as i32, 36, 0xFF3A_4A6A);
            }
            o.frame(x as i32, 24, w as i32, 36, 2, 0xFF6A_7A9A);
            o.text(x + 14.0, 28.0, 22.0, label, if self.page == page { WHITE } else { DIM });
            x += w + 12.0;
        }
        o.text(x + 6.0, 30.0, 18.0, "F8 換頁", DIM);
        let fields = self.fields();
        let focused = fields.get(self.focus).copied();
        let row = |o: &mut Overlay, f: Field, x: i32, y: i32, w: i32, h: i32, label: &str, value: &str| {
            let on = focused == Some(f);
            o.rect(x, y, w, h, if on { 0xFF2E_4A80 } else { 0x9020_2838 });
            if on {
                o.frame(x, y, w, h, 2, GOLD);
            }
            let size = (h as f32 * 0.62).min(22.0);
            let top = y as f32 + (h as f32 - size * 1.4) / 2.0;
            o.text(x as f32 + 10.0, top, size, label, DIM);
            o.text(x as f32 + 110.0, top, size, value, if on { GOLD } else { WHITE });
        };
        match self.page {
            Page::Pads => {
                for p in 0..2 {
                    let x = 40 + p as i32 * 450;
                    o.text(x as f32, 84.0, 24.0, &format!("第 {} 人", p + 1), GOLD);
                    let pad = pads[p].as_deref().unwrap_or("未指派手把");
                    row(o, Field::Pad(p), x, 124, 430, 44, "手把", pad);
                    let c = &CATALOG[self.editing[p]];
                    row(o, Field::Character(p), x, 184, 430, 44, "角色", c.name);
                    let slots = settings.players[p].get(c.id).copied().unwrap_or([0; 4]);
                    for (i, &m) in slots.iter().enumerate() {
                        let name = if m > 0 { c.moves[m as usize - 1] } else { "未綁定" };
                        let key = &settings.keyboard[p][10 + i];
                        let label = if key.is_empty() { SLOTS[i].to_string() } else { format!("{}／{}", SLOTS[i], key_label(key)) };
                        row(o, Field::Slot(p, i), x, 244 + i as i32 * 54, 430, 44, &label, name);
                    }
                }
                o.text(40.0, 480.0, 18.0, "快捷以原版輸入序列出招；目前只開放斬的四招，其他角色的快捷尚未驗證。", DIM);
            }
            Page::Keyboard => {
                for p in 0..2 {
                    let x = 40 + p as i32 * 450;
                    o.text(x as f32, 76.0, 22.0, &format!("第 {} 人鍵盤", p + 1), GOLD);
                    for (a, label) in KEYBOARD_ACTIONS.iter().enumerate() {
                        let value = if self.binding == Some((p, a)) {
                            "按下新鍵；Esc 取消".to_string()
                        } else {
                            key_label(&settings.keyboard[p][a])
                        };
                        row(o, Field::Key(p, a), x, 110 + a as i32 * 34, 430, 30, label, &value);
                    }
                }
                row(o, Field::ResetKeyboard, 40, 594, 430, 34, "還原", "兩人鍵盤還原預設");
            }
        }
        let help = if self.binding.is_some() {
            "先放開所有鍵，再按新鍵；Delete 清空，Esc 取消。衝突不覆寫。"
        } else {
            "Tab／↑↓ 選欄位；←→／Enter 變更；F8 換頁；Esc 或 F10 關閉。"
        };
        o.text(40.0, 642.0, 18.0, help, DIM);
        if let Some(n) = notice {
            o.text(40.0, 674.0, 20.0, n, GOLD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(p: &mut Panel, s: &Settings, k: Scan) -> Vec<Effect> {
        let e = p.key(k, true, s);
        p.key(k, false, s);
        e
    }

    #[test]
    fn navigation_and_slots() {
        let s = Settings::default();
        let mut p = Panel::default();
        p.open(Some([1, 9]));
        assert_eq!(p.editing, [1, 9]);
        // 第 1 人：手把、角色、四格。手把欄左右送命令。
        assert_eq!(press(&mut p, &s, RIGHT), vec![Effect::CyclePad { player: 0, delta: 1 }]);
        press(&mut p, &s, TAB);
        assert!(press(&mut p, &s, LEFT).is_empty());
        assert_eq!(p.editing[0], 0);
        press(&mut p, &s, DOWN);
        // 斬第 1 格預設天雷斬（1），右鍵變 2。
        let e = press(&mut p, &s, RIGHT);
        let Effect::Save(n) = &e[0] else { panic!("{e:?}") };
        assert_eq!(n.players[0]["jaan"][0], 2);
        // 左鍵從 1 回到 0（空），再左鍵到最後一招。
        let e = press(&mut p, &s, LEFT);
        let Effect::Save(n) = &e[0] else { panic!() };
        assert_eq!(n.players[0]["jaan"][0], 0);
        let e = press(&mut p, n, LEFT);
        let Effect::Save(n) = &e[0] else { panic!() };
        assert_eq!(n.players[0]["jaan"][0], CATALOG[0].moves.len() as i64);
        // 上鍵從第 0 欄繞到最後。
        p.focus = 0;
        press(&mut p, &s, UP);
        assert_eq!(p.focus, 11);
        assert_eq!(press(&mut p, &s, ESC), vec![Effect::Close]);
    }

    #[test]
    fn rebinding() {
        let s = Settings::default();
        let mut p = Panel::default();
        p.open(None);
        press(&mut p, &s, F8);
        assert_eq!(p.page, Page::Keyboard);
        // 第 1 人「上」（第 1 欄）。Enter 還按著時不收鍵。
        press(&mut p, &s, DOWN);
        let e = p.key(ENTER, true, &s);
        assert!(matches!(&e[0], Effect::Notice(n) if n.contains("第 1 人上")));
        assert!(p.binding());
        assert!(p.key(Scan::new(0x13), true, &s).is_empty(), "Enter 未放開就收了鍵");
        p.key(Scan::new(0x13), false, &s);
        p.key(ENTER, false, &s);
        // 已被第 2 人用的鍵：衝突，不覆寫。
        let e = press(&mut p, &s, Scan::ext(0x1C));
        assert!(matches!(&e[0], Effect::Notice(_)), "{e:?}");
        assert!(p.binding());
        // 保留鍵 F10：不支援。
        let e = press(&mut p, &s, Scan::new(0x44));
        assert!(matches!(&e[0], Effect::Notice(n) if n.contains("保留")));
        // R 鍵：成功。
        let e = press(&mut p, &s, Scan::new(0x13));
        let Effect::Save(n) = &e[0] else { panic!("{e:?}") };
        assert_eq!(n.keyboard[0][1], "R");
        assert!(!p.binding());
        // 再進重綁，Delete 清空。
        let e = p.key(ENTER, true, &n);
        assert!(matches!(&e[0], Effect::Notice(_)));
        p.key(ENTER, false, &n);
        let e = press(&mut p, &n, DELETE);
        let Effect::Save(m) = &e[0] else { panic!("{e:?}") };
        assert_eq!(m.keyboard[0][1], "");
        // Esc 取消重綁，不關面板。
        p.key(ENTER, true, &m);
        p.key(ENTER, false, &m);
        assert_eq!(press(&mut p, &m, ESC), vec![Effect::Notice("已取消，保留原鍵位。".into())]);
        assert!(p.open && !p.binding());
        // 還原預設是最後一欄。
        p.focus = 28;
        let e = press(&mut p, &m, ENTER);
        let Effect::Save(d) = &e[0] else { panic!() };
        assert_eq!(d.keyboard, keyboard_defaults());
    }

    #[test]
    fn draws_both_pages() {
        let s = Settings::default();
        let mut p = Panel::default();
        p.open(None);
        let mut a = Overlay::default();
        p.draw(&mut a, &s, &[Some("Test Pad".into()), None], Some("提示"));
        press(&mut p, &s, F8);
        let mut b = Overlay::default();
        p.draw(&mut b, &s, &[None, None], None);
        assert!(a.pixels != b.pixels);
        assert!(a.pixels.iter().all(|&x| x >> 24 != 0), "面板底色要蓋住整個畫面");
    }
}
