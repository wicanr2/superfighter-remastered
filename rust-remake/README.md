# 快打至尊 Rust 原生核心

以 Rust 重寫 1993 年 DOS 遊戲《快打至尊》（SUPER FIGHTER，SF.EXE）的全部遊戲邏輯，不經任何模擬器執行。目的是文化保存：讓這款遊戲的規則以可讀、可查證的原始碼留存。

決定見 [ADR 0001](../docs/adr/0001-rust-native-core.md)，架構、對拍契約與階段見 [規格 051](../docs/spec/051-rust-native-core.md)。未完成項以 [worklist.json](worklist.json) 為準。

## 做法

- 每個 Rust 函式對應 SF.EXE 的一個 IDA 函式，註明線性位址與證據等級（已證實、強推論、假說、未知）。
- 遊戲資料保留原版記憶體佈局，段值與指標逐 byte 相同。
- 正確性靠 lockstep 對拍：dosgolem 執行原版並錄 trace，Rust 版在每個同步點的比較域雜湊必須相同。
- 玩家自備原版檔案。repo 不含 SF.EXE、資料檔或任何由原版衍生的 bytes。

## 結構

| 路徑 | 職責 |
|---|---|
| `crates/sf-machine` | 平台模型：1 MiB 記憶體、VGA、DOS 配置與檔案、MZ 載入、雜湊、同步介面；第二期的繪製事件型別與依事件重組畫面的核對器（`draw.rs`） |
| `crates/sf-game` | SF.EXE 的可讀翻譯；`launcher.rs` 重現 SF.COM 對遊戲的補丁與 INT 62h；`training.rs` 是第二期的練習模式，介入點寫在原位址的翻譯函式內，預設關閉 |
| `crates/sf-trace` | 讀 dosgolem trace、重播環境值、逐同步點比對，重播時一併以繪製事件重組畫面並逐點核對；`sf-replay` 命令列工具；`sf-explore` 從對戰快照替 P1 搜尋按鍵 |
| `crates/sf-desktop` | 桌面版：依真實時間推進 BIOS tick 與回掃的 Host、BIOS 鍵盤、滑鼠、畫面掃描、winit 視窗，以及 cpal 輸出的原曲與 PCM；第二期的設定檔（`settings.rs`）、鍵盤綁定與快捷路由（`router.rs`）、gilrs 手把（`pad.rs`）、前端暫停、F10 設定面板（`panel.rs`）、內嵌字型的畫面文字（`text.rs`），以及讀 Go 版素材的 HD 合成（`hd/`） |
| `crates/sf-android` | Android 入口（NativeActivity）：目錄、軟鍵盤、經 JNI 查連著的手把，其餘與桌面版共用 `sf-desktop` 的 `app` 模組；手把事件換成 `Pad` 在 `sf-desktop/src/device_pad.rs`（規格 056） |
| `vendor/winit` | winit 0.30.13 原始碼加上 Android 手把裝置事件的補丁，工作區以 `[patch.crates-io]` 取用；上游雜湊與改動見 `vendor/README.md` |
| `tools/android/` | APK 組裝、容器內模擬器測試與輸入腳本（觸控、軟鍵盤、uinput 虛擬手把、切背景、HD 速度比較） |
| `re/addresses.json` | 位址的附加語意與證據等級 |
| `re/compare-domain.txt`、`re/sites.json` | 比較域與同步點，錄製器與 Rust 共用 |
| `tools/ida/` | IDA 9.4 補建入口、全量清單匯出、常駐記憶體切片反組譯 |
| `tools/re/dump_func.py` | 依清單印出函式，位址查詢併入同一份輸出 |
| `tools/re/classify_functions.py`、`re/functions.json` | 每個函式的子系統、首次使用階段與翻譯狀態，由清單、位址註記與覆蓋率產生 |
| `tools/oracle/` | dosgolem 端：trace 錄製器、開機狀態、函式覆蓋率、補丁寫入與常駐記憶體探針 |
| `tools/diff_dump.py` | 同一同步點兩端比較域的逐 byte 差異 |
| `tools/docker/` | 桌面版的建置與 GUI 測試映像（Linux、mingw-w64、Xvfb、PulseAudio）、Wine 9.0 驗證映像、osxcross 交叉編譯映像 |
| `tools/desktop/gui_smoke.sh` | Xvfb 內以 XTest 鍵盤事件走桌面版正常路徑並截圖，Linux 原生或 Wine；Linux 另錄實際音訊輸出 |
| `tools/desktop/build_macos.sh` | osxcross 建 x86_64、arm64，lipo 合成 universal，靜態檢查 Mach-O |

