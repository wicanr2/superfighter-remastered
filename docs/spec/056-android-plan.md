# 056：Android 版規劃

狀態：A1 的模擬器部分完成，實機待使用者測（worklist `android-a1-device`）。A2 的模擬器部分完成：以觸控按鈕走完一場單打，排行榜以系統軟鍵盤輸入名字；觸控的實機手感併入 `android-a1-device`。A3 的模擬器部分完成：虛擬 USB 手把走選單、對戰、暫停、拔除與補位，切背景再回來不重開局；實體手把與背景時的聲音待實機（worklist `android-a3-pad-lifecycle`）。A4 的模擬器部分完成：HD 素材隨 APK，觸控選單可切換原貌與 HD；模擬器上 HD 使遊戲變慢，手機上的合成耗時與遊戲速度待實機量（worklist `android-a4-hd`）。A5 的本機部分完成：`dist-all/v.2.1.1-20261211/` 有 engine 與 full-local 兩個 arm64 APK，稽核通過，模擬器以 ARM 轉譯安裝啟動；實機安裝與試玩待使用者（worklist `android-a5-package`）。使用者於 2026-12-10 問到 Android 是否有規劃，同意先寫規劃；同日決定開始第一期，觸控、手把與原版資料位置照本規格的預設做法。上層規格見 [051](051-rust-native-core.md)、[053](053-rust-phase2.md)。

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
| 觸控配置 | 第 1 版要調整（2026-12-10）：十字鍵、按鈕放大、拳腳橫排、快捷換位置。第 2 版與「依螢幕比例自動選手機式或平板式」同日經使用者確認 |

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
| 標題的操作設定 | 照原版顯示；原版此畫面讀鍵盤重綁，要用實體鍵盤（2026-12-10 確認） | 同上 |

- 手把：gilrs 不支援 Android，改從 Android 的輸入事件取方向與按鍵，再換成 `Pad`。winit 0.30.13 的 `handle_input_event`（`src/platform_impl/android/mod.rs`）把每個 MotionEvent 都轉成觸控，搖桿類事件的 HAT 十字鍵與扳機軸值因此丟掉；手把按鍵則混在 `KeyboardInput` 裡。A3 改 winit 的 Android 輸入處理，見「A3 作法」。
- 觸控按鈕的位置、大小與透明度先出 SVG 視覺稿，使用者確認後才實作。拇指可及、至少 48 dp、避開瀏海與手勢列、只做橫向。視覺稿見 [android-touch-layout.svg](../images/android-touch-layout.svg)：第 1 版的圓形搖桿、弧形快捷與上下錯開的拳腳，使用者要求改成十字鍵、按鈕放大、拳腳橫排、快捷換位置；第 2 版照改，使用者確認。
- 雙打：只支援兩支手把（A0 決定）。

## 原版資料與附帶檔案

| 檔案 | 位置 | 說明 |
|---|---|---|
| 原版 125 檔 | engine 包：App 專屬目錄的 `original/`；full-local 包：APK 內 | 啟動時照桌面版逐檔核對大小與 SHA-256，缺檔時在畫面說明放置位置 |
| HD 素材、FluidR3_GM | APK 的 assets，第一次啟動解到內部儲存 | 經 AssetManager 讀取；SoundFont 約 142 MB。HD 只帶 Rust 版讀到的 124 檔（見「A4 作法」），不帶整個素材目錄。測試用 APK（兩種 ABI、原版、SoundFont、HD）339,066,516 位元組 |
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
| 紀錄 | stdout 與 stderr 以 `dup2` 接到外部專屬目錄的 `stderr.log`，adb 可取回；外部儲存還不能用時（剛開機），改放內部儲存的 `files/stderr.log`，第一行註明原因 |
| 組 APK | 不用 Gradle：`tools/android/apk.sh` 以 NDK 的 API 26 clang 連結，aapt2 連結清單與 assets，zip 加入 `lib/`，`zipalign -P 16`，再以本機除錯金鑰（`workplace/rust-remake/android/debug.keystore`，不進 Git）簽章 |
| 模擬器 | `tools/android/emulator.sh`：每次新建 AVD 冷開機，無視窗、無音訊裝置、軟體 GPU；從啟動器入口啟動，不送輸入，定時截圖，取回 stderr.log 與 logcat |

