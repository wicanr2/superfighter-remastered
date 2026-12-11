//! HD 呈現（規格 053 E）。讀 Go 版同一套素材（`assets/hd`），由繪製事件（規格 053 D）辨認
//! 背景與角色姿態，在視窗解析度直接合成；遊戲狀態與原貌畫面不受影響。
//!
//! - 一個畫格從背景事件開始、到送顯示事件結束。背景以 480×204 原背景的 SHA-256 認出場景。
//! - 角色圖（本體、附帶圖、飛行道具）依角色、圖號、圖檔群組（一般或勝利，比對記憶體中的
//!   圖檔指標表）與色盤組找姿態，核對原圖的寬高與 SHA-256，再核對 DAC 的 16 色。同角色時
//!   第二人可用 MAN.COL 換色；本體用第二色盤時，可由主色盤原稿換色（Go 版規格 041、045）。
//! - 影子、介面、開場字樣與送顯示後直寫的勝負字樣以原檔核對後改畫 HD（`shadows`、`hud`、
//!   `banners`）；其他寫入（星星、火花、數字……）照原版的點與色號放大畫上，順序不變。
//! - 不是對戰畫格時，以原檔重組標題、選角、結果報紙與接關整張畫面，與 A000h、DAC 相符才改畫 HD（`screens`）。
//! - 任何一項不符、素材未載入或未完成，整個畫格退回原貌；不畫半套。
//! - 核對與打包在模擬執行緒上。畫圖預設在呼叫的執行緒上（測試、推廣片，逐格決定）；
//!   [`Hd::paint_in_thread`] 改交給合成執行緒（`worker`，規格 058）。
//!
//! 定位照 Go 版 `renderdata.Sprite.Placement`，含原版以 byte 為單位裁切造成的位移，以及
//! 雙向翻轉時保留左裁切的來源起點（規格 040）。

pub mod assets;
pub mod banners;
pub mod hud;
pub mod image;
pub mod loader;
pub mod shadows;
pub mod screens;
mod worker;

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use sf_machine::sha256::sha256;
use sf_machine::{linear, DrawEvent, DrawKind, Machine, Sprite, SpritePart, DATA_SEG, VRAM_SEG};

use self::assets::{Assets, Palette16};
use self::banners::Banner;
use self::image::{over, pack, resize, unpremultiply, Rgba};
use self::loader::{Loaded, Request};
use self::shadows::ShadowItem;
use self::screens::{Scaled, Screen};
use self::worker::Worker;

/// 合成好的畫格，每點 0x00RRGGBB；尺寸等於畫格在視窗中的大小。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u32>,
}

impl Picture {
    /// 前端暫停用：每個分量減半（與 [`crate::screen::dim`] 相同）。
    pub fn dimmed(&self) -> Picture {
        Picture { w: self.w, h: self.h, px: self.px.iter().map(|p| (p >> 1) & 0x7F7F7F).collect() }
    }
}

/// 次數與耗時（微秒）。[`Hd::stats`] 記實際重畫（不含快取命中），[`Hd::calls`] 記模擬執行緒上
/// 每次 [`Hd::compose`] 呼叫。
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub paints: u64,
    pub total_us: u64,
    pub max_us: u64,
    /// 超過一個原版畫格（70 Hz 約 14.3 ms）的次數。
    pub slow: u64,
}

impl Stats {
    fn add(&mut self, us: u64) {
        self.paints += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
        self.slow += (us > 14_300) as u64;
    }
}

/// 合成中換成 HD 的一張角色圖（供測試與狀態顯示）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShownSprite {
    pub side: u8,
    /// 本體；否則是飛行物、光效等額外圖。
    pub body: bool,
    pub character: u8,
    pub slot: u8,
    /// 勝利圖檔（WIN.FIG）的圖。
    pub victory: bool,
    /// 原版畫這張圖用的色盤組：0 主色盤，1 第二色盤。
    pub bank: u8,
}

/// 原稿的配色。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Variant {
    Normal,
    /// 同角色第二人：主色盤換成 MAN.COL 的替代色。
    Alternate,
    /// 本體用第二色盤：主色盤原稿換成第二色盤，只換原圖用到的色號。
    Secondary,
}

#[derive(Clone, Debug)]
struct SpriteItem {
    side: u8,
    body: bool,
    character: u8,
    pose: usize,
    /// 色盤組（0 或 1）與色號基底。
    bank: u8,
    colour: u8,
    flags: u8,
    /// 原稿左上角與可見範圍，單位是畫面緩衝的點（x 0–319，y 為緩衝列）。
    origin: (i32, i32),
    clip: (i32, i32, i32, i32),
}

#[derive(Clone, Debug)]
enum Item {
    Sprite(SpriteItem),
    /// 已核對的影子：HD 改畫柔邊黑影。
    Shadow(ShadowItem),
    /// 已核對的介面疊圖：生命條、計時、字樣與勝場改畫 HD，其餘點照原版。
    Hud(hud::HudItem),
    /// 已核對的開場字樣：窗口內改畫 HD 字。
    Banner(Banner),
    /// 照原版畫的點：（畫面緩衝位移, 色號）。
    Writes(Vec<(u16, u8)>),
}

#[derive(Clone, Debug)]
struct Capture {
    serial: u64,
    scene: Result<u8, String>,
    camera: u16,
    /// 背景寫到的畫面緩衝列 `[lo, hi)`。
    rows: (i32, i32),
    items: Vec<Item>,
    /// 第一個不能換成 HD 的原因。
    error: Option<String>,
}

enum Slot<T> {
    Pending,
    Ready(T),
    Failed(String),
}

/// 一個對戰畫格的合成工作：核對通過後畫這一格要用的全部資料，不含機器狀態。
struct Battle {
    capture: Arc<Capture>,
    background: Arc<Rgba>,
    /// 每張角色圖（依畫格中的次序）的配色與原稿。
    plan: Vec<(Variant, Arc<Rgba>)>,
    start_row: i32,
    height: i32,
    dac: Box<[u8; 768]>,
    overscan: u8,
    w: u32,
    h: u32,
    /// 送顯示之後直寫 A000h 的點與已核對的字樣。
    post: Vec<(u16, u8)>,
    post_banners: Vec<Banner>,
    /// 兩名角色。
    pair: (u8, u8),
}

/// 一份合成工作。
enum Job {
    Battle(Battle),
    /// 整張畫面：狀態（含游標）、縮好的美術、輸出大小。
    Screen(Screen, Arc<Scaled>, u32, u32),
}

impl Job {
    fn label(&self) -> &'static str {
        match self {
            Job::Battle(_) => "HD 背景與角色",
            Job::Screen(s, ..) => s.label(),
        }
    }
}

/// 工作的鍵：相同就是同一張畫格，不必重畫。
#[derive(Clone, PartialEq)]
enum Key {
    /// 畫格序號、送顯示後直寫點數、寬、高、DAC。
    Battle(u64, usize, u32, u32, Box<[u8; 768]>),
    Screen(Screen, u32, u32),
}

impl Key {
    fn label(&self) -> &'static str {
        match self {
            Key::Battle(..) => "HD 背景與角色",
            Key::Screen(s, ..) => s.label(),
        }
    }
}

/// 畫圖與它的快取（姿態縮圖、介面字圖），只在畫圖的執行緒上用。
#[derive(Default)]
struct Painter {
    scaled: HashMap<(usize, Variant, u32, u32), Arc<Rgba>>,
    /// 縮圖快取對應的輸出大小與兩名角色。
    size: (u32, u32),
    pair: Option<(u8, u8)>,
    hud: hud::HudCache,
}