## 建置與測試

全部在 Docker 內執行，不需網路。

```sh
rust-remake/tools/cargo.sh test --workspace
```

需要原版的測試在缺檔時略過。要跑載入對拍，指定原版目錄：

```sh
SF_ORIG=/path/to/原版目錄 rust-remake/tools/cargo.sh test -p sf-machine --test loader_snapshot
```

## 對拍

先用 dosgolem 錄 trace，再讓 Rust 重播：

```sh
rust-remake/tools/oracle/run.sh trace_rec trace-boot-v2
SF_ORIG=/path/to/原版目錄 rust-remake/tools/cargo.sh run -p sf-trace --bin sf-replay -- \
  /orig /work/oracle/trace-boot-v2/trace.txt
```

標題選單之後的路徑需要輸入。`-input` 指定 `re/inputs/` 的按鍵腳本，`-stop-at` 可列多個同步點，停在先到的那個；寫成 `SITE:N` 時在該點第 N 次記錄後停止：

```sh
rust-remake/tools/oracle/run.sh trace_rec trace-title-idle-v1 -stop-at 10752 -budget 600000000
rust-remake/tools/oracle/run.sh trace_rec trace-title-keys-v2 -stop-at 106B8,1072B,10D42,10752 \
  -input /project/rust-remake/re/inputs/title-menu-v1.txt
```

腳本也能操作滑鼠：`move X Y`（dosgolem 的像素座標）、`press N`、`release N`（0 左、1 右、2 中），範例見 `re/inputs/title-select-mouse-v1.txt`。遊戲登記的 INT 33h 回呼在同步點執行，trace 以 `M` 記錄事件。

對戰的按鍵腳本由 `tools/gen_battle_input.py` 產生，以對戰每格開頭 15D9Fh 計格：

```sh
rust-remake/tools/py.sh rust-remake/tools/gen_battle_input.py 15000 versus > rust-remake/re/inputs/battle-versus-v1.txt
rust-remake/tools/oracle/run.sh trace_rec trace-battle-versus-v1 -stop-at 114B5 -budget 12000000000 \
  -input /project/rust-remake/re/inputs/battle-versus-v1.txt
```

錄製器每秒約 280 萬指令，一場兩回合的雙打約 14 分鐘；Rust 重播同一份 trace 約一到兩分鐘。錄製器容器內的時限預設 1800 秒，整局錄製以 `SF_ORACLE_TIMEOUT=<秒>` 放寬。

對戰之後的結果畫面接在對戰腳本後面。第四個參數是截止格，丟掉晚於對戰最後一格的事件，對戰不變，錄製器也能確認腳本每一列都用上：

```sh
rust-remake/tools/py.sh rust-remake/tools/gen_battle_input.py 15000 single mix 360 > rust-remake/re/inputs/result-single-giveup-v1.txt
# 再接上結果報紙、接關選單與排行榜的按鍵（見該檔註解）
rust-remake/tools/oracle/run.sh trace_rec trace-result-single-giveup-v1 -stop-at 102CA:2 -budget 12000000000 \
  -input /project/rust-remake/re/inputs/result-single-giveup-v1.txt
```

排行榜會寫回 FIGHT.CFG：dosgolem 寫進該次錄製的 scratch 目錄，Rust 寫進重播的寫入層，原版目錄都不動。