建置映像 `sf-rust-android:1.99.1-ndk27d-r2`（`tools/docker/android.Dockerfile`）：cmdline-tools 24.0（zip 核對 SHA-1）、platform-tools 37.0.3、build-tools 36.1.0、android-35 平台、NDK 27.3.13750724（r27d）、emulator 37.3.10、android-35 google_apis x86_64 系統映像 r09，以及 Rust 的 aarch64、x86_64 Android 目標。r1 少了模擬器要的 `libxkbfile1`、`libice6`、`libsm6`（ldd 查出），r2 在最後一層補上。`platform-tools` 與 `emulator` 的套件路徑沒有版本，重建時 sdkmanager 會裝當下最新版，以 `--list_installed` 的輸出為準。

## A2 作法

| 部分 | 作法 |
|---|---|
| 觸控層 | `sf-desktop/src/touch.rs`：配置、手指追蹤、選單與繪製，只產生 `Pad` 與前端動作，不碰遊戲狀態。桌面版的 `Options::touch` 為假，不建觸控層 |
| 配置 | 依視窗比例選：4:3 畫面兩側空白至少 184 dp 時用手機式，略窄時整組縮小到 0.85 倍為止；再窄就用平板式，半透明疊在畫面下方兩角，暫停與選單鈕降到高度 27% 處。尺寸照視覺稿第 2 版，以 winit 的 scale_factor 換算 dp |
| 判定 | 十字鍵：按下時落在外框內才算，之後滑出仍照角度；離中心 13 dp 內中立，其餘依角度分八格。按鈕：判定圓是畫出的 1.15 倍，滑出就放開，滑進別的按鈕不算按下。每根手指各自追蹤；沒有按下事件的手指不理會（上游 winit 把手把搖桿報成沒有按下的觸控移動，A3 的補丁後不再送來） |
| 路由 | 觸控是 `Router` 的第三個來源，固定給第 1 人，和手把一樣要先回到中立才生效；雙打的對戰中不採用，按鈕變淡。解除待命時已在中立的手把與觸控照常生效，因為它們只在狀態改變時送來 |
| 前端動作 | `Input::Front`：暫停鈕同手把 Start；選單打開時暫停、關上時回到原狀；選單項目為繼續、練習（F9）、原貌／HD（F12）、設定面板（F10，要接實體鍵盤）、隱藏或顯示觸控按鈕。項目在手指放開時生效 |
| 軟鍵盤 | Host 在有觸控層時把「是否在輸入名字」（同步點 1774Bh）與「觸控是否有效」交給平台，視窗依前者叫出或收起系統軟鍵盤。Android 由 sf-android 經 `AndroidApp` 送顯式要求（`showSoftInput` flags 0）：winit 的 `set_ime_allowed` 送隱式要求（SHOW_IMPLICIT），依 AOSP `InputMethodService.onShowInputRequested`，隱式要求在輸入法為全螢幕模式（手機橫拿）且鍵盤還沒出現時、或裝置有實體鍵盤時被拒絕，模擬器 logcat 記為 `onFailed at PHASE_IME_ON_SHOW_SOFT_INPUT_TRUE`。收起也用 flags 0：依 Android 文件，HIDE_IMPLICIT_ONLY 收不掉顯式叫出的鍵盤。輸入法送出的字元經 NativeActivity 的按鍵事件進入 winit，和實體鍵盤同一條路 |

模擬器腳本：`tools/android/build.sh emulator <秒> <輸入腳本>`，腳本以 `adb shell input` 注入單指觸控並截圖，格式見 `tools/android/emulator.sh`；多指由單元測試涵蓋。腳本可在啟動前放入檔案（`pre push`）、等紀錄出現指定文字再開始計時（`sync`）、取回存檔（`pull`）與記錄輸入法狀態（`ime`）。AVD 設成沒有實體鍵盤（`hw.keyboard=no`），和一般手機一樣；有實體鍵盤時輸入法不顯示軟鍵盤。

## A3 作法

