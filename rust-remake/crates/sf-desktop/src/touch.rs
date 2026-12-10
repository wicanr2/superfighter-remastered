//! 觸控按鈕（規格 056 A2）。配置照 `docs/images/android-touch-layout.svg` 第 2 版，使用者於
//! 2026-12-10 確認。
//!
//! - 配置依視窗比例自動選：4:3 畫面兩側的空白放得下按鈕時放在空白（手機式）；放不下時改成半透明疊在
//!   畫面下方兩角（平板式），暫停與選單鈕降到計時與生命列之下。
//! - 尺寸以 dp 計，視窗的 scale_factor 就是每 dp 的像素數。兩側空白略窄時整組縮小，最小到
//!   [`MIN_SIDE_SCALE`] 倍。
//! - 十字鍵：手指按下時要落在外框內；之後滑出外框仍照角度算。離中心在死區內是中立，其餘依角度分八格，
//!   每格 45°，所以按在兩臂之間就是斜角。
//! - 按鈕：按下時要落在判定範圍內（畫出的圓放大 [`HIT`] 倍）。滑出判定範圍就放開，滑進別的按鈕不算按下。
//! - 每根手指各自追蹤。沒有手指按住任何控制項時是中立。
//! - 暫停鈕按下即送 [`Front::Pause`]；選單鈕打開觸控選單並暫停，選單項目在手指放開時生效。
//! - 觸控層只產生 [`Pad`] 與 [`Front`]，不碰遊戲狀態；遊戲看到的仍是原版按鍵（[`crate::router`]）。

use ab_glyph::{point, Font, ScaleFont};

use crate::host::Front;
use crate::pad::stick_direction;
use crate::router::Pad;
use crate::screen::Placement;
use crate::text::{font, over, scale, text_width};

/// 手機式兩側空白至少要這麼寬（dp）才用原尺寸：右側拳鈕左緣到螢幕右緣 181 dp，留 3 dp。
const SIDE_DP: f32 = 184.0;
/// 兩側空白放按鈕時最多縮到這個倍數，再小就改用平板式。
pub const MIN_SIDE_SCALE: f32 = 0.85;
/// 按鈕的判定範圍是畫出來的圓放大這個倍數。
pub const HIT: f32 = 1.15;

/// 十字鍵以外的控制項。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Punch,
    Kick,
    /// 快捷 1–4（0–3）。
    Quick(usize),
    Pause,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

impl Circle {
    fn contains(&self, x: f32, y: f32, k: f32) -> bool {
        (x - self.x).hypot(y - self.y) <= self.r * k
    }
}

/// 十字鍵：中心、外框半寬、臂的半寬與死區半徑（像素）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dpad {
    pub x: f32,
    pub y: f32,
    pub half: f32,
    pub arm: f32,
    pub dead: f32,
}

impl Dpad {
    fn contains(&self, x: f32, y: f32) -> bool {
        (x - self.x).abs() <= self.half && (y - self.y).abs() <= self.half
    }

    /// 觸點換成八方向，`dy` 向下為正。
    pub fn direction(&self, x: f32, y: f32) -> (i8, i8) {
        let (dx, dy) = (x - self.x, y - self.y);
        let r = dx.hypot(dy);
        if r <= self.dead {
            return (0, 0);
        }
        stick_direction(dx / r, dy / r).unwrap_or((0, 0))
    }
}

/// 一種視窗大小的按鈕位置（像素）。
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub w: u32,
    pub h: u32,
    /// 平板式：疊在畫面上。
    pub overlay: bool,
    /// 每 dp 的像素數（視窗的 scale_factor）。
    pub dp: f32,
    /// 每 dp 的像素數乘上縮小倍數。
    pub unit: f32,
    pub dpad: Dpad,
    pub buttons: Vec<(Control, Circle)>,
}

