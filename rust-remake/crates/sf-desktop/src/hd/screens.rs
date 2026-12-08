//! 整張畫面的 HD：標題（規格 046、049）、選角（規格 047、025、049）、結果報紙與接關（規格 048、049）。
//!
//! 這些畫面由 RLE 解碼後整段複製到 A000h，或直接畫在 A000h，不經繪製事件。合成時以玩家
//! 原檔重組整張畫面應有的內容（選取框、肖像、格框、國旗、名字、接關面板、滑鼠游標），與實際
//! A000h 逐點相同、DAC 也相符，才換成 HD 畫面（Go 版 `gamecore/title.go`、
//! `desktop/selection_hd.go`、`desktop/screen_sources.go` 的核對）。結果報紙與接關照 Go 版先把
//! 色號換成 RGB 再比。
//! 任何一項不符就整張退回原貌。HD 美術讀 `assets/hd/screens.json`（Go 版 `hd.LoadScreens`），
//! 清單要完整；每個畫面用到的鍵在背景執行緒讀入，缺一張就整個畫面退回原貌。

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use ab_glyph::{point, Font, ScaleFont};
use serde::Deserialize;
use sf_game::ds;
use sf_machine::{Machine, DATA_SEG, VRAM_SEG};

use super::assets::{original, read_art};
use super::image::{decode_png, over, pack, unpremultiply, Rgba};

const TITLE_SHA: &str = "a4790f1da67dbff8eec45c573826b95ee9e9c48ed165f99dfc1cf9176ef03f10";
const SFNAME_SHA: &str = "9268d0093b84b67508ea1e2280ec5707c20b6d31a929bfd736b89e132a1842bc";
const SELMAN_SHA: &str = "9b40caeee1eff32370a6826e1362087ae1da086237731f06de905d696b6c195a";
const BIGFIG_SHA: &str = "4897b865c3fef8fd1c788ec5e32226de7086dbd8ff1987a5efc62ea15bd29477";
/// BIGFIG.XBB 每張肖像的 byte 數：300h byte 檔頭（前 60h byte 是 32 色）加 89×89 點。
const PORTRAIT: usize = 8689;
const PORTRAIT_SIDE: usize = 89;
/// 選取框色號（標題 33h）；選角格框的一般色（F0h）與游標色（F1h）。
const TITLE_BOX: u8 = 0x33;
const BOX_IDLE: u8 = 0xF0;
const BOX_CURSOR: u8 = 0xF1;
/// 標題字標 HD 圖中對應原字標 285×69 點的範圍（Go 版 `titleHDPhases` 的 SubImage）。
const LOGO_CROP: (u32, u32, u32, u32) = (61, 153, 1952, 621);
/// 選角 VS 圖的範圍（Go 版 `drawSelectionHD`）。
const VS_CROP: (u32, u32, u32, u32) = (47, 67, 1547, 930);

fn expand(v: u8) -> u8 {
    (v & 0x3F) << 2 | (v & 0x3F) >> 4
}

fn rgb6(c: &[u8]) -> u32 {
    (expand(c[0]) as u32) << 16 | (expand(c[1]) as u32) << 8 | expand(c[2]) as u32
}

/// `loop` 指令的次數：cx 為 0 時 65536 次。
fn loop_count(cx: u16) -> u32 {
    if cx == 0 {
        0x10000
    } else {
        cx as u32
    }
}