`SF_ORIG` 也讓 `cargo.sh test --workspace` 跑 `lockstep` 測試，重播 `workplace/rust-remake/oracle/` 下的 trace（清單見 `crates/sf-trace/tests/lockstep.rs`），缺檔的略過。出現不符時，兩端在同一序號存下比較域再比對：

```sh
rust-remake/tools/oracle/run.sh trace_rec trace-boot-v2-dump48 -dump-at 48
SF_ORIG=… rust-remake/tools/cargo.sh run -p sf-trace --bin sf-replay -- \
  /orig /work/oracle/trace-boot-v2/trace.txt --dump-at 48 /work/oracle/trace-boot-v2-dump48
rust-remake/tools/py.sh rust-remake/tools/diff_dump.py workplace/rust-remake/oracle/trace-boot-v2-dump48 48
```

單打要贏過電腦時，先把 trace 錄到某回合的第二格，再讓 `sf-explore` 從該處的快照搜尋 P1 的按鍵，接在原腳本後面寫成新腳本；新腳本仍要由 dosgolem 錄製並對拍。`--check-clock` 檢查 BIOS tick 推算規則與一份 trace 的實際讀值（作法與限制見規格 051「R4：單打通關探索」）：

```sh
SF_ORIG=… rust-remake/tools/cargo.sh run --release -p sf-trace --bin sf-explore -- \
  /orig /work/oracle/<trace>/trace.txt /work/<原腳本> /work/<新腳本>
SF_ORIG=… rust-remake/tools/cargo.sh run --release -p sf-trace --bin sf-explore -- \
  /orig /work/oracle/<trace>/trace.txt --check-clock
```

`trace_rec -coverage <IDA 清單>` 另寫 `coverage.json`，記錄每個函式第一次命中時的 trace 序號，不改變 trace 內容。`classify_functions.py` 把清單、`re/addresses.json`、Rust 原始碼的位址註記與各份覆蓋率合成 `re/functions.json`（容器內專案唯讀，先寫到 workplace 再複製）：

```sh
rust-remake/tools/py.sh /project/rust-remake/tools/re/classify_functions.py \
  /project/workplace/rust-remake/ida/inventory-v4.json /project/workplace/rust-remake/exp/functions.json \
  '/project/workplace/rust-remake/oracle/cov-*'
cp workplace/rust-remake/exp/functions.json rust-remake/re/functions.json
```

探針、IDA 匯出與 trace 都含原版內容，只放 `workplace/rust-remake/`。

## 桌面版

建置映像（需要網路，只做一次）：

```sh
docker build -t sf-rust-desktop:1.99.1-bookworm-r2 -f rust-remake/tools/docker/desktop.Dockerfile rust-remake/tools/docker
docker build -t sf-rust-wine:noble-r1 -f rust-remake/tools/docker/wine.Dockerfile rust-remake/tools/docker
docker build -t sf-rust-osxcross:1.99.1-sdk15.5-r1 -f rust-remake/tools/docker/osxcross.Dockerfile rust-remake/tools/docker
```

osxcross 映像含 Apple SDK，只在本機使用，不推送、不匯出。

建置三平台，再以 Xvfb 跑正常路徑：

```sh
SF_RUST_IMAGE=sf-rust-desktop:1.99.1-bookworm-r2 rust-remake/tools/cargo.sh build --release -p sf-desktop
SF_RUST_IMAGE=sf-rust-desktop:1.99.1-bookworm-r2 rust-remake/tools/cargo.sh build --release --target x86_64-pc-windows-gnu -p sf-desktop
rust-remake/tools/desktop/build_macos.sh
rust-remake/tools/desktop/gui_smoke.sh linux-v1
rust-remake/tools/desktop/gui_smoke.sh windows-v1 windows
```

macOS 版在 Linux 上只能做靜態檢查，結果在 `workplace/rust-remake/desktop-build/macos/check.txt`。

音樂要 SoundFont `FluidR3_GM.sf2`（Debian 套件 fluid-soundfont-gm，MIT）。放在 `workplace/rust-remake/soundfont/` 時，音訊測試與 Linux 煙霧測試會用它；路徑寫容器內的位置：