impl Layout {
    /// `dp` 是每 dp 的像素數（視窗的 scale_factor）。
    pub fn new(w: u32, h: u32, dp: f32) -> Layout {
        let (wf, hf) = (w as f32, h as f32);
        let dp = dp.max(0.5);
        let side = Placement::fit(w.max(1), h.max(1)).x as f32 / dp;
        let s = (side / SIDE_DP).min(1.0);
        let overlay = s < MIN_SIDE_SCALE;
        let u = if overlay { dp } else { dp * s };
        // 設計稿的位置（dp）：從左緣、右緣、下緣量。
        let left = |x: f32| x * u;
        let right = |x: f32| wf - x * u;
        let bottom = |y: f32| hf - y * u;
        let top = if overlay { (hf * 0.27).max(42.0 * u) } else { 42.0 * u };
        let c = |x: f32, y: f32, r: f32| Circle { x, y, r: r * u };
        let buttons = vec![
            (Control::Punch, c(right(141.0), bottom(76.0), 40.0)),
            (Control::Kick, c(right(50.0), bottom(76.0), 40.0)),
            (Control::Quick(0), c(right(130.0), bottom(229.0), 30.0)),
            (Control::Quick(1), c(right(53.0), bottom(229.0), 30.0)),
            (Control::Quick(2), c(right(130.0), bottom(160.0), 30.0)),
            (Control::Quick(3), c(right(53.0), bottom(160.0), 30.0)),
            (Control::Pause, c(right(38.0), top, 24.0)),
            (Control::Menu, c(left(76.0), top, 24.0)),
        ];
        let dpad = Dpad { x: left(103.0), y: bottom(122.0), half: 70.5 * u, arm: 25.0 * u, dead: 13.0 * u };
        Layout { w, h, overlay, dp, unit: u, dpad, buttons }
    }

    pub fn circle(&self, c: Control) -> Circle {
        self.buttons.iter().find(|(k, _)| *k == c).map(|(_, c)| *c).expect("每個控制項都有位置")
    }

    /// 觸點下的按鈕；判定範圍重疊時取最近的。`hidden` 時只剩選單鈕。
    fn button_at(&self, x: f32, y: f32, hidden: bool) -> Option<Control> {
        self.buttons
            .iter()
            .filter(|(c, b)| (!hidden || *c == Control::Menu) && b.contains(x, y, HIT))
            .min_by(|a, b| {
                let d = |c: &Circle| (x - c.x).hypot(y - c.y);
                d(&a.1).total_cmp(&d(&b.1))
            })
            .map(|(c, _)| *c)
    }

    /// 觸控選單：外框與各項目的矩形（x0、y0、x1、y1）。
    fn menu(&self) -> ([f32; 4], Vec<[f32; 4]>) {
        let (wf, hf) = (self.w as f32, self.h as f32);
        // 選單以 dp 為準，太矮的螢幕整體縮小。
        let height_dp = 20.0 + 44.0 + ITEMS * 52.0 + (ITEMS - 1.0) * 12.0 + 20.0;
        let u = self.dp.min(hf * 0.94 / height_dp);
        let pw = (380.0 * u).min(wf * 0.8);
        let ph = height_dp * u;
        let (x0, y0) = ((wf - pw) / 2.0, (hf - ph) / 2.0);
        let items = (0..ITEMS as usize)
            .map(|i| {
                let y = y0 + (20.0 + 44.0 + i as f32 * 64.0) * u;
                [x0 + 20.0 * u, y, x0 + pw - 20.0 * u, y + 52.0 * u]
            })
            .collect();
        ([x0, y0, x0 + pw, y0 + ph], items)
    }

    fn menu_item_at(&self, x: f32, y: f32) -> Option<usize> {
        self.menu().1.iter().position(|r| x >= r[0] && x <= r[2] && y >= r[1] && y <= r[3])
    }
}

/// 觸控選單的項目數。
const ITEMS: f32 = 5.0;

/// 手指的觸控階段（winit 的 Cancelled 當作放開）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Move,
    End,
}

/// 一根手指按住的東西。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hold {
    /// 十字鍵與目前觸點。
    Dpad(f32, f32),
    Button(Control),
    /// 選單項目，放開時生效。
    Item(usize),
    /// 沒按到東西，或滑出了按鈕。
    Idle,
}

/// 畫面上要畫的狀態；相同就不重畫。
#[derive(Clone, Debug, PartialEq)]
struct Look {
    dir: (i8, i8),
    pressed: Vec<Control>,
    menu: bool,
    hidden: bool,
    item: Option<usize>,
}

/// 觸控按鈕的狀態。
#[derive(Default)]
pub struct Touch {
    layout: Option<Layout>,
    fingers: Vec<(u64, Hold)>,
    menu: bool,
    hidden: bool,
    layer: Layer,
}

impl Touch {
    /// 視窗大小或密度改變：重新配置，按住中的手指全部放開。
    pub fn resize(&mut self, w: u32, h: u32, dp: f32) {
        let l = Layout::new(w, h, dp);
        if self.layout.as_ref() != Some(&l) {
            self.layout = Some(l);
            self.fingers.clear();
            self.layer.look = None;
        }
    }

    pub fn layout(&self) -> Option<&Layout> {
        self.layout.as_ref()
    }

    /// 視窗被收回或失焦：之後收不到放開，當作全部放開。
    pub fn reset(&mut self) {
        self.fingers.clear();
    }

