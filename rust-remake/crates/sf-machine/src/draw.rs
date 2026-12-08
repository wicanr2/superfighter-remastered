//! 繪製事件（規格 053 D）：sf-game 的繪製函式在每次寫畫面緩衝或 A000h 之前，把這次寫入交給
//! [`crate::Host::draw_event`]。事件有兩部分：
//!
//! - [`DrawKind`]：畫的是什麼（背景、角色圖、影子、字圖……）與它的來源、位置、鏡像、裁切，
//!   給 HD 呈現層辨認用。
//! - [`Raster`]：原版迴圈的實際參數，照 16 位元位移繞回與段值逐列遞增。照它逐點重做，結果與
//!   原版的寫入相同，包括原版的裁切怪癖。
//!
//! 事件只描述，不改變遊戲狀態。[`Painter`] 依事件在影子記憶體重組畫面，用來驗證事件完整而正確。

use crate::memory::{linear, SIZE};
use crate::Machine;

/// 一點的寫法。來源 byte 為 `v`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// 原樣複製。
    Copy,
    /// 每 byte 一點；`v` 非 0 時寫 `v | or`。
    Or(u8),
    /// 每 byte 一點；`v` 非 0 時寫 `v + add`（8 位元繞回）。
    Add(u8),
    /// 每 byte 一點；低 4 位元非 0 時寫 `v | or`。
    Glyph(u8),
    /// 每 byte 兩點，高半位元在前；半位元非 0 時寫 `n | base`，0 透明。
    Packed(u8),
}

/// 原版一次繪製迴圈的參數。每列從來源讀 `count` byte，依 `ink` 寫到目的地；同列相鄰兩點的
/// 目的位移差是 `step`。位移都是 16 位元，在段內繞回。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raster {
    /// 第一列的來源段與位移。
    pub src: (u16, u16),
    /// 每列讀完後，來源位移再加的值（16 位元補數，可為負）。
    pub src_skip: u16,
    /// 每列之後來源段加的值。
    pub src_seg_step: u16,
    /// 第一列第一點的目的段與位移。
    pub dst: (u16, u16),
    /// 下一列起點位移相對這列起點的差。
    pub dst_row: u16,
    /// 每列之後目的段加的值（14h 是往下一列，FFECh 是往上一列）。
    pub dst_seg_step: u16,
    /// 同列相鄰兩點的位移差：1 或 FFFFh。
    pub step: u16,
    /// 每列讀的 byte 數，1–65536。
    pub count: u32,
    /// 列數。
    pub rows: u32,
    pub ink: Ink,
}

impl Raster {
    /// 逐點重做：`read` 讀來源 byte，`write` 收到每一個實際寫入的段、位移與值。
    pub fn run(&self, read: impl Fn(u16, u16) -> u8, mut write: impl FnMut(u16, u16, u8)) {
        let (mut sseg, mut si) = self.src;
        let (mut dseg, mut row) = self.dst;
        for _ in 0..self.rows {
            let mut d = row;
            for _ in 0..self.count {
                let v = read(sseg, si);
                si = si.wrapping_add(1);
                match self.ink {
                    Ink::Copy => write(dseg, d, v),
                    Ink::Or(c) if v != 0 => write(dseg, d, v | c),
                    Ink::Add(c) if v != 0 => write(dseg, d, v.wrapping_add(c)),
                    Ink::Glyph(c) if v & 0x0F != 0 => write(dseg, d, v | c),
                    Ink::Packed(base) => {
                        if v & 0xF0 != 0 {
                            write(dseg, d, v >> 4 | base);
                        }
                        d = d.wrapping_add(self.step);
                        if v & 0x0F != 0 {
                            write(dseg, d, v & 0x0F | base);
                        }
                    }
                    _ => {}
                }
                d = d.wrapping_add(self.step);
            }
            si = si.wrapping_add(self.src_skip);
            sseg = sseg.wrapping_add(self.src_seg_step);
            row = row.wrapping_add(self.dst_row);
            dseg = dseg.wrapping_add(self.dst_seg_step);
        }
    }
}

/// 兩名角色：0 是 P1，1 是 P2。
pub type Side = u8;

/// 角色圖的種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpritePart {
    /// 角色本體（141FAh／1439Bh）。
    Body,
    /// 依發射參數畫在身上的附帶圖（142C0h／14461h）。
    Attached,
    /// 飛行道具（1453Ch）。
    Projectile,
}