```sh
SF_ORIG=$PWD/workplace/orig SF_SOUNDFONT=/work/soundfont/FluidR3_GM.sf2 SF_WAV_OUT=/work/audio/title-demo.wav \
  SF_RUST_IMAGE=sf-rust-desktop:1.99.1-bookworm-r2 rust-remake/tools/cargo.sh test --release -p sf-desktop --test audio -- --nocapture
```

發行包（規格 053 F）。版號在 `VERSION`；先提交，建置收據記錄提交與是否有未提交變更：

```sh
rust-remake/tools/release/build.sh          # dist 編譯設定，三平台二進位與收據 → workplace/rust-remake/release-bin/<版號>/
docker run --rm --network none --memory 3g --cpus 2 --pids-limit 128 --log-opt max-size=10m --log-opt max-file=3 \
  -u "$(id -u):$(id -g)" -v "$PWD:/project:ro" -v "$PWD/workplace/rust-remake:/work" \
  -v "$PWD/workplace/orig:/orig:ro" -v "$PWD/dist-all:/dist" -e CARGO_HOME=/work/cargo-home -w /project/rust-remake \
  sf-rust-desktop:1.99.1-bookworm-r2 python3 -I /project/rust-remake/tools/release/package.py licenses   # 之後依序 packages、audit（有 APK 時 audit 改由下方 release 執行）
rust-remake/tools/android/build.sh licenses  # Android 的第三方授權
rust-remake/tools/android/build.sh apk engine && rust-remake/tools/android/build.sh apk full-local
rust-remake/tools/android/build.sh release   # 兩個 APK 加進 dist-all/<版號>/，再稽核全部封包（規格 056 A5）
rust-remake/tools/release/package_smoke.sh  # 解開六個桌面包，Linux／Wine 包內啟動，macOS 靜態檢查
```

每個平台兩包：engine 不含原版資料，可散布；full-local 另含 125 個原版檔，只留本機。兩者都附 HD 素材、FluidR3_GM 與第三方授權。Android 的兩包是 APK，內容相同，以本機除錯金鑰簽章；交付用 APK 的模擬器測試以 `SF_APK_KIND=engine` 或 `full-local` 執行 `tools/android/build.sh emulator`。輸出在 `dist-all/<版號>/`（不進 Git）。

執行：`sf-desktop [--training] [--hd=HD 素材目錄] [--hd-on] [原版目錄] [存檔目錄]`，`--version` 印出版號（`VERSION`）。原版目錄只讀；省略時依序找環境變數 `SF_ORIG`、執行檔旁（macOS `.app` 另找 `Contents/Resources`）的 `original/`、存檔目錄的 `original/`。啟動前以 125 個檔案的清單（`internal/gamefiles/source-manifest.json`）逐檔核對大小與 SHA-256，找不到或不符時在視窗中說明原因，不啟動遊戲。存檔目錄放遊戲寫回的 FIGHT.CFG，省略時用作業系統的使用者資料目錄下的 `superfighter-rust`。存檔目錄的 `settings.json` 是兩名玩家的鍵盤綁定與各角色四格快捷，格式同 Go 版（規格 053 B）。F10 開關設定面板（規格 053 A）：F8 切換「手把／角色四格」與「鍵盤組態」兩頁，Tab／↑↓ 選欄位，←→／Enter 變更，鍵盤欄按 Enter 後按新鍵重綁、Delete 清空、Esc 取消；變更立即存檔。對戰中 Esc 或手把 Start 暫停，視窗失焦也暫停；F9 或 `--training` 開練習模式（雙方鎖滿血、停止倒數、電腦中立，下一個可操作回合生效，狀態與提示顯示在視窗標題）；F11 切換全螢幕。HD 素材是 Go 版同一套 `assets/hd`，依序找 `--hd=目錄`、環境變數 `SF_HD`、執行檔旁（或 `.app` 的 `Contents/Resources`）的 `assets/hd`，與原檔核對通過才可用；F12 切換原貌／HD，預設原貌，`--hd-on` 啟動即開（規格 053 E）。HD 換對戰的背景、角色、特效、影子、介面與回合、勝負字樣，以及標題、選角、結果報紙與接關。回合開場（ROUND／FIGHT 的開合）與收場（倒地、勝利姿態）每格顯示一次回掃（規格 051 速度模型）。SoundFont 依序找環境變數 `SF_SOUNDFONT`、執行檔旁（或 `.app` 的 `Contents/Resources`）的 `FluidR3_GM.sf2`、`/usr/share/sounds/sf2/FluidR3_GM.sf2`；找不到時只有語音與音效，沒有音樂。