    pub fn menu_open(&self) -> bool {
        self.menu
    }

    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// 一根手指的事件，回傳要前端做的事。沒有 Start 的手指（例如手把搖桿被當成觸控移動）不理會。
    pub fn event(&mut self, id: u64, phase: Phase, x: f32, y: f32) -> Vec<Front> {
        let Some(l) = self.layout.clone() else { return Vec::new() };
        let mut out = Vec::new();
        match phase {
            Phase::Start => {
                self.fingers.retain(|f| f.0 != id);
                let hold = if self.menu {
                    match l.menu_item_at(x, y) {
                        Some(i) => Hold::Item(i),
                        None if l.button_at(x, y, true) == Some(Control::Menu) => {
                            self.menu = false;
                            out.push(Front::Menu(false));
                            Hold::Button(Control::Menu)
                        }
                        None => Hold::Idle,
                    }
                } else {
                    let dpad_taken = self.fingers.iter().any(|f| matches!(f.1, Hold::Dpad(..)));
                    match l.button_at(x, y, self.hidden) {
                        Some(Control::Pause) => {
                            out.push(Front::Pause);
                            Hold::Button(Control::Pause)
                        }
                        Some(Control::Menu) => {
                            self.menu = true;
                            for f in &mut self.fingers {
                                f.1 = Hold::Idle;
                            }
                            out.push(Front::Menu(true));
                            Hold::Button(Control::Menu)
                        }
                        Some(c) => Hold::Button(c),
                        None if !self.hidden && !dpad_taken && l.dpad.contains(x, y) => Hold::Dpad(x, y),
                        None => Hold::Idle,
                    }
                };
                self.fingers.push((id, hold));
            }
            Phase::Move => {
                if let Some(f) = self.fingers.iter_mut().find(|f| f.0 == id) {
                    match f.1 {
                        Hold::Dpad(..) => f.1 = Hold::Dpad(x, y),
                        Hold::Button(c) if !l.circle(c).contains(x, y, HIT) => f.1 = Hold::Idle,
                        Hold::Item(i) if l.menu_item_at(x, y) != Some(i) => f.1 = Hold::Idle,
                        _ => {}
                    }
                }
            }
            Phase::End => {
                if let Some(pos) = self.fingers.iter().position(|f| f.0 == id) {
                    let (_, hold) = self.fingers.remove(pos);
                    if let Hold::Item(i) = hold {
                        if self.menu && l.menu_item_at(x, y) == Some(i) {
                            self.choose(i, &mut out);
                        }
                    }
                }
            }
        }
        out
    }

    /// 選了選單項目：先關選單（回到開選單前的暫停狀態），再做該項。
    fn choose(&mut self, i: usize, out: &mut Vec<Front>) {
        self.menu = false;
        for f in &mut self.fingers {
            f.1 = Hold::Idle;
        }
        out.push(Front::Menu(false));
        match i {
            1 => out.push(Front::Training),
            2 => out.push(Front::Hd),
            3 => out.push(Front::Panel),
            4 => self.hidden = !self.hidden,
            _ => {}
        }
    }

    /// 目前按住的狀態。
    pub fn pad(&self) -> Pad {
        let mut p = Pad::default();
        if let Some(l) = &self.layout {
            for (_, h) in &self.fingers {
                match *h {
                    Hold::Dpad(x, y) => (p.dx, p.dy) = l.dpad.direction(x, y),
                    Hold::Button(Control::Punch) => p.punch = true,
                    Hold::Button(Control::Kick) => p.kick = true,
                    Hold::Button(Control::Quick(i)) => p.quick[i] = true,
                    _ => {}
                }
            }
        }
        p.neutral = (p.dx, p.dy) == (0, 0) && !p.punch && !p.kick && !p.quick.contains(&true);
        p
    }

    fn look(&self) -> Look {
        let mut pressed = Vec::new();
        let mut item = None;
        for (_, h) in &self.fingers {
            match *h {
                Hold::Button(c) => pressed.push(c),
                Hold::Item(i) => item = Some(i),
                _ => {}
            }
        }
        let p = self.pad();
        Look { dir: (p.dx, p.dy), pressed, menu: self.menu, hidden: self.hidden, item }
    }

