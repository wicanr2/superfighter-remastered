//! 以虛擬時鐘從正常進入點執行到展示對戰，收集音效命令，再離線演奏。
//! 需要原版（SF_ORIG）；缺少就略過。有 SF_SOUNDFONT 時另驗音樂的音量；
//! 有 SF_WAV_OUT 時把演奏結果寫成 WAV 供人耳抽聽。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use sf_desktop::audio_out;
use sf_desktop::sound::{Mixer, Sound, Synth};
use sf_desktop::virtual_platform::VirtualPlatform;
use sf_desktop::{run, Desktop, Input};
use sf_machine::Halt;

const S: u64 = 1_000_000;
const RATE: u32 = 48_000;

fn orig() -> Option<PathBuf> {
    std::env::var("SF_ORIG").ok().map(PathBuf::from)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-desktop-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn write_wav(path: &std::path::Path, samples: &[f32]) {
    let mut b = Vec::with_capacity(44 + samples.len() * 2);
    let data = (samples.len() * 2) as u32;
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(RATE.to_le_bytes());
    b.extend((RATE * 4).to_le_bytes());
    b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for &v in samples {
        b.extend(((v * 32767.0).round() as i16).to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// 標題音樂、展示對戰的語音與拳腳音效：請求都讀得出原曲與原 PCM，演奏不削波。
#[test]
fn title_and_demo_sounds() {
    let Some(orig) = orig() else {
        eprintln!("略過：缺 SF_ORIG");
        return;
    };
    let end = 60 * S;
    let mut d = Desktop::new(VirtualPlatform::new(vec![(end, Input::Quit)]), 0);
    assert_eq!(run(&orig, &scratch("audio"), &mut d).expect("載入"), Halt::Quit);
    let demo = d.stats.get(&0x15D9F).expect("沒有進入展示對戰").first;
    let sounds = std::mem::take(&mut d.platform.sounds);
    let st = &d.sounds;
    eprintln!("曲子 {}、PCM {}、無表頭 {}、讀不出 {:?}", st.music, st.samples, st.untagged, st.rejected);
    assert!(st.rejected.is_empty());
    assert_eq!(st.untagged, 0, "PCM 來源不是 Compact PCM 記錄");
    assert!(matches!(sounds[0].1, Sound::Midi(true)), "FIGHT.CFG 的音樂設定應為開");
    assert!(sounds.iter().any(|(_, s)| matches!(s, Sound::Digital(true))));
    let songs: Vec<_> = sounds.iter().filter_map(|(t, s)| if let Sound::Music(m) = s { Some((*t, m)) } else { None }).collect();
    for (t, m) in &songs {
        eprintln!("曲子 {:.2} s：division {}、{} 軌、{} byte", *t as f64 / S as f64, m.division, m.tracks.len(),
            m.tracks.iter().map(Vec::len).sum::<usize>());
    }
    assert!(songs.len() >= 2, "標題與展示對戰各應有曲子");
    let demo_samples: Vec<_> = sounds.iter().filter(|(t, s)| *t >= demo && matches!(s, Sound::Sample { .. })).collect();
    let controls: std::collections::BTreeMap<u16, usize> = demo_samples.iter().fold(Default::default(), |mut m, (_, s)| {
        if let Sound::Sample { control, .. } = s {
            *m.entry(*control).or_default() += 1;
        }
        m
    });
    eprintln!("展示對戰的 PCM 請求 {}，控制 {controls:?}", demo_samples.len());
    assert!(!demo_samples.is_empty(), "展示對戰沒有任何 PCM 請求");

    // 依請求時刻離線演奏。
    let font = audio_out::find_soundfont().map(|p| audio_out::read_soundfont(&p).expect("SoundFont"));
    let mut mixer = Mixer::new(RATE);
    // 音訊回呼內的耗時：命令處理與每 10 ms 一塊的合成。數字隨測試機負載變動，只記錄不判定。
    let mut worst_command = Duration::ZERO;
    let mut timed = |mixer: &mut Mixer, s: Sound| {
        let t = Instant::now();
        mixer.command(s);
        worst_command = worst_command.max(t.elapsed());
    };
    if let Some(f) = &font {
        let t = Instant::now();
        let synth = Synth::new(f, RATE).expect("合成器");
        eprintln!("建立合成器 {:.2} ms（在音訊回呼外）", t.elapsed().as_secs_f64() * 1e3);
        timed(&mut mixer, Sound::Synth(synth));
    }
    let frame_at = |t: u64| (t as u128 * RATE as u128 / S as u128) as usize;
    let mut out: Vec<f32> = Vec::with_capacity(frame_at(end) * 2);
    let (mut worst_block, mut total) = (Duration::ZERO, Duration::ZERO);
    let mut render_to = |mixer: &mut Mixer, out: &mut Vec<f32>, n: usize| {
        while out.len() < n * 2 {
            let start = out.len();
            out.resize((start + RATE as usize / 100 * 2).min(n * 2), 0.0);
            let t = Instant::now();
            mixer.render(&mut out[start..]);
            let d = t.elapsed();
            worst_block = worst_block.max(d);
            total += d;
        }
    };
    for (t, s) in sounds {
        render_to(&mut mixer, &mut out, frame_at(t));
        timed(&mut mixer, s);
    }
    render_to(&mut mixer, &mut out, frame_at(end));
    let seconds = out.len() as f64 / 2.0 / RATE as f64;
    eprintln!(
        "回呼耗時：命令最長 {:.2} ms；10 ms 一塊的合成最長 {:.2} ms，合計 {:.2} s／{seconds:.0} s 音訊",
        worst_command.as_secs_f64() * 1e3,
        worst_block.as_secs_f64() * 1e3,
        total.as_secs_f64()
    );

    let clipped = out.iter().filter(|v| v.abs() >= 0.999).count();
    let peak = out.iter().fold(0f32, |a, v| a.max(v.abs()));
    let title = &out[frame_at(3 * S) * 2..frame_at(25 * S) * 2];
    let battle = &out[frame_at(demo) * 2..];
    eprintln!("峰值 {peak:.3}、削波 {clipped}；標題 RMS {:.4}、展示對戰 RMS {:.4}", rms(title), rms(battle));
    if let Some(path) = std::env::var_os("SF_WAV_OUT") {
        write_wav(std::path::Path::new(&path), &out);
    }
    assert!(clipped * 1000 < out.len(), "削波超過千分之一");
    assert!(rms(battle) > 0.005, "展示對戰幾乎沒有聲音");
    if font.is_some() {
        assert!(rms(title) > 0.005, "標題音樂幾乎沒有聲音");
    } else {
        eprintln!("缺 SoundFont：不驗音樂音量");
    }
}