/// RLE 圖檔（Go 版 `hd.DecodeCPM`）：寬、高、旗標（1 表示帶 256 色 6 位元色盤）、標記 byte；
/// 之後遇到標記為（次數, 值），否則是一點。回傳寬、高、點與色盤（沒有色盤時全 0）。
pub fn decode_cpm(b: &[u8], max_w: usize, max_h: usize) -> Result<(usize, usize, Vec<u8>, [u8; 768]), String> {
    let mut palette = [0u8; 768];
    if b.len() < 6 {
        return Err("圖像表頭不足".into());
    }
    let w = u16::from_le_bytes([b[0], b[1]]) as usize;
    let h = u16::from_le_bytes([b[2], b[3]]) as usize;
    if w < 1 || h < 1 || w > max_w || h > max_h || b[4] > 1 {
        return Err("圖像尺寸或格式錯誤".into());
    }
    let mut at = 5;
    if b[4] == 1 {
        if b.len() < 774 {
            return Err("圖像色盤不足".into());
        }
        for (i, &v) in b[5..773].iter().enumerate() {
            if v > 63 {
                return Err("圖像色盤越界".into());
            }
            palette[i] = v;
        }
        at = 773;
    }
    let marker = b[at];
    at += 1;
    let mut out = Vec::with_capacity(w * h);
    while at < b.len() {
        let (mut value, mut count) = (b[at], 1usize);
        at += 1;
        if value == marker {
            if at + 2 > b.len() {
                return Err("圖像 run 截斷".into());
            }
            count = b[at] as usize;
            value = b[at + 1];
            at += 2;
        }
        if count < 1 || out.len() + count > w * h {
            return Err("圖像 run 越界".into());
        }
        out.extend(std::iter::repeat_n(value, count));
    }
    if out.len() != w * h {
        return Err("圖像內容長度錯誤".into());
    }
    Ok((w, h, out, palette))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestJson {
    version: u32,
    kind: String,
    images: Vec<ScreenImage>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenImage {
    pub key: String,
    pub file: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

/// `screens.json`：33 張畫面美術（標題人物與字標、VS、十一人正常與敗者肖像、報紙、七面旗）。
pub struct ScreenManifest {
    pub images: HashMap<String, ScreenImage>,
}

fn manifest_keys() -> Vec<String> {
    let mut k: Vec<String> = ["title-person", "title-logo", "selection-vs", "paper"].iter().map(|s| s.to_string()).collect();
    for i in 0..11 {
        k.push(format!("left-{i}"));
        k.push(format!("right-{i}"));
    }
    for i in 0..7 {
        k.push(format!("flag-{i}"));
    }
    k
}

impl ScreenManifest {
    /// 讀清單：版本、種類、33 個鍵各一次、尺寸與總像素有界（Go 版 `LoadScreens` 的條件）。
    pub fn load(dir: &Path) -> Result<Self, String> {
        let bytes = read_art(dir, "screens.json", "", 64 << 10)?;
        let m: ManifestJson = serde_json::from_slice(&bytes).map_err(|e| format!("畫面清單：{e}"))?;
        let wanted = manifest_keys();
        if m.version != 1 || m.kind != "hd-screen-art" || m.images.len() != wanted.len() {
            return Err("畫面 HD 清單不完整".into());
        }
        let mut images = HashMap::new();
        let mut pixels = 0u64;
        for row in m.images {
            if !wanted.contains(&row.key)
                || images.contains_key(&row.key)
                || row.sha256.len() != 64
                || !(1..=4096).contains(&row.width)
                || !(1..=4096).contains(&row.height)
            {
                return Err("畫面 HD 鍵或尺寸錯誤".into());
            }
            pixels += row.width as u64 * row.height as u64;
            if pixels > 64 << 20 {
                return Err("畫面 HD 像素總量過大".into());
            }
            images.insert(row.key.clone(), row);
        }
        Ok(ScreenManifest { images })
    }

    /// 讀一張圖，核對 SHA-256 與尺寸。
    pub fn image(&self, dir: &Path, key: &str) -> Result<Rgba, String> {
        let row = self.images.get(key).ok_or_else(|| format!("畫面 HD 缺 {key}"))?;
        let bytes = read_art(dir, &row.file, &row.sha256, 32 << 20)?;
        let img = decode_png(&bytes, 4096)?;
        if (img.w, img.h) != (row.width, row.height) {
            return Err(format!("{}：實際尺寸不符", row.file));
        }
        Ok(img)
    }
}

/// 玩家原檔重組的整張畫面參照。
pub struct ScreenRefs {
    title: Result<TitleRef, String>,
    selection: Result<SelectionRef, String>,
    result: Result<ResultRef, String>,
}

impl ScreenRefs {
    pub fn load(orig: &Path) -> ScreenRefs {
        ScreenRefs { title: TitleRef::load(orig), selection: SelectionRef::load(orig), result: ResultRef::load(orig) }
    }
}

struct TitleRef {
    /// TITLE.CPM 加上 SFNAME.CPM（第 96 列第 18 行起，0 為透明）的 320×200 點。
    base: Vec<u8>,
    /// TITLE.CPM 的 256 色（6 位元）。
    palette: [u8; 768],
    /// SFNAME.CPM 的 285×94 點：HD 字標依它的循環色範圍換色。
    logo: Vec<u8>,
}

impl TitleRef {
    fn load(orig: &Path) -> Result<Self, String> {
        let title = original(orig, "TITLE.CPM", TITLE_SHA)?;
        let (w, h, mut base, palette) = decode_cpm(&title, 320, 200)?;
        if (w, h) != (320, 200) || title[4] != 1 {
            return Err("標題圖尺寸或色盤錯誤".into());
        }
        let name = original(orig, "SFNAME.CPM", SFNAME_SHA)?;
        let (lw, lh, logo, _) = decode_cpm(&name, 320, 200)?;
        if (lw, lh) != (285, 94) {
            return Err("標題字尺寸錯誤".into());
        }
        for (at, &v) in logo.iter().enumerate() {
            if v != 0 {
                base[(at / 285 + 96) * 320 + at % 285 + 18] = v;
            }
        }
        Ok(TitleRef { base, palette, logo })
    }
}

struct SelectionRef {
    /// SELMAN.CPM 的 320×200 點與 256 色（6 位元）。
    base: Vec<u8>,
    palette: [u8; 768],
    /// BIGFIG.XBB：十一張肖像。
    bigfig: Vec<u8>,
}

impl SelectionRef {
    fn load(orig: &Path) -> Result<Self, String> {
        let bigfig = original(orig, "BIGFIG.XBB", BIGFIG_SHA)?;
        if bigfig.len() != 11 * PORTRAIT {
            return Err("肖像檔長度錯誤".into());
        }
        let sel = original(orig, "SELMAN.CPM", SELMAN_SHA)?;
        let (w, h, base, palette) = decode_cpm(&sel, 320, 200)?;
        if (w, h) != (320, 200) {
            return Err("選角圖尺寸錯誤".into());
        }
        Ok(SelectionRef { base, palette, bigfig })
    }
}

/// 滑鼠游標（104D1h 畫在 A000h 的 16×16 圖樣）：ds:648h 為 0 時在 ds:654h 的位移，黑遮罩
/// 位元 0 的點寫 0、白遮罩位元 1 的點寫 FFh。回傳畫面內的（位移, 色號），白點在黑點之後。
fn cursor_points(m: &Machine) -> Vec<(u16, u8)> {
    if m.mem.r16(DATA_SEG, ds::CURSOR_HIDDEN) != 0 {
        return Vec::new();
    }
    let pos = m.mem.r16(DATA_SEG, ds::CURSOR_POS);
    let mut out = Vec::new();
    for y in 0..16u16 {
        let black = m.mem.r16(DATA_SEG, ds::CURSOR_BLACK_MASK + y * 2);
        let white = m.mem.r16(DATA_SEG, ds::CURSOR_WHITE_MASK + y * 2);
        for x in 0..16u16 {
            let p = pos.wrapping_add(y * 320 + x);
            if p as usize >= 64000 {
                continue;
            }
            let bit = 0x8000 >> x;
            if black & bit == 0 {
                out.push((p, 0));
            }
            if white & bit != 0 {
                out.push((p, 0xFF));
            }
        }
    }
    out
}

/// 畫面上的滑鼠游標：（位移, 色號）與兩色的 RGB。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Cursor {
    points: Vec<(u16, u8)>,
    colours: [u32; 2],
    /// 游標左上角的位移（ds:654h），也是指標點。
    pos: u16,
}

impl Cursor {
    fn read(m: &Machine) -> Cursor {
        let dac = &m.vga.dac;
        Cursor {
            points: cursor_points(m),
            colours: [rgb6(&dac[0..3]), rgb6(&dac[0xFF * 3..0x100 * 3])],
            pos: m.mem.r16(DATA_SEG, ds::CURSOR_POS),
        }
    }

    /// 同一個游標改畫在左上角 `(x, y)`；超出畫面的點不畫（原版在右緣會折到下一列）。
    fn moved_to(&self, x: u16, y: u16) -> Cursor {
        let points = self
            .points
            .iter()
            .filter_map(|&(p, c)| {
                let rel = p.wrapping_sub(self.pos);
                let (nx, ny) = (x as u32 + (rel % 320) as u32, y as u32 + (rel / 320) as u32);
                (nx < 320 && ny < 200).then_some(((ny * 320 + nx) as u16, c))
            })
            .collect();
        Cursor { points, colours: self.colours, pos: (y as u32 * 320 + x as u32) as u16 }
    }
}

/// 選角的 HD 縮圖：指標 `(x, y)` 落在第幾名角色的縮圖上，與該縮圖的左上角（原版畫面座標）。
/// 第 0–7 名在原版格框（第 150–182 列）上方 23 列，魔王 8–10 在原版沒有格框（Go 版
/// `selectionPortraitRect`）。
pub fn thumb_at(x: u16, y: u16) -> Option<(usize, u16, u16)> {
    (0..11).find_map(|i| {
        let (tx, ty) = thumb_rect(i);
        let (tx, ty) = (tx as u16, ty as u16);
        (x >= tx && x < tx + 33 && y >= ty && y < ty + 33).then_some((i, tx, ty))
    })
}

/// 10479h 的框（標題選取框）：上緣向右 x1 − x0 + 1 點，右緣向下 y1 − y0 − 1 點，再反向。
fn title_frame(buf: &mut [u8], b: [u16; 4], colour: u8) {
    let width = b[2].wrapping_sub(b[0]).wrapping_add(1);
    let height = b[3].wrapping_sub(b[1]).wrapping_sub(1);
    let mut di = b[1].wrapping_mul(320).wrapping_add(b[0]);
    let mut put = |di: u16| {
        if let Some(p) = buf.get_mut(di as usize) {
            *p = colour;
        }
    };
    for _ in 0..width {
        put(di);
        di = di.wrapping_add(1);
    }
    for _ in 0..loop_count(height) {
        put(di);
        di = di.wrapping_add(0x140);
    }
    for _ in 0..width {
        put(di);
        di = di.wrapping_sub(1);
    }
    for _ in 0..loop_count(height) {
        put(di);
        di = di.wrapping_sub(0x140);
    }
}

/// 10DA6h 畫第 `index` 格框會寫到的位移（`select.rs` 的 `draw_box`）。第 8–10 格讀到格框表
/// 之後的變數，原版照樣畫出多餘的線（規格 025）。
fn select_box(m: &Machine, index: u16, hit: &mut [bool]) {
    let b = ds::SELECT_BOXES.wrapping_add(index << 3);
    let r = |o: u16| m.mem.r16(DATA_SEG, b.wrapping_add(o));
    let (x0, y0, x1, y1) = (r(0), r(2), r(4), r(6));
    let width = x1.wrapping_sub(x0);
    let height = y1.wrapping_sub(y0);
    let mut di = y0.wrapping_mul(0x140).wrapping_add(x0);
    for _ in 0..width {
        hit[di as usize] = true;
        di = di.wrapping_add(1);
    }
    for _ in 0..loop_count(height) {
        hit[di as usize] = true;
        di = di.wrapping_add(0x140);
    }
    for _ in 0..width {
        hit[di as usize] = true;
        di = di.wrapping_sub(1);
    }
    for _ in 0..loop_count(height) {
        hit[di as usize] = true;
        di = di.wrapping_sub(0x140);
    }
}

fn full_screen(m: &Machine) -> Result<&[u8], String> {
    if m.vga.geometry() != Some((0, 320, 200)) {
        return Err("顯示設定不是整張畫面".into());
    }
    Ok(m.mem.slice(VRAM_SEG as u32 * 16, 64000))
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TitleState {
    pub selected: usize,
    /// 色號 7–14 輪轉的相位（0–7）。
    pub phase: usize,
    /// 選取框的閃爍色。
    flash: u32,
    /// 四個選項框（x0, y0, x1, y1）。
    buttons: [[u16; 4]; 4],
    cursor: Cursor,
}

/// 標題選單（102CAh）：A000h 等於標題圖、標題字、目前選項框與滑鼠游標；DAC 除了輪轉的
/// 7–14 與閃爍的 33h 都等於 TITLE.CPM，7–14 是原色的某一輪轉相位，33h 是 ds:820h 色表之一。
fn title(r: &TitleRef, m: &Machine) -> Result<TitleState, String> {
    let vram = full_screen(m)?;
    let selected = m.mem.r16(DATA_SEG, ds::TOP_MODE) as usize;
    if selected > 3 {
        return Err("標題選項越界".into());
    }
    let mut buttons = [[0u16; 4]; 4];
    for (i, b) in buttons.iter_mut().enumerate() {
        for (k, v) in b.iter_mut().enumerate() {
            *v = m.mem.r16(DATA_SEG, ds::MENU_BOXES + (i * 8 + k * 2) as u16);
        }
    }
    let mut expected = r.base.clone();
    title_frame(&mut expected, buttons[selected], TITLE_BOX);
    let cursor = Cursor::read(m);
    for &(p, c) in &cursor.points {
        expected[p as usize] = c;
    }
    if vram != &expected[..] {
        return Err("不是標題畫面".into());
    }
    let dac = &m.vga.dac;
    for i in 0..256 {
        if (7..=14).contains(&i) || i == TITLE_BOX as usize {
            continue;
        }
        if dac[i * 3..i * 3 + 3] != r.palette[i * 3..i * 3 + 3] {
            return Err("標題色盤不符".into());
        }
    }
    let colour = |p: &[u8; 768], i: usize| p[i * 3..i * 3 + 3].to_vec();
    let phase = (0..8)
        .find(|&ph| (0..8).all(|i| dac[(7 + i) * 3..(7 + i) * 3 + 3] == colour(&r.palette, 7 + (i + ph) % 8)[..]))
        .ok_or("標題循環色不符")?;
    let f = &dac[TITLE_BOX as usize * 3..TITLE_BOX as usize * 3 + 3];
    let known = (0..8u16).any(|i| (0..3u16).all(|k| m.mem.r8(DATA_SEG, ds::MENU_BLINK_COLOURS + i * 4 + k) & 0x3F == f[k as usize]));
    if !known {
        return Err("標題閃爍色不符".into());
    }
    Ok(TitleState { selected, phase, flash: rgb6(f), buttons, cursor })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SelectionState {
    /// 正在選的玩家（0 或 1）與游標。
    pub player: usize,
    pub cursor: usize,
    /// 兩側顯示的肖像。
    pub portraits: [Option<u8>; 2],
    /// 八格格框上的 F0h／F1h 點（x, y, 色號）。
    selectors: Vec<(u16, u16, u8)>,
    /// F0h、F1h 的 RGB。
    ink: [u32; 2],
    cursor_state: Cursor,
}

fn portrait_at(side: usize, x: usize, y: usize) -> usize {
    let dx = if side == 0 { 11 + x } else { 302 - x };
    (15 + y) * 320 + dx
}

/// 選角（110E0h）：A000h 等於 SELMAN.CPM 加上兩側肖像（BIGFIG.XBB，P1 色號 A0h 起、P2 色號
/// C0h 起鏡像）與滑鼠游標；八格格框上可為 F0h／F1h，第 8–10 格框線（格框表之後的變數）
/// 寫到的點也可為 F0h／F1h。DAC 0–9Fh 等於 SELMAN.CPM，兩側 32 色等於該肖像的色盤。
fn selection(r: &SelectionRef, m: &Machine) -> Result<SelectionState, String> {
    let vram = full_screen(m)?;
    let player = match m.mem.r16(DATA_SEG, ds::PORTRAIT_POS) {
        0x12CB => 0,
        0x1395 => 1,
        _ => return Err("選角玩家未對應".into()),
    };
    let cursor = m.mem.r16(DATA_SEG, ds::SELECT_CURSOR) as usize;
    if cursor > 10 {
        return Err("選角游標越界".into());
    }
    let dac = &m.vga.dac;
    if dac[..160 * 3] != r.palette[..160 * 3] {
        return Err("選角色盤不符".into());
    }
    // 第 8–10 格的框（例如全為 0 時是第 0、64、128、192、256 行的直線）可能蓋到另一側肖像；
    // Go 版以過濾後的畫面核對（規格 025），這裡在這些點接受 F0h／F1h。
    let mut stray = vec![false; 0x10000];
    for index in 8..=10 {
        select_box(m, index, &mut stray);
    }
    let is_ink = |v: u8| v == BOX_IDLE || v == BOX_CURSOR;
    let mut expected = r.base.clone();
    let mut portraits = [None; 2];
    for (side, found) in portraits.iter_mut().enumerate() {
        let bank = 160 + side * 32;
        for c in 0..11 {
            let rec = &r.bigfig[c * PORTRAIT..(c + 1) * PORTRAIT];
            if dac[bank * 3..bank * 3 + 96] != rec[..96] {
                continue;
            }
            let same = (0..PORTRAIT_SIDE).all(|y| {
                (0..PORTRAIT_SIDE).all(|x| {
                    let at = portrait_at(side, x, y);
                    vram[at] == rec[768 + y * PORTRAIT_SIDE + x].wrapping_add(bank as u8) || (stray[at] && is_ink(vram[at]))
                })
            });
            if same {
                if found.is_some() {
                    return Err("選角肖像不唯一".into());
                }
                *found = Some(c as u8);
            }
        }
        if let Some(c) = *found {
            let rec = &r.bigfig[c as usize * PORTRAIT..(c as usize + 1) * PORTRAIT];
            for y in 0..PORTRAIT_SIDE {
                for x in 0..PORTRAIT_SIDE {
                    expected[portrait_at(side, x, y)] = rec[768 + y * PORTRAIT_SIDE + x].wrapping_add(bank as u8);
                }
            }
        }
    }
    if portraits[player] != Some(cursor as u8) || (player == 1 && portraits[0].is_none()) {
        return Err("選角肖像與游標不符".into());
    }
    let cursor_state = Cursor::read(m);
    for &(p, c) in &cursor_state.points {
        expected[p as usize] = c;
    }
    let mut border = vec![false; 64000];
    for column in 0..8 {
        let (x0, x1) = (28 + 33 * column, 60 + 33 * column);
        for y in 150..=182 {
            for x in x0..=x1 {
                if x == x0 || x == x1 || y == 150 || y == 182 {
                    border[y * 320 + x] = true;
                }
            }
        }
    }
    let mut selectors = Vec::new();
    for (at, &v) in vram.iter().enumerate() {
        let ink = is_ink(v);
        if border[at] && ink {
            selectors.push(((at % 320) as u16, (at / 320) as u16, v));
        }
        if v != expected[at] && !(ink && (border[at] || stray[at])) {
            return Err("不是選角畫面".into());
        }
    }
    let ink = [rgb6(&dac[BOX_IDLE as usize * 3..]), rgb6(&dac[BOX_CURSOR as usize * 3..])];
    Ok(SelectionState { player, cursor, portraits, selectors, ink, cursor_state })
}

const SHIN_SHA: &str = "28659c54fe5ce751c630424c3ef234717debd8aa9fe451eaab1d1e2639670845";
const LOSEFIG_SHA: &str = "b1b1781bc799dca14f3ce0f3b74e451e654bafe88341249a977a34ab909b159c";
const WC_SHA: &str = "774f14af079c7148fb05a5db21fdfb17abc0a658c9fcd9a82958166ebaf8b0e0";
const FLAG_XBB_SHA: &str = "87a5bf27cb516d1e5612252dd0a3dff5f3980c837ea4b96b644ece0257acc6d1";
const FLAG_FIG_SHA: &str = "64ad397ba0a29808b5e8dc147c456be6c1f26df6d94258a3d2340b0f2a2e51ce";
const NAME_SHA: &str = "60c0bbe367e44ab9fda512df2ba93ad62d70147df90079d07ff15818f21bad82";
const SH_SHA: &str = "852bd5b565dd140c66ccce5c98eeb5dfb209609bacd229e532e2c3fcffdd7191";
/// 接關選單兩個選項框（ds:4242h，`sf_game::result` 的 BOXES）。Go 版核對 SF.EXE 的同一筆資料
/// 等於這兩組值。
const CONTINUE_BOXES: u16 = 0x4242;
const CONTINUE_OUTLINES: [[usize; 4]; 2] = [[112, 150, 152, 174], [168, 150, 208, 174]];
/// 接關面板在畫面上的位置（160AAh 的 A7E0h：第 134 列第 96 行）與大小。
const PANEL_X: usize = 96;
const PANEL_Y: usize = 134;
const PANEL_W: usize = 129;
const PANEL_H: usize = 57;

/// 原檔的一張 RGB 圖（每點 3 byte）。
#[derive(Clone)]
struct Raster {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn raster(w: usize, h: usize, indices: &[u8], palette: &[[u8; 3]; 256], mirror: bool) -> Raster {
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let sx = if mirror { w - 1 - x } else { x };
            rgb.extend_from_slice(&palette[indices[y * w + sx] as usize]);
        }
    }
    Raster { w, h, rgb }
}

fn palette8(p: &[u8]) -> [[u8; 3]; 256] {
    let mut out = [[0u8; 3]; 256];
    for (i, c) in out.iter_mut().enumerate().take(p.len() / 3) {
        *c = [expand(p[i * 3]), expand(p[i * 3 + 1]), expand(p[i * 3 + 2])];
    }
    out
}

/// 結果報紙（160AAh）的原檔參照（Go 版 `buildResultReferences`）。
struct ResultRef {
    /// SHIN.FIG 的 320×200 RGB。
    paper: Vec<u8>,
    /// 左側可能的肖像：勝方檔（BIGFIG）十一張、敗方檔（LOSEFIG）十一張。
    left: Vec<Raster>,
    /// 右側（鏡像）：敗方檔十一張、勝方檔十一張。
    right: Vec<Raster>,
    /// 標題字（WC.XBB）三張 65×169。
    outcomes: Vec<Raster>,
    /// 國旗（FLAG.XBB）七面 65×33。
    flags: Vec<Raster>,
    /// 名字（NAME.XBB）十一個，高 11；0 為報紙色、其餘為黑。
    names: Vec<Raster>,
    /// 接關面板（SH.XBB）129×57 的 RGB 與色號。
    panel: Raster,
    panel_indices: Vec<u8>,
    /// 未選選項框擦掉時的顏色（SHIN.FIG 的第 32 色）。
    erase: [u8; 3],
}

impl ResultRef {
    fn load(orig: &Path) -> Result<Self, String> {
        let shin = original(orig, "SHIN.FIG", SHIN_SHA)?;
        let (w, h, indices, pal) = decode_cpm(&shin, 320, 200)?;
        if (w, h) != (320, 200) {
            return Err("原報紙尺寸錯誤".into());
        }
        let palette = palette8(&pal);
        let paper = raster(320, 200, &indices, &palette, false).rgb;
        let (_, _, _, flag_pal) = decode_cpm(&original(orig, "FLAG.FIG", FLAG_FIG_SHA)?, 480, 204)?;
        let flag_palette = palette8(&flag_pal);
        let big = original(orig, "BIGFIG.XBB", BIGFIG_SHA)?;
        let lose = original(orig, "LOSEFIG.XBB", LOSEFIG_SHA)?;
        let portrait = |raw: &[u8], i: usize, mirror: bool| -> Result<Raster, String> {
            if raw.len() != 11 * PORTRAIT {
                return Err("原肖像數量錯誤".into());
            }
            let b = &raw[i * PORTRAIT..(i + 1) * PORTRAIT];
            if b[..96].iter().any(|&v| v > 63) || b[768..].iter().any(|&v| v >= 32) {
                return Err("原肖像色盤或色號錯誤".into());
            }
            Ok(raster(89, 89, &b[768..], &palette8(&b[..96]), mirror))
        };
        let mut left = Vec::new();
        let mut right = Vec::new();
        for (file, side, mirror) in [(&big, 0, false), (&lose, 0, false), (&lose, 1, true), (&big, 1, true)] {
            for i in 0..11 {
                let p = portrait(file, i, mirror)?;
                if side == 0 { left.push(p) } else { right.push(p) }
            }
        }
        let sprites = |b: &[u8], pal: &[[u8; 3]; 256], w: usize, h: usize, count: usize| -> Result<Vec<Raster>, String> {
            let mut out = Vec::new();
            let mut pos = 0;
            while pos < b.len() {
                if pos + 2 > b.len() || (b[pos] as usize, b[pos + 1] as usize) != (w, h) || pos + 2 + w * h > b.len() {
                    return Err("原字圖尺寸或界限錯誤".into());
                }
                out.push(raster(w, h, &b[pos + 2..pos + 2 + w * h], pal, false));
                pos += 2 + w * h;
            }
            if out.len() != count {
                return Err("原字圖數量錯誤".into());
            }
            Ok(out)
        };
        let outcomes = sprites(&original(orig, "WC.XBB", WC_SHA)?, &palette, 65, 169, 3)?;
        let flags = sprites(&original(orig, "FLAG.XBB", FLAG_XBB_SHA)?, &flag_palette, 65, 33, 7)?;
        let name = original(orig, "NAME.XBB", NAME_SHA)?;
        let mut names = Vec::new();
        let mut name_pal = [[0u8; 3]; 256];
        name_pal[0] = [219, 219, 219];
        for i in 0..11 {
            let at = u16::from_le_bytes([name[i * 2], name[i * 2 + 1]]) as usize;
            if at < 46 || at + 2 > name.len() {
                return Err("原姓名指標越界".into());
            }
            let (w, h) = (name[at] as usize, name[at + 1] as usize);
            if w < 1 || h != 11 || at + 2 + w * h > name.len() {
                return Err("原姓名尺寸錯誤".into());
            }
            let px = &name[at + 2..at + 2 + w * h];
            if px.iter().any(|&v| v > 6) {
                return Err("原姓名色號錯誤".into());
            }
            let ones: Vec<u8> = px.iter().map(|&v| (v != 0) as u8).collect();
            names.push(raster(w, h, &ones, &name_pal, false));
        }
        let sh = original(orig, "SH.XBB", SH_SHA)?;
        if sh.len() != 2 + PANEL_W * PANEL_H || (sh[0] as usize, sh[1] as usize) != (PANEL_W, PANEL_H) {
            return Err("原接關面板錯誤".into());
        }
        let panel_indices = sh[2..].to_vec();
        let panel = raster(PANEL_W, PANEL_H, &panel_indices, &palette, false);
        Ok(ResultRef { paper, left, right, outcomes, flags, names, panel, panel_indices, erase: palette[32] })
    }
}

fn crop(rgb: &[u8], x: usize, y: usize, w: usize, h: usize) -> Option<Vec<u8>> {
    if x + w > 320 || y + h > 200 {
        return None;
    }
    let mut out = Vec::with_capacity(w * h * 3);
    for j in 0..h {
        out.extend_from_slice(&rgb[((y + j) * 320 + x) * 3..((y + j) * 320 + x + w) * 3]);
    }
    Some(out)
}

/// `patterns` 中唯一與畫面 (x, y) 起 w × h 相同的一張。
fn unique(rgb: &[u8], patterns: &[Raster], x: usize, y: usize) -> Option<usize> {
    let mut found = None;
    for (i, p) in patterns.iter().enumerate() {
        if crop(rgb, x, y, p.w, p.h).as_deref() == Some(&p.rgb[..]) {
            if found.is_some() {
                return None;
            }
            found = Some(i);
        }
    }
    found
}

fn stamp(dst: &mut [u8], p: &Raster, x: usize, y: usize) {
    for j in 0..p.h {
        dst[((y + j) * 320 + x) * 3..((y + j) * 320 + x + p.w) * 3].copy_from_slice(&p.rgb[j * p.w * 3..(j + 1) * p.w * 3]);
    }
}

/// 選項框的點（上下兩緣與左右兩緣），與 15F98h 畫到的點相同。
fn border_points(b: [usize; 4]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for x in b[0]..=b[2] {
        out.push((x, b[1]));
        out.push((x, b[3]));
    }
    for y in b[1] + 1..b[3] {
        out.push((b[0], y));
        out.push((b[2], y));
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ContinueState {
    /// 目前的選項：0 再戰、1 放棄。
    pub selected: u8,
    /// 選項框的閃爍色。
    highlight: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResultState {
    /// 兩側角色。
    pub characters: [u8; 2],
    /// 勝方：0 左（P1）、1 右（P2）。
    pub winner: u8,
    /// 標題字（WC.XBB 第幾張）。
    pub outcome: u8,
    /// 兩側國旗（FLAG.XBB 第幾面）。
    pub flags: [u8; 2],
    /// 單打輸了時的接關選單。
    pub continued: Option<ContinueState>,
}

/// 結果報紙（160AAh）與接關選單（16399h）：A000h 經 DAC 換成 RGB 後，等於 SHIN.FIG 加上兩側
/// 肖像、標題字、國旗與名字（接關時再加 SH.XBB 與選項框）；每一項在原檔中唯一（Go 版
/// `identifyPlainResult`、`identifyContinueResult`）。
fn result(r: &ResultRef, m: &Machine) -> Result<ResultState, String> {
    let vram = full_screen(m)?;
    let dac = &m.vga.dac;
    let mut rgb = Vec::with_capacity(64000 * 3);
    for &v in vram {
        let c = &dac[v as usize * 3..v as usize * 3 + 3];
        rgb.extend_from_slice(&[expand(c[0]), expand(c[1]), expand(c[2])]);
    }
    let left = unique(&rgb, &r.left, 18, 34).ok_or("不是結果畫面")?;
    let right = unique(&rgb, &r.right, 214, 34).ok_or("不是結果畫面")?;
    let flags = [unique(&rgb, &r.flags, 30, 154).ok_or("結果國旗不符")?, unique(&rgb, &r.flags, 226, 154).ok_or("結果國旗不符")?];
    let characters = [left % 11, right % 11];
    let base = |outcome: usize, names: [usize; 2]| {
        let mut e = r.paper.clone();
        stamp(&mut e, &r.left[left], 18, 34);
        stamp(&mut e, &r.right[right], 214, 34);
        stamp(&mut e, &r.outcomes[outcome], 128, 15);
        stamp(&mut e, &r.flags[flags[0]], 30, 154);
        stamp(&mut e, &r.flags[flags[1]], 226, 154);
        for (side, &c) in characters.iter().enumerate() {
            stamp(&mut e, &r.names[c], names[side], 134);
        }
        e
    };
    let state = |outcome: usize, continued| ResultState {
        characters: characters.map(|c| c as u8),
        winner: (left / 11) as u8,
        outcome: outcome as u8,
        flags: flags.map(|f| f as u8),
        continued,
    };
    // 一般報紙：兩側肖像一勝一敗，名字在各自半邊唯一的位置。
    if left / 11 == right / 11 {
        if let Some(outcome) = unique(&rgb, &r.outcomes, 128, 15) {
            let mut names = [0usize; 2];
            let mut ok = true;
            for (side, &c) in characters.iter().enumerate() {
                let p = &r.names[c];
                let (begin, end): (usize, usize) = if side == 0 { (0, 128) } else { (196, 320) };
                let hits: Vec<usize> = (begin..=end.saturating_sub(p.w)).filter(|&x| crop(&rgb, x, 134, p.w, p.h).as_deref() == Some(&p.rgb[..])).collect();
                if hits.len() != 1 {
                    ok = false;
                    break;
                }
                names[side] = hits[0];
            }
            if ok && base(outcome, names) == rgb {
                return Ok(state(outcome, None));
            }
        }
    }
    // 接關選單：P1 輸了（左敗、右勝），名字以 63、259 置中，標題字被面板蓋住一部分。
    if left < 11 || right < 11 {
        return Err("不是結果畫面".into());
    }
    for (i, b) in CONTINUE_OUTLINES.iter().enumerate() {
        for (k, &v) in b.iter().enumerate() {
            if m.mem.r16(DATA_SEG, CONTINUE_BOXES + (i * 8 + k * 2) as u16) as usize != v {
                return Err("接關選項框不符".into());
            }
        }
    }
    let highlight = &dac[0xF1 * 3..0xF2 * 3];
    let blink = (0..8u16).any(|i| (0..3u16).all(|k| m.mem.r8(DATA_SEG, ds::MENU_BLINK_COLOURS + i * 4 + k) & 0x3F == highlight[k as usize]));
    let erase = [0xF0 * 3, 0xF0 * 3 + 1, 0xF0 * 3 + 2].map(|i| expand(dac[i]));
    if !blink || erase != r.erase {
        return Err("接關色盤不符".into());
    }
    let at = |p: (usize, usize)| p.1 * 320 + p.0;
    let full = |b: [usize; 4], v: u8| border_points(b).into_iter().all(|p| vram[at(p)] == v);
    let selected = match (full(CONTINUE_OUTLINES[0], 0xF1), full(CONTINUE_OUTLINES[1], 0xF1)) {
        (true, false) => 0,
        (false, true) => 1,
        _ => return Err("接關選項框不符".into()),
    };
    let inactive = border_points(CONTINUE_OUTLINES[1 - selected]);
    let erased = inactive.iter().all(|&p| vram[at(p)] == 0xF0);
    let kept = inactive.iter().all(|&p| vram[at(p)] == r.panel_indices[(p.1 - PANEL_Y) * PANEL_W + p.0 - PANEL_X]);
    if !erased && !kept {
        return Err("接關選項框不符".into());
    }
    let names = [63 - r.names[characters[0]].w / 2, 259 - r.names[characters[1]].w / 2];
    let mut found = None;
    for outcome in 0..r.outcomes.len() {
        let mut e = base(outcome, names);
        stamp(&mut e, &r.panel, PANEL_X, PANEL_Y);
        let hl = [expand(highlight[0]), expand(highlight[1]), expand(highlight[2])];
        for p in border_points(CONTINUE_OUTLINES[selected]) {
            e[at(p) * 3..at(p) * 3 + 3].copy_from_slice(&hl);
        }
        if erased {
            for &p in &inactive {
                e[at(p) * 3..at(p) * 3 + 3].copy_from_slice(&r.erase);
            }
        }
        if e == rgb {
            if found.is_some() {
                return Err("接關標題字不唯一".into());
            }
            found = Some(outcome);
        }
    }
    let outcome = found.ok_or("不是接關畫面")?;
    Ok(state(outcome, Some(ContinueState { selected: selected as u8, highlight: rgb6(highlight) })))
}

/// 認得的整張畫面。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    Title(TitleState),
    Selection(SelectionState),
    Result(ResultState),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenKind {
    Title,
    Selection,
    Result,
}

impl Screen {
    pub fn kind(&self) -> ScreenKind {
        match self {
            Screen::Title(_) => ScreenKind::Title,
            Screen::Selection(_) => ScreenKind::Selection,
            Screen::Result(_) => ScreenKind::Result,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Screen::Title(_) => "HD 標題",
            Screen::Selection(_) => "HD 選角",
            Screen::Result(r) if r.continued.is_some() => "HD 接關",
            Screen::Result(_) => "HD 結果報紙",
        }
    }

    /// 選角畫面的滑鼠游標改畫在實際指標 `(x, y)`。HD 選角時原版收到的指標位置經過換算
    /// （縮圖與原版格框不在同一處，見 [`crate::host`]），游標要畫在玩家的指標上。
    /// 原版沒有畫游標時不畫。
    pub fn put_cursor(&mut self, x: u16, y: u16) {
        if let Screen::Selection(s) = self {
            if !s.cursor_state.points.is_empty() {
                s.cursor_state = s.cursor_state.moved_to(x, y);
            }
        }
    }

    /// 這個畫面用到的美術（[`load_image`] 的鍵）。
    pub fn art_keys(&self) -> Vec<String> {
        match self {
            Screen::Title(_) => {
                let mut k = vec![PERSON_KEY.to_string()];
                k.extend((0..8).map(|i| format!("title-phase-{i}")));
                k
            }
            Screen::Selection(_) => {
                let mut k = vec!["selection-logo".to_string(), "selection-vs-crop".to_string()];
                k.extend((0..11).map(|i| format!("left-{i}")));
                k
            }
            Screen::Result(r) => {
                let (a, b) = result_portraits(r);
                vec!["paper".into(), a, b, format!("flag-{}", r.flags[0]), format!("flag-{}", r.flags[1])]
            }
        }
    }
}

/// 結果報紙兩側的 HD 肖像：勝方用一般肖像（left-N）、敗方用敗者肖像（right-N）。
fn result_portraits(r: &ResultState) -> (String, String) {
    let [a, b] = r.characters;
    if r.winner == 0 {
        (format!("left-{a}"), format!("right-{b}"))
    } else {
        (format!("right-{a}"), format!("left-{b}"))
    }
}

/// 依原檔參照認出目前的整張畫面；都不是時回傳 None。
pub fn recognise(refs: &ScreenRefs, m: &Machine) -> Option<Screen> {
    if let Ok(r) = &refs.title {
        if let Ok(s) = title(r, m) {
            return Some(Screen::Title(s));
        }
    }
    if let Ok(r) = &refs.selection {
        if let Ok(s) = selection(r, m) {
            return Some(Screen::Selection(s));
        }
    }
    if let Ok(r) = &refs.result {
        if let Ok(s) = result(r, m) {
            return Some(Screen::Result(s));
        }
    }
    None
}

/// 背景執行緒：讀一組美術。`title-phase-N` 是標題字標依原檔循環色範圍換色的第 N 個相位，
/// `selection-logo` 是灰階的標題字標，`selection-vs-crop` 是 VS 圖的有效範圍；其餘照清單讀。
pub fn load_images(dir: &Path, manifest: &ScreenManifest, refs: &ScreenRefs, keys: &[String]) -> Vec<(String, Result<Arc<Rgba>, String>)> {
    let mut phases: Option<Result<Vec<Arc<Rgba>>, String>> = None;
    let mut out = Vec::new();
    for key in keys {
        let r = if let Some(n) = key.strip_prefix("title-phase-") {
            let all = phases.get_or_insert_with(|| {
                let r = refs.title.as_ref().map_err(|e| e.clone())?;
                Ok(title_phases(r, &manifest.image(dir, "title-logo")?)?.into_iter().map(Arc::new).collect())
            });
            match (all, n.parse::<usize>()) {
                (Ok(v), Ok(i)) if i < v.len() => Ok(v[i].clone()),
                (Err(e), _) => Err(e.clone()),
                _ => Err(format!("沒有 {key}")),
            }
        } else if key == "selection-logo" {
            manifest.image(dir, "title-logo").map(|l| Arc::new(grey_logo(&l)))
        } else if key == "selection-vs-crop" {
            manifest.image(dir, "selection-vs").and_then(|vs| {
                let (x0, y0, x1, y1) = VS_CROP;
                if vs.w < x1 || vs.h < y1 {
                    return Err("VS 圖尺寸錯誤".into());
                }
                Ok(Arc::new(vs.crop(x0, y0, x1, y1)))
            })
        } else {
            manifest.image(dir, key).map(Arc::new)
        };
        out.push((key.clone(), r));
    }
    out
}

/// 選角底圖的浮水印：標題字標轉灰階、alpha 乘 0.48（Go 版 `loadSelectionHD`）。
fn grey_logo(logo: &Rgba) -> Rgba {
    let mut out = Rgba::new(logo.w, logo.h);
    for (o, &p) in out.px.iter_mut().zip(&logo.px) {
        let [r, g, b, a] = unpremultiply(p);
        let v = ((299 * r as u32 + 587 * g as u32 + 114 * b as u32 + 500) / 1000) as u8;
        *o = pack(v, v, v, (a as f64 * 0.48) as u8);
    }
    out
}

/// 標題字標的八個循環相位（Go 版 `titleHDPhases`）：HD 字標中對應原字標循環色（7–14）的
/// 範圍，以雙線性取樣的比例混入換色後的顏色；換色依原圖用到的 1–15 色反距離加權。這是 HD
/// 美術近似，不是原版逐點材質。
fn title_phases(r: &TitleRef, logo: &Rgba) -> Result<Vec<Rgba>, String> {
    let (w, h) = (logo.w as usize, logo.h as usize);
    if (w, h) != (1983, 793) {
        return Err("HD 字標尺寸錯誤".into());
    }
    let base: Vec<[f64; 3]> = (0..256).map(|i| [0, 1, 2].map(|k| expand(r.palette[i * 3 + k]) as f64)).collect();
    let mut used = [false; 16];
    for &v in &r.logo[..285 * 69] {
        if (1..=15).contains(&v) {
            used[v as usize] = true;
        }
    }
    let src: Vec<[u8; 4]> = logo.px.iter().map(|&p| unpremultiply(p)).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if src[y * w + x][3] >= 16 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return Err("HD 字標沒有可見圖像".into());
    }
    let mut material = vec![0f64; w * h];
    for y in y0..y1 {
        for x in x0..x1 {
            let u = ((x - x0) as f64 + 0.5) * 285.0 / (x1 - x0) as f64 - 0.5;
            let v = ((y - y0) as f64 + 0.5) * 69.0 / (y1 - y0) as f64 - 0.5;
            let (left, top) = (u.floor() as i64, v.floor() as i64);
            let (fx, fy) = (u - left as f64, v - top as f64);
            let mut sum = 0.0;
            for dy in 0..2 {
                for dx in 0..2 {
                    let (sx, sy) = (left + dx, top + dy);
                    if !(0..285).contains(&sx) || !(0..69).contains(&sy) {
                        continue;
                    }
                    let value = r.logo[(sy * 285 + sx) as usize];
                    if !(7..=14).contains(&value) {
                        continue;
                    }
                    let wx = if dx == 1 { fx } else { 1.0 - fx };
                    let wy = if dy == 1 { fy } else { 1.0 - fy };
                    sum += wx * wy;
                }
            }
            material[y * w + x] = sum;
        }
    }
    let (cx0, cy0, cx1, cy1) = LOGO_CROP;
    let mut out = Vec::new();
    for phase in 0..8 {
        let mut target = base.clone();
        for i in 0..8 {
            target[7 + i] = base[7 + (i + phase) % 8];
        }
        let mut cache: HashMap<[u8; 3], [f64; 3]> = HashMap::new();
        let mut img = Rgba::new(cx1 - cx0, cy1 - cy0);
        for y in cy0 as usize..cy1 as usize {
            for x in cx0 as usize..cx1 as usize {
                let p = src[y * w + x];
                if p[3] == 0 {
                    continue;
                }
                let rgb = [p[0], p[1], p[2]];
                let mapped = *cache.entry(rgb).or_insert_with(|| map_colour(rgb, &base, &target, &used));
                let blend = material[y * w + x];
                let c = |k: usize| {
                    let m = mapped[k].round().clamp(0.0, 255.0);
                    (rgb[k] as f64 + (m - rgb[k] as f64) * blend).round().clamp(0.0, 255.0) as u8
                };
                img.px[(y - cy0 as usize) * img.w as usize + (x - cx0 as usize)] = pack(c(0), c(1), c(2), p[3]);
            }
        }
        out.push(img);
    }
    Ok(out)
}

/// 一個顏色換到目標相位：與原圖用到的某色完全相同時取該色的目標色，否則依距離平方加 16 的
/// 平方倒數加權平移。
fn map_colour(rgb: [u8; 3], base: &[[f64; 3]], target: &[[f64; 3]], used: &[bool; 16]) -> [f64; 3] {
    let mut delta = [0f64; 3];
    let mut sum = 0.0;
    for i in 1..=15 {
        if !used[i] {
            continue;
        }
        let d2: f64 = (0..3).map(|k| (rgb[k] as f64 - base[i][k]).powi(2)).sum();
        if d2 == 0.0 {
            return target[i];
        }
        let weight = 1.0 / ((d2 + 16.0) * (d2 + 16.0));
        sum += weight;
        for k in 0..3 {
            delta[k] += weight * (target[i][k] - base[i][k]);
        }
    }
    if sum == 0.0 {
        return rgb.map(|v| v as f64);
    }
    [0, 1, 2].map(|k| (rgb[k] as f64 + delta[k] / sum).round().clamp(0.0, 255.0))
}

/// 畫面座標（320×200）換到 `w × h` 的畫格。
#[derive(Clone, Copy)]
struct Map {
    sx: f64,
    sy: f64,
}

impl Map {
    fn x(&self, x: f64) -> i32 {
        (x * self.sx).round() as i32
    }

    fn y(&self, y: f64) -> i32 {
        (y * self.sy).round() as i32
    }

    /// 畫面矩形換到畫格的大小（寬, 高），與 `x`、`y` 的取整一致。
    fn size(&self, x: f64, y: f64, w: f64, h: f64) -> (u32, u32) {
        ((self.x(x + w) - self.x(x)).max(1) as u32, (self.y(y + h) - self.y(y)).max(1) as u32)
    }
}

/// 縮好的圖：（美術鍵, 寬, 高）→ 圖。
pub type Scaled = HashMap<(String, u32, u32), Arc<Rgba>>;

const PERSON_KEY: &str = "title-person";

fn thumb_rect(character: usize) -> (f64, f64) {
    if character >= 8 {
        (110.0 + 33.0 * (character - 8) as f64, 164.0)
    } else {
        (28.0 + 33.0 * character as f64, 127.0)
    }
}

/// 畫面上要畫的美術：（鍵, x, y, 寬, 高, 鏡像），座標是原版畫面座標。
fn placements(screen: &Screen) -> Vec<(String, f64, f64, f64, f64, bool)> {
    let mut out = Vec::new();
    match screen {
        Screen::Title(s) => {
            out.push((PERSON_KEY.to_string(), 0.0, 0.0, 320.0, 200.0, false));
            // 八個相位都先縮好，相位換了不必再等。
            for i in 0..8 {
                if i != s.phase {
                    out.push((format!("title-phase-{i}"), 18.0, 96.0, 285.0, 69.0, false));
                }
            }
            out.push((format!("title-phase-{}", s.phase), 18.0, 96.0, 285.0, 69.0, false));
        }
        Screen::Selection(_) => {
            out.push(("selection-logo".into(), 16.0, 72.0, 275.0, 45.0, false));
            out.push(("selection-vs-crop".into(), 110.0, 40.0, 93.0, 58.0, false));
            for i in 0..11 {
                for x in [11.0, 214.0] {
                    out.push((format!("left-{i}"), x, 15.0, 89.0, 89.0, x > 100.0));
                }
                let (tx, ty) = thumb_rect(i);
                out.push((format!("left-{i}"), tx + 1.0, ty + 1.0, 31.0, 31.0, false));
            }
        }
        Screen::Result(r) => {
            let (a, b) = result_portraits(r);
            out.push(("paper".into(), 0.0, 0.0, 320.0, 200.0, false));
            out.push((a, 18.0, 34.0, 89.0, 89.0, false));
            out.push((b, 214.0, 34.0, 89.0, 89.0, true));
            out.push((format!("flag-{}", r.flags[0]), 30.0, 154.0, 65.0, 33.0, false));
            out.push((format!("flag-{}", r.flags[1]), 226.0, 154.0, 65.0, 33.0, false));
        }
    }
    out
}

/// 合成這個畫面要用的縮放圖：（鍵, 寬, 高），不重複。同一畫面的全部相位與肖像一次要齊。
pub fn needs(screen: &Screen, w: u32, h: u32) -> Vec<(String, u32, u32)> {
    let map = Map { sx: w as f64 / 320.0, sy: h as f64 / 200.0 };
    let mut out: Vec<(String, u32, u32)> = Vec::new();
    for (key, x, y, pw, ph, _) in placements(screen) {
        let (sw, sh) = map.size(x, y, pw, ph);
        if !out.iter().any(|n| n.0 == key && (n.1, n.2) == (sw, sh)) {
            out.push((key, sw, sh));
        }
    }
    out
}

/// 不透明畫格（0x00RRGGBB）。
struct Canvas<'a> {
    px: &'a mut [u32],
    w: i32,
    h: i32,
    map: Map,
}

impl Canvas<'_> {
    /// 畫面座標的矩形 [x, x+w) × [y, y+h) 填色。
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, rgb: u32) {
        let (x0, y0, x1, y1) = (self.map.x(x), self.map.y(y), self.map.x(x + w), self.map.y(y + h));
        self.fill(x0, y0, x1, y1, rgb);
    }

    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, rgb: u32) {
        for yy in y0.max(0)..y1.min(self.h) {
            let row = (yy * self.w) as usize;
            self.px[row + x0.max(0) as usize..row + x1.min(self.w).max(x0.max(0)) as usize].fill(rgb);
        }
    }

    /// 畫格座標的外框，粗 `t`。
    fn frame(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, t: i32, rgb: u32) {
        self.fill(x0, y0, x1, y0 + t, rgb);
        self.fill(x0, y1 - t, x1, y1, rgb);
        self.fill(x0, y0 + t, x0 + t, y1 - t, rgb);
        self.fill(x1 - t, y0 + t, x1, y1 - t, rgb);
    }

    /// 已縮好的圖疊在畫面座標 (x, y)；`mirror` 左右翻轉。
    fn image(&mut self, img: &Rgba, x: f64, y: f64, mirror: bool) {
        let (ox, oy) = (self.map.x(x), self.map.y(y));
        for iy in 0..img.h as i32 {
            let yy = oy + iy;
            if yy < 0 || yy >= self.h {
                continue;
            }
            for ix in 0..img.w as i32 {
                let xx = ox + ix;
                if xx < 0 || xx >= self.w {
                    continue;
                }
                let sx = if mirror { img.w as i32 - 1 - ix } else { ix };
                let p = img.px[(iy * img.w as i32 + sx) as usize];
                let d = &mut self.px[(yy * self.w + xx) as usize];
                *d = over(*d, p);
            }
        }
    }

    /// 一行文字，左上角在畫格座標 (x, top)，字身 `size` 點。
    fn text(&mut self, x: f32, top: f32, size: f32, s: &str, rgb: u32) {
        let f = crate::text::font();
        let scale = crate::text::scale(size);
        let sf = f.as_scaled(scale);
        let baseline = top + sf.ascent();
        let mut pen = x;
        let mut prev = None;
        for c in s.chars() {
            let id = f.glyph_id(c);
            if let Some(p) = prev {
                pen += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(scale, point(pen.round(), baseline.round()));
            if let Some(o) = f.outline_glyph(g) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| {
                    let (xx, yy) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
                    if xx < 0 || yy < 0 || xx >= self.w || yy >= self.h {
                        return;
                    }
                    let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u32;
                    let d = &mut self.px[(yy * self.w + xx) as usize];
                    *d = over(*d, premul(rgb, a));
                });
            }
            pen += sf.h_advance(id);
            prev = Some(id);
        }
    }

    /// 原版的滑鼠游標照原點放大。
    fn cursor(&mut self, c: &Cursor) {
        for &(p, v) in &c.points {
            let (x, y) = ((p % 320) as f64, (p / 320) as f64);
            let rgb = if v == 0 { c.colours[0] } else { c.colours[1] };
            self.rect(x, y, 1.0, 1.0, rgb);
        }
    }
}