    /// 把觸控按鈕疊到視窗畫面（每點 0x00RRGGBB，寬 `w`）。`live` 為假時（雙打的對戰）按鈕變淡。
    pub fn draw(&mut self, dst: &mut [u32], w: u32, h: u32, live: bool) {
        let Some(l) = self.layout.clone() else { return };
        if (l.w, l.h) != (w, h) || dst.len() < (w * h) as usize {
            return;
        }
        let look = self.look();
        if self.layer.look.as_ref() != Some(&look) || self.layer.w != w || self.layer.h != h {
            self.layer.render(&l, &look);
        }
        let base = if l.overlay { 0.7 } else { 1.0 };
        let dim = base * if live { 1.0 } else { 0.35 };
        for b in &self.layer.boxes {
            let k = ((if b.dim { dim } else { 1.0 }) * 256.0) as u32;
            for y in b.y0..b.y1 {
                let row = y * w as usize;
                for x in b.x0..b.x1 {
                    let src = self.layer.px[row + x];
                    if src >> 24 != 0 {
                        dst[row + x] = mix(dst[row + x], src, k);
                    }
                }
            }
        }
    }
}

/// `src`（ARGB）乘上 `k`/256 的透明度疊到 `dst`（0RGB）上。
fn mix(dst: u32, src: u32, k: u32) -> u32 {
    let a = ((src >> 24) * k) >> 8;
    if a == 0 {
        return dst;
    }
    let c = |sh: u32| (((src >> sh) & 0xFF) * a + ((dst >> sh) & 0xFF) * (255 - a)) / 255;
    (c(16) << 16) | (c(8) << 8) | c(0)
}

/// 一塊要疊上去的範圍（像素，不含 `x1`、`y1`）。
struct Area {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    /// 會依平板式與雙打變淡；選單不變淡。
    dim: bool,
}

/// 視窗大小的觸控層（每點 0xAARRGGBB，不預乘），只有 `boxes` 內有內容。
#[derive(Default)]
struct Layer {
    w: u32,
    h: u32,
    px: Vec<u32>,
    boxes: Vec<Area>,
    look: Option<Look>,
}

const WHITE_FILL: u32 = 0x38FF_FFFF;
const WHITE_PRESSED: u32 = 0x80FF_FFFF;
const STROKE: u32 = 0x99FF_FFFF;
const ICON: u32 = 0xEEFF_FFFF;
const LABEL: u32 = 0xFFFF_FFFF;
const PUNCH: (u32, u32) = (0x73E0_533D, 0xC8E0_533D);
const KICK: (u32, u32) = (0x733D_7FE0, 0xC83D_7FE0);
const QUICK: (u32, u32) = (0x59F0_C040, 0xB4F0_C040);

impl Layer {
    fn render(&mut self, l: &Layout, look: &Look) {
        if (self.w, self.h) != (l.w, l.h) {
            self.w = l.w;
            self.h = l.h;
            self.px = vec![0; (l.w * l.h) as usize];
        } else {
            for b in std::mem::take(&mut self.boxes) {
                for y in b.y0..b.y1 {
                    let row = y * self.w as usize;
                    self.px[row + b.x0..row + b.x1].fill(0);
                }
            }
        }
        self.boxes.clear();
        self.look = Some(look.clone());
        let u = l.unit;
        let bw = (2.0 * u / 2.625 * 1.5).max(1.5);
        if !look.hidden {
            self.dpad(&l.dpad, look.dir, bw);
            for (c, b) in &l.buttons {
                let down = look.pressed.contains(c);
                match *c {
                    Control::Punch => self.round_button(b, if down { PUNCH.1 } else { PUNCH.0 }, "拳", 0.72, bw),
                    Control::Kick => self.round_button(b, if down { KICK.1 } else { KICK.0 }, "腳", 0.72, bw),
                    Control::Quick(i) => {
                        let label = ["1", "2", "3", "4"][i];
                        self.round_button(b, if down { QUICK.1 } else { QUICK.0 }, label, 0.8, bw)
                    }
                    Control::Pause => {
                        self.round_button(b, if down { WHITE_PRESSED } else { WHITE_FILL }, "", 0.0, bw);
                        let (bwid, bh) = (b.r * 0.19, b.r * 0.8);
                        for dx in [-b.r * 0.22, b.r * 0.22] {
                            let (cx, cy) = (b.x + dx, b.y);
                            self.shape(cx - bwid, cy - bh / 2.0, cx + bwid, cy + bh / 2.0, |x, y| rect_sd(x, y, cx, cy, bwid / 2.0, bh / 2.0), |_, _| ICON, ICON, 0.0, true);
                        }
                    }
                    Control::Menu => {}
                }
            }
        }
        if let Some((_, b)) = l.buttons.iter().find(|(c, _)| *c == Control::Menu) {
            let down = look.pressed.contains(&Control::Menu) || look.menu;
            self.round_button(b, if down { WHITE_PRESSED } else { WHITE_FILL }, "", 0.0, bw);
            for k in [-1.0f32, 0.0, 1.0] {
                let (cx, cy, hw, hh) = (b.x, b.y + k * b.r * 0.28, b.r * 0.47, b.r * 0.07);
                self.shape(cx - hw, cy - hh, cx + hw, cy + hh, |x, y| rect_sd(x, y, cx, cy, hw, hh), |_, _| ICON, ICON, 0.0, true);
            }
        }
        if look.menu {
            self.menu(l, look);
        }
    }

