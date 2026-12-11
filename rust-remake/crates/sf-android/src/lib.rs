//! 《快打至尊》Rust 重寫版的 Android 入口（規格 056 A1）。
//!
//! NativeActivity 載入 `libsf_android.so` 後呼叫 [`android_main`]。視窗、說明畫面、音訊與遊戲執行緒
//! 與桌面版共用 [`sf_desktop::app::launch`]；本檔只決定目錄：
//!
//! - 存檔目錄：App 內部儲存（`getFilesDir`），放 FIGHT.CFG 與 settings.json。
//! - 原版目錄：APK 內附原版（本機完整包）時解到內部儲存的 `original/`；否則用 App 外部專屬目錄
//!   （`Android/data/<套件名>/files`）的 `original/`，由玩家經 USB 傳檔或 adb 放入。
//! - SoundFont：外部專屬目錄有 `FluidR3_GM.sf2` 時用它，否則把 APK 內附的解到內部儲存。
//! - HD 素材（規格 056 A4）：APK 內附的解到內部儲存的 `hd/`，預設原貌，由觸控選單切換；HD 合成的
//!   耗時與對戰速度每 20 秒寫進紀錄。
//!
//! APK 的內容每個版本只解一次（內部儲存的 `extracted.txt` 記版號）。stdout 與 stderr 轉到外部專屬
//! 目錄的 `stderr.log`，可用 adb 取回；外部儲存還不能用時改放內部儲存的 `stderr.log`。
//!
//! 手把（規格 056 A3）：按鍵與搖桿由 winit 補丁送成裝置事件，連著哪些手把由 [`gamepads`] 經 JNI 查。
#![cfg(target_os = "android")]

use std::ffi::CString;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Component, Path};

use jni::objects::{JIntArray, JString};
use jni::refs::Reference;
use jni::{jni_sig, jni_str, JValue, JavaVM};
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

/// APK 內附的 HD 素材解到 `dest`。清單 `hd-files.txt` 每行是「SHA-256、兩個空白、相對路徑」，
/// 雜湊由 HD 載入時逐檔核對。APK 沒有清單時回傳 `Ok(false)`。
fn extract_hd(android: &AndroidApp, dest: &Path) -> std::io::Result<bool> {
    let Some(mut asset) = android.asset_manager().open(c"hd-files.txt") else { return Ok(false) };
    let mut list = String::new();
    asset.read_to_string(&mut list)?;
    for line in list.lines().filter(|l| !l.is_empty()) {
        let rel = line.split_once("  ").map(|(_, r)| r).unwrap_or_default();
        let safe = !rel.is_empty() && Path::new(rel).components().all(|c| matches!(c, Component::Normal(_)));
        if !safe {
            return Err(std::io::Error::other(format!("hd-files.txt 的路徑不合法：{line}")));
        }
        if !extract(android, &format!("hd/{rel}"), &dest.join(rel))? {
            return Err(std::io::Error::other(format!("APK 缺 hd/{rel}")));
        }
    }
    Ok(true)
}

/// APK 內附的檔案是否已解到內部儲存。
struct Bundled {
    original: bool,
    soundfont: bool,
    hd: bool,
}

