# 056：Android 版規劃

狀態：A1 的模擬器部分完成，實機待使用者測（worklist `android-a1-device`）。使用者於 2026-12-10 問到 Android 是否有規劃，同意先寫規劃；同日決定開始第一期，觸控、手把與原版資料位置照本規格的預設做法。上層規格見 [051](051-rust-native-core.md)、[053](053-rust-phase2.md)。

## A0 決定

| 項目 | 決定 |
|---|---|
| 是否做 Android | 做。2026-12-10 使用者選「開始第一期」，平台範圍加入 Android |
| 最低版本 | API 26（Android 8.0），cpal 的 AAudio 需要 |
| ABI | 交付只做 arm64-v8a。容器內模擬器是 x86_64，測試用 APK 另編 x86_64 |
| SDK 授權 | 使用者同意下載 Android SDK 與 NDK；建置映像以 `sdkmanager --licenses` 接受 |
| 套件名稱 | `io.github.wicanr2.superfighter`（與儲存庫同一擁有者） |
| 交付方式 | 先只做本機 APK，放 `workplace/`；engine 與 full-local 進 `dist-all/` 在 A5，公開發布另問 |
| 雙打方式 | 只支援兩支手把（2026-12-10）。觸控只給單打與 P1；雙打時觸控按鈕不給任何玩家 |
| 排行榜輸入名字 | 系統軟鍵盤（2026-12-10）：進入輸入名字的畫面時叫出 Android 鍵盤，字母照原版送進遊戲 |
| 觸控配置 | 第 1 版要調整（2026-12-10）：十字鍵、按鈕放大、拳腳橫排、快捷換位置。第 2 版待確認，連同「依螢幕比例自動選手機式或平板式」 |

## 範圍

- 遊戲核心（`sf-game`、`sf-machine`）與對拍契約不變。Android 版只新增宿主：視窗、畫面、聲音、輸入、存檔與原版資料的位置。
- 輸入不另建狀態機。觸控與手把都換成桌面版已有的 `router::Pad`（八方向、拳、腳、四格快捷、Start），交給同一個 `Router`，對戰中仍只送原版十個動作的掃描碼（規格 004、053 B）。
- 不改招式、傷害、速度或判定。觸控按鈕不自創連發、緩衝或寬容度。
- 原版資料不隨可散布的套件發行，沿用規格 053 F 的 engine 與 full-local 兩種包。

## 依賴查證

以本機 cargo 快取中的鎖定版本查證（`workplace/rust-remake/cargo-home/registry/src/`）。A1 已實際編譯到 aarch64、x86_64 Android 並在模擬器執行（見「驗證」）。

| 部分 | 鎖定版本 | Android 支援 | 依據 |
|---|---|---|---|
| 視窗與事件 | winit 0.30.13 | 有，`android-native-activity` 或 `android-game-activity` 功能，經 android-activity 0.6.1 | `src/platform_impl/android`、`Cargo.toml` 的 features |
| 畫面輸出 | softbuffer 0.4.8 | 有，Android NDK 後端 | `src/backends/android.rs`、README 平台表 |
| 聲音 | cpal 0.18.2 | 有，AAudio，最低 Android 8.0（API 26） | `src/host/aaudio`、README |
| 手把 | gilrs 0.11.2 | 沒有，平台表 Android 三欄都是 ✕；gilrs-core 0.6.8 在 Android 用空的預設平台，可編譯，執行時回報不支援 | README 平台表、`gilrs-core/src/platform` |
| 合成器、字型、PNG | rustysynth、ab_glyph、png | 純 Rust，不依賴作業系統 | A1 編譯通過，模擬器載入 SoundFont |

`android-activity` 與 `ndk` 已在 `Cargo.lock` 解出的套件中。加入 `sf-android` 只在 `Cargo.lock` 多一筆本身的套件；`cargo fetch` 取 Android 目標的原始碼後，lock 沒有再變。

## 輸入

