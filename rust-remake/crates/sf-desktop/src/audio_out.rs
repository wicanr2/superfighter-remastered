//! 音訊裝置輸出：cpal 串流在音訊執行緒呼叫 [`Mixer::render`]，命令經通道送達。
//! SoundFont 由背景執行緒載入後以 [`Sound::Font`] 送來；載入前收到的曲子在載入後從頭演奏。

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize};
use rustysynth::SoundFont;

use crate::sound::{Mixer, Sound, Synth};

/// 播放中的音訊輸出，丟掉時停止。
pub struct Output {
    stream: cpal::Stream,
    /// 輸出取樣率；合成器要用同一個。
    pub rate: u32,
    /// 輸出格式，供診斷訊息使用。
    pub description: String,
}

impl Output {
    /// 在另一執行緒關閉串流，最多等 `limit`；逾時回傳 false，交給行程結束收拾。
    /// 關閉要等 cpal 的音訊執行緒結束並關閉裝置，音訊伺服器沒有回應時可能一直等下去。
    /// cpal 0.18 各平台的 `Stream` 都是 `Send`（`assert_stream_send!`）。
    pub fn close(self, limit: Duration) -> bool {
        let (done, wait) = mpsc::channel();
        let stream = self.stream;
        std::thread::spawn(move || {
            drop(stream);
            let _ = done.send(());
        });
        wait.recv_timeout(limit).is_ok()
    }

    /// 停下（`false`）或恢復（`true`）裝置串流，給 Android 切到背景用。停下時混音器不再被呼叫，
    /// 命令留在通道裡，恢復後照順序處理。
    pub fn set_running(&self, on: bool) -> Result<(), String> {
        if on {
            self.stream.play().map_err(|e| format!("無法恢復播放：{e}"))
        } else {
            self.stream.pause().map_err(|e| format!("無法停止播放：{e}"))
        }
    }
}

/// 每次回呼的目標長度。ALSA 的緩衝是兩個週期，總緩衝約 40 ms。
/// 裝置預設在 PulseAudio 的 ALSA 外掛實測為 21 ms 緩衝，限 2 顆 CPU 的測試容器常欠載。
const PERIOD_MS: u32 = 20;

/// 開啟預設輸出裝置，回傳串流與命令通道。沒有裝置或開啟失敗時回傳原因。
pub fn open() -> Result<(Output, Sender<Sound>), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("沒有預設的音訊輸出裝置")?;
    let supported = device.default_output_config().map_err(|e| format!("讀不到輸出設定：{e}"))?;
    let format = supported.sample_format();
    let range = supported.buffer_size().clone();
    let config: StreamConfig = supported.into();
    let rate = config.sample_rate;
    let attempt = |config: StreamConfig| -> Result<(cpal::Stream, Sender<Sound>), String> {
        let (tx, rx) = mpsc::channel();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, rx),
            SampleFormat::I16 => build::<i16>(&device, config, rx),
            SampleFormat::U16 => build::<u16>(&device, config, rx),
            SampleFormat::I32 => build::<i32>(&device, config, rx),
            SampleFormat::U8 => build::<u8>(&device, config, rx),
            other => Err(format!("不支援的取樣格式 {other}")),
        }?;
        Ok((stream, tx))
    };
    // 裝置給出範圍時要求約 PERIOD_MS 的回呼；開不成或範圍未知時用裝置預設。
    let fixed = match range {
        SupportedBufferSize::Range { min, max } if min <= max => Some((rate * PERIOD_MS / 1000).clamp(min, max)),
        _ => None,
    };
    let fixed_stream = fixed.and_then(|n| {
        attempt(StreamConfig { buffer_size: BufferSize::Fixed(n), ..config.clone() }).ok().map(|(s, t)| (s, t, n))
    });
    let (stream, tx, buffer) = match fixed_stream {
        Some((s, t, n)) => (s, t, format!("每次回呼 {n} 畫格")),
        None => {
            let (s, t) = attempt(config.clone())?;
            (s, t, "裝置預設緩衝".to_string())
        }
    };
    let description = format!("{rate} Hz、{} 聲道、{format}、{buffer}", config.channels);
    stream.play().map_err(|e| format!("無法開始播放：{e}"))?;
    Ok((Output { stream, rate, description }, tx))
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    rx: Receiver<Sound>,
) -> Result<cpal::Stream, String> {
    let channels = config.channels as usize;
    let mut mixer = Mixer::new(config.sample_rate);
    let mut buf: Vec<f32> = Vec::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                while let Ok(s) = rx.try_recv() {
                    mixer.command(s);
                }
                let frames = data.len() / channels.max(1);
                buf.resize(frames * 2, 0.0);
                mixer.render(&mut buf);
                for (i, frame) in data.chunks_mut(channels.max(1)).enumerate() {
                    let (l, r) = (buf[2 * i], buf[2 * i + 1]);
                    for (c, out) in frame.iter_mut().enumerate() {
                        let v = match (channels, c) {
                            (1, _) => (l + r) * 0.5,
                            (_, 0) => l,
                            (_, 1) => r,
                            _ => 0.0,
                        };
                        *out = T::from_sample(v);
                    }
                }
            },
            {
                let mut errors = ErrorLog::default();
                move |e| {
                    errors.report(&e.to_string());
                }
            },
            None,
        )
        .map_err(|e| format!("無法開啟音訊串流：{e}"))
}

