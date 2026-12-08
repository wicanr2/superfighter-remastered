//! seg001 音效 driver 的呼叫層模型。
//!
//! 依規格 050／051，driver 只對齊到呼叫層：遊戲發出的請求記入 [`Driver::log`]，
//! 由前端以原曲與原 PCM 播放。driver 自有狀態（序列器、PCM 指標、CS 變數）不在
//! 對拍比較域。裝置偵測屬於硬體環境，結果由 [`Host`](sf_machine::Host) 提供：
//! 對拍時是 dosgolem 的「無裝置」，桌面版依玩家設定。

use crate::{ds, Game};
use sf_machine::{Flow, ReadKind};

/// 遊戲對 driver 的請求，依發出順序記錄。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// 1839Eh：依 FIGHT.CFG 位移 20h 的值初始化音樂裝置。
    InitMidi { requested: u16, detected: u8 },
    /// 197CEh：依 FIGHT.CFG 位移 21h 的值初始化數位音效，bx 為 PCM 緩衝段。
    InitDigital { requested: u16, buffer_seg: u16, detected: u8 },
    /// 182FDh：播放 es:di 的曲子資料。
    PlayMusic { seg: u16, off: u16 },
    /// 18381h：停止音樂。
    StopMusic,
    /// 1981Eh：播放 PCM 音效，參數見 [`play_sample`]。
    PlaySample { ax: u16, bx: u16, cx: u16 },
    /// 19873h：播放 `seg:off` 的 PCM 資料，參數見 [`play_buffer`]。
    PlayBuffer { seg: u16, off: u16, bx: u16, cx: u16 },
    /// 184ADh：關閉 driver，還原 INT 61h、INT 1、INT 8 向量與 PIT 頻率。
    Shutdown,
}

#[derive(Clone, Debug, Default)]
pub struct Driver {
    /// ds:4665h，183B7h 第一次執行時設為 1。
    pub installed: bool,
    /// cs:byte_1829Ah 與 ds:4657h：音樂裝置類別，0 為無。
    pub midi_type: u8,
    /// cs:byte_1979Eh：數位音效裝置類別，0 為無。
    pub digital_type: u8,
    pub log: Vec<Command>,
}

/// 1839Eh → 183B7h：初始化音樂裝置。暫存器全部保存，遊戲看得到的只有 ds:4657h、ds:4665h。
pub fn init_midi(g: &mut Game, requested: u16) -> Flow<()> {
    if g.audio.installed {
        return Ok(());
    }
    // 183EFh：偵測結果（xor ah,ah 後大於 6 視為 0；≥2 時呼叫偵測函式）。
    let detected = g.read(0x183EF, ReadKind::SoundMidi)?[0] as u8;
    g.set_ds8(ds::DRIVER_MIDI_TYPE, detected);
    g.audio.midi_type = detected;
    g.audio.installed = true;
    g.set_ds8(ds::DRIVER_INSTALLED, 1);
    g.audio.log.push(Command::InitMidi { requested, detected });
    Ok(())
}

/// 197CEh：初始化數位音效。
pub fn init_digital(g: &mut Game, requested: u16, buffer_seg: u16) -> Flow<()> {
    let detected = g.read(0x197FD, ReadKind::SoundDigital)?[0] as u8;
    g.audio.digital_type = detected;
    g.audio.log.push(Command::InitDigital { requested, buffer_seg, detected });
    Ok(())
}

/// 182FDh → 18318h：先停止，再在裝置存在時以 INT 61h AH=1 播放。
pub fn play_music(g: &mut Game, seg: u16, off: u16) -> Flow<()> {
    stop_music(g)?;
    g.audio.log.push(Command::PlayMusic { seg, off });
    Ok(())
}

/// 18381h：裝置存在時以 INT 61h AH=3 停止。
pub fn stop_music(g: &mut Game) -> Flow<()> {
    g.audio.log.push(Command::StopMusic);
    Ok(())
}

/// 1981Eh（far）：播放一段 PCM 音效。數位音效裝置類別為 0 時 driver 直接返回。
///
/// `ax` 的位元 5–6 選音效庫段（cs:1580h 表），低 6 位元選庫內第幾段；`bx`、`cx`
/// 原樣傳給裝置函式。呼叫層只記錄請求。
pub fn play_sample(g: &mut Game, ax: u16, bx: u16, cx: u16) {
    g.audio.log.push(Command::PlaySample { ax, bx, cx });
}

/// 101F3h：以 bx = 0、cx = 1 播放 `ax` 號音效。
pub fn play_effect(g: &mut Game, ax: u16) {
    play_sample(g, ax, 0, 1);
}

/// 19873h（far）：播放 `es:di` 的 PCM 資料。數位音效裝置類別為 0 時直接返回；否則以
/// dx = 1F40h、`bx`、`cx` 呼叫裝置函式（cs:19862h 表）。呼叫層只記錄請求。
pub fn play_buffer(g: &mut Game, seg: u16, off: u16, bx: u16, cx: u16) {
    g.audio.log.push(Command::PlayBuffer { seg, off, bx, cx });
}

/// 184ADh（far）：關閉 driver。回傳原版返回時的 AL；`al` 是呼叫前的 AL。
///
/// driver 未安裝（ds:4665h 為 0）時直接返回。否則等 PCM 播完（184BAh 的忙碌迴圈，
/// cs:word_1979Ch 低位元組為 0），停止音樂（18381h），清掉 ds:4665h 與音樂裝置類別，
/// 再以 INT 21h AH=25h 還原 INT 61h、INT 1，PIT 0 號計數器設回 0（65536 分頻），
/// 最後還原 INT 8。這時 AX = 2508h，所以返回的 AL 是 08h。
pub fn shutdown(g: &mut Game, al: u8) -> Flow<u8> {
    if g.ds8(ds::DRIVER_INSTALLED) == 0 {
        return Ok(al);
    }
    while g.read(0x184BA, ReadKind::PcmBusy)?[0] as u8 != 0 {}
    stop_music(g)?;
    g.set_ds8(ds::DRIVER_INSTALLED, 0);
    g.audio.installed = false;
    g.audio.midi_type = 0;
    g.audio.log.push(Command::Shutdown);
    Ok(0x08)
}
