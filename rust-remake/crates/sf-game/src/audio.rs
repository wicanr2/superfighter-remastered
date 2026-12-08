//! seg001 音效 driver 的呼叫層模型。
//!
//! 依規格 050／051，driver 只對齊到呼叫層：遊戲發出的請求以 [`AudioRequest`] 交給
//! [`Host::audio`](sf_machine::Host::audio)，由宿主以原曲與原 PCM 發聲。driver 自有狀態
//! （序列器、PCM 指標、CS 變數）不在對拍比較域。裝置偵測屬於硬體環境，結果由
//! [`Host`](sf_machine::Host) 提供：對拍時是 dosgolem 的「無裝置」，桌面版也回報無裝置，
//! 遊戲因此走對拍過的分支。

use crate::{ds, Game};
use sf_machine::{AudioRequest, Flow, ReadKind};

#[derive(Clone, Debug, Default)]
pub struct Driver {
    /// ds:4665h，183B7h 第一次執行時設為 1。
    pub installed: bool,
    /// cs:byte_1829Ah 與 ds:4657h：音樂裝置類別，0 為無。
    pub midi_type: u8,
    /// cs:byte_1979Eh：數位音效裝置類別，0 為無。
    pub digital_type: u8,
    /// cs:word_19810h、19812h、19814h（1981Eh 以 `cs:[bx+1580h]` 讀取）：三個音效庫的段值。
    /// 197CEh 在數位音效設定非 0 時寫入，與偵測結果無關；沒寫入前是映像初值 64h、C8h、12Ch。
    pub banks: [u16; 3],
}

impl Driver {
    pub fn new() -> Self {
        Driver { banks: [0x64, 0xC8, 0x12C], ..Default::default() }
    }
}

fn request(g: &mut Game, req: AudioRequest) {
    g.host.audio(req, &g.m);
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
    request(g, AudioRequest::InitMidi { requested });
    Ok(())
}

/// 197CEh：初始化數位音效。`requested` 非 0 時先把 `buffer_seg`、`buffer_seg + 3C0h`、
/// `buffer_seg + 500h` 存成三個音效庫段（197DBh–197EDh），再呼叫偵測函式（cs:197F8h 表）。
pub fn init_digital(g: &mut Game, requested: u16, buffer_seg: u16) -> Flow<()> {
    if requested != 0 {
        let b0 = buffer_seg;
        let b1 = b0.wrapping_add(0x3C0);
        let b2 = b1.wrapping_add(0x140);
        g.audio.banks = [b0, b1, b2];
    }
    let detected = g.read(0x197FD, ReadKind::SoundDigital)?[0] as u8;
    g.audio.digital_type = detected;
    request(g, AudioRequest::InitDigital { requested });
    Ok(())
}

/// 182FDh → 18318h：先停止，再在裝置存在時以 INT 61h AH=1 播放。
pub fn play_music(g: &mut Game, seg: u16, off: u16) -> Flow<()> {
    stop_music(g)?;
    request(g, AudioRequest::PlayMusic { seg, off });
    Ok(())
}

/// 18381h：裝置存在時以 INT 61h AH=3 停止。
pub fn stop_music(g: &mut Game) -> Flow<()> {
    request(g, AudioRequest::StopMusic);
    Ok(())
}

/// 1981Eh 的來源選擇：`ax` 的位元 6–7（1983Ch 的 `shr bx` 五次後 `and bx, 6`）選音效庫，
/// 低 6 位元選庫內偏移表的第幾項（1984Eh `mov ax, [si]`）。回傳 PCM 記錄的段與位移。
/// 第 4 個音效庫（cs:19816h）沒有任何寫入，原版讀到的是 19817h 的指令 bytes，回傳 `None`。
pub fn sample_source(g: &Game, ax: u16) -> Option<(u16, u16)> {
    let bank = *g.audio.banks.get(((ax >> 6) & 3) as usize)?;
    Some((bank, g.m.mem.r16(bank, (ax & 0x3F) << 1)))
}

/// 1981Eh（far）：播放一段 PCM 音效。數位音效裝置類別為 0 時 driver 直接返回。
///
/// 來源見 [`sample_source`]；`bx`（播放控制）、`cx`（次數）與取樣率 1F40h 傳給裝置函式。
/// 呼叫層把請求交給宿主。
pub fn play_sample(g: &mut Game, ax: u16, bx: u16, cx: u16) {
    if let Some((seg, off)) = sample_source(g, ax) {
        request(g, AudioRequest::PlaySample { seg, off, control: bx, repeats: cx });
    }
}

/// 101F3h：以 bx = 0、cx = 1 播放 `ax` 號音效。
pub fn play_effect(g: &mut Game, ax: u16) {
    play_sample(g, ax, 0, 1);
}

/// 19873h（far）：播放 `es:di` 的 PCM 資料。數位音效裝置類別為 0 時直接返回；否則以
/// dx = 1F40h、`bx`、`cx` 呼叫裝置函式（cs:19862h 表）。呼叫層把請求交給宿主。
pub fn play_buffer(g: &mut Game, seg: u16, off: u16, bx: u16, cx: u16) {
    request(g, AudioRequest::PlaySample { seg, off, control: bx, repeats: cx });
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
    request(g, AudioRequest::Shutdown);
    Ok(0x08)
}