| 部分 | 作法 |
|---|---|
| winit 補丁 | `rust-remake/vendor/winit` 放 crates.io 的 winit 0.30.13 原始碼，工作區以 `[patch.crates-io]` 取代上游（2026-12-11 使用者選擇整套放進 repo）。搖桿類來源的 MotionEvent 改送 `DeviceEvent::Motion`（X、Y、HAT_X、HAT_Y、LTRIGGER、RTRIGGER、BRAKE、GAS，軸號為 Android `AXIS_*`）；手把來源的按鍵改送 `DeviceEvent::Button`（Android 按鍵碼），音量鍵照舊；另加 `DeviceIdExtAndroid` 取輸入裝置編號。上游雜湊、改動與重套方法見 `vendor/README.md`、`vendor/winit.patch`。其他平台的程式不變 |
| 換成 Pad | `sf-desktop/src/device_pad.rs`，不碰平台 API。按鍵與桌面版 gilrs 同位置：X 拳、A 腳（對戰外當 Enter）、R1／R2／L1／L2 快捷 1–4、Start 暫停。方向：HAT 優先，再來 DPAD 按鍵，都沒按時左搖桿過 0.30 取八方向；中立要搖桿在 0.25 內、沒有按鍵、扳機放開。類比扳機到 0.75 算按下、退到 0.65 放開，同 gilrs 預設。數值都沿用桌面版，規格 002 列為待實測 |
| 連線與指派 | sf-android 經 JNI 每 0.5 秒查 `InputDevice.getDeviceIds()`，來源含 SOURCE_GAMEPAD 或 SOURCE_JOYSTICK 的裝置才算手把，判斷方式照 Android 開發者文件〈Handle controller actions〉。新手把補進還沒有手把的第 1、2 人；查不到的手把丟掉狀態、空出位置，該玩家收到 `None`，按住的鍵全部放開。不在清單裡的裝置送來事件時馬上重查。設定面板的改指派照桌面版的候選順序 |
| 生命週期 | 切到背景（winit 的 `suspended`）：照失焦暫停、放開觸控與手把，並停下 cpal 串流（`Stream::pause`）。回前景：重建繪圖面、恢復串流，遊戲維持暫停，由玩家按暫停鈕或 Start 繼續。在背景時不查手把，回前景後第一輪事件迴圈就查 |

模擬器腳本另有 `key`（`input keyevent`，例如 HOME）、`launch`（從啟動器入口再啟動，切回前景）、`dumpsys`，以及虛擬手把：`padopen` 以 Android 的 `uinput` 指令接上一支虛擬 USB 手把，`padkey`、`padaxis` 送 Linux evdev 的按鍵與軸（Android 照 Generic.kl 換碼），`padclose` 結束該 `uinput` 行程，裝置隨之移除。虛擬手把是合成裝置，不等於實機手把；藍牙手把的按鍵對應依廠商的 kl 檔，要實機確認。

## A4 作法

| 部分 | 作法 |
|---|---|
| 素材 | `tools/android/apk.sh` 呼叫發行工具 `tools/release/package.py` 的 `hd_files()`，取與桌面發行包同一組 124 檔（角色清單與圖集、畫面清單與圖、十一景背景），逐檔核對 SHA-256 後放進 APK 的 `assets/hd/`，另寫清單 `assets/hd-files.txt`，每行是 SHA-256 與相對路徑。APK 收據多記 `hd_files` |
| 解出 | 第一次啟動照清單解到內部儲存的 `hd/`，只接受一般的相對路徑，缺檔就不開 HD；`extracted.txt` 多記一行 HD。雜湊由 HD 載入時照桌面版逐檔核對 |
| 開關 | 預設原貌。觸控選單第 3 項「原貌／HD 切換」同桌面版 F12 |
| 量測 | Android 版每 20 秒（實際時間）在 `stderr.log` 寫一行：這段時間的對戰格數與每秒格數；有 HD 重畫時另記次數、畫格大小、平均耗時、超過 14.3 ms 的次數與至今最長。快取命中不算重畫。另記模擬執行緒上每次合成呼叫的平均與最長耗時，以及合成執行緒略過的工作數（規格 058）。桌面版不寫 |

對戰迴圈每格等 BIOS tick 改變（規格 051「速度模型」），原版速度約每秒 18.2 格。HD 的畫圖在合成執行緒上進行（規格 058，使用者 2026-12-11 選定）：模擬執行緒只核對這一格並打包合成工作，畫面顯示最近畫好的 HD 畫格。手機有空的核心時，HD 不拖慢遊戲；畫得慢時 HD 略過畫格、顯示晚一些。

