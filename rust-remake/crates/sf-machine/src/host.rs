//! 遊戲與外界的介面。
//!
//! 原版以忙等迴圈等硬體，或直接讀 BIOS、計時器、滑鼠、鍵盤緩衝。Rust 版把這些點
//! 改成呼叫 [`Host`]。每次呼叫都帶 `site`：原版那條指令的 IDA 線性位址，與
//! `rust-remake/re/sites.json` 相同，對拍時用來確認兩邊走到同一個位置。

use crate::Machine;

/// 環境讀取的種類。名稱與 sites.json 的 `kind` 相同，值依原版暫存器順序。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadKind {
    /// `mov ax, 0000:046Ch`：BIOS tick 低位字組 → [AX]
    BiosTick,
    /// INT 33h AX=0000h → [AX, BX]
    MouseReset,
    /// INT 33h AX=0003h → [BX 按鍵, CX 橫座標, DX 縱座標]
    MouseState,
    /// BIOS 鍵盤緩衝頭尾 0000:041Ah／041Ch → [頭, 尾]
    KeyBuffer,
    /// INT 16h AH=00h → [AX]
    KeyRead,
    /// driver 的 PCM 播放中旗標 → [AX]
    PcmBusy,
    /// driver 偵測音樂裝置的結果 → [AL]
    SoundMidi,
    /// driver 偵測數位音效裝置的結果 → [AL]
    SoundDigital,
    /// INT 21h AH=2Ch → [CX 時:分, DX 秒:百分之一秒]
    DosTime,
    /// `in al, 201h` 遊戲埠 → [AL]：低 4 位元為四軸單穩態輸出（1 表示仍在計時），
    /// 高 4 位元為四個按鈕（0 表示按下）。沒有搖桿時全為 1。
    GamePort,
}

impl ReadKind {
    pub fn name(&self) -> &'static str {
        match self {
            ReadKind::BiosTick => "bios_tick",
            ReadKind::MouseReset => "mouse_reset",
            ReadKind::MouseState => "mouse_state",
            ReadKind::KeyBuffer => "key_buffer",
            ReadKind::KeyRead => "key_read",
            ReadKind::PcmBusy => "pcm_busy",
            ReadKind::SoundMidi => "sound_midi",
            ReadKind::SoundDigital => "sound_digital",
            ReadKind::DosTime => "dos_time",
            ReadKind::GamePort => "game_port",
        }
    }
}

/// 同步點交付給遊戲的外部事件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// 鍵盤控制器送出的掃描碼（放開碼 bit 7 為 1）。此刻 INT 9 指向誰就由誰處理：
    /// 遊戲自己的處理常式（[`Machine::int9`](crate::Machine::int9)）或 BIOS（[`Host::bios_key`]）。
    Scancode(u8),
    /// 滑鼠驅動的事件（INT 33h 事件遮罩；位置沒變的移動為 0）。遊戲以 AX=0Ch 登記的遮罩
    /// 涵蓋這次事件時執行登記的回呼。位置與按鍵狀態由之後的 `mouse_state` 讀取提供。
    Mouse(u16),
    /// 練習模式的開關（規格 053 C，原版沒有）。只改要求，下一個可操作回合的 15D9Fh 才生效。
    /// 對拍與探索的 Host 不送，所以原版路徑不受影響。
    Training(bool),
}

/// 練習模式的狀態，有變化時以 [`Host::training`] 回報。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrainingState {
    pub requested: bool,
    pub active: bool,
    /// 本次執行曾經啟用。之後關閉也保留：這次的畫面與紀錄不能當作未修改的原版。
    pub modified: bool,
    /// 啟用時的計時，鎖住期間每次倒數後恢復成它。
    pub timer: u16,
    /// 每名玩家被擋下的傷害次數。
    pub blocked: [u64; 2],
    /// 要求了但沒有啟用的原因；空字串表示沒有。
    pub reason: &'static str,
}

/// 遊戲對 seg001 音效 driver 的請求。依規格 050、051，driver 只對齊到呼叫層：
/// 宿主可依請求以原曲與原 PCM 發聲，對拍不比較。位址都是 IDA 線性位址。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioRequest {
    /// 1839Eh：FIGHT.CFG 位移 20h 的字（音樂裝置設定）。為 0 時 driver 不啟用音樂。
    InitMidi { requested: u16 },
    /// 197CEh：FIGHT.CFG 位移 21h 的字（數位音效設定）。為 0 時 driver 不啟用 PCM。
    InitDigital { requested: u16 },
    /// 18318h：播放 `seg:off` 的曲子（標準 MIDI 檔）。之前已先發出 [`AudioRequest::StopMusic`]。
    PlayMusic { seg: u16, off: u16 },
    /// 18381h：停止音樂。
    StopMusic,
    /// 1981Eh、19873h：播放 `seg:off` 的 PCM 記錄。`control` 是原版的 bx（播放控制），
    /// `repeats` 是 cx（次數，0 為不停循環）。
    PlaySample { seg: u16, off: u16, control: u16, repeats: u16 },
    /// 184ADh：關閉 driver。
    Shutdown,
}

/// 遊戲停止執行的原因。翻譯函式以 `Result<_, Halt>` 傳遞，讓對拍在第一個不符處停下。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    /// trace 已到預定的結束點。
    TraceEnd,
    /// 與 trace 不符：位置序列或比較域雜湊。
    Mismatch(String),
    /// 走到尚未翻譯的原版位址（IDA 線性位址）。
    Unported(u32),
    /// 原版結束程式（INT 21h AH=4Ch），附結束前印出的訊息。
    Exit(String),
    /// 宿主要求停止，例如玩家關閉桌面視窗。不是原版的行為。
    Quit,
}

pub type Flow<T> = Result<T, Halt>;

pub trait Host {
    /// 同步點。原版在這裡等硬體（回掃、tick、延遲）。回傳此刻送達的事件。
    fn sync(&mut self, site: u32, m: &Machine) -> Flow<Vec<Event>>;
    /// 環境讀取。回傳原版當時讀到的值，依 [`ReadKind`] 說明的順序。
    fn read(&mut self, site: u32, kind: ReadKind, m: &Machine) -> Flow<[u16; 4]>;
    /// INT 9 仍是 BIOS 時送達的掃描碼。BIOS 把它翻成字元放進 0040:001Eh 的環形緩衝，
    /// 遊戲之後以 [`ReadKind::KeyBuffer`]／[`ReadKind::KeyRead`] 讀取，所以緩衝屬於宿主。
    fn bios_key(&mut self, code: u8);
    /// 音效 driver 的請求。原版此刻呼叫 driver；`m` 是呼叫當下的記憶體，供宿主取出曲子與 PCM。
    /// 預設不做事：對拍與探索都不發聲。
    fn audio(&mut self, _req: AudioRequest, _m: &Machine) {}
    /// 練習模式的狀態變了。預設不做事。
    fn training(&mut self, _state: &TrainingState) {}
    /// 繪製函式即將寫畫面緩衝或 A000h（規格 053 D）。`m` 是寫入前的記憶體。預設不做事；
    /// 事件只供呈現與驗證，宿主不能藉此改變遊戲狀態。
    fn draw_event(&mut self, _e: &crate::draw::DrawEvent, _m: &Machine) {}
}