/// 音訊錯誤的輸出節流。部分後端在一次欠載後每個週期回報同一錯誤（實測：ALSA 的 pulse 外掛在
/// 恢復後的 `snd_pcm_avail_delay` 持續回 EIO，聲音照常），同一訊息只印第 1、2、4、8…次。
#[derive(Default)]
struct ErrorLog {
    seen: Vec<(String, u64)>,
}

impl ErrorLog {
    /// 記一次錯誤，回傳是否印出。
    fn report(&mut self, text: &str) -> bool {
        let n = match self.seen.iter_mut().find(|(t, _)| t == text) {
            Some((_, n)) => {
                *n += 1;
                *n
            }
            None => {
                // 不同訊息的種類有限；超過上限時只計數最後一種，避免無限增長。
                if self.seen.len() < 16 {
                    self.seen.push((text.to_string(), 1));
                } else if let Some(last) = self.seen.last_mut() {
                    *last = (text.to_string(), 1);
                }
                1
            }
        };
        let show = n.is_power_of_two();
        if show {
            if n == 1 {
                eprintln!("音訊輸出錯誤：{text}");
            } else {
                eprintln!("音訊輸出錯誤（第 {n} 次）：{text}");
            }
        }
        show
    }
}

#[cfg(test)]
mod tests {
    use super::ErrorLog;

    #[test]
    fn repeated_errors_print_at_powers_of_two() {
        let mut log = ErrorLog::default();
        let shown = (1..=20).filter(|_| log.report("a")).count();
        assert_eq!(shown, 5); // 第 1、2、4、8、16 次
        assert!(log.report("b"), "新訊息第一次要印");
        assert!(!log.report("a"), "第 21 次不印");
    }
}

/// SoundFont 的檔名。規格 050 的原曲以 FluidR3_GM 演奏。
pub const SOUNDFONT_NAME: &str = "FluidR3_GM.sf2";

/// 依序找 SoundFont：環境變數 `SF_SOUNDFONT`、附帶檔案目錄（[`crate::resource_dirs`]）的 `FluidR3_GM.sf2`、
/// Debian／Ubuntu 套件 fluid-soundfont-gm 的位置。
pub fn find_soundfont() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SF_SOUNDFONT") {
        return Some(PathBuf::from(p));
    }
    let beside = crate::resource_dirs().into_iter().map(|d| d.join(SOUNDFONT_NAME));
    let system = PathBuf::from("/usr/share/sounds/sf2").join(SOUNDFONT_NAME);
    beside.into_iter().chain([system]).find(|p| p.is_file())
}

/// 讀入 SoundFont。
pub fn read_soundfont(path: &std::path::Path) -> Result<Arc<SoundFont>, String> {
    let file = File::open(path).map_err(|e| format!("無法開啟 {}：{e}", path.display()))?;
    let font = SoundFont::new(&mut BufReader::new(file)).map_err(|e| format!("{} 不是可用的 SoundFont：{e:?}", path.display()))?;
    Ok(Arc::new(font))
}

/// 在背景執行緒讀入 SoundFont、以輸出取樣率 `rate` 建好合成器，再送給音訊執行緒。
pub fn load_soundfont(path: PathBuf, rate: u32, tx: Sender<Sound>) {
    std::thread::spawn(move || match read_soundfont(&path).and_then(|font| Synth::new(&font, rate)) {
        Ok(synth) => {
            let _ = tx.send(Sound::Synth(synth));
        }
        Err(e) => eprintln!("{e}；音樂不發聲"),
    });
}