實機要量每秒對戰格數、重畫耗時與略過的工作數。合成執行緒仍不夠時，下一步是 GPU 合成，要另寫規格並取得決定。

## A5 作法

| 部分 | 作法 |
|---|---|
| 版號 | 加入 Android 平台，次版號加一：`v.2.1.0-20261211`，versionCode 20100。同日加入規格 058 的合成執行緒後升為 `v.2.1.1-20261211`，versionCode 20101。桌面三平台與 Android 同一個提交建置，放在同一個 `dist-all/<版號>/` |
| 授權 | `tools/android/build.sh licenses` 以 `licenses.py android` 取 aarch64-linux-android 上 sf-android 的依賴，另附 NDK 工具鏈的 `NOTICE.toolchain`（Rust 的 Android 目標靜態連入 NDK 的 libunwind 與 compiler-rt） |
| APK 內容 | engine 與 full-local 只含 arm64-v8a，`assets/` 另放 RRSAL-1.0（`LICENSE`）、第三方授權（`licenses/`）與 `VERSION`；full-local 另含 125 個原版檔。以本機除錯金鑰簽章，收據記錄提交與未提交路徑數 |
| 放進 dist-all | `tools/android/build.sh release` 執行 `package.py android`：核對兩個 APK 與桌面包同一個提交、沒有未提交變更，以 `Superfighter-Rust-<版號>-android-arm64-<種類>.apk` 放進 `patch/`、`full-local/`，收據放 `smoke/`，更新 `SHA256SUMS.json` 與 `patch/release-manifest.json`；接著執行 `package.py audit` 稽核全部封包 |
| APK 稽核 | 路徑不越界、只含 arm64-v8a 的 `libsf_android.so`、`VERSION`、`LICENSE` 與條款檔齊全、有 SoundFont、HD 清單與 `assets/hd/` 一致且逐檔雜湊相符；engine 不得含原版檔的雜湊、`assets/original/` 或原版副檔名，full-local 的 125 個原版檔都要是原版雜湊；`aapt2 dump badging` 的套件名稱與版號、`apksigner verify` 通過 |
| 包內啟動 | 容器內模擬器的系統映像帶 ARM 轉譯（libndk_translation），以 `SF_APK_KIND` 安裝交付用 APK：engine 不放原版資料，應出現說明畫面；full-local 照 `tools/android/package-smoke.txt` 走到對戰，切到 HD 後分段截圖到 90 秒，再切回原貌 |

## 驗證

2026-12-10，原始碼為本規格所在提交。

- 桌面版拆出 `app` 模組後：sf-desktop 全部測試通過（單元 70、HD 10 與其餘整合測試）。Linux GUI 煙霧測試 `linux-app-split-v1` 從啟動、展示對戰、F9、F10 面板到離開通過，結束碼 0，標題 RMS 0.1025、展示對戰 0.0785、削波 0。沒有原版與原版不符時都停在說明畫面。
- 測試用 APK（`workplace/rust-remake/android/v.2.0.1-20261210/test/`，內附原版，只留本機）：162,813,124 bytes，SHA-256 `0c04c6a1c378917611faec1c5d323c8e28a4fc6e1e42e719920fdb30c6c278a8`，versionCode 20001。兩個 `libsf_android.so` 只依賴系統程式庫（libandroid、libaaudio、libdl、liblog、libm、libc），不需要 libc++_shared。
- 模擬器（`emulator-20261210T073633Z`，Android 15 x86_64，1080×2400 橫向）：安裝成功，冷啟動 6.4 秒（含第一次解出 SoundFont）。原版 125 檔從 APK 解出並核對通過。截圖依序是標題淡入（3 秒）、標題（8 到 25 秒）、展示對戰 BULLET 對 JOKER（40、60 秒，計時從 99 到 79，與實際經過的 20 秒相符）、回到標題（80 秒）、下一場展示的選角（100 秒）與 ONIMALU 對 JOKER（120 秒）。畫面以 4:3 置中。行程 120 秒內沒有換過，logcat 沒有本程式的崩潰。
- stderr 顯示手把不可用（gilrs 不支援 Android，A3 處理），以及數次音訊緩衝不足；模擬器以 `-no-audio` 啟動，聲音要在實機確認。

未驗：實機（arm64）的啟動、聲音與速度；觸控、手把與 HD 屬 A2 到 A4。

A2（2026-12-10）：