/// APK 內附的原版、SoundFont 與 HD 素材解到內部儲存。
fn extract_bundled(android: &AndroidApp, internal: &Path) -> Bundled {
    let marker = internal.join("extracted.txt");
    let stamp = std::fs::read_to_string(&marker).unwrap_or_default();
    let mut lines = stamp.lines();
    if lines.next() == Some(version()) {
        let original = lines.next() == Some("original");
        let soundfont = lines.next() == Some("soundfont");
        let hd = lines.next() == Some("hd");
        eprintln!("APK 內容已在先前解出（原版 {original}、SoundFont {soundfont}、HD {hd}）");
        return Bundled { original, soundfont, hd };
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
    let hd = match extract_hd(android, &internal.join("hd")) {
        Ok(found) => found,
        Err(e) => {
            eprintln!("解出 HD 素材失敗：{e}");
            false
        }
    };
    let text = format!(
        "{}\n{}\n{}\n{}\n",
        version(),
        if original { "original" } else { "-" },
        if soundfont { "soundfont" } else { "-" },
        if hd { "hd" } else { "-" }
    );
    if let Err(e) = std::fs::write(&marker, text) {
        eprintln!("無法寫入 {}：{e}", marker.display());
    }
    eprintln!("APK 內容解出：原版 {original}、SoundFont {soundfont}、HD {hd}");
    Bundled { original, soundfont, hd }
}

/// `InputDevice.SOURCE_GAMEPAD`、`SOURCE_JOYSTICK`。
const SOURCE_GAMEPAD: i32 = 0x0000_0401;
const SOURCE_JOYSTICK: i32 = 0x0100_0010;

/// 連著的手把（輸入裝置編號、名稱），依 `InputDevice.getDeviceIds()` 的順序。來源含 SOURCE_GAMEPAD
/// 或 SOURCE_JOYSTICK 的裝置才算，判斷方式照 Android 開發者文件〈Handle controller actions〉的
/// `getGameControllerIds`。
fn gamepads(vm: &JavaVM) -> Result<Vec<(i32, String)>, String> {
    vm.attach_current_thread(|env| -> jni::errors::Result<Vec<(i32, String)>> {
        let class = jni_str!("android/view/InputDevice");
        let ids = env.call_static_method(class, jni_str!("getDeviceIds"), jni_sig!("()[I"), &[])?.l()?;
        let ids = env.cast_local::<JIntArray>(ids)?;
        let mut buf = vec![0; ids.len(env)?];
        ids.get_region(env, 0, &mut buf)?;
        let mut out = Vec::new();
        for id in buf {
            let sig = jni_sig!("(I)Landroid/view/InputDevice;");
            let device = env.call_static_method(class, jni_str!("getDevice"), sig, &[JValue::Int(id)])?.l()?;
            if device.is_null() {
                continue;
            }
            let sources = env.call_method(&device, jni_str!("getSources"), jni_sig!("()I"), &[])?.i()?;
            if sources & SOURCE_GAMEPAD != SOURCE_GAMEPAD && sources & SOURCE_JOYSTICK != SOURCE_JOYSTICK {
                continue;
            }
            let name = env.call_method(&device, jni_str!("getName"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let name = env.cast_local::<JString>(name)?;
            out.push((id, if name.is_null() { String::new() } else { name.try_to_string(env)? }));
        }
        Ok(out)
    })
    .map_err(|e| e.to_string())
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
    let bundled = extract_bundled(&android, &internal);
    let original = if bundled.original {
        vec![internal.join("original")]
    } else {
        external.iter().map(|d| d.join("original")).chain([internal.join("original")]).collect()
    };
    let soundfont = external
        .iter()
        .map(|d| d.join(audio_out::SOUNDFONT_NAME))
        .chain(bundled.soundfont.then(|| internal.join(audio_out::SOUNDFONT_NAME)))
        .find(|p| p.is_file());
    let options = Options {
        save: internal.clone(),
        original,
        original_hint: Some("Android 11 起，這個資料夾要用電腦經 USB 傳檔或 adb push 放入。".into()),
        leave_hint: "關閉程式即可離開。".into(),
        hd: bundled.hd.then(|| internal.join("hd")),
        hd_on: false,
        training: false,
        soundfont,
        touch: true,
        // 顯式要求（flags 0）才不會被輸入法拒絕；收起也不限於隱式叫出的。
        soft_keyboard: Some(Box::new({
            let app = android.clone();
            move |show| if show { app.show_soft_input(false) } else { app.hide_soft_input(false) }
        })),
        gamepads: Some(Box::new({
            // SAFETY: vm_as_ptr 是 NativeActivity 的 JavaVM，程式結束前都有效。
            let vm = unsafe { JavaVM::from_raw(android.vm_as_ptr().cast()) };
            move || gamepads(&vm)
        })),
        perf_report: true,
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