/// 畫圖的地方。
enum Painting {
    /// 在呼叫 [`Hd::compose`] 的執行緒上畫，逐格決定（測試、推廣片）。
    Inline(Painter),
    /// 交給合成執行緒（規格 058）。
    Thread(Worker<Job>),
}

type Poses = Arc<HashMap<usize, Arc<Rgba>>>;

pub struct Hd {
    pub enabled: bool,
    /// 最近一次合成的結果或退回原貌的原因。
    pub reason: String,
    assets: Arc<Assets>,
    tx: Sender<Request>,
    rx: Receiver<Loaded>,
    backgrounds: HashMap<u8, Slot<Arc<Rgba>>>,
    characters: HashMap<u8, Slot<Poses>>,
    building: Option<Capture>,
    ready: Option<Arc<Capture>>,
    /// 最近一次合成用的畫格與顯示起點列、可見列數。
    shown: Option<(Arc<Capture>, Vec<(u16, u8)>, Vec<Banner>, i32, i32)>,
    /// 實際重畫（不含快取命中）的次數、總時間與最長時間（微秒）。
    pub stats: Stats,
    /// 最近一次沿用上一格時，不經繪製事件改變的點：（點數, 第一點, 最後一點）。
    pub untracked: (usize, u16, u16),
    /// 送顯示時畫面緩衝的內容，加上之後直寫 A000h 的點：實際 A000h 應與它相同，
    /// 不同表示畫面已由不經事件的寫入換掉（標題、結果報紙等整張畫面）。
    expected: Option<Box<[u8]>>,
    /// 送顯示之後直寫 A000h 的點（勝負字樣），照原版點疊在 HD 畫格上；已核對的字圖範圍內
    /// 改畫 HD 字（`post_banners`）。
    post: Vec<(u16, u8)>,
    post_banners: Vec<Banner>,
    /// 上次送顯示時畫面緩衝的內容。
    buffer: Option<Box<[u8]>>,
    /// 上次送顯示之後、沒有進行中畫格時寫到畫面緩衝的點（回合結束重畫名字與勝場）。
    loose: Vec<(u16, u8)>,
    /// 同一段期間的繪製，已辨認（介面疊圖等）；第一個不能換成 HD 的原因另記。
    loose_items: Vec<Item>,
    loose_error: Option<String>,
    /// 沒有進行中的畫格時寫到畫面緩衝的列 `[lo, hi)`。
    orphan: Option<(i32, i32)>,
    serial: u64,
    /// 上一個背景的原色號與認出的場景。
    last_background: Option<(Vec<u8>, Result<u8, String>)>,
    /// 縮好的背景：（場景, 寬, 高, 圖）；圖為 None 表示縮放中。
    scaled_background: Option<(u8, u32, u32, Option<Arc<Rgba>>)>,
    painting: Painting,
    /// 同步合成時上一張畫格與它的鍵。
    last: Option<(Key, Arc<Picture>)>,
    /// 合成執行緒：目前段最近送出的工作的鍵、最近畫好的畫格。
    sent: Option<Key>,
    display: Option<Arc<Picture>>,
    /// 最近回傳的 HD 畫格是哪一種整張畫面（對戰畫格為 None）。
    shown_screen: Option<Screen>,
    /// 模擬執行緒上每次 [`Hd::compose`] 佔用的時間（含核對；同步合成時也含畫圖）。
    pub calls: Stats,
    /// 整張畫面的 HD 美術（依鍵）。
    screen_images: HashMap<String, Slot<Arc<Rgba>>>,
    /// 整張畫面縮好的圖、縮放中的（鍵, 寬, 高）與它們對應的畫格大小。
    screen_scaled: Arc<Scaled>,
    screen_scaling: std::collections::HashSet<(String, u32, u32)>,
    screen_size: (u32, u32),
    screen_now: Option<Screen>,
    /// 玩家的指標（原版畫面座標）；HD 選角把游標畫在這裡（[`Screen::put_cursor`]）。
    pub pointer: Option<(u16, u16)>,
}

/// 畫面緩衝段（ds:0Eh）。
const BACK_SEG: u16 = sf_game::ds::LOAD_BUF_SEG;
/// 畫面緩衝的列數：原版背景 204 列。
const BUFFER_ROWS: i32 = 204;

fn expand(v: u8) -> u8 {
    (v & 0x3F) << 2 | (v & 0x3F) >> 4
}

/// Go 版 `Sprite.Placement`：原稿左上角與可見範圍（緩衝座標）。
#[allow(clippy::too_many_arguments)]
fn placement(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    left: i32,
    right: i32,
    top: i32,
    flags: u8,
) -> Option<((i32, i32), (i32, i32, i32, i32))> {
    let (l, r) = ((left + 1) / 2, (right + 1) / 2);
    let pairs = (w + 1) / 2 - l - r;
    let rows = h - top;
    if pairs <= 0 || rows <= 0 {
        return None;
    }
    let (x, y) = (x.max(0), y.max(0));
    let (mut ox, mut oy) = (x - l * 2, y - top);
    let mut clip = (x, y, x + pairs * 2, y + rows);
    if flags & 0x40 != 0 {
        let origin = x + w - left - right;
        // 原 1480Ah（雙向翻轉）保留左裁切；只左右翻轉的 146E8h 改讀右側。
        let source_pair = if flags & 0x80 != 0 { l } else { r };
        ox = origin + source_pair * 2 + 1 - w;
        clip.0 = origin - pairs * 2 + 1;
        clip.2 = origin + 1;
    }
    if flags & 0x80 != 0 {
        oy = y + rows + 1 - h;
        clip.1 = y + 1;
        clip.3 = y + rows + 1;
    }
    let clip = (clip.0.max(0), clip.1.max(0), clip.2.min(320), clip.3.min(BUFFER_ROWS));
    if clip.0 >= clip.2 || clip.1 >= clip.3 {
        return None;
    }
    Some(((ox, oy), clip))
}