fn premul(rgb: u32, a: u32) -> u32 {
    let m = |c: u32| (c * a + 127) / 255;
    a << 24 | m(rgb >> 16 & 0xFF) << 16 | m(rgb >> 8 & 0xFF) << 8 | m(rgb & 0xFF)
}

fn line_height(size: f32) -> f32 {
    let sf = crate::text::font().as_scaled(crate::text::scale(size));
    sf.ascent() - sf.descent()
}

/// 結果報紙的名字（Go 版 `drawResultHD` 的 labels）。
const RESULT_NAMES: [&str; 11] = ["JAAN", "SARORKOV", "BULLET", "PHO HUANG", "FRANK", "ONIMALU", "LAN", "KING TAI CHI", "WIDOW", "JOKER", "INDIAN JOE"];
/// 標題字（WC.XBB 三張）各自的中文：兩個字時放在第一與第三格。
const RESULT_HEADINGS: [&str; 3] = ["壓倒勝", "逆轉勝", "險勝"];
const INK: u32 = 0x111111;

impl Canvas<'_> {
    /// Go 版 `resultText`：字放進框（畫格座標）內置中，四邊留 `margin` 點，放不下就縮小；
    /// `thick` 再往上下左右各偏 `d` 點重畫一次加粗。
    #[allow(clippy::too_many_arguments)]
    fn fit_text(&mut self, b: (i32, i32, i32, i32), size: f32, s: &str, thick: bool, margin: f32, d: f32, rgb: u32) {
        let (bw, bh) = ((b.2 - b.0) as f32 - 2.0 * margin, (b.3 - b.1) as f32 - 2.0 * margin);
        let (w, h) = (crate::text::text_width(size, s), line_height(size));
        let mut factor = 1.0f32;
        if w > bw {
            factor = bw / w;
        }
        if h * factor > bh {
            factor = bh / h;
        }
        let size = size * factor;
        let (w, h) = (crate::text::text_width(size, s), line_height(size));
        let x = b.0 as f32 + ((b.2 - b.0) as f32 - w) / 2.0;
        let y = b.1 as f32 + ((b.3 - b.1) as f32 - h) / 2.0;
        let offsets: &[(f32, f32)] = if thick { &[(0.0, 0.0), (-d, 0.0), (d, 0.0), (0.0, -d), (0.0, d)] } else { &[(0.0, 0.0)] };
        for &(dx, dy) in offsets {
            self.text(x + dx, y + dy, size, s, rgb);
        }
    }

    /// 畫面座標的矩形換成畫格座標（x0, y0, x1, y1）。
    fn rect_px(&self, x: f64, y: f64, w: f64, h: f64) -> (i32, i32, i32, i32) {
        (self.map.x(x), self.map.y(y), self.map.x(x + w), self.map.y(y + h))
    }
}

