//! 《快打至尊》Rust 重寫版的 Android 入口（規格 056 A1）。
//!
//! NativeActivity 載入 `libsf_android.so` 後呼叫 [`android_main`]。視窗、說明畫面、音訊與遊戲執行緒
//! 與桌面版共用 [`sf_desktop::app::launch`]；本檔只決定目錄：
//!
//! - 存檔目錄：App 內部儲存（`getFilesDir`），放 FIGHT.CFG 與 settings.json。
//! - 原版目錄：APK 內附原版（本機完整包）時解到內部儲存的 `original/`；否則用 App 外部專屬目錄
//!   （`Android/data/<套件名>/files`）的 `original/`，由玩家經 USB 傳檔或 adb 放入。
//! - SoundFont：外部專屬目錄有 `FluidR3_GM.sf2` 時用它，否則把 APK 內附的解到內部儲存。
//!
//! APK 的內容每個版本只解一次（內部儲存的 `extracted.txt` 記版號）。stdout 與 stderr 轉到外部專屬
//! 目錄的 `stderr.log`，可用 adb 取回；外部儲存還不能用時改放內部儲存的 `stderr.log`。
#![cfg(target_os = "android")]

use std::ffi::CString;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

use sf_desktop::app::{self, Options, Outcome, UserEvent};
use sf_desktop::{audio_out, original, version};
use winit::event_loop::EventLoop;
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;

/// 把 stdout 與 stderr 接到檔案（附加），每次啟動先寫一行起點。打不開時回傳錯誤，不動描述子。
fn redirect_output(path: &Path) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let _ = writeln!(f, "---- 快打至尊 {} 啟動（UNIX 時間 {now}）", version());
    // SAFETY: dup2 只換掉 1、2 兩個描述子指向的檔案；f 關閉後它們仍指向同一檔案。
    unsafe {
        libc::dup2(f.as_raw_fd(), 1);
        libc::dup2(f.as_raw_fd(), 2);
    }
    Ok(())
}

/// 把 APK assets 中的 `name` 解到 `dest`（先寫暫存檔再改名）。APK 沒有這個檔時回傳 `Ok(false)`。
fn extract(android: &AndroidApp, name: &str, dest: &Path) -> std::io::Result<bool> {
    let c = CString::new(name).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    let Some(mut asset) = android.asset_manager().open(&c) else { return Ok(false) };
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = dest.with_extension("part");
    let mut f = std::fs::File::create(&tmp)?;
    let n = std::io::copy(&mut asset, &mut f)?;
    f.sync_all()?;
    drop(f);
    if n != asset.length() as u64 {
        return Err(std::io::Error::other(format!("{name} 只讀到 {n} bytes，應為 {}", asset.length())));
    }
    std::fs::rename(&tmp, dest)?;
    Ok(true)
}

/// APK 內附的原版與 SoundFont 解到內部儲存。回傳（APK 內附原版, APK 內附 SoundFont）。
fn extract_bundled(android: &AndroidApp, internal: &Path) -> (bool, bool) {
    let marker = internal.join("extracted.txt");
    let stamp = std::fs::read_to_string(&marker).unwrap_or_default();
    let mut lines = stamp.lines();
    if lines.next() == Some(version()) {
        let original = lines.next() == Some("original");
        let soundfont = lines.next() == Some("soundfont");
        eprintln!("APK 內容已在先前解出（原版 {original}、SoundFont {soundfont}）");
        return (original, soundfont);
    }
    let mut original = true;
    for name in original::names() {
        match extract(android, &format!("original/{name}"), &internal.join("original").join(&name)) {
            Ok(true) => {}
            Ok(false) => {
                original = false;
                break;
            }
            Err(e) => {
                eprintln!("解出原版 {name} 失敗：{e}");
                original = false;
                break;
            }
        }
    }
    let soundfont = match extract(android, audio_out::SOUNDFONT_NAME, &internal.join(audio_out::SOUNDFONT_NAME)) {
        Ok(found) => found,
        Err(e) => {
            eprintln!("解出 SoundFont 失敗：{e}");
            false
        }
    };
    let text = format!(
        "{}\n{}\n{}\n",
        version(),
        if original { "original" } else { "-" },
        if soundfont { "soundfont" } else { "-" }
    );
    if let Err(e) = std::fs::write(&marker, text) {
        eprintln!("無法寫入 {}：{e}", marker.display());
    }
    eprintln!("APK 內容解出：原版 {original}、SoundFont {soundfont}");
    (original, soundfont)
}

#[no_mangle]
fn android_main(android: AndroidApp) {
    let external = android.external_data_path();
    let internal = android.internal_data_path();
    // 記錄檔放外部儲存，玩家可經 USB 取回。剛開機時外部儲存可能還沒準備好，這時改放內部儲存。
    let fallback = match external.as_ref().map(|d| redirect_output(&d.join("stderr.log"))) {
        Some(Ok(())) => None,
        Some(Err(e)) => Some(e.to_string()),
        None => Some("取不到外部儲存目錄".to_string()),
    };
    if let Some(reason) = fallback {
        if let Some(Ok(())) = internal.as_ref().map(|d| redirect_output(&d.join("stderr.log"))) {
            eprintln!("記錄檔改放內部儲存：外部儲存不能用（{reason}）");
        }
    }
    let Some(internal) = internal else {
        eprintln!("取不到 App 內部儲存目錄");
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&internal) {
        eprintln!("無法建立 {}：{e}", internal.display());
        return;
    }
    let (bundled_original, bundled_soundfont) = extract_bundled(&android, &internal);
    let original = if bundled_original {
        vec![internal.join("original")]
    } else {
        external.iter().map(|d| d.join("original")).chain([internal.join("original")]).collect()
    };
    let soundfont = external
        .iter()
        .map(|d| d.join(audio_out::SOUNDFONT_NAME))
        .chain(bundled_soundfont.then(|| internal.join(audio_out::SOUNDFONT_NAME)))
        .find(|p| p.is_file());
    let options = Options {
        save: internal.clone(),
        original,
        original_hint: Some("Android 11 起，這個資料夾要用電腦經 USB 傳檔或 adb push 放入。".into()),
        leave_hint: "關閉程式即可離開。".into(),
        hd: None,
        hd_on: false,
        training: false,
        soundfont,
        touch: true,
        // 顯式要求（flags 0）才不會被輸入法拒絕；收起也不限於隱式叫出的。
        soft_keyboard: Some(Box::new({
            let app = android.clone();
            move |show| if show { app.show_soft_input(false) } else { app.hide_soft_input(false) }
        })),
    };
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    builder.with_android_app(android);
    let event_loop = match builder.build() {
        Ok(l) => l,
        Err(e) => {
            eprintln!("無法啟動事件迴圈：{e}");
            return;
        }
    };
    match app::launch(event_loop, options) {
        Outcome::Notice => eprintln!("只顯示了說明畫面"),
        Outcome::Game(r) => eprintln!("遊戲結束：{r:?}"),
    }
}