- 單元測試：`touch.rs` 6 項（手機與平板配置、十字鍵八方向與死區、多指與滑出放開、暫停與選單、繪製範圍與變淡）、`router.rs` 新增 2 項（觸控給第 1 人、雙打不採用、對戰外當方向鍵與 Enter、解除待命）；sf-desktop 單元 78 項全過。整合測試 `tests/touch.rs` 從原版建機器，核對名字輸入與雙打對戰的通知；controls、panel、training、headless、audio 照常通過。
- Linux GUI 煙霧測試 `linux-touch-a2-v1` 通過，桌面版行為不變。
- 模擬器 `emulator-20261210T090045Z`，腳本 `tools/android/touch-smoke.txt`：腳在標題當 Enter 進單打選角，再按兩次確認後進入斬對斬的對戰；按住十字鍵右時右臂變亮；快捷 1 出天雷斬（狀態列「第 1 人：天雷斬」）；暫停鈕暫停與繼續；選單鈕打開五項選單，選「練習模式」後選單關閉、遊戲恢復並開練習；隱藏後只剩選單鈕，再選一次恢復。adb 指令在模擬器上每次要 1 到 4 秒，實際時刻記在 `input-log.txt`。
- 模擬器 `emulator-20261210T133752Z`，腳本 `tools/android/name-entry-smoke.txt`：啟動前放入排行榜清空的 FIGHT.CFG（原版設定檔把位移 40h–DFh 清 0，只在 workplace；原版排行榜最低 940 分，放棄後的分數進不了榜）。第 1 人不動，被電腦擊倒兩回合；結果報紙等滿 360 tick；接關選單按十字鍵右、腳，選定「放棄」；排行榜打完祝賀文字後叫出 Gboard（`dumpsys input_method`：`mInputShown=true`、`mIsInputViewShown=true`），鍵盤佔畫面下方，上方仍看得到「ENTER YOUR NAME」。點 z、a、n 後遊戲顯示 ZAN，點輸入法的 Enter 後鍵盤收起，排行榜第 1 名顯示 ZAN、1 分；取回的 FIGHT.CFG 位移 40h 起為 `5A 41 4E 00`，分數 1。stderr.log 依序記「軟鍵盤：叫出（輸入名字）」、「軟鍵盤：收起」。
- 同一腳本的前幾輪：`emulator-20261210T093645Z` 用 winit 的隱式要求，鍵盤沒有出現，logcat 為 `showSoftInput() … flags=1` 後 `onFailed at PHASE_IME_ON_SHOW_SOFT_INPUT_TRUE`；`emulator-20261210T094623Z` 改顯式要求後鍵盤出現並輸入 SV，用來量按鍵位置。
- Linux GUI 煙霧測試 `linux-touch-a2-v2`（加入軟鍵盤的叫出方法後）通過。
- 未驗：實機手感與實機上的軟鍵盤（併入 worklist `android-a1-device`）；多指同時按只由單元測試涵蓋。

A3（2026-12-11）：

- 單元測試：`device_pad.rs` 7 項（按鍵對應、HAT／DPAD／搖桿的優先序與門檻、扳機遲滯、連線指派與斷線、未列裝置觸發重查、放開、改指派）；sf-desktop 單元 85 項全過。
- 模擬器 `emulator-20261211T002346Z`，腳本 `tools/android/gamepad-smoke.txt`：
  - 接上虛擬 USB 手把 SF Test Pad 1，InputReader 判為 `KEYBOARD | GAMEPAD | JOYSTICK`，程式記「第 1 人手把」。A 在標題當 Enter 進單打，斬對嵐。
  - 以觸控選單開練習模式讓電腦不動後：HAT 右讓斬走近對手，放開停住；X 出拳；R1 出天雷斬（狀態列「第 1 人：天雷斬」）；Start 暫停與繼續。
  - 接上第 2 支，記「第 2 人手把」。按住左搖桿下（下蹲）時拔掉第 1 支：InputReader 記裝置移除，程式記「第 1 人手把斷線」，斬站起並維持站姿。
  - 接上第 3 支，補上第 1 人；HAT 下讓斬下蹲，放開站起。
