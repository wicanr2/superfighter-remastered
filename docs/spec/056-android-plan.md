# 056：Android 版規劃

狀態：DRAFT，規劃中，尚未定案。AGENTS.md 把玩家入口固定為 Windows、macOS、Linux 三平台，加入 Android 等於改變平台範圍，要使用者先決定 A0 各項才進入實作。使用者於 2026-12-10 問到 Android 是否有規劃，同意先寫規劃。上層規格見 [051](051-rust-native-core.md)、[053](053-rust-phase2.md)。

## 範圍

- 遊戲核心（`sf-game`、`sf-machine`）與對拍契約不變。Android 版只新增宿主：視窗、畫面、聲音、輸入、存檔與原版資料的位置。
- 輸入不另建狀態機。觸控與手把都換成桌面版已有的 `router::Pad`（八方向、拳、腳、四格快捷、Start），交給同一個 `Router`，對戰中仍只送原版十個動作的掃描碼（規格 004、053 B）。
- 不改招式、傷害、速度或判定。觸控按鈕不自創連發、緩衝或寬容度。
- 原版資料不隨可散布的套件發行，沿用規格 053 F 的 engine 與 full-local 兩種包。

## 依賴查證

以本機 cargo 快取中的鎖定版本查證（`workplace/rust-remake/cargo-home/registry/src/`），尚未實際編譯到 Android。

| 部分 | 鎖定版本 | Android 支援 | 依據 |
|---|---|---|---|
| 視窗與事件 | winit 0.30.13 | 有，`android-native-activity` 或 `android-game-activity` 功能，經 android-activity 0.6.1 | `src/platform_impl/android`、`Cargo.toml` 的 features |
| 畫面輸出 | softbuffer 0.4.8 | 有，Android NDK 後端 | `src/backends/android.rs`、README 平台表 |
| 聲音 | cpal 0.18.2 | 有，AAudio，最低 Android 8.0（API 26） | `src/host/aaudio`、README |
| 手把 | gilrs 0.11.2 | 沒有，平台表 Android 三欄都是 ✕；gilrs-core 0.6.8 沒有 Android 平台實作 | README 平台表、`gilrs-core/src/platform` |
| 合成器、字型、PNG | rustysynth、ab_glyph、png | 純 Rust，不依賴作業系統〔強推論〕 | 套件性質，未編譯驗證 |

`android-activity` 與 `ndk` 已在 `Cargo.lock` 解出的套件中，Android 目標的依賴可能不必再下載〔假說，建置時核對〕。

## 輸入

| 情境 | 觸控 | 換成 |
|---|---|---|
| 對戰中 | 左下八方向搖桿；右下拳、腳兩鍵；右側四格快捷 | `Pad` 的方向、punch、kick、quick |
| 對戰外的選單 | 同一個方向鍵；腳鍵當 Enter | 與桌面版手把相同：方向鍵、South 為 Enter |
| 暫停 | 右上暫停鍵 | `Pad::start` |
| 前端功能 | 右上選單：練習（F9）、設定（F10）、HD 切換（F12） | 直接呼叫前端，不送給遊戲 |
| 排行榜輸入名字 | 待定：系統軟鍵盤或畫面上的字母選擇 | 原版讀整個鍵盤，桌面版對戰外照原樣送實體鍵 |
| 標題的操作設定 | 待定：原版此畫面讀鍵盤重綁，觸控是否開放要決定 | 同上 |

- 手把：gilrs 不支援 Android，改從 Android 的輸入事件取方向與按鍵，再換成 `Pad`。winit 0.30 是否把手把按鍵交給應用程式〔未知〕，A1 先量；不行就直接讀 android-activity 的輸入事件〔假說〕。
- 觸控按鈕的位置、大小與透明度先出 SVG 視覺稿，使用者確認後才實作。拇指可及、至少 48 dp、避開瀏海與手勢列、只做橫向。
- 雙打：一台手機兩人觸控不實際，預設兩支手把或一人觸控一人手把，A0 決定。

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

## 驗證

目前只有依賴查證；沒有任何 Android 建置或執行收據。