    /// 疊一個形狀：`sd` 是到邊界的有號距離（內部為負），邊界以內 `bw` 的帶狀用 `stroke`，其餘用 `fill`。
    #[allow(clippy::too_many_arguments)]
    fn shape(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        sd: impl Fn(f32, f32) -> f32,
        fill: impl Fn(f32, f32) -> u32,
        stroke: u32,
        bw: f32,
        dim: bool,
    ) {
        let (w, h) = (self.w as f32, self.h as f32);
        let xa = (x0 - 1.0).floor().clamp(0.0, w) as usize;
        let ya = (y0 - 1.0).floor().clamp(0.0, h) as usize;
        let xb = (x1 + 2.0).ceil().clamp(0.0, w) as usize;
        let yb = (y1 + 2.0).ceil().clamp(0.0, h) as usize;
        if xa >= xb || ya >= yb {
            return;
        }
        for y in ya..yb {
            for x in xa..xb {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let d = sd(px, py);
                if d >= 0.5 {
                    continue;
                }
                let cov = (0.5 - d).min(1.0);
                let colour = if d > -bw { stroke } else { fill(px, py) };
                let a = ((colour >> 24) as f32 * cov).round() as u32;
                let p = &mut self.px[y * self.w as usize + x];
                *p = over(*p, colour, a);
            }
        }
        self.boxes.push(Area { x0: xa, y0: ya, x1: xb, y1: yb, dim });
    }

    fn round_button(&mut self, b: &Circle, fill: u32, label: &str, size: f32, bw: f32) {
        let (cx, cy, r) = (b.x, b.y, b.r);
        self.shape(cx - r, cy - r, cx + r, cy + r, |x, y| (x - cx).hypot(y - cy) - r, |_, _| fill, STROKE, bw, true);
        if !label.is_empty() {
            self.text(cx, cy, r * size, label, LABEL, true);
        }
    }