| 情境 | 觸控 | 換成 |
|---|---|---|
| 對戰中 | 左下十字鍵（八方向，斜角按在兩臂之間）；右下拳、腳橫排；其上 2×2 四格快捷 | `Pad` 的方向、punch、kick、quick |
| 對戰外的選單 | 同一個方向鍵；腳鍵當 Enter | 與桌面版手把相同：方向鍵、South 為 Enter |
| 暫停 | 右上暫停鍵 | `Pad::start` |
| 前端功能 | 右上選單：練習（F9）、設定（F10）、HD 切換（F12） | 直接呼叫前端，不送給遊戲 |
| 排行榜輸入名字 | 系統軟鍵盤，字母照原版送進遊戲 | 原版讀整個鍵盤，桌面版對戰外照原樣送實體鍵 |
| 標題的操作設定 | 預設照原版顯示；原版此畫面讀鍵盤重綁，要用實體鍵盤（隨第 2 版視覺稿確認） | 同上 |

- 手把：gilrs 不支援 Android，改從 Android 的輸入事件取方向與按鍵，再換成 `Pad`。winit 0.30 是否把手把按鍵交給應用程式〔未知〕，A1 先量；不行就直接讀 android-activity 的輸入事件〔假說〕。
- 觸控按鈕的位置、大小與透明度先出 SVG 視覺稿，使用者確認後才實作。拇指可及、至少 48 dp、避開瀏海與手勢列、只做橫向。視覺稿見 [android-touch-layout.svg](../images/android-touch-layout.svg)：第 1 版的圓形搖桿、弧形快捷與上下錯開的拳腳，使用者要求改成十字鍵、按鈕放大、拳腳橫排、快捷換位置；第 2 版照改，待使用者確認。
- 雙打：只支援兩支手把（A0 決定）。

## 原版資料與附帶檔案

| 檔案 | 位置 | 說明 |
|---|---|---|
| 原版 125 檔 | engine 包：App 專屬目錄的 `original/`；full-local 包：APK 內 | 啟動時照桌面版逐檔核對大小與 SHA-256，缺檔時在畫面說明放置位置 |
| HD 素材、FluidR3_GM | APK 的 assets | 經 AssetManager 讀取；SoundFont 約 142 MB，HD 素材目錄約 197 MB；桌面 engine 包的 ZIP 約 320 MB，APK 預估相近 |
| 存檔與設定 | App 內部儲存（`getFilesDir`） | FIGHT.CFG 與 settings.json，不寫工作目錄 |

Android 11 起一般檔案管理員看不到其他 App 的專屬目錄，engine 包的原版資料要經電腦 USB 傳檔或系統的檔案選擇器放入。選擇器要 Java 端程式碼，A0 決定是否接受。

## 分期

| 階段 | 工作 | 完成條件 |
|---|---|---|
| A0 決定 | 是否做 Android；最低版本（建議 API 26）；只做 arm64-v8a；交付方式（只做本機 APK，或另有公開的 engine 包）；接受 Android SDK 授權；雙打方式 | 使用者逐項決定，寫進本規格與 AGENTS |
| A1 骨架 | Docker 映像加 Android SDK、NDK 與 cargo 的 Android 目標；`sf-desktop` 拆出共用宿主與 `android_main` 入口；原貌畫面與聲音 | 模擬器（容器內，`/dev/kvm`）從啟動到標題與展示對戰；實機同樣走到展示對戰並有聲音 |
| A2 觸控 | 視覺稿確認後做觸控覆蓋層，換成 `Pad` | 單元測試核對觸控到 `Pad` 的換算；模擬器以合成觸控走選角與一場對戰；實機手感另驗 |
| A3 手把與生命週期 | Android 手把換成 `Pad`；切到背景時暫停並停止音訊，回前景恢復；斷線不卡鍵 | 實機手把走選單與對戰、斷線重連；切背景再回來不卡鍵、不重開局 |
| A4 HD 與效能 | HD 在手機解析度下的 CPU 合成耗時；不足時評估 GPU | 量到中階機型每格合成時間；不足以維持原版速度時先只出原貌 |
| A5 打包 | APK 簽章（本機除錯金鑰，正式金鑰由使用者保管、不進 Git）；engine 與 full-local 兩包放 `dist-all/<版號>/` | 包內稽核同規格 053 F；實機安裝、啟動、試玩與抽聽 |

## 風險與未知

- 手機的 CPU 合成：桌面 1280×960 每次重畫約 3 ms（規格 053 E），手機螢幕約 2400×1080、處理器較慢，HD 可能不夠快〔未量〕。
- 原版的忙碌迴圈：桌面版以讓出時間的輪詢處理（規格 051 速度模型），手機的電量與發熱未量。
- 容器內的模擬器可以跑合成觸控與畫面，但觸控手感、延遲與聲音只能在實機確認。
- Android 套件管理與權限（存取原版資料）的做法會影響玩家安裝步驟，A0 前不定。