/// 依 [`needs`] 縮好的圖合成畫格。
pub fn paint(screen: &Screen, scaled: &Scaled, w: u32, h: u32) -> Result<Vec<u32>, String> {
    let map = Map { sx: w as f64 / 320.0, sy: h as f64 / 200.0 };
    let mut px = vec![0u32; w as usize * h as usize];
    let mut c = Canvas { px: &mut px, w: w as i32, h: h as i32, map };
    // 照 placements 的位置與大小取縮好的圖。
    let draw = |c: &mut Canvas, key: &str, x: f64, y: f64, pw: f64, ph: f64, mirror: bool| -> Result<(), String> {
        let (sw, sh) = map.size(x, y, pw, ph);
        let img = scaled.get(&(key.to_string(), sw, sh)).ok_or_else(|| format!("缺縮放圖 {key}"))?;
        c.image(img, x, y, mirror);
        Ok(())
    };
    // Go 版以 3 倍（960×600）的點為單位；這裡換成畫格的點。
    let k = (map.sx / 3.0) as f32;
    match screen {
        Screen::Title(s) => {
            draw(&mut c, PERSON_KEY, 0.0, 0.0, 320.0, 200.0, false)?;
            draw(&mut c, &format!("title-phase-{}", s.phase), 18.0, 96.0, 285.0, 69.0, false)?;
            // 選項按鈕（Go 版 drawTitleHD）：紫底、淡紫框，目前選項用原版的閃爍色；字置中。
            let labels = ["單　打", "雙　打", "設　定", "結　束"];
            let size = 28.8 * k;
            let th = line_height(size);
            for (i, b) in s.buttons.iter().enumerate() {
                let (x, y) = (b[0] as f64, b[1] as f64);
                let (bw, bh) = (b[2] as f64 - x + 2.0, b[3] as f64 - y);
                c.rect(x, y, bw, bh, 0x4F3966);
                let ink = if i == s.selected { s.flash } else { 0xBB9BD8 };
                let (x0, y0, x1, y1) = c.rect_px(x, y, bw, bh);
                c.frame(x0, y0, x1, y1, ((2.0 * k).round() as i32).max(1), ink);
                let tw = crate::text::text_width(size, labels[i]);
                if tw > (x1 - x0) as f32 - 8.0 * k || th > (y1 - y0) as f32 {
                    return Err("標題選項字放不下".into());
                }
                c.text(x0 as f32 + ((x1 - x0) as f32 - tw) / 2.0, y0 as f32 + ((y1 - y0) as f32 - th) / 2.0, size, labels[i], 0xFAEFFF);
            }
            c.cursor(&s.cursor);
        }
        Screen::Selection(s) => {
            c.rect(0.0, 0.0, 320.0, 200.0, 0x4F4F4F);
            draw(&mut c, "selection-logo", 16.0, 72.0, 275.0, 45.0, false)?;
            for (side, character) in s.portraits.iter().enumerate() {
                let x = if side == 0 { 9.0 } else { 212.0 };
                c.rect(x, 13.0, 93.0, 93.0, 0x120E0A);
                c.rect(x, 13.0, 91.0, 91.0, 0xE4BA2E);
                match character {
                    Some(ch) => draw(&mut c, &format!("left-{ch}"), x + 2.0, 15.0, 89.0, 89.0, side == 1)?,
                    None => c.rect(x + 2.0, 15.0, 89.0, 89.0, 0xB90000),
                }
            }
            draw(&mut c, "selection-vs-crop", 110.0, 40.0, 93.0, 58.0, false)?;
            for i in 0..11 {
                let (tx, ty) = thumb_rect(i);
                c.rect(tx, ty, 33.0, 33.0, 0x151515);
                draw(&mut c, &format!("left-{i}"), tx + 1.0, ty + 1.0, 31.0, 31.0, false)?;
            }
            // 原版格框（第 150–182 列）上移 23 列到縮圖列。
            for &(x, y, v) in &s.selectors {
                let rgb = if v == BOX_IDLE { s.ink[0] } else { s.ink[1] };
                c.rect(x as f64, y as f64 - 23.0, 1.0, 1.0, rgb);
            }
            // 魔王（8–10）在原版沒有格框：顯示中的魔王肖像在 HD 縮圖外加一圈（Go 版相同）。
            for (side, character) in s.portraits.iter().enumerate() {
                let Some(ch) = *character else { continue };
                if ch < 8 {
                    continue;
                }
                let (tx, ty) = thumb_rect(ch as usize);
                let ink = s.ink[side];
                c.rect(tx, ty, 33.0, 1.0, ink);
                c.rect(tx, ty + 32.0, 33.0, 1.0, ink);
                c.rect(tx, ty, 1.0, 33.0, ink);
                c.rect(tx + 32.0, ty, 1.0, 33.0, ink);
            }
            c.cursor(&s.cursor_state);
        }
        Screen::Result(r) => {
            // Go 版 drawResultHD：報紙、兩側肖像（右側鏡像）、國旗、名字與標題字。
            let (a, b) = result_portraits(r);
            draw(&mut c, "paper", 0.0, 0.0, 320.0, 200.0, false)?;
            draw(&mut c, &a, 18.0, 34.0, 89.0, 89.0, false)?;
            draw(&mut c, &b, 214.0, 34.0, 89.0, 89.0, true)?;
            draw(&mut c, &format!("flag-{}", r.flags[0]), 30.0, 154.0, 65.0, 33.0, false)?;
            draw(&mut c, &format!("flag-{}", r.flags[1]), 226.0, 154.0, 65.0, 33.0, false)?;
            let d = k.round().max(1.0);
            for (side, &ch) in r.characters.iter().enumerate() {
                let x = if side == 0 { 18.0 } else { 214.0 };
                let b = c.rect_px(x, 130.0, 89.0, 20.0);
                c.fit_text(b, 37.0 * k, RESULT_NAMES[ch as usize], false, 3.0 * k, d, INK);
            }
            let glyphs: Vec<char> = RESULT_HEADINGS[r.outcome as usize].chars().collect();
            for (i, g) in glyphs.iter().enumerate() {
                let slot = if glyphs.len() == 2 && i == 1 { 2 } else { i };
                let b = c.rect_px(128.0, 15.0 + slot as f64 * 56.0, 65.0, 56.0);
                c.fit_text(b, 135.0 * k, &g.to_string(), true, 3.0 * k, d, INK);
            }
            if let Some(s) = &r.continued {
                // Go 版 drawContinueHD：新的不透明面板與字型，原點陣只用來辨識。
                let (x0, y0, x1, y1) = c.rect_px(PANEL_X as f64, PANEL_Y as f64, PANEL_W as f64, PANEL_H as f64);
                c.fill(x0, y0, x1, y1, 0x47270C);
                let i3 = (3.0 * k).round() as i32;
                c.fill(x0 + i3, y0 + i3, x1 - i3, y1 - i3, 0xB16F19);
                let i7 = (7.0 * k).round() as i32;
                c.frame(x0 + i7, y0 + i7, x1 - i7, y1 - i7, ((2.0 * k).round() as i32).max(1), 0xF5DA82);
                for (side, label) in ["再戰", "放棄"].iter().enumerate() {
                    let o = CONTINUE_OUTLINES[side];
                    let (bx0, by0, bx1, by1) = (c.map.x(o[0] as f64), c.map.y(o[1] as f64), c.map.x(o[2] as f64), c.map.y(o[3] as f64));
                    c.fill(bx0, by0, bx1, by1, 0xE0AE41);
                    let ink = if side == s.selected as usize { s.highlight } else { 0x613A0C };
                    c.frame(bx0, by0, bx1, by1, i3.max(1), ink);
                    let i4 = (4.0 * k).round() as i32;
                    c.fit_text((bx0 + i4, by0 + i4, bx1 - i4, by1 - i4), 45.0 * k, label, true, 3.0 * k, d, INK);
                }
            }
        }
    }
    Ok(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_follows_pointer_and_thumbs() {
        let pos = 100 * 320 + 50;
        let c = Cursor { points: vec![(pos, 0), (pos + 320 + 1, 0xFF), (pos + 15, 0)], colours: [0, 0xFFFFFF], pos };
        let moved = c.moved_to(60, 20);
        assert_eq!(moved.points, vec![(20 * 320 + 60, 0), (21 * 320 + 61, 0xFF), (20 * 320 + 75, 0)]);
        // 超出右緣與下緣的點不畫。
        let edge = c.moved_to(310, 199);
        assert_eq!(edge.points, vec![(199 * 320 + 310, 0)]);
        assert_eq!(edge.pos, 199 * 320 + 310);
        assert_eq!(thumb_at(28, 127), Some((0, 28, 127)));
        assert_eq!(thumb_at(60, 159), Some((0, 28, 127)));
        assert_eq!(thumb_at(61, 127), Some((1, 61, 127)));
        assert_eq!(thumb_at(291, 159), Some((7, 259, 127)));
        assert_eq!(thumb_at(292, 159), None);
        assert_eq!(thumb_at(110, 164), Some((8, 110, 164)));
        assert_eq!(thumb_at(208, 196), Some((10, 176, 164)));
        assert_eq!(thumb_at(27, 127), None);
        assert_eq!(thumb_at(100, 163), None);
        assert_eq!(thumb_at(109, 170), None);
    }

    #[test]
    fn cpm_runs_and_rejects() {
        // 2×2、無色盤、標記 FFh：一點 05、run（3 次 07）。
        let ok = [2, 0, 2, 0, 0, 0xFF, 5, 0xFF, 3, 7];
        let (w, h, px, _) = decode_cpm(&ok, 320, 200).unwrap();
        assert_eq!((w, h, px), (2, 2, vec![5, 7, 7, 7]));
        assert!(decode_cpm(&[2, 0, 2, 0, 0, 0xFF, 0xFF, 9, 7], 320, 200).is_err(), "run 越界");
        assert!(decode_cpm(&[2, 0, 2, 0, 0, 0xFF, 5], 320, 200).is_err(), "長度不足");
        assert!(decode_cpm(&[2, 0, 2, 0, 2, 0xFF, 5], 320, 200).is_err(), "旗標");
    }

    #[test]
    fn title_frame_matches_original_order() {
        // 框 (2, 1)–(5, 3)：上緣寫 x1 − x0 + 1 = 4 點到 (5, 1)，di 停在 (6, 1)；右緣寫 y1 − y0 − 1 = 1 點
        // (6, 1)；下緣從 (6, 2) 反向寫 4 點；左緣寫 1 點 (2, 2)。與 title.rs 的 draw_frame 同序。
        let mut buf = vec![0u8; 320 * 5];
        title_frame(&mut buf, [2, 1, 5, 3], 9);
        let set: Vec<usize> = buf.iter().enumerate().filter(|p| *p.1 == 9).map(|p| p.0).collect();
        let at = |x: usize, y: usize| y * 320 + x;
        let mut want = vec![at(2, 1), at(3, 1), at(4, 1), at(5, 1), at(6, 1), at(6, 2), at(5, 2), at(4, 2), at(3, 2), at(2, 2)];
        want.sort();
        assert_eq!(set, want);
    }

    #[test]
    fn paint_keeps_images_inside_the_frame() {
        let mut px = vec![0u32; 64 * 40];
        let mut c = Canvas { px: &mut px, w: 64, h: 40, map: Map { sx: 0.2, sy: 0.2 } };
        let mut img = Rgba::new(4, 2);
        img.px.fill(0xFF_FF0000);
        img.px[0] = 0xFF_00FF00;
        c.image(&img, 310.0, 195.0, true);
        // (62, 39) 起，翻轉後綠點在最右；超出畫格的部分不畫。
        assert_eq!(px[39 * 64 + 62], 0xFF0000);
        assert_eq!(px[39 * 64 + 63], 0xFF0000);
        let mut px2 = vec![0u32; 64 * 40];
        let mut c = Canvas { px: &mut px2, w: 64, h: 40, map: Map { sx: 0.2, sy: 0.2 } };
        c.image(&img, 0.0, 0.0, true);
        assert_eq!(px2[3], 0x00FF00);
        assert_eq!(px2[0], 0xFF0000);
    }
}