/// 一張角色圖（角色圖檔內的 4 位元圖）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sprite {
    pub side: Side,
    pub part: SpritePart,
    /// 圖號（動作格的圖號欄位或發射參數）。
    pub sprite: u8,
    /// 圖的段與位移，指向 2 byte 表頭（寬、高）。
    pub image: (u16, u16),
    /// 圖左上角的場景 x 與畫面 y（裁切前；y 可為負）。
    pub x: u16,
    pub y: i16,
    /// blit 入口的畫面緩衝位移：裁切後、翻轉調整前的左上角（y × 320 + 畫面 x）。
    pub origin: u16,
    /// 鏡頭 x（ds:1332h）。
    pub camera: u16,
    /// 旗標 bit 6 左右翻轉、bit 7 上下翻轉。
    pub flags: u8,
    /// 原版算出的上、左、右裁切量。
    pub top: u8,
    pub left: u8,
    pub right: u8,
    /// 色號基底（C0h、D0h、E0h、F0h）。
    pub colour: u8,
}

/// 畫的是什麼。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawKind {
    /// 13E09h（開場，`scroll` 為垂直位移）或 13DE4h（對戰，`scroll` 為 None）：背景依鏡頭複製到畫面。
    Background { camera: u16, scroll: Option<u8> },
    /// 13FAAh：介面疊圖（生命、計時、名字、勝場）。
    Board,
    /// 13635h：回合字樣的開合，`phase` 是 ds:131Ah、`step` 是 ds:131Ch。
    RoundBanner { phase: u16, step: u16 },
    /// 14167h：影子，`x` 是場景 x。
    Shadow { side: Side, x: u16 },
    /// 角色本體、附帶圖與飛行道具。
    Sprite(Sprite),
    /// 120A3h／120CDh：暈眩星星，`image` 是資料段內的圖。
    Stars { side: Side, x: u16, image: u16 },
    /// 12179h：命中火花。
    Spark { side: Side, x: u16, image: u16 },
    /// 13685h：NAME.XBB 式字圖（勝負字樣、計分標題），`entry` 是字圖在 `bank` 段的位移。
    Glyph { bank: u16, entry: u16 },
    /// 13BAEh：計分的一位數字。
    ScoreDigit { digit: u8 },
    /// 13A40h：計分畫面在兩個 64 KiB 緩衝間整段複製。
    BufferCopy,
    /// 13E5Ch：畫面緩衝整段複製到 A000h。`start` 是已寫入 CRTC 0Ch、0Dh 的顯示起點（4 byte 為單位）。
    Present { start: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawEvent {
    pub kind: DrawKind,
    pub raster: Raster,
}

/// 依事件重組畫面的影子記憶體。每個事件在寫入前送達。核對三件事：
///
/// - 上一個事件的寫入與實際記憶體逐 byte 相同（下一次回到宿主時核對）。
/// - 送顯示前，畫面緩衝即將顯示的範圍每一點都由事件寫成，且與實際相同。事件的來源 byte
///   讀自實際記憶體，所以畫面緩衝要在這裡另外核對，不能只靠 A000h。
/// - 寫過 A000h 的事件之後，實際顯示的範圍每一點都由事件寫成，且與實際相同。
pub struct Painter {
    shadow: Vec<u8>,
    known: Vec<bool>,
    /// 上一個事件寫過的線性位址，下一次回到宿主時核對。
    touched: Vec<u32>,
    last: Option<DrawKind>,
    pub events: u64,
    pub presents: u64,
    /// 核對實際顯示範圍的次數。
    pub screens: u64,
    /// 兩種可見範圍核對過的點數。
    pub checked: u64,
}

impl Default for Painter {
    fn default() -> Self {
        Painter {
            shadow: vec![0; SIZE],
            known: vec![false; SIZE],
            touched: Vec::new(),
            last: None,
            events: 0,
            presents: 0,
            screens: 0,
            checked: 0,
        }
    }
}

const VRAM: std::ops::Range<u32> = 0xA_0000..0xB_0000;

impl Painter {
    /// 核對上一個事件寫過的位址；它寫過 A000h 時再核對實際顯示範圍。原版在事件之後、
    /// 下一次回到宿主之前完成寫入。
    pub fn settle(&mut self, m: &Machine) -> Result<(), String> {
        let mut screen = false;
        for &lin in &self.touched {
            let (want, got) = (self.shadow[lin as usize], m.mem.linear_r8(lin));
            if want != got {
                let n = self.touched.len();
                self.touched.clear();
                return Err(format!(
                    "事件 #{} {:?} 的寫入不符：線性 {lin:05X} 應為 {want:02X}，實際 {got:02X}（共寫 {n} 點）",
                    self.events, self.last
                ));
            }
            screen |= VRAM.contains(&lin);
        }
        self.touched.clear();
        if screen {
            self.screens += 1;
            self.check_visible(crate::VRAM_SEG, "顯示", m)?;
        }
        Ok(())
    }

    /// 事件送達（寫入前）。
    pub fn event(&mut self, e: &DrawEvent, m: &Machine) -> Result<(), String> {
        self.settle(m)?;
        self.events += 1;
        self.last = Some(e.kind);
        if let DrawKind::Present { .. } = e.kind {
            self.presents += 1;
            self.check_visible(e.raster.src.0, "送顯示前的畫面緩衝", m)?;
        }
        let (shadow, known, touched) = (&mut self.shadow, &mut self.known, &mut self.touched);
        e.raster.run(
            |s, o| m.mem.r8(s, o),
            |s, o, v| {
                let lin = linear(s, o);
                shadow[lin as usize] = v;
                known[lin as usize] = true;
                touched.push(lin);
            },
        );
        Ok(())
    }

    /// 段 `seg` 中依目前 CRTC 顯示幾何會顯示的範圍，要全部由事件寫成且與實際相同。
    fn check_visible(&mut self, seg: u16, what: &str, m: &Machine) -> Result<(), String> {
        let Some((start, pitch, height)) = m.vga.geometry() else { return Ok(()) };
        for y in 0..height {
            let row = start.wrapping_add(y.wrapping_mul(pitch));
            for x in 0..320u16 {
                let lin = linear(seg, row.wrapping_add(x));
                let got = m.mem.linear_r8(lin);
                if !self.known[lin as usize] {
                    let n = self.events;
                    return Err(format!("{what}（第 {n} 個事件後）：第 {y} 列第 {x} 點（線性 {lin:05X}）不是事件寫的"));
                }
                let want = self.shadow[lin as usize];
                if want != got {
                    return Err(format!(
                        "{what}（第 {} 個事件後）：第 {y} 列第 {x} 點（線性 {lin:05X}）重組為 {want:02X}，實際 {got:02X}",
                        self.events
                    ));
                }
            }
        }
        self.checked += height as u64 * 320;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(r: &Raster, src: &[u8]) -> Vec<(u16, u16, u8)> {
        let mut out = Vec::new();
        r.run(|_, o| src[o as usize], |s, o, v| out.push((s, o, v)));
        out
    }

    #[test]
    fn packed_hflip_and_rows() {
        // 2 列、每列 1 byte（2 點），左右翻轉往上一列。
        let r = Raster {
            src: (0, 0),
            src_skip: 0,
            src_seg_step: 0,
            dst: (0x100, 10),
            dst_row: 0,
            dst_seg_step: 0x14u16.wrapping_neg(),
            step: 0xFFFF,
            count: 1,
            rows: 2,
            ink: Ink::Packed(0xC0),
        };
        assert_eq!(run(&r, &[0x12, 0x30]), vec![(0x100, 10, 0xC1), (0x100, 9, 0xC2), (0xEC, 10, 0xC3)]);
    }

    #[test]
    fn copy_wraps_offset_and_skips_back() {
        // 背景式：來源每列回到原位移、段加 1；目的位移接續、在段內繞回。
        let r = Raster {
            src: (0, 0),
            src_skip: 2u16.wrapping_neg(),
            src_seg_step: 1,
            dst: (0, 0xFFFF),
            dst_row: 2,
            dst_seg_step: 0,
            step: 1,
            count: 2,
            rows: 2,
            ink: Ink::Copy,
        };
        let out = run(&r, &[7, 8]);
        assert_eq!(out, vec![(0, 0xFFFF, 7), (0, 0, 8), (0, 1, 7), (0, 2, 8)]);
    }

    #[test]
    fn inks() {
        let mk = |ink| Raster {
            src: (0, 0),
            src_skip: 0,
            src_seg_step: 0,
            dst: (0, 0),
            dst_row: 0,
            dst_seg_step: 0,
            step: 1,
            count: 3,
            rows: 1,
            ink,
        };
        let src = [0x00, 0x05, 0x50];
        assert_eq!(run(&mk(Ink::Or(0xA0)), &src), vec![(0, 1, 0xA5), (0, 2, 0xF0)]);
        assert_eq!(run(&mk(Ink::Add(0xA4)), &src), vec![(0, 1, 0xA9), (0, 2, 0xF4)]);
        assert_eq!(run(&mk(Ink::Glyph(0xA0)), &src), vec![(0, 1, 0xA5)]);
        assert_eq!(run(&mk(Ink::Copy), &src).len(), 3);
    }
}