## 現況

R0 完成：`re/functions.json` 分類 327 個函式，已翻譯 235（231 個有覆蓋率命中，verified 241）、音效 driver 呼叫層 11、部分翻譯 1、未翻譯 80，未翻譯與未命中的都寫明原因。R1、R2 完成，含按鍵與滑鼠注入。R3 的完成條件已達：標題選單（閒置逾時、鍵盤與滑鼠選擇）、選角（雙打、單打電腦對手、密技、展示、滑鼠），雙打、單打、展示四場對戰到整場結束，以及對戰中暫停、展示中止、平手。搖桿已翻譯，但 dosgolem 沒有搖桿，錄不到。R4 完成：雙打結果報紙到回標題、單打落敗後的接關（再戰、放棄）、排行榜（未進榜、進榜輸入名字）、操作設定與離開程式，以及單打難度 0、1、2 整段通關（各 11 場含三名魔王、結局、排行榜、回標題）逐點相同；通關的輸入由 `sf-explore` 逐回合產生。八段角色結局都逐點相同：0、1、5 號為正常探索，2、3、4、6、7 號以 P1 鎖血、P2 一擊倒地的通關輔助錄製，不算正常玩家路徑（規格 055）。難度 1 以 2 號時電腦提早選了魔王，原版一直重打 10 號到計分畫面除法溢位；對拍改用補上 MS-DOS 預設處理的 dosgolem 專用副本，這條路徑到 DOS 結束程式為止逐點相同（規格 054）。R5 在 Docker 內可驗的部分完成：Linux 原生與 Windows（Wine）桌面版從啟動、展示對戰到離開通過煙霧測試，Linux 錄到實際的音樂與 PCM 輸出；macOS universal 版通過靜態檢查。Windows、macOS 真機與人耳抽聽未做。第二期（規格 053）：輸入路由、設定檔、手把、斬的快捷、前端暫停、練習模式與 F10 設定面板已移植，整合測試以快捷進入規格 004 的已驗招式路徑、在面板重綁後新鍵生效並讀回設定，練習模式關閉時對拍照樣逐點相同（目前 30 份）。繪製事件已交給 Host：30 份對拍重播時，每次送顯示與每次直寫 A000h 之後的畫面都由事件重組並逐點相同。HD 的對戰背景、角色、柔邊陰影、介面與回合、勝負字樣已移植（F12 切換，預設原貌）：整合測試從正常入口切換三次，並從開場打到回合結束，遊戲狀態與原貌畫格都與不接 HD 時相同，缺角色圖時整格退回原貌；十一名角色各打一場到勝負（含勝利姿態），特殊招式的光效逐招抽樣。標題、選角、結果報紙與接關也換成 HD：以玩家原檔重組整張畫面，與實際畫面逐點相同才換，整合測試從正常入口走到這些畫面，遊戲狀態與原貌畫格都與不接 HD 時相同，缺畫面美術時整張原貌。本機已建 v.2.1.0-20261211 的封包（engine 不含原版、full-local 含原版，規格 053 F）：三平台各兩包，Linux 與 Wine 從解開的包內啟動走完正常路徑，macOS 只做結構檢查；Android 兩個 arm64 APK（規格 056 A5）在容器內模擬器以 ARM 轉譯啟動；未發布。剩餘項目見 `worklist.json`（真機、實體手把、Android 第一期）。Android 入口在 `crates/sf-android`，建置與模擬器測試見 `tools/android/build.sh`（規格 056）。