- 同一腳本的前一輪 `emulator-20261211T001637Z`：第 1 支在 `padclose` 時沒有移除，後開的 uinput 行程繼承了它的 FIFO 寫入端，要等那些行程結束才讀到 EOF；`emulator.sh` 改成背景行程先關其他手把的 FIFO。這一輪電腦一直攻擊，看不出方向的效果，下一輪改開練習模式。
- 模擬器 `emulator-20261211T002723Z`，腳本 `tools/android/lifecycle-smoke.txt`：對戰中按 HOME，程式記「切到背景：遊戲暫停，音訊串流停止」，畫面換成桌面；從啟動器入口再啟動後記「回到前景：恢復音訊串流，遊戲維持暫停」，計時停在切走前的 90，畫面顯示暫停中；按暫停鈕後照常進行，沒有重開局。模擬器以 `-no-audio` 啟動，`dumpsys media.aaudio` 找不到服務，背景時沒有聲音要在實機確認。
- 同一腳本的前一輪 `emulator-20261210T135219Z` 在主機負載高時跑：System UI 無回應，回前景後的截圖全黑，兩行紀錄都有。負載降低後重跑正常。
- 桌面版：sf-desktop 全部測試通過（單元 85、HD 10 與其餘整合測試）；Linux GUI 煙霧測試 `linux-gamepad-a3-v1` 從啟動、展示對戰、F9、F10 面板到離開通過，結束碼 0，標題 RMS 0.1026、展示對戰 0.0759、削波 0。
- 未驗：實體手把（USB、藍牙，以及依廠商 kl 檔的按鍵對應）、實機切背景時的聲音，見 worklist `android-a3-pad-lifecycle`。

A4（2026-12-11）：

- 測試用 APK 帶 HD 124 檔，共 339,066,516 位元組。
- 模擬器 `emulator-20261211T004619Z`（`tools/android/hd-smoke.txt` 第 1 版）：第一次啟動解出原版、SoundFont 與 HD，載入 1630 個姿態、11 景。單打進叢林場景（JAAN 對 ONIMALU）後由觸控選單開 HD，背景、角色、介面與第 2 回合開場字樣都換成 HD；再由選單切回原貌。畫格 1440×1080，HD 每次重畫平均 41 到 42 ms。
- 模擬器 `emulator-20261211T005330Z`（第 2 版，當時在模擬執行緒上同步合成）：宮殿場景（JAAN 對 PHO HUANG），開練習模式讓電腦不動、計時停在 95，原貌、HD、原貌各約 50 秒。每 20 秒的紀錄：

  | 時段 | 每秒對戰格數 | HD 重畫 |
  |---|---|---|
  | 原貌 | 16.9、16.7 | 無 |
  | 切到 HD 的那段 | 8.6 | 79 次，平均 83.4 ms |
  | HD | 11.7、10.4 | 213 次平均 42.7 ms、189 次平均 49.8 ms，幾乎每次超過 14.3 ms |
  | 切回原貌的那段 | 12.1 | 23 次，平均 85.3 ms |
  | 原貌 | 16.0 | 無 |

  模擬器只有 3 核、以軟體繪圖（swiftshader），原貌時段也到不了 18.2 格，所以這些數字不代表手機。能確定的是上面「A4 作法」說的機制：合成太慢時遊戲跟著變慢。
- 桌面版：sf-desktop 全部測試通過（單元 85、HD 10 與其餘整合測試）。
- 模擬器 `emulator-20261211T063813Z`（test APK，提交 `b771faf`，`hd-smoke.txt` 第 2 版，200 秒）：叢林場景（JAAN 對 ONIMALU），練習模式。切到 HD 後約 13 秒的截圖已是 HD，切回原貌正常，沒有 ANR。每 20 秒的紀錄：

  | 時段 | 每秒對戰格數 | HD 重畫（畫格 1440×1080） | 模擬執行緒上每次合成呼叫 |
  |---|---|---|---|
  | 原貌 | 15.5、16.9 | 無 | 無 |
  | 切到 HD 的那段（含開選單暫停） | 11.3 | 113 次，平均 70.9 ms | 平均 0.27 ms |
  | HD | 16.3、15.6 | 291 次平均 46.7 ms、259 次平均 52.1 ms；略過 21、35 份 | 平均 0.33、0.28 ms，最長 24.1 ms |
  | 切回原貌的那段（含開選單暫停） | 15.9 | 45 次，平均 49.8 ms；略過 7 份 | 平均 0.74 ms，最長 59.0 ms |
  | 原貌 | 16.8 | 無 | 無 |

  同步合成時 HD 時段是 10.4 到 11.7 格（上方 `emulator-20261211T005330Z`）。改成合成執行緒後，HD 時段接近原貌時段。每次重畫仍要 47 到 52 ms，HD 畫面約每秒 13 到 15 張，其餘畫格沿用上一張。執行期間主機負載從 10.6 升到 38.7（其他專案）。模擬執行緒上最長 59 ms 的呼叫原因未查，桌面同一路徑最長 3.2 ms。