    fn dpad(&mut self, d: &Dpad, dir: (i8, i8), bw: f32) {
        let (cx, cy, h, a) = (d.x, d.y, d.half, d.arm);
        // 外框（淡）：手指按下時要落在這個範圍內。
        let rad = h * 0.11;
        self.shape(cx - h, cy - h, cx + h, cy + h, |x, y| round_rect_sd(x, y, cx, cy, h, h, rad), |_, _| 0x10FF_FFFF, 0x40FF_FFFF, 1.0, true);
        // 十字：按著的方向臂變亮。
        let lit = move |x: f32, y: f32| {
            let on = (dir.1 < 0 && y < cy - a) || (dir.1 > 0 && y > cy + a) || (dir.0 < 0 && x < cx - a) || (dir.0 > 0 && x > cx + a);
            if on {
                WHITE_PRESSED
            } else {
                WHITE_FILL
            }
        };
        let cross = move |x: f32, y: f32| rect_sd(x, y, cx, cy, a, h).min(rect_sd(x, y, cx, cy, h, a));
        self.shape(cx - h, cy - h, cx + h, cy + h, cross, lit, STROKE, bw, true);
        // 四個方向的三角形與四角的斜向小三角形。
        let t = a * 0.62;
        let arrows = [
            [(cx, cy - h + a * 0.35), (cx - t, cy - h + a * 0.35 + t * 1.2), (cx + t, cy - h + a * 0.35 + t * 1.2)],
            [(cx, cy + h - a * 0.35), (cx - t, cy + h - a * 0.35 - t * 1.2), (cx + t, cy + h - a * 0.35 - t * 1.2)],
            [(cx - h + a * 0.35, cy), (cx - h + a * 0.35 + t * 1.2, cy - t), (cx - h + a * 0.35 + t * 1.2, cy + t)],
            [(cx + h - a * 0.35, cy), (cx + h - a * 0.35 - t * 1.2, cy - t), (cx + h - a * 0.35 - t * 1.2, cy + t)],
        ];
        for tri in arrows {
            self.polygon(&tri, 0xCCFF_FFFF);
        }
        let k = h * 0.78;
        let s = a * 0.42;
        for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let tip = (cx + sx * k, cy + sy * k);
            let tri = [tip, (tip.0 - sx * s * 1.6, tip.1), (tip.0, tip.1 - sy * s * 1.6)];
            self.polygon(&tri, 0x99FF_FFFF);
        }
    }

    fn polygon(&mut self, v: &[(f32, f32)], argb: u32) {
        let x0 = v.iter().map(|p| p.0).fold(f32::MAX, f32::min);
        let x1 = v.iter().map(|p| p.0).fold(f32::MIN, f32::max);
        let y0 = v.iter().map(|p| p.1).fold(f32::MAX, f32::min);
        let y1 = v.iter().map(|p| p.1).fold(f32::MIN, f32::max);
        let pts: Vec<(f32, f32)> = v.to_vec();
        self.shape(x0, y0, x1, y1, move |x, y| convex_sd(x, y, &pts), |_, _| argb, argb, 0.0, true);
    }

    fn menu(&mut self, l: &Layout, look: &Look) {
        let (outer, items) = l.menu();
        let [x0, y0, x1, y1] = outer;
        let (cx, cy, hw, hh) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let item_h = items[0][3] - items[0][1];
        let bw = (item_h / 26.0).max(1.5);
        self.shape(x0, y0, x1, y1, |x, y| round_rect_sd(x, y, cx, cy, hw, hh, item_h * 0.2), |_, _| 0xEC10_141C, 0xFFFF_D45A, bw, false);
        self.text(cx, y0 + item_h * 0.85, item_h * 0.42, "選單", 0xFFFF_D45A, false);
        let labels = ["繼續遊戲", "練習模式（開／關）", "原貌／HD 切換", "設定面板（要接實體鍵盤）", if look.hidden { "顯示觸控按鈕" } else { "隱藏觸控按鈕" }];
        for (i, r) in items.iter().enumerate() {
            let fill = if look.item == Some(i) { 0xFF4A_5570 } else { 0xFF2A_3140 };
            let (icx, icy, ihw, ihh) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0, (r[2] - r[0]) / 2.0, (r[3] - r[1]) / 2.0);
            self.shape(r[0], r[1], r[2], r[3], |x, y| round_rect_sd(x, y, icx, icy, ihw, ihh, ihh * 0.3), |_, _| fill, 0xFF5A_6680, 1.0, false);
            self.text(icx, icy, item_h * 0.38, labels[i], LABEL, false);
        }
    }

    /// 文字置中在 (`cx`, `cy`)，字身 `size` 像素。
    fn text(&mut self, cx: f32, cy: f32, size: f32, s: &str, argb: u32, dim: bool) {
        let f = font();
        let sc = scale(size);
        let sf = f.as_scaled(sc);
        let width = text_width(size, s);
        let top = cy - (sf.ascent() - sf.descent()) / 2.0;
        let baseline = top + sf.ascent();
        let mut pen = cx - width / 2.0;
        let mut prev = None;
        let (mut xa, mut ya, mut xb, mut yb) = (usize::MAX, usize::MAX, 0usize, 0usize);
        let (w, h) = (self.w as i32, self.h as i32);
        for c in s.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                pen += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(sc, point(pen.round(), baseline.round()));
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                let px = &mut self.px;
                o.draw(|gx, gy, cov| {
                    let (x, y) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if x < 0 || y < 0 || x >= w || y >= h {
                        return;
                    }
                    let a = ((argb >> 24) as f32 * cov.clamp(0.0, 1.0)).round() as u32;
                    let p = &mut px[y as usize * w as usize + x as usize];
                    *p = over(*p, argb, a);
                });
                xa = xa.min(b.min.x.max(0.0) as usize);
                ya = ya.min(b.min.y.max(0.0) as usize);
                xb = xb.max((b.max.x.ceil().max(0.0) as usize).min(self.w as usize));
                yb = yb.max((b.max.y.ceil().max(0.0) as usize).min(self.h as usize));
            }
            pen += sf.h_advance(id);
            prev = Some(id);
        }
        if xa < xb && ya < yb {
            self.boxes.push(Area { x0: xa, y0: ya, x1: xb, y1: yb, dim });
        }
    }
}

/// 中心 (`cx`, `cy`)、半寬 `hx`、半高 `hy` 的矩形的有號距離。
fn rect_sd(x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32) -> f32 {
    let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0)
}

fn round_rect_sd(x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    rect_sd(x, y, cx, cy, (hx - r).max(0.0), (hy - r).max(0.0)) - r
}