/// 依 [`placement`] 預測原版 blit 寫到畫面緩衝的點與色號，依位移排序。
fn predicted(packed: &[u8], origin: (i32, i32), clip: (i32, i32, i32, i32), flags: u8, colour: u8) -> Vec<(u16, u8)> {
    let (w, h) = (packed[0] as i32, packed[1] as i32);
    let stride = (w as usize).div_ceil(2);
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let b = packed[2 + y as usize * stride + x as usize / 2];
            let v = if x % 2 == 0 { b >> 4 } else { b & 0x0F };
            if v == 0 {
                continue;
            }
            let px = if flags & 0x40 != 0 { origin.0 + w - 1 - x } else { origin.0 + x };
            let py = if flags & 0x80 != 0 { origin.1 + h - 1 - y } else { origin.1 + y };
            if px >= clip.0 && px < clip.2 && py >= clip.1 && py < clip.3 {
                out.push(((py * 320 + px) as u16, v | colour));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Go 版 `alternateCharacterImage`：以原色盤到新色盤的色差，按距離加權轉移每點的 RGB。
/// `active` 非 0 時只用這些色號。alpha 不變。
fn recolour(src: &Rgba, base: &Palette16, target: &Palette16, active: u16) -> Rgba {
    let e = |p: &Palette16| p.map(|c| c.map(expand));
    let (base, target) = (e(base), e(target));
    if base == target {
        return src.clone();
    }
    let mut out = src.clone();
    for p in out.px.iter_mut() {
        let [r, g, b, a] = unpremultiply(*p);
        if a == 0 {
            continue;
        }
        let rgb = [r, g, b];
        let mut delta = [0f64; 3];
        let mut sum = 0f64;
        let mut exact = None;
        for i in 1..16 {
            if active != 0 && active & (1 << i) == 0 {
                continue;
            }
            let distance: f64 = (0..3).map(|k| (rgb[k] as f64 - base[i][k] as f64).powi(2)).sum();
            if distance == 0.0 {
                exact = Some(target[i]);
                break;
            }
            let reg = distance + 16.0;
            let weight = 1.0 / (reg * reg);
            sum += weight;
            for k in 0..3 {
                delta[k] += weight * (target[i][k] as f64 - base[i][k] as f64);
            }
        }
        let c = exact.unwrap_or_else(|| {
            [0, 1, 2].map(|k| if sum > 0.0 { (rgb[k] as f64 + delta[k] / sum).round().clamp(0.0, 255.0) as u8 } else { rgb[k] })
        });
        *p = pack(c[0], c[1], c[2], a);
    }
    out
}

impl Hd {
    pub fn new(assets: Assets) -> Hd {
        let assets = Arc::new(assets);
        let (tx, rx) = loader::spawn(assets.clone());
        Hd {
            enabled: true,
            reason: "等待對戰畫面".into(),
            assets,
            tx,
            rx,
            backgrounds: HashMap::new(),
            characters: HashMap::new(),
            building: None,
            ready: None,
            shown: None,
            stats: Stats::default(),
            untracked: (0, 0, 0),
            expected: None,
            post: Vec::new(),
            post_banners: Vec::new(),
            buffer: None,
            loose: Vec::new(),
            loose_items: Vec::new(),
            loose_error: None,
            orphan: None,
            serial: 0,
            last_background: None,
            scaled_background: None,
            painting: Painting::Inline(Painter::default()),
            last: None,
            sent: None,
            display: None,
            shown_screen: None,
            calls: Stats::default(),
            screen_images: HashMap::new(),
            screen_scaled: Arc::default(),
            screen_scaling: Default::default(),
            screen_size: (0, 0),
            screen_now: None,
            pointer: None,
        }
    }

    /// 開關 HD。關閉時丟掉進行中的畫格；開啟後從下一個背景事件開始合成。
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        self.building = None;
        self.ready = None;
        self.orphan = None;
        self.expected = None;
        self.post.clear();
        self.post_banners.clear();
        self.buffer = None;
        self.loose.clear();
        self.loose_items.clear();
        self.loose_error = None;
        self.screen_now = None;
        self.hide();
        self.reason = if on { "等待下一個畫格".into() } else { "原貌".into() };
    }

    /// 改由合成執行緒畫圖（視窗程式與 Android 版，規格 058）。
    pub fn paint_in_thread(&mut self) {
        let assets = self.assets.clone();
        let mut painter = Painter::default();
        self.painting = Painting::Thread(Worker::spawn("hd-paint", move |job| painter.paint(&assets, job)));
        self.last = None;
        self.hide();
    }

    /// 由合成執行緒畫圖。
    pub fn threaded(&self) -> bool {
        matches!(self.painting, Painting::Thread(_))
    }

    /// 合成執行緒還沒畫好目前段最近送出的工作。
    pub fn waiting(&self) -> bool {
        matches!(&self.painting, Painting::Thread(w) if w.waiting())
    }

    /// 合成執行緒沒畫就略過的工作數（被較新的取代，或所屬的段已結束）。
    pub fn skipped(&self) -> u64 {
        match &self.painting {
            Painting::Thread(w) => w.skipped(),
            Painting::Inline(_) => 0,
        }
    }

    /// 這一格不顯示 HD（畫面更新關閉）：結束目前段。
    pub fn discard(&mut self) {
        self.hide();
    }

    /// 最近回傳的 HD 畫格是哪一種整張畫面；對戰畫格為 None。
    pub fn shown_screen(&self) -> Option<&Screen> {
        self.shown_screen.as_ref()
    }

    /// 這一格退回原貌。合成執行緒結束目前段：之前送出的工作不畫，畫好的結果不用。
    fn hide(&mut self) {
        if let Painting::Thread(w) = &mut self.painting {
            w.reset();
        }
        self.sent = None;
        self.display = None;
    }

    /// 這一格與上一份工作相同：同步合成時比上一張畫格，合成執行緒比目前段最近送出的工作。
    fn current(&self, key: &Key) -> bool {
        match self.painting {
            Painting::Inline(_) => self.last.as_ref().is_some_and(|l| &l.0 == key),
            Painting::Thread(_) => self.sent.as_ref() == Some(key),
        }
    }

    /// 記下回傳的畫格是哪一份工作（[`Hd::shown`] 等查詢與指標換算用）。
    fn show(&mut self, job: &Job) {
        self.reason = job.label().into();
        match job {
            Job::Battle(b) => {
                self.shown = Some((b.capture.clone(), b.post.clone(), b.post_banners.clone(), b.start_row, b.height));
                self.shown_screen = None;
            }
            Job::Screen(s, ..) => {
                self.shown = None;
                self.shown_screen = Some(s.clone());
            }
        }
    }

    /// 收下合成執行緒畫好的畫格。畫不出來時這一段結束。
    fn collect(&mut self) {
        let done = match &mut self.painting {
            Painting::Thread(w) => w.collect(),
            Painting::Inline(_) => return,
        };
        for d in done {
            self.stats.add(d.us);
            match d.result {
                Ok(pic) => {
                    self.display = Some(pic);
                    self.show(&d.job);
                }
                Err(e) => {
                    self.reason = e;
                    self.hide();
                    return;
                }
            }
        }
    }

    /// 畫這一格（同步合成），或送給合成執行緒並回傳目前段最近畫好的畫格。`job` 為 None
    /// 表示與上一份相同。
    fn render(&mut self, key: Key, job: Option<Job>) -> Option<Arc<Picture>> {
        match &mut self.painting {
            Painting::Inline(painter) => {
                let Some(job) = job else {
                    self.reason = key.label().into();
                    return self.last.as_ref().map(|l| l.1.clone());
                };
                let t = std::time::Instant::now();
                match painter.paint(&self.assets, &job) {
                    Ok(pic) => {
                        self.stats.add(t.elapsed().as_micros() as u64);
                        let pic = Arc::new(pic);
                        self.last = Some((key, pic.clone()));
                        self.show(&job);
                        Some(pic)
                    }
                    Err(e) => {
                        self.reason = e;
                        None
                    }
                }
            }
            Painting::Thread(worker) => {
                if let Some(job) = job {
                    worker.submit(job);
                    self.sent = Some(key);
                }
                match &self.display {
                    Some(p) => Some(p.clone()),
                    None => {
                        self.reason = "HD 合成中".into();
                        None
                    }
                }
            }
        }
    }

    /// 繪製事件（寫入前）。
    pub fn event(&mut self, e: &DrawEvent, m: &Machine) {
        if !self.enabled {
            self.building = None;
            self.ready = None;
            return;
        }
        let back = linear(m.mem.r16(DATA_SEG, BACK_SEG), 0);
        match e.kind {
            DrawKind::Background { camera, .. } => {
                self.serial += 1;
                let scene = self.identify(e.raster.src.0, m);
                let first = (e.raster.dst.1 / 320) as i32;
                let rows = (first, first + e.raster.rows as i32);
                let mut error = None;
                if linear(e.raster.dst.0, 0) != back || e.raster.dst.1 % 320 != 0 {
                    error = Some("背景目的地未對應，保留原貌".to_string());
                }
                // 上一次送顯示之後、這次背景之前的寫入，要被這次背景蓋掉才算數。
                if let Some((lo, hi)) = self.orphan.take() {
                    if lo < rows.0 || hi > rows.1 {
                        error.get_or_insert("背景之外的寫入保留原貌".into());
                    }
                }
                self.building = Some(Capture { serial: self.serial, scene, camera, rows, items: Vec::new(), error });
            }
            DrawKind::Present { .. } => {
                // 13E5Ch 把來源整段 64 KiB 複製到 A000h:0；複製前的來源就是接著要顯示的內容。
                let src = linear(e.raster.src.0, e.raster.src.1);
                let snap: Option<Box<[u8]>> =
                    (src as usize + 0x10000 <= sf_machine::memory::SIZE).then(|| m.mem.slice(src, 0x10000).into());
                self.ready = match self.building.take() {
                    Some(c) => Some(Arc::new(c)),
                    None => snap.as_deref().and_then(|s| self.carry(s)),
                };
                self.expected = snap.clone();
                self.buffer = snap;
                self.post.clear();
                self.post_banners.clear();
                self.loose.clear();
                self.loose_items.clear();
                self.loose_error = None;
            }
            kind => {
                let mut writes = Vec::new();
                let mut vram = Vec::new();
                e.raster.run(
                    |s, o| m.mem.r8(s, o),
                    |s, o, v| {
                        let lin = linear(s, o);
                        if lin.wrapping_sub(back) < 0x10000 {
                            writes.push(((lin - back) as u16, v));
                        } else if lin.wrapping_sub(VRAM_SEG as u32 * 16) < 0x10000 {
                            vram.push(((lin - VRAM_SEG as u32 * 16) as u16, v));
                        }
                    },
                );
                // 畫格進行中寫 A000h 的點會被接著的送顯示整段蓋掉；送顯示之後的才留在畫面上。
                if self.building.is_none() && !vram.is_empty() {
                    if let Some(x) = self.expected.as_mut() {
                        for &(off, v) in &vram {
                            x[off as usize] = v;
                        }
                    }
                    // 勝負字樣（13963h）：字圖與寫入都核對過才改畫 HD 字，否則照原版點。
                    if let (DrawKind::Glyph { bank, entry }, Ok(art)) = (kind, &self.assets.banners) {
                        if let Ok(b) = banners::victory(art, e, bank, entry, &vram, m) {
                            self.post_banners.push(b);
                        }
                    }
                    self.post.extend(vram);
                }
                if self.building.is_none() {
                    for &(off, _) in &writes {
                        let r = (off / 320) as i32;
                        let (lo, hi) = self.orphan.unwrap_or((r, r + 1));
                        self.orphan = Some((lo.min(r), hi.max(r + 1)));
                    }
                    self.loose.extend(writes.iter().copied());
                }
                let item = match kind {
                    DrawKind::Sprite(s) => self.resolve(&s, &writes, m).map(Item::Sprite),
                    DrawKind::Shadow { side, x } => match &self.assets.shadow {
                        Ok(art) => {
                            let camera = m.mem.r16(DATA_SEG, sf_game::fighter::CAMERA_X);
                            shadows::resolve(art, e, side, x, camera, &writes, m).map(Item::Shadow)
                        }
                        Err(_) => Ok(Item::Writes(writes)),
                    },
                    DrawKind::Board => match &self.assets.hud {
                        Ok(_) if linear(e.raster.dst.0, 0) != back => Err("介面目的地未對應，保留原貌".into()),
                        Ok(art) => hud::resolve(art, e, &writes, m).map(Item::Hud),
                        Err(_) => Ok(Item::Writes(writes)),
                    },
                    DrawKind::RoundBanner { phase, .. } => match &self.assets.banners {
                        Ok(art) => banners::round(art, e, phase, back, &writes, m).map(Item::Banner),
                        Err(_) => Ok(Item::Writes(writes)),
                    },
                    _ => Ok(Item::Writes(writes)),
                };
                // 沒有進行中的畫格：留給沒有新背景的送顯示沿用（見 `carry`）。
                let Some(c) = self.building.as_mut() else {
                    match item {
                        Ok(i) => self.loose_items.push(i),
                        Err(r) => {
                            self.loose_error.get_or_insert(r);
                        }
                    }
                    return;
                };
                match item {
                    Ok(i) => c.items.push(i),
                    Err(r) => {
                        c.error.get_or_insert(r);
                    }
                }
            }
        }
    }

    /// 沒有新背景就送顯示（15E3Fh 回合結束：重畫名字、勝場與介面後送顯示）：沿用上一格的組成，
    /// 加上這段期間的寫入。畫面緩衝只能在這些寫入的位置改變，且寫入都在背景列內。
    fn carry(&mut self, snap: &[u8]) -> Option<Arc<Capture>> {
        let prev = self.ready.as_ref()?;
        let before = self.buffer.as_ref()?;
        let mut error = None;
        let mut touched = vec![false; 0x10000];
        for &(off, _) in &self.loose {
            let r = (off / 320) as i32;
            if r < prev.rows.0 || r >= prev.rows.1 {
                error = Some("背景之外的寫入保留原貌".to_string());
            }
            touched[off as usize] = true;
        }
        // 不經繪製事件改變的點（回合結束 files::load_sample 把語音讀到資料段 +3C00h，超過 6400h bytes 就溢進畫面緩衝開頭），
        // 原版畫面上也會出現：照原版點收進畫格。
        let untracked: Vec<(u16, u8)> = before
            .iter()
            .zip(snap)
            .enumerate()
            .filter(|&(i, (a, b))| a != b && !touched[i])
            .map(|(i, (_, &b))| (i as u16, b))
            .collect();
        for &(off, _) in &untracked {
            let r = (off / 320) as i32;
            if r < prev.rows.0 || r >= prev.rows.1 {
                error = Some("背景之外的寫入保留原貌".to_string());
            }
        }
        self.untracked = (untracked.len(), untracked.first().map_or(0, |p| p.0), untracked.last().map_or(0, |p| p.0));
        self.serial += 1;
        let mut c = (**prev).clone();
        c.serial = self.serial;
        if !untracked.is_empty() {
            c.items.push(Item::Writes(untracked));
        }
        c.items.extend(self.loose_items.iter().cloned());
        if c.error.is_none() {
            c.error = error.or_else(|| self.loose_error.clone());
        }
        Some(Arc::new(c))
    }

    /// 以 480×204 原背景的 SHA-256 認出場景。
    fn identify(&mut self, seg: u16, m: &Machine) -> Result<u8, String> {
        let base = linear(seg, 0);
        if base as usize + 480 * 204 > sf_machine::memory::SIZE {
            return Err("背景來源越界".into());
        }
        let bytes = m.mem.slice(base, 480 * 204);
        if let Some((prev, scene)) = &self.last_background {
            if prev.as_slice() == bytes {
                return scene.clone();
            }
        }
        let sha = sha256(bytes);
        let scene = match self.assets.background_by_reference(&sha) {
            Some(d) => Ok(d.scene),
            None => Err("此場景保留原貌".into()),
        };
        self.last_background = Some((bytes.to_vec(), scene.clone()));
        scene
    }

    /// 一張角色圖換成哪個姿態（Go 版 `Characters.Select` 的單張部分）。
    /// `writes` 是這次 blit 寫到畫面緩衝的點，用來核對定位。
    fn resolve(&self, s: &Sprite, writes: &[(u16, u8)], m: &Machine) -> Result<SpriteItem, String> {
        let side = s.side as u16;
        let character = m.mem.r16(DATA_SEG, sf_game::ds::FIGHTER_P1 + side * 2);
        if character > 10 || side > 1 {
            return Err("角色編號未對應".into());
        }
        let character = character as u8;
        let body = s.part == SpritePart::Body;
        let bank = (s.colour >> 4) & 1;
        if s.colour != 0xC0 + 0x20 * s.side + 0x10 * bank {
            return Err("此色盤保留原貌".into());
        }
        let table_off = sf_game::fighter::SPRITE_INDEX + 0x120 * side;
        let table: Vec<u8> = (0..0x120u16).map(|i| m.mem.r8(DATA_SEG, table_off + i)).collect();
        let victory = if self.assets.tables.get(&(character, false)) == Some(&table) {
            false
        } else if self.assets.tables.get(&(character, true)) == Some(&table) {
            true
        } else {
            return Err("角色圖像群組未對應，保留原貌".into());
        };
        if !body && ((s.flags & 0xC0 != 0 && s.flags & 0xC0 != 0x40) || s.left != 0 || s.right != 0 || s.top != 0) {
            return Err("此特效翻轉或裁切保留原貌".into());
        }
        if s.sprite >= 72 || (victory && bank == 1) {
            return Err("角色圖像群組未對應，保留原貌".into());
        }
        let missing = || format!("此動作的 HD 素材尚未完成（角色 {character}、圖 {}、色盤組 {bank}），保留原貌", s.sprite);
        let pose = if body && bank == 1 {
            let p = self.assets.pose(character, s.sprite, 0).ok_or_else(missing)?;
            if !self.assets.poses[p].secondary_main {
                return Err(missing());
            }
            p
        } else {
            self.assets.pose(character, s.sprite, if victory { 2 } else { bank }).ok_or_else(missing)?
        };
        let p = &self.assets.poses[pose];
        let (seg, off) = s.image;
        let (w, h) = (m.mem.r8(seg, off), m.mem.r8(seg, off.wrapping_add(1)));
        if (w, h) != (p.width, p.height) {
            return Err("角色來源不符，保留原貌".into());
        }
        let len = 2 + (w as u16).div_ceil(2) * h as u16;
        let packed: Vec<u8> = (0..len).map(|i| m.mem.r8(seg, off.wrapping_add(i))).collect();
        if sha256(&packed) != p.source_sha256 {
            return Err("角色來源不符，保留原貌".into());
        }
        // 本體用場景座標減鏡頭；附帶圖與飛行道具用 blit 入口位置（Go 版相同）。
        let (x, y) = if body {
            (s.x.wrapping_sub(s.camera) as i16 as i32, s.y as i32)
        } else {
            ((s.origin % 320) as i32, (s.origin / 320) as i32)
        };
        let (wi, hi) = (w as i32, h as i32);
        let (origin, clip) = placement(x, y, wi, hi, s.left as i32, s.right as i32, s.top as i32, s.flags)
            .ok_or("角色圖在畫面外")?;
        // 定位要與原版實際寫入的點與色號完全相同（Go 版 spriteGeometryMatches）。
        let mut actual = writes.to_vec();
        actual.sort_unstable();
        if predicted(&packed, origin, clip, s.flags, s.colour) != actual {
            return Err("翻轉或裁切未吻合原版寫入，保留原貌".into());
        }
        Ok(SpriteItem { side: s.side, body, character, pose, bank, colour: s.colour, flags: s.flags, origin, clip })
    }

    /// 收下背景執行緒載好的圖。
    fn poll(&mut self) {
        while let Ok(l) = self.rx.try_recv() {
            match l {
                Loaded::Background(s, r) => {
                    self.backgrounds.insert(s, r.map_or_else(Slot::Failed, Slot::Ready));
                }
                Loaded::Character(c, r) => {
                    self.characters.insert(c, r.map_or_else(Slot::Failed, |p| Slot::Ready(Arc::new(p))));
                }
                Loaded::Scaled(s, w, h, img) => {
                    if let Some((ks, kw, kh, slot)) = self.scaled_background.as_mut() {
                        if (*ks, *kw, *kh) == (s, w, h) {
                            *slot = Some(img);
                        }
                    }
                }
                Loaded::ScreenImages(v) => {
                    for (k, r) in v {
                        self.screen_images.insert(k, r.map_or_else(Slot::Failed, Slot::Ready));
                    }
                }
                Loaded::ScreenScaled(v) => {
                    for (k, img) in v {
                        // 視窗大小已改的舊結果不要。
                        if self.screen_scaling.remove(&k) {
                            Arc::make_mut(&mut self.screen_scaled).insert(k, img);
                        }
                    }
                }
            }
        }
    }

    fn background(&mut self, scene: u8) -> Result<Arc<Rgba>, String> {
        match self.backgrounds.get(&scene) {
            Some(Slot::Ready(b)) => Ok(b.clone()),
            Some(Slot::Failed(e)) => Err(format!("HD 背景無法載入，保留原貌：{e}")),
            Some(Slot::Pending) => Err("HD 背景載入中".into()),
            None => {
                let _ = self.tx.send(Request::Background(scene));
                self.backgrounds.insert(scene, Slot::Pending);
                Err("HD 背景載入中".into())
            }
        }
    }

    fn poses(&mut self, character: u8) -> Result<Poses, String> {
        match self.characters.get(&character) {
            Some(Slot::Ready(p)) => Ok(p.clone()),
            Some(Slot::Failed(e)) => Err(format!("HD 角色無法載入，保留原貌：{e}")),
            Some(Slot::Pending) => Err("HD 角色載入中".into()),
            None => {
                let _ = self.tx.send(Request::Character(character));
                self.characters.insert(character, Slot::Pending);
                Err("HD 角色載入中".into())
            }
        }
    }

    /// 等所有載入完成（測試用）。
    pub fn wait_loaded(&mut self, timeout: std::time::Duration) -> bool {
        let end = std::time::Instant::now() + timeout;
        loop {
            self.poll();
            let pending = self.backgrounds.values().any(|s| matches!(s, Slot::Pending))
                || self.characters.values().any(|s| matches!(s, Slot::Pending))
                || matches!(self.scaled_background, Some((_, _, _, None)))
                || self.screen_images.values().any(|s| matches!(s, Slot::Pending))
                || !self.screen_scaling.is_empty();
            if !pending {
                return true;
            }
            if std::time::Instant::now() >= end {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// 依目前的 DAC 與顯示幾何合成 `w × h` 的 HD 畫格；不能合成時回傳 None 並在 `reason` 寫原因。
    /// 由合成執行緒畫圖時，回傳的是目前段最近畫好的畫格，可能比這一格早（規格 058）。
    pub fn compose(&mut self, m: &Machine, w: u32, h: u32) -> Option<Arc<Picture>> {
        let t = std::time::Instant::now();
        let out = self.compose_frame(m, w, h);
        self.calls.add(t.elapsed().as_micros() as u64);
        out
    }

    fn compose_frame(&mut self, m: &Machine, w: u32, h: u32) -> Option<Arc<Picture>> {
        self.poll();
        self.collect();
        self.screen_now = None;
        if matches!(&self.painting, Painting::Thread(t) if t.stopped()) {
            self.reason = "HD 合成執行緒已停止，保留原貌".into();
            self.hide();
            return None;
        }
        let prepared = match self.prepare_battle(m, w, h) {
            Ok(p) => Ok(p),
            Err(r) => {
                // 不是對戰畫格時，看是不是整張畫面（標題、選角、結果報紙、接關）。
                let screen = if self.enabled { screens::recognise(&self.assets.screen_refs, m) } else { None };
                match screen {
                    None => Err(r),
                    Some(s) => {
                        self.screen_now = Some(s.clone());
                        let mut s = s;
                        if let Some((x, y)) = self.pointer {
                            s.put_cursor(x, y);
                        }
                        self.prepare_screen(s, w, h)
                    }
                }
            }
        };
        match prepared {
            Ok((key, job)) => self.render(key, job),
            Err(r) => {
                self.reason = r;
                self.hide();
                None
            }
        }
    }

    /// 最近一次合成認出的整張畫面（不論 HD 是否已畫出）。
    pub fn screen(&self) -> Option<&Screen> {
        self.screen_now.as_ref()
    }

    /// 整張畫面的工作；與上一份相同時 job 為 None。
    fn prepare_screen(&mut self, s: Screen, w: u32, h: u32) -> Result<(Key, Option<Job>), String> {
        let key = Key::Screen(s.clone(), w, h);
        if self.current(&key) {
            return Ok((key, None));
        }
        if let Err(e) = &self.assets.screens {
            return Err(format!("畫面 HD 素材無法載入，保留原貌：{e}"));
        }
        // 這個畫面用的美術：缺的一次要齊，任何一張不能讀就整張退回原貌。
        let mut art = HashMap::new();
        let mut missing = Vec::new();
        let mut pending = false;
        for key in s.art_keys() {
            match self.screen_images.get(&key) {
                Some(Slot::Ready(a)) => {
                    art.insert(key, a.clone());
                }
                Some(Slot::Failed(e)) => return Err(format!("畫面 HD 素材無法載入，保留原貌：{e}")),
                Some(Slot::Pending) => pending = true,
                None => missing.push(key),
            }
        }
        if !missing.is_empty() {
            for k in &missing {
                self.screen_images.insert(k.clone(), Slot::Pending);
            }
            let _ = self.tx.send(Request::ScreenImages(missing));
            pending = true;
        }
        if pending {
            return Err("畫面 HD 素材載入中".into());
        }
        // 縮放：視窗大小改了就丟掉舊尺寸的縮圖。
        if self.screen_size != (w, h) {
            self.screen_scaled = Arc::default();
            self.screen_scaling.clear();
            self.screen_size = (w, h);
        }
        let mut wanted = Vec::new();
        for (key, sw, sh) in screens::needs(&s, w, h) {
            let k = (key, sw, sh);
            if self.screen_scaled.contains_key(&k) || self.screen_scaling.contains(&k) {
                continue;
            }
            let img = art.get(&k.0).ok_or_else(|| format!("畫面 HD 缺 {}", k.0))?.clone();
            self.screen_scaling.insert(k.clone());
            wanted.push((k.0, img, k.1, k.2));
        }
        if !wanted.is_empty() {
            let _ = self.tx.send(Request::ScaleScreen(wanted));
        }
        if !self.screen_scaling.is_empty() {
            return Err("畫面 HD 縮放中".into());
        }
        let scaled = self.screen_scaled.clone();
        Ok((key, Some(Job::Screen(s, scaled, w, h))))
    }

    /// 最近一次合成的場景、顯示起點列與可見列數。
    pub fn shown(&self) -> Option<(u8, i32, i32)> {
        let (c, _, _, start, height) = self.shown.as_ref()?;
        Some((*c.scene.as_ref().ok()?, *start, *height))
    }

    /// 最近一次合成含的送顯示後直寫點數（勝負字樣）。
    pub fn posted(&self) -> usize {
        self.shown.as_ref().map_or(0, |s| s.1.len())
    }

    /// 最近一次合成中照原版畫的點：（畫面緩衝位移, 最後的色號），不含之後被 HD 角色圖範圍
    /// 蓋到的點，含送顯示後直寫 A000h 的點。這些點在 HD 畫格中應與原貌同色。
    pub fn written(&self) -> Vec<(u16, u8)> {
        let Some((c, post, banners, _, _)) = &self.shown else { return Vec::new() };
        let mut map: HashMap<u16, u8> = HashMap::new();
        for i in &c.items {
            match i {
                Item::Writes(w) => map.extend(w.iter().copied()),
                Item::Sprite(s) => map.retain(|&off, _| {
                    let (x, y) = ((off % 320) as i32, (off / 320) as i32);
                    !(x >= s.clip.0 && x < s.clip.2 && y >= s.clip.1 && y < s.clip.3)
                }),
                // 柔邊黑影蓋住方框內先前的點。
                Item::Shadow(s) => map.retain(|&off, _| {
                    let (x, y) = ((off % 320) as i32, (off / 320) as i32);
                    !(x >= s.clip.0 && x < s.clip.1 && (shadows::ROW..shadows::ROW + 9).contains(&y))
                }),
                Item::Hud(h) => {
                    map.retain(|&off, _| !h.replaced(off));
                    map.extend(h.kept.iter().copied());
                }
                Item::Banner(b) => map.retain(|&off, _| !b.replaced(off)),
            }
        }
        map.extend(post.iter().copied());
        map.retain(|&off, _| !banners.iter().any(|b| b.replaced(off)));
        let mut out: Vec<(u16, u8)> = map.into_iter().collect();
        out.sort_unstable();
        out
    }

    /// 最近一次合成中換成 HD 字的字樣（開場與勝負）。
    pub fn banners(&self) -> Vec<String> {
        let Some((c, _, post, _, _)) = &self.shown else { return Vec::new() };
        let opening = c.items.iter().filter_map(|i| if let Item::Banner(b) = i { Some(b) } else { None });
        opening.chain(post).map(|b| b.label.clone()).collect()
    }

    /// 最近一次合成中換成柔邊黑影的影子數。
    pub fn shadows(&self) -> usize {
        let Some((c, _, _, _, _)) = &self.shown else { return 0 };
        c.items.iter().filter(|i| matches!(i, Item::Shadow(_))).count()
    }

    /// 最近一次合成中換成 HD 的介面疊圖：（計時, 兩人生命, 兩人顯示的勝場）。
    pub fn huds(&self) -> Vec<(u16, [u16; 2], [u16; 2])> {
        let Some((c, _, _, _, _)) = &self.shown else { return Vec::new() };
        c.items
            .iter()
            .filter_map(|i| if let Item::Hud(h) = i { Some((h.state.timer, h.state.health, h.state.display)) } else { None })
            .collect()
    }

    /// 最近一次合成中換成 HD 的角色圖。
    pub fn sprites(&self) -> Vec<ShownSprite> {
        let Some((c, _, _, _, _)) = &self.shown else { return Vec::new() };
        c.items
            .iter()
            .filter_map(|i| match i {
                Item::Sprite(s) => {
                    let p = &self.assets.poses[s.pose];
                    Some(ShownSprite { side: s.side, body: s.body, character: s.character, slot: p.slot, victory: p.victory, bank: s.bank })
                }
                _ => None,
            })
            .collect()
    }

    /// 對戰畫格的工作：核對這一格，通過後打包；與上一份相同時 job 為 None。
    fn prepare_battle(&mut self, m: &Machine, w: u32, h: u32) -> Result<(Key, Option<Job>), String> {
        if !self.enabled {
            return Err("原貌".into());
        }
        let capture = self.ready.clone().ok_or("此畫面保留原貌")?;
        if let Some(e) = &capture.error {
            return Err(e.clone());
        }
        let scene = capture.scene.clone()?;
        let def = self.assets.backgrounds.iter().find(|d| d.scene == scene).cloned().ok_or("此場景保留原貌")?;
        let (start, pitch, height) = m.vga.geometry().ok_or("顯示設定未對應，保留原貌")?;
        let start_row = (start / 320) as i32;
        if pitch != 320 || start % 320 != 0 || start_row + height as i32 > BUFFER_ROWS {
            return Err("顯示設定未對應，保留原貌".into());
        }
        if start_row < capture.rows.0 || start_row + height as i32 > capture.rows.1 {
            return Err("可見列超出背景，保留原貌".into());
        }
        // 實際顯示的 A000h 要等於送顯示的內容加上之後的直寫；整張畫面換掉時就不是這個畫格。
        let expected = self.expected.as_ref().ok_or("此畫面保留原貌")?;
        let vram = m.mem.slice(VRAM_SEG as u32 * 16, 0x10000);
        let (a, b) = (start_row as usize * 320, (start_row as usize + height as usize) * 320);
        if vram[a..b] != expected[a..b] {
            return Err("畫面已不是這個對戰畫格，保留原貌".into());
        }
        // 影子換成黑影的前提：原版影子色（A7h）就是 BOARD.COL 的影子色。
        if capture.items.iter().any(|i| matches!(i, Item::Shadow(_))) {
            let want = self.assets.shadow.as_ref().map(|a| a.colour).map_err(|e| e.clone())?;
            if m.vga.dac[0xA7 * 3..0xA7 * 3 + 3] != want {
                return Err("影子色盤未對應，保留原貌".into());
            }
        }
        // 介面與字樣換成 HD 的前提：色號 A0h–AFh 是 BOARD.COL 的介面色。
        if capture.items.iter().any(|i| matches!(i, Item::Hud(_) | Item::Banner(_))) || !self.post_banners.is_empty() {
            let want = self.assets.hud.as_ref().map(|a| a.palette).map_err(|e| e.clone())?;
            if m.vga.dac[0xA0 * 3..0xB0 * 3] != want {
                return Err("介面色盤轉換中，保留原貌".into());
            }
        }
        let dac = &m.vga.dac;
        let colours: Vec<u8> = dac[..384].iter().map(|&v| expand(v)).collect();
        if sha256(&colours) != Assets::palette_sha(&def) {
            return Err("色盤轉場，保留原貌".into());
        }
        // 兩名角色的本體各一張。
        let mut bodies = [None, None];
        for i in &capture.items {
            if let Item::Sprite(s) = i {
                if s.body {
                    if bodies[s.side as usize].is_some() {
                        return Err("角色次序未對應".into());
                    }
                    bodies[s.side as usize] = Some(s.character);
                }
            }
        }
        let [Some(c0), Some(c1)] = bodies else { return Err("等待兩名完整角色".into()) };
        let same = c0 == c1;
        // 換角色後釋放其他角色的圖（每名約 20–27 MiB）；縮圖由畫圖的一方釋放（Painter）。
        if self.characters.len() > 2 {
            self.characters.retain(|&c, s| c == c0 || c == c1 || matches!(s, Slot::Pending));
        }
        // 素材：背景與兩名角色都要載好。
        let source = self.background(scene)?;
        // 背景整張縮到輸出比例（480 × 204 原尺寸），在載入執行緒做；縮好之前退回原貌。
        let (bw, bh) = ((480 * w).div_ceil(320), (204 * h).div_ceil(200));
        let background = match &self.scaled_background {
            Some((s, a, b, Some(img))) if (*s, *a, *b) == (scene, bw, bh) => img.clone(),
            Some((s, a, b, None)) if (*s, *a, *b) == (scene, bw, bh) => return Err("HD 背景縮放中".into()),
            _ => {
                let _ = self.tx.send(Request::Scale(scene, source, bw, bh));
                self.scaled_background = Some((scene, bw, bh, None));
                return Err("HD 背景縮放中".into());
            }
        };
        let mut poses = HashMap::new();
        for c in [c0, c1] {
            poses.insert(c, self.poses(c)?);
        }
        // 每張角色圖的配色。
        let mut plan = Vec::new();
        for i in &capture.items {
            let Item::Sprite(s) = i else { continue };
            let lookup = |bank: u8| self.assets.palettes.get(&(s.character, bank));
            let actual: Palette16 = std::array::from_fn(|k| {
                let p = (s.colour as usize + k) * 3;
                [dac[p], dac[p + 1], dac[p + 2]]
            });
            let variant = if lookup(s.bank) == Some(&actual) {
                if s.body && s.bank == 1 {
                    Variant::Secondary
                } else {
                    Variant::Normal
                }
            } else if s.bank == 0 && s.side == 1 && same && self.assets.alternate.get(&s.character) == Some(&actual) {
                Variant::Alternate
            } else {
                return Err("角色色盤轉場，保留原貌".into());
            };
            let crop = poses.get(&s.character).and_then(|p| p.get(&s.pose)).ok_or("此動作的 HD 素材尚未完成，保留原貌")?;
            plan.push((variant, crop.clone()));
        }
        let key = Key::Battle(capture.serial, self.post.len(), w, h, Box::new(*dac));
        if self.current(&key) {
            return Ok((key, None));
        }
        let job = Battle {
            capture,
            background,
            plan,
            start_row,
            height: height as i32,
            dac: Box::new(*dac),
            overscan: m.vga.overscan,
            w,
            h,
            post: self.post.clone(),
            post_banners: self.post_banners.clone(),
            pair: (c0, c1),
        };
        Ok((key, Some(Job::Battle(job))))
    }
}

impl Painter {
    fn paint(&mut self, assets: &Assets, job: &Job) -> Result<Picture, String> {
        match job {
            Job::Battle(b) => Ok(self.battle(assets, b)),
            Job::Screen(s, scaled, w, h) => Ok(Picture { w: *w, h: *h, px: screens::paint(s, scaled, *w, *h)? }),
        }
    }

    /// 畫一個對戰畫格。
    fn battle(&mut self, assets: &Assets, job: &Battle) -> Picture {
        let Battle { capture, background, plan, start_row, height, dac, overscan, w, h, post, post_banners, pair } = job;
        let (start_row, height, w, h) = (*start_row, *height, *w, *h);
        // 輸出大小改了就丟掉縮圖；兩名角色換人時只留目前兩人的。
        if self.size != (w, h) {
            self.scaled.clear();
            self.size = (w, h);
        }
        if self.pair != Some(*pair) {
            let (c0, c1) = *pair;
            self.scaled.retain(|k, _| assets.poses[k.0].character == c0 || assets.poses[k.0].character == c1);
            self.pair = Some(*pair);
        }
        let (wi, hi) = (w as i32, h as i32);
        let sx = w as f32 / 320.0;
        let sy = h as f32 / 200.0;
        // 緩衝座標換輸出座標：與原貌放大（screen::blit）同一種取整。
        let map_x = |b: i32| (b * wi).div_euclid(320);
        let map_y = |b: i32| ((b - start_row) * hi).div_euclid(200);
        let visible = (height * hi / 200).min(hi);
        let lut: Vec<u32> = (0..=255u8).map(|i| crate::screen::colour(dac, i)).collect();
        let border = lut[*overscan as usize];
        let mut px = vec![border; (w * h) as usize];
        // 照原版畫的點：每點填滿它在輸出上對應的矩形。
        let put = |px: &mut [u32], writes: &[(u16, u8)]| {
            for &(off, v) in writes {
                let (bx, by) = ((off % 320) as i32, (off / 320) as i32);
                if by < start_row || by >= start_row + height {
                    continue;
                }
                let (x0, x1) = (map_x(bx), map_x(bx + 1).min(wi));
                let (y0, y1) = (map_y(by).max(0), map_y(by + 1).min(visible));
                let c = lut[v as usize];
                for y in y0..y1 {
                    px[(y * wi + x0) as usize..(y * wi + x1) as usize].fill(c);
                }
            }
        };

        // 背景：已縮好的整張依鏡頭與顯示起點取窗。
        let bg = background;
        let x0 = map_x(capture.camera as i32);
        let y0 = (start_row as f32 * sy).round() as i32;
        for oy in 0..visible {
            let by = (y0 + oy).clamp(0, bg.h as i32 - 1) as u32;
            let row = &mut px[(oy * wi) as usize..((oy + 1) * wi) as usize];
            for (ox, d) in row.iter_mut().enumerate() {
                let bx = (x0 + ox as i32).clamp(0, bg.w as i32 - 1) as u32;
                *d = bg.at(bx, by) & 0xFF_FFFF;
            }
        }

        let mut k = 0;
        let mut shadows_done = false;
        for item in &capture.items {
            match item {
                Item::Writes(writes) => put(&mut px, writes),
                Item::Hud(h) => {
                    put(&mut px, &h.kept);
                    hud::paint(h, &mut self.hud, &mut px, wi, visible, map_x, map_y);
                }
                Item::Banner(b) => banners::paint(b, &mut self.hud, &mut px, wi, visible, map_x, map_y),
                // 兩人的影子一起畫，重疊處取較濃的一個（同 Go 版單一影子紋理）。
                Item::Shadow(_) if shadows_done => {}
                Item::Shadow(_) => {
                    shadows_done = true;
                    let all: Vec<&ShadowItem> = capture
                        .items
                        .iter()
                        .filter_map(|i| if let Item::Shadow(s) = i { Some(s) } else { None })
                        .collect();
                    let top = map_y(shadows::ROW).max(0);
                    let bottom = map_y(shadows::ROW + 9).min(visible);
                    let alpha = shadows::alpha(&all, w, top, bottom - top, map_x, |oy| {
                        start_row as f32 + oy * 200.0 / h as f32
                    });
                    for y in 0..(bottom - top).max(0) {
                        let row = &mut px[((top + y) * wi) as usize..((top + y + 1) * wi) as usize];
                        let a = &alpha[(y * wi) as usize..((y + 1) * wi) as usize];
                        for (d, &a) in row.iter_mut().zip(a) {
                            if a != 0 {
                                *d = over(*d, (a as u32) << 24) & 0xFF_FFFF;
                            }
                        }
                    }
                }
                Item::Sprite(s) => {
                    let (variant, crop) = &plan[k];
                    k += 1;
                    let p = &assets.poses[s.pose];
                    let (tw, th) = ((p.width as f32 * sx).round() as u32, (p.height as f32 * sy).round() as u32);
                    let key = (s.pose, *variant, tw, th);
                    let art = match self.scaled.get(&key) {
                        Some(a) => a.clone(),
                        None => {
                            let base = assets.palettes.get(&(s.character, 0));
                            let src = match (variant, base) {
                                (Variant::Alternate, Some(b)) => {
                                    recolour(crop, b, &assets.alternate[&s.character], 0)
                                }
                                (Variant::Secondary, Some(b)) => {
                                    recolour(crop, b, &assets.palettes[&(s.character, 1)], p.used)
                                }
                                _ => (**crop).clone(),
                            };
                            let a = Arc::new(resize(&src, tw, th));
                            self.scaled.insert(key, a.clone());
                            a
                        }
                    };
                    let (px0, py0) = (map_x(s.origin.0), map_y(s.origin.1));
                    let (cx0, cx1) = (map_x(s.clip.0).max(0), map_x(s.clip.2).min(wi));
                    let (cy0, cy1) = (map_y(s.clip.1).max(0), map_y(s.clip.3).min(visible));
                    let (hf, vf) = (s.flags & 0x40 != 0, s.flags & 0x80 != 0);
                    for y in cy0..cy1 {
                        let mut v = y - py0;
                        if vf {
                            v = th as i32 - 1 - v;
                        }
                        if v < 0 || v >= th as i32 {
                            continue;
                        }
                        let src = &art.px[(v as u32 * tw) as usize..((v as u32 + 1) * tw) as usize];
                        let row = &mut px[(y * wi) as usize..((y + 1) * wi) as usize];
                        for x in cx0..cx1 {
                            let mut u = x - px0;
                            if hf {
                                u = tw as i32 - 1 - u;
                            }
                            if u >= 0 && u < tw as i32 {
                                row[x as usize] = over(row[x as usize], src[u as usize]);
                            }
                        }
                    }
                }
            }
        }
        // 送顯示之後直寫 A000h 的點（勝負字樣）蓋在最上面；已核對的字圖改畫 HD 字。
        let kept: Vec<(u16, u8)> =
            post.iter().copied().filter(|&(off, _)| !post_banners.iter().any(|b| b.replaced(off))).collect();
        put(&mut px, &kept);
        for b in post_banners {
            banners::paint(b, &mut self.hud, &mut px, wi, visible, map_x, map_y);
        }
        Picture { w, h, px }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_plain_and_clipped() {
        // 不翻轉、不裁切：原稿在 (10, 20)，可見 10×5（寬 9 補成 10 點）。
        assert_eq!(placement(10, 20, 9, 5, 0, 0, 0, 0), Some(((10, 20), (10, 20, 20, 25))));
        // 左裁 3 點：以 byte 為單位跳 2 byte，原稿左移 4 點。
        assert_eq!(placement(-3, 20, 9, 5, 3, 0, 0, 0), Some(((-4, 20), (0, 20, 6, 25))));
        // 上裁 2 列。
        assert_eq!(placement(10, -2, 9, 5, 0, 0, 2, 0), Some(((10, -2), (10, 0, 20, 3))));
        // 全部裁掉。
        assert_eq!(placement(10, 20, 2, 5, 3, 0, 0, 0), None);
    }

    #[test]
    fn placement_flips() {
        // 左右翻轉：原版從 di + 寬 往左畫，原稿右移一點。
        assert_eq!(placement(10, 20, 9, 5, 0, 0, 0, 0x40), Some(((11, 20), (10, 20, 20, 25))));
        // 上下翻轉：從第 寬 列往上畫，原稿下移一列。
        assert_eq!(placement(10, 20, 9, 5, 0, 0, 0, 0x80), Some(((10, 21), (10, 21, 20, 26))));
        // 雙向翻轉加左裁：來源起點保留左裁（規格 040）。
        let hv = placement(-3, 20, 9, 5, 3, 0, 0, 0xC0).unwrap();
        let h = placement(-3, 20, 9, 5, 3, 0, 0, 0x40).unwrap();
        assert_eq!(hv.0 .0, h.0 .0 + 4);
    }

    #[test]
    fn recolour_maps_exact_colours_and_keeps_alpha() {
        let mut base = [[0u8; 3]; 16];
        let mut target = [[0u8; 3]; 16];
        base[1] = [0x3F, 0, 0];
        target[1] = [0, 0x3F, 0];
        base[2] = [0, 0, 0x3F];
        target[2] = [0, 0, 0x3F];
        let mut src = Rgba::new(3, 1);
        src.px = vec![pack(255, 0, 0, 255), pack(255, 0, 0, 128), pack(0, 0, 255, 255)];
        let out = recolour(&src, &base, &target, 0);
        assert_eq!(unpremultiply(out.px[0]), [0, 255, 0, 255]);
        assert_eq!(unpremultiply(out.px[1])[3], 128);
        assert_eq!(unpremultiply(out.px[2]), [0, 0, 255, 255]);
        // 只用色號 2 時，紅色不在 active 內，只受藍色（不變）的權重影響，維持原色。
        let kept = recolour(&src, &base, &target, 1 << 2);
        assert_eq!(unpremultiply(kept.px[0]), [255, 0, 0, 255]);
    }
}