- 未驗：中階手機上的合成耗時與 HD 開啟時的每秒對戰格數，見 worklist `android-a4-hd`。

A5（2026-12-11）：

- 發行：`dist-all/v.2.1.1-20261211/`，建置自提交 `3c30607`（含規格 058），桌面三平台各兩包與 Android 兩個 APK；大小與 SHA-256 見規格 053 F。前一版 `v.2.1.0-20261211`（提交 `e9e5cf7`）留在 dist-all，下面標 v.2.1.0 的模擬器收據用的是那一版。
- APK：engine 323,754,389 位元組（292 個項目，0 個原版檔），full-local 325,041,143 位元組（417 個項目，125 個原版檔）。兩者只含 arm64-v8a，HD 124 檔，versionCode 20101、versionName `v.2.1.1-20261211`，簽章憑證 SHA-256 `b304fcb0a92a495df75402b6097542d41045d314250ae9393e1f381332492614`（本機除錯金鑰）。第三方授權 79 個 crate（10 個沒有附檔）加上 NDK 的 `NOTICE.toolchain`。稽核通過（`smoke/package-audit.json`）。
- 模擬器 `emulator-20261211T013905Z`（v.2.1.0 engine）：解出 SoundFont 與 HD，沒有原版資料。畫面說明要放原版資料的兩個位置，以及 Android 11 起要經電腦 USB 傳檔或 adb push；紀錄寫明找過的兩個路徑。
- 模擬器 `emulator-20261211T021942Z`（v.2.1.0 full-local，`tools/android/package-smoke.txt`）：ARM 轉譯下解出原版、SoundFont 與 HD，125 個原版檔核對通過，載入 1630 個姿態、11 景。觸控從標題走到單打對戰（JAAN 對 ONIMALU），選單切到 HD 再切回原貌，logcat 沒有 ANR。這一輪切到 HD 後約 11 秒內沒有 HD 畫面。
- 模擬器 `emulator-20261211T022731Z`（v.2.1.0 full-local，`package-smoke.txt` 改為切到 HD 後分段截到 90 秒）：切換後第一個 20 秒區段沒有 HD 重畫，約 14 秒時的截圖已是 HD（道場，JAAN 對 JAAN）；之後結果報紙與接關畫面也是 HD，切回原貌正常，沒有 ANR。ARM 轉譯下第一張 HD 要十幾秒才出現，時間花在哪裡未量。HD 重畫平均 57 到 61 ms（含第一次縮放角色圖的區段 150 ms），對戰每秒 3.4 到 9.8 格，都不代表手機的速度。
- 前兩輪（`emulator-20261211T014352Z`、`emulator-20261211T015742Z`）在主機負載 22 到 42 時跑：System UI 無回應的對話框擋住觸控，也讓程式失焦；程式照設計暫停，回前景後維持暫停。`emulator.sh` 改為開機後設定 `hide_error_dialogs`，ANR 改從 logcat 取出，存成 `anr.txt`。
- 模擬器 `emulator-20261211T070110Z`（v.2.1.1 full-local，`package-smoke.txt`）：ARM 轉譯下從標題走到單打對戰（港口，JAAN 對 KING TAI CHI），切到 HD 後下一張截圖（實際約 15 秒後）已是 HD；切換後第一個 20 秒區段有 93 次 HD 重畫，對戰每秒 10.5 格。之後結果報紙與接關畫面也是 HD，切回原貌正常，沒有 ANR。模擬執行緒上每次合成呼叫平均 0.27 到 2.15 ms，最長 70.2 ms（結果與接關畫面的區段），ARM 轉譯下的數字不代表手機。
- 未驗：arm64 實機安裝、試玩與聲音，見 worklist `android-a5-package`；HD 的速度見 `android-a4-hd`。