## A1 作法

| 部分 | 作法 |
|---|---|
| 共用宿主 | 視窗、說明畫面、音訊與遊戲執行緒從桌面版 `main.rs` 移到 `sf-desktop` 的 `app` 模組（`app::launch`）。桌面版只剩參數與目錄解析，Android 入口只決定目錄。Android 切到背景時（winit 的 `suspended`）丟掉繪圖面並照失焦暫停，回前景重建繪圖面 |
| 入口 | `crates/sf-android`：cdylib `libsf_android.so`，winit 的 `android-native-activity` 功能，`android_main` 建事件迴圈後交給 `app::launch`。非 Android 目標編成空程式庫 |
| 目錄 | 存檔：App 內部儲存。原版：APK 內附時解到內部儲存的 `original/`，否則找外部專屬目錄 `Android/data/<套件名>/files/original/`。SoundFont：外部專屬目錄優先，否則解出 APK 內附的。每個版本只解一次（`extracted.txt` 記版號） |
| 紀錄 | stdout 與 stderr 以 `dup2` 接到外部專屬目錄的 `stderr.log`，adb 可取回 |
| 組 APK | 不用 Gradle：`tools/android/apk.sh` 以 NDK 的 API 26 clang 連結，aapt2 連結清單與 assets，zip 加入 `lib/`，`zipalign -P 16`，再以本機除錯金鑰（`workplace/rust-remake/android/debug.keystore`，不進 Git）簽章 |
| 模擬器 | `tools/android/emulator.sh`：每次新建 AVD 冷開機，無視窗、無音訊裝置、軟體 GPU；從啟動器入口啟動，不送輸入，定時截圖，取回 stderr.log 與 logcat |

建置映像 `sf-rust-android:1.99.1-ndk27d-r2`（`tools/docker/android.Dockerfile`）：cmdline-tools 24.0（zip 核對 SHA-1）、platform-tools 37.0.3、build-tools 36.1.0、android-35 平台、NDK 27.3.13750724（r27d）、emulator 37.3.10、android-35 google_apis x86_64 系統映像 r09，以及 Rust 的 aarch64、x86_64 Android 目標。r1 少了模擬器要的 `libxkbfile1`、`libice6`、`libsm6`（ldd 查出），r2 在最後一層補上。`platform-tools` 與 `emulator` 的套件路徑沒有版本，重建時 sdkmanager 會裝當下最新版，以 `--list_installed` 的輸出為準。

## 驗證

2026-12-10，原始碼為本規格所在提交。

- 桌面版拆出 `app` 模組後：sf-desktop 全部測試通過（單元 70、HD 10 與其餘整合測試）。Linux GUI 煙霧測試 `linux-app-split-v1` 從啟動、展示對戰、F9、F10 面板到離開通過，結束碼 0，標題 RMS 0.1025、展示對戰 0.0785、削波 0。沒有原版與原版不符時都停在說明畫面。
- 測試用 APK（`workplace/rust-remake/android/v.2.0.1-20261210/test/`，內附原版，只留本機）：162,813,124 bytes，SHA-256 `0c04c6a1c378917611faec1c5d323c8e28a4fc6e1e42e719920fdb30c6c278a8`，versionCode 20001。兩個 `libsf_android.so` 只依賴系統程式庫（libandroid、libaaudio、libdl、liblog、libm、libc），不需要 libc++_shared。
- 模擬器（`emulator-20261210T073633Z`，Android 15 x86_64，1080×2400 橫向）：安裝成功，冷啟動 6.4 秒（含第一次解出 SoundFont）。原版 125 檔從 APK 解出並核對通過。截圖依序是標題淡入（3 秒）、標題（8 到 25 秒）、展示對戰 BULLET 對 JOKER（40、60 秒，計時從 99 到 79，與實際經過的 20 秒相符）、回到標題（80 秒）、下一場展示的選角（100 秒）與 ONIMALU 對 JOKER（120 秒）。畫面以 4:3 置中。行程 120 秒內沒有換過，logcat 沒有本程式的崩潰。
- stderr 顯示手把不可用（gilrs 不支援 Android，A3 處理），以及數次音訊緩衝不足；模擬器以 `-no-audio` 啟動，聲音要在實機確認。

未驗：實機（arm64）的啟動、聲音與速度；觸控、手把與 HD 屬 A2 到 A4。