/// 凸多邊形的近似有號距離：到各邊所在直線的距離取最大（外側為正）。
fn convex_sd(x: f32, y: f32, v: &[(f32, f32)]) -> f32 {
    let n = v.len() as f32;
    let (gx, gy) = (v.iter().map(|p| p.0).sum::<f32>() / n, v.iter().map(|p| p.1).sum::<f32>() / n);
    let mut d = f32::MIN;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        let (ex, ey) = (b.0 - a.0, b.1 - a.1);
        let len = ex.hypot(ey).max(1e-6);
        let (mut nx, mut ny) = (ey / len, -ex / len);
        if (gx - a.0) * nx + (gy - a.1) * ny > 0.0 {
            nx = -nx;
            ny = -ny;
        }
        d = d.max((x - a.0) * nx + (y - a.1) * ny);
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    const DP: f32 = 2.625;

    fn phone() -> Touch {
        let mut t = Touch::default();
        t.resize(2400, 1080, DP);
        t
    }

    fn at(t: &Touch, c: Control) -> (f32, f32) {
        let b = t.layout().unwrap().circle(c);
        (b.x, b.y)
    }

    #[test]
    fn phone_buttons_sit_beside_the_picture() {
        let l = Layout::new(2400, 1080, DP);
        assert!(!l.overlay);
        let p = Placement::fit(2400, 1080);
        let (left, right) = (p.x as f32, (p.x + p.w) as f32);
        for (_, b) in &l.buttons {
            assert!(b.x + b.r <= left || b.x - b.r >= right, "{b:?}");
            assert!(b.y - b.r >= 0.0 && b.y + b.r <= 1080.0);
            // 都不小於 48 dp（快捷 60 dp、暫停 48 dp）。
            assert!(b.r * 2.0 >= 47.0 * DP * 0.99 * MIN_SIDE_SCALE);
        }
        assert!(l.dpad.x + l.dpad.half <= left);
        // 19.5:9 的手機空白較窄：整組縮小，仍在兩側。
        let n = Layout::new(2340, 1080, DP);
        assert!(!n.overlay && n.unit < DP && n.unit >= DP * MIN_SIDE_SCALE);
        let p = Placement::fit(2340, 1080);
        assert!(n.buttons.iter().all(|(_, b)| b.x + b.r <= p.x as f32 || b.x - b.r >= (p.x + p.w) as f32));
    }

    #[test]
    fn tablet_and_wide_screens_overlay() {
        let t = Layout::new(2048, 1536, 2.0);
        assert!(t.overlay && t.unit == 2.0);
        // 暫停與選單鈕低於計時與生命列。
        assert!(t.circle(Control::Pause).y >= 1536.0 * 0.27 - 0.5);
        // 16:9 的空白太窄。
        assert!(Layout::new(1920, 1080, DP).overlay);
    }

    #[test]
    fn dpad_eight_ways_and_dead_zone() {
        let mut t = phone();
        let d = t.layout().unwrap().dpad;
        t.event(1, Phase::Start, d.x + 2.0, d.y - 1.0);
        assert_eq!(t.pad(), Pad { neutral: true, ..Pad::default() });
        for (fx, fy, want) in [(1.0, 0.0, (1, 0)), (1.0, 1.0, (1, 1)), (0.0, -1.0, (0, -1)), (-1.0, -1.0, (-1, -1)), (-1.0, 0.2, (-1, 0))] {
            t.event(1, Phase::Move, d.x + fx * d.half * 0.8, d.y + fy * d.half * 0.8);
            assert_eq!((t.pad().dx, t.pad().dy), want);
        }
        // 滑出外框仍照角度算。
        t.event(1, Phase::Move, d.x, d.y + d.half * 3.0);
        assert_eq!((t.pad().dx, t.pad().dy), (0, 1));
        t.event(1, Phase::End, 0.0, 0.0);
        assert!(t.pad().neutral);
        // 手指按下時在外框外：不是十字鍵。
        t.event(2, Phase::Start, d.x + d.half * 1.2, d.y);
        t.event(2, Phase::Move, d.x + d.half * 0.5, d.y);
        assert!(t.pad().neutral);
    }

    #[test]
    fn fingers_are_independent_and_slide_out_releases() {
        let mut t = phone();
        let d = t.layout().unwrap().dpad;
        let (px, py) = at(&t, Control::Punch);
        let (kx, ky) = at(&t, Control::Kick);
        t.event(10, Phase::Start, d.x + d.half * 0.7, d.y);
        t.event(11, Phase::Start, px, py);
        t.event(12, Phase::Start, kx, ky);
        let p = t.pad();
        assert_eq!((p.dx, p.dy, p.punch, p.kick, p.neutral), (1, 0, true, true, false));
        // 放開拳，方向與腳仍按著。
        t.event(11, Phase::End, px, py);
        assert_eq!((t.pad().dx, t.pad().punch, t.pad().kick), (1, false, true));
        // 腳的手指滑到拳上：滑出就放開，滑進拳不算按下。
        t.event(12, Phase::Move, px, py);
        assert!(!t.pad().kick && !t.pad().punch);
        // 沒有 Start 的手指（手把搖桿）不理會。
        t.event(99, Phase::Move, px, py);
        assert!(!t.pad().punch);
        t.event(10, Phase::End, 0.0, 0.0);
        assert!(t.pad().neutral);
        // 快捷 3。
        let (qx, qy) = at(&t, Control::Quick(2));
        t.event(13, Phase::Start, qx, qy);
        assert_eq!(t.pad().quick, [false, false, true, false]);
    }

    #[test]
    fn pause_and_menu() {
        let mut t = phone();
        let (sx, sy) = at(&t, Control::Pause);
        assert_eq!(t.event(1, Phase::Start, sx, sy), vec![Front::Pause]);
        assert_eq!(t.event(1, Phase::End, sx, sy), vec![]);
        // 按著拳時開選單：拳放開，選單暫停遊戲。
        let (px, py) = at(&t, Control::Punch);
        t.event(2, Phase::Start, px, py);
        let (mx, my) = at(&t, Control::Menu);
        assert_eq!(t.event(3, Phase::Start, mx, my), vec![Front::Menu(true)]);
        assert!(t.menu_open() && t.pad().neutral);
        t.event(3, Phase::End, mx, my);
        // 選「練習模式」：放開時才生效，先關選單再切換。
        let items = t.layout().unwrap().menu().1;
        let r = items[1];
        let (ix, iy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        assert_eq!(t.event(4, Phase::Start, ix, iy), vec![]);
        assert_eq!(t.event(4, Phase::End, ix, iy), vec![Front::Menu(false), Front::Training]);
        assert!(!t.menu_open());
        // 項目上按下、滑走再放開：不生效。
        t.event(5, Phase::Start, mx, my);
        t.event(5, Phase::End, mx, my);
        let r = t.layout().unwrap().menu().1[3];
        t.event(6, Phase::Start, (r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        t.event(6, Phase::Move, 1.0, 1.0);
        assert_eq!(t.event(6, Phase::End, 1.0, 1.0), vec![]);
        assert!(t.menu_open());
        // 再按選單鈕關選單。
        assert_eq!(t.event(7, Phase::Start, mx, my), vec![Front::Menu(false)]);
        t.event(7, Phase::End, mx, my);
        // 隱藏觸控按鈕：只剩選單鈕。
        t.event(8, Phase::Start, mx, my);
        t.event(8, Phase::End, mx, my);
        let r = t.layout().unwrap().menu().1[4];
        let (hx, hy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        t.event(9, Phase::Start, hx, hy);
        assert_eq!(t.event(9, Phase::End, hx, hy), vec![Front::Menu(false)]);
        assert!(t.hidden());
        t.event(10, Phase::Start, px, py);
        assert!(t.pad().neutral);
        assert_eq!(t.event(11, Phase::Start, sx, sy), vec![]);
    }

    #[test]
    fn draws_only_around_the_controls() {
        let mut t = phone();
        let (w, h) = (2400u32, 1080u32);
        let mut buf = vec![0x0010_2030u32; (w * h) as usize];
        t.draw(&mut buf, w, h, true);
        let px = |b: &[u32], (x, y): (f32, f32)| b[y as usize * w as usize + x as usize];
        // 畫面中央不動；拳鈕中心偏紅，按下時更紅。
        assert_eq!(px(&buf, (1200.0, 540.0)), 0x0010_2030);
        let punch = at(&t, Control::Punch);
        let idle = px(&buf, (punch.0 - t.layout().unwrap().circle(Control::Punch).r * 0.6, punch.1));
        assert!((idle >> 16) & 0xFF > 0x40, "{idle:06x}");
        t.event(1, Phase::Start, punch.0, punch.1);
        let mut buf2 = vec![0x0010_2030u32; (w * h) as usize];
        t.draw(&mut buf2, w, h, true);
        let lit = px(&buf2, (punch.0 - t.layout().unwrap().circle(Control::Punch).r * 0.6, punch.1));
        assert!((lit >> 16) & 0xFF > (idle >> 16) & 0xFF);
        // 雙打的對戰：變淡。
        let mut buf3 = vec![0x0010_2030u32; (w * h) as usize];
        t.draw(&mut buf3, w, h, false);
        let dim = px(&buf3, (punch.0 - t.layout().unwrap().circle(Control::Punch).r * 0.6, punch.1));
        assert!((dim >> 16) & 0xFF < (lit >> 16) & 0xFF);
    }
}
