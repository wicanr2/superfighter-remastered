# 快打至尊 Remastered：目前狀態

2026-12-08 重新開工：使用者決定以純 Rust 重寫 SF.EXE 核心，脫離 dosgolem 執行路徑，用於文化保存。決定與被取代的舊契約見 [ADR 0001](docs/adr/0001-rust-native-core.md)，架構與對拍契約見 [規格 051](docs/spec/051-rust-native-core.md)（DRAFT），程式在 [rust-remake/](rust-remake/README.md)。dosgolem 改作對拍基準；Go 版 v.1.0.3 交付保持不變。目前完成 R1 與 R2：Rust 從進入點跑到標題選單，52 個同步點的程式區、配置區、VRAM、DAC 與顯示參數都與 dosgolem trace 相同（收據見規格 051）。正常啟動鏈的 `SF.COM` 會改寫 SF.EXE 64 byte 程式碼並提供 INT 62h，效果與 Rust 作法見[規格 052](docs/spec/052-launcher-chain.md)。R3 的完成條件已達：標題選單、選角，雙打、單打（含贏回合後的計分畫面）、展示四場對戰從正常啟動到整場結束，以及對戰中暫停、展示中止、平手，共十三份 trace 逐點相同（收據見規格 051）。搖桿已翻譯，但 dosgolem 的遊戲埠回 FFh，沒有搖桿可錄。按鍵依當下 INT 9 擁有者交給 BIOS 或遊戲 ISR。R4 完成：雙打結果報紙到回標題、單打落敗後的接關（再戰、放棄）、排行榜（未進榜、進榜輸入名字並寫回 FIGHT.CFG）、標題選單第 2 項操作設定與第 3 項離開程式，以及單打難度 0、1、2 整段通關（各 11 場含三名魔王、結局、排行榜、回標題）逐點相同。通關的輸入由 `sf-explore` 從 dosgolem 快照逐回合搜尋 P1 按鍵產生，證據仍是 dosgolem 錄製加對拍。滑鼠路徑（標題與選角的落點改選與點選）已以注入滑鼠的 trace 逐點相同。難度 1 的通關（P1 為 0 號）走過 0 號的角色結局、製作群、over 與 more3，難度 2 的通關（P1 為 1 號）走過 1 號的角色結局、city3、over 與 six；5 號的難度 1 通關同為正常探索。其餘 2、3、4、6、7 號的角色結局依使用者 2026-12-09 指示，以 P1 鎖血、P2 一擊倒地的通關輔助錄製並逐點相同，這五份不算正常玩家路徑（規格 055）。難度 1 以 2 號單打時，電腦提早選了魔王 10 號，名單用完後 111A0h 一直給已打敗的 10 號，到不了結局；總分超過 655359 後計分畫面在 13C17h 除法溢位。使用者於 2026-12-09 決定照 MS-DOS 的預設處理：Rust 對拍改用補上 INT 0 預設處理的 dosgolem 專用副本（Go 版副本不變），原版與 Rust 都印出 Divide overflow 並結束程式，這條路徑逐點一致（規格 054）。R0 函式分類完成：`rust-remake/re/functions.json` 分類 327 個函式，由 IDA 清單、位址註記與 14 份覆蓋率錄製產生，已翻譯 235 個中 203 個有命中，verified 213。R5 在 Docker 內可驗的部分完成：`sf-desktop` 以真實時間推進 BIOS tick 與回掃，Linux 原生與 Windows（Wine 9.0）在 Xvfb 從啟動、展示對戰到離開通過煙霧測試，原版目錄雜湊不變；音效 driver 呼叫層的請求由桌面 Host 播成原曲（rustysynth 與 FluidR3_GM）與原四位元 PCM，Linux 錄到實際輸出；macOS universal 版以 osxcross 建置並通過靜態檢查。Windows、macOS 真機與人耳抽聽未做。第二期（[規格 053](docs/spec/053-rust-phase2.md)）開工：輸入路由、與 Go 版同格式的設定檔、gilrs 手把、斬的快捷、前端暫停、練習模式與 F10 設定面板（重綁、四格、手把指派、內嵌 Noto Sans CJK TC 的畫面文字）已移植，整合測試從正常入口以快捷進入規格 004 的已驗招式路徑、在面板重綁後新鍵生效且設定可讀回，練習模式關閉時 20 份對拍照樣逐點相同。繪製事件已交給 Host（規格 053 D）：角色、附帶圖、飛行道具、影子、背景、介面、回合與勝負字樣、星星、火花、計分數字與送顯示都帶語意與實際迴圈參數，24 份對拍重播時以事件重組每次送顯示與直寫 A000h 之後的畫面，全部逐點相同；竄改單一事件會被攔下。HD 的對戰背景、角色、柔邊陰影、介面與回合、勝負字樣已移植（規格 053 E）：讀 Go 版同一套 `assets/hd` 與玩家原檔，以原檔核對姿態、影子圖、介面點陣與字圖，由繪製事件辨認場景與姿態，並以實際寫入核對定位；F12 切換、預設原貌。標題、選角、結果報紙與接關也已換成 HD：以玩家原檔重組整張畫面，與實際畫面逐點相同才換。整合測試從正常入口切換三次，並從開場打到回合結束，遊戲狀態與原貌畫格都與不接 HD 時相同，HD 畫格中照原版畫的點（含送顯示後直寫的勝負字樣）與原貌同色，缺角色圖時整格退回原貌；1280×960 每次重畫平均約 3–4 ms。桌面版的回合開場原本在一次回掃內跑完（原版開場不等硬體），改為每格等一次回掃，66 格約 0.94 秒，依據是 dosgolem trace 的開場每格指令數（規格 051 速度模型）。十一名角色各從正常選角打一場到勝負（含勝利姿態），特殊招式光效逐招抽樣；回合收場（倒地、勝利姿態）也改為每格一次回掃。整張畫面（標題、選角、結果）與本機已建 v.2.1.1-20261211 的封包（規格 053 F、056 A5）：三平台各兩包，另有 Android 兩個 arm64 APK；engine 包不含原版，啟動前以 125 檔清單核對玩家的原版，缺漏時在視窗說明；full-local 包含原版只留本機。Linux 與 Wine 從解開的包內啟動走完正常路徑，macOS 只做結構檢查。沒有 tag 或 Release。v.2.0.1 的本機推廣片以正式程式離線算繪（規格 057）：64.7 秒、1280×720／60 fps，含標題、雙打選角、金太極對小丑打到 KO，以及原貌與 HD 同格對照；技術檢查通過，人耳抽聽與完整觀看待使用者簽收。使用者於 2026-12-10 決定開始 Android 第一期（規格 056）：A1 到 A3 的模擬器部分完成。測試用 APK 在容器內 Android 15 x86_64 模擬器從啟動、標題走到展示對戰；以觸控按鈕走完一場單打、放棄接關，並以系統軟鍵盤在排行榜輸入名字；以虛擬 USB 手把走選單與對戰、拔除與補位；切到背景再回來維持暫停、不重開局。手把經 winit 0.30.13 的補丁版（`rust-remake/vendor/winit`，2026-12-11 使用者選擇整套放進 repo）讀取。HD 素材隨 APK，觸控選單切換原貌與 HD。HD 的畫圖已移到合成執行緒（規格 058，使用者 2026-12-11 選定），桌面與 Android 的模擬執行緒只核對並打包，不再等畫圖；手機上的速度待實機量（A4）。交付用的 engine 與 full-local APK 已建在 `dist-all/v.2.1.1-20261211/`（A5，含規格 058）。arm64 實機（安裝、觸控手感、實體手把、聲音與 HD 速度）未驗。

2026-11-04 本機磁碟清理：專案由 20 GB 降到 11 GB。`dist-all` 保留 v.1.0.3 的封包、影片與驗收紀錄，舊版只留清單與文字驗收收據。歷史文字收據另壓入 `workplace/cold-evidence-20261104.tar.gz`，10-26 的封存檔仍在且可還原。紀錄與還原方式見 [磁碟清理](docs/disk-cleanup-20261104.md)。 2026-12-10 檢查時 `dist-all/v.1.0.3-20261021/` 已不在本機，`dist-all` 只有 v.2.0.0 與 v.2.0.1；下文 v.1.0.3 的封包與影片路徑記錄的是當時狀態。

2026-10-26 儲存維護：89,759 個歷史中介檔已壓縮為 6.43 GiB，完整還原通過後清除 89,759 個散檔，淨釋出 11.73 GiB。清單與還原入口見 [AGENTS](AGENTS.md#研究中介資料封存與還原) 及 [清理總表](workplace/maintenance-cleanup-20261026.json)。
本輪已移除被 r2 取代的本專案舊錄影映像 r1；下方歷史段落中保留 r1 的描述記錄當時狀態，目前 Docker 狀態見本輪盤點。


更新日期：2026-10-21。本檔為唯一現況；待辦見 [WORKLIST](WORKLIST.md)，完整歷程見 [WORKLOG](WORKLOG.md)，規則與索引見 [AGENTS](AGENTS.md)。

專案階段已依使用者指示結案。現行交付為 v.1.0.3-20261021；穩定 60 fps 未達標、真機／手把與人工驗收限制保持，沒有進行中的開發或驗證工作。

結案清理的逐檔計畫、結果與重建來源位於 workplace/flow-study-v1/closure-cleanup-plan.json／closure-cleanup.json，執行工具為 closure_cleanup.py。解壓副本只刪除與保留 ZIP 完全一致的檔案，差異檔、額外資料、原 manifest 及索引留在原位置。重跑解壓測試前，依計畫所列 archive 在全新目錄還原；現行版本可用 tools/unpack_release.py 的 output 參數。編譯快取可由 tools/build_desktop.sh 重建，離線 Go 模組與目前完整執行環境保持。

本次刪除 33,228 個重複檔案與快取，檔案內容共 15,295,408,488 bytes；刪除前後核對 8,813 個保留檔案 SHA，均一致。七版共五十六個 ZIP、六支正式影片、原版、HD 原稿、IDA 資料庫、目前程式與研究收據保留。另有 1,806 個解壓差異檔／額外檔案／manifest 留在原位置。擁有權及異常目錄檢查通過。

目前來源、workplace/bin 與本機八包為 **v.1.0.3-20261021**，已納入 025 選角完整發布修正。四架構相較 selection-atomic-bin 的確切編譯輸入僅 VERSION 改變；Linux SHA ac19af15877e0182a365dff32dbcc8e7d68eed50a11a9e80bde76ccfc000895b。八包逐檔／SHA／CRC／權利分類及 Linux／Wine 各引擎、完整版共四次乾淨解壓啟動通過。交付為 dist-all/v.1.0.3-20261021，編譯與來源見 workplace/flow-study-v1/v103-bin／v103-build.json，本版 smoke 保存建置與啟動收據。沒有新 Release，舊 tag 與歷版交付保持。

新版推廣片為 75 秒、4,500 格、1280×720／60 fps 檔案、AAC 48 kHz 雙聲道，六十六秒本機 Intel MTL GPU 實錄包含六秒 HD 標題、三魔王各六秒兩人選角與十四秒對戰。蜘蛛女選角依時間順序剪成兩段，其餘選角連續；沒有加速或動作插值。成片 7,990,025 bytes，SHA 44459b0f6e9fe51912b7586c20b0ac781059d90cda74154b4dabdaf4f43cd505；完整解碼、非靜音、峰值 -8.1dB、黑幀零、三場戰鬥大於二秒凍結零、字幕及九段畫面抽查通過。完整版、原音與影片只留本機，README 三張圖片已換成本版 GPU 來源，來源與 SHA 見 docs/screenshots/source.json。

**本機穩定 60 fps 尚未達標。** 三場實際 Draw 分別為 24.4534／26.2077／22.5978 fps；Update 為 43.2925／47.5482／42.5737 TPS，原版完成畫格另為 16.2191／18.2206／16.2929 fps。影片檔案的 60 fps 不代替遊戲實際速度。已保存軟體繪圖、Intel EGL、效能核心親和性及 VAAPI 試錄，未挑零延遲樣本；尚未建立相同本機環境的舊／新程式效能對照，不能將差異全歸因硬體或宣稱效能回歸已排除。

本機使用 UID 1000、4 GiB／4 CPU、cpuset 0–3、network none 與 renderD128 群組 992，GPU 身分為 Mesa Intel Graphics MTL、Mesa 25.2.8、VirtualGL 3.1.4，硬體錄影編碼為 h264_vaapi。工具鏈 superfighter-local-capture:noble-egl-20261021-r2 的 image ID 為 sha256:2bdbe127a3c4651c152270ce6091b0d1c91d1f4ebfe4c43866d64453bd79e414；Dockerfile、套件版本與探針見本版 smoke 及 workplace/flow-study-v1/v103-gpu-probe／v103-vaapi-probe.log。r1 保留供先前試錄重現。Ada 本輪沒有重連或執行工作。

選角修正原始驗證為 selection-atomic-local-v3 的二十七項正常 UI、210 個 HD 選角 Draw 原貌零，另有 25 個入場 HD 標題等待 Draw。原版成對 1,063 點 RAM／暫存器／RGB 一致，525 次中間態隔離及來源拒絕通過；原修正 Linux SHA 89aba7c3b77e0b4088a8e1002b378b8c179121d8b4906e86c7193a45fce15111。新版三場 GPU 錄影另外觀測 121／252／265 個 HD 選角 Draw，原貌零。這些完成範圍不外推穩定 60 fps、實體手把、其他平台真機或完整動畫。

本輪清理新建 Wine 前綴及失敗重建的重複 ZIP，共 914,205,786 bytes；逐檔清單在本版 smoke/workspace-cleanup.json。原資料、試錄、輸入、日誌、設定、歷版四十八個 ZIP 與五支影片保持。最終總稽核及來源交接見本版 smoke/final-audit.json／source-closeout.json。以下為 v.1.0.2 與更早交付證據，保持各自當時範圍。

既有八包的版本為 `v.1.0.2-20261021`，已納入移除畫面外姓名／確認按鈕的介面。雙打沿原標題選單、第一人確認、第二人確認、進入 mode=1 對戰；HD 上排八人、第二排三魔王及十一頭像點選保持。該版二十七項正常介面收據在 selection-native-no-buttons；四架構相較該輪實際編譯輸入僅 VERSION 改變。交付建置位於 workplace/flow-study-v1/v102-bin，八包、四次 Linux／Wine 解壓啟動及新版影片均已完成。本輪沒有新增 Release，舊 tag、封包與影片保留。開發程式仍用該版本字串，以最上方實際編譯輸入與雜湊區別。

v.1.0.2 的影片 75 秒、4,500 格、1280×720／60 fps、AAC 48 kHz；66 秒原生 GPU 實錄含六秒遊戲內 HD 標題、三名魔王各六秒雙打兩人選角及十四秒戰鬥。原標題 music-01 實錄非靜音，成片峰值 -7.3dB，完整解碼、黑幀零、戰鬥凍結零及九段畫面／字幕抽查通過。影片 SHA a09876bd404d88b86cbe0fc16c58994c407e52a6b40c9a977fc09792f13d8e2c，僅留本版 promo。

v.1.0.2 的 Ada 補測為 59.9886 fps／TPS，1,201 個間隔平均 16.6664 ms、p99 24.8805 ms、最大 34.0841 ms，超過 33.3 ms 一次，CPU 配額節流零；原版完成畫格另計 23.5759 fps。原始結果在 workplace/flow-study-v1/ada-results/ada-v102-60-v2；不以重跑挑零停頓的結果。首次腳本在第二人完成繪製前點擊而逾時，補上匹配玩家與已畫肖像的等待後，同二進位及工具鏈乾淨重跑，遊戲不改。一次過早複製的未完成快照另存 incomplete-copy，不作驗收。

前輪流暢度根因已在 ada 實際 NVIDIA RTX 2000 Ada 驗證。相同診斷程式在 EGL 擷取路徑開 VSync 約 52 fps，關閉後約 189 fps，前端仍為 60 TPS，證實同步等待限制輸出。正式版新增可選 `-capture-fps 60`，預設螢幕 VSync 保留；HD 相同對戰格重用合成結果。當時二十秒錄影 60.017 fps、1,202 間隔無超過 33.3 ms，僅代表前輪樣本，不代替本輪尾部數值。原版核心、PIT、規則與動作節奏未改。前輪證據保存在 `workplace/flow-study-v1/ada-results/ada-formal-60/receipt.json`；vsync 欄位是診斷環境請求，正式 CLI capture_fps=60 已關閉 VSync。VirtualGL 使用實際 GPU，Xvfb 僅作 2D 擷取；不代替實體螢幕、手把或其他平台真機驗收。

使用者要求一次完成 HD 接入、最後抽樣，另選擇同輪原版音訊播放，以及蜘蛛女 B 版全覆蓋紫色連身衣。集中 HD 已完成抽樣。正式版 [v.1.0.0-20261021](https://github.com/wicanr2/superfighter-remastered/releases/tag/v.1.0.0-20261021) 已發布，四架構、八包與本機推廣片均已完成；Release 僅含四個引擎包與 manifest。v.0.2.0 的 154 張與原音驗證保持。儲存庫在 `/home/anr2/cht/快打至尊/superfighter-remastered`，`main` 追蹤 [origin/main](https://github.com/wicanr2/superfighter-remastered)，保持私人。父目錄只留舊快照。

v1 發布狀態以上方摘要及下表為準，歷史版本不覆寫。已發布 `v.0.1.0-20261020` 與本機 `v.0.1.1-20261021` 的封包、影片保持原樣。原版資料、OGG、WAV、記憶體、研究收據及私有執行器不上傳。HD PNG 與正常 HD 截圖依使用者授權加入 Git。

## 已確認方向

- Windows、macOS、Linux 原生桌面，dosgolem 包裹原版核心；參考 zeliard，沒有 web 玩家入口。
- HD 採街機手繪。蜘蛛女 B 全覆蓋連身衣取代先前低伏稿，144 個一般／WIN 入口統一服裝。
- 單打、雙打開放三名魔王。兩人可獨立指派手把與鍵盤，最多四格快捷，R1／R2／L1／L2 對應招式 1..4；五招角色可任選四招。
- 原音使用原 MIDI 軟體演奏與原 Compact PCM，不新配音；完整版與含原曲影片只留本機，引擎包不含原版及原音。

## 唯一現況表

| 項目 | 目前程式與素材 | 最近驗證及限制 |
|---|---|---|
| 集中視覺接線 | [049](docs/spec/049-hd-batch-integration.md)：十一景、標題、完整選角、結果報紙與接關正式載入 | 十二組正常 Linux／Wine 場景共 112 張，包含原貌切換、恢復、缺件、雙側勝者及接關兩選項；實際對戰景 0／2／4／6／7／10，十一景原來源另有資料檢查 |
| 角色與特效 | 1630 鍵、78 圖集、22 原始來源；十一人一般／WIN、既有光效 | 真實完整包、來源、透明區與拒絕檢查通過；全部動畫沒有逐格人工簽收 |
| 蜘蛛女 B | 45 組一般、五組與一般同 bytes 的 WIN、144 入口 | 原 PNG 與提示詞保留。原 DAT 基底朝左，依實際來源及左玩家 0x44 flags 修正圖格朝向，保留遊戲翻轉邏輯；Linux 一般動作、首勝 WIN 專用圖格、兩次 KO／結果／返回及 Wine 普通操作通過；所有動畫不外推 |
| 原音 | [050](docs/spec/050-original-audio-playback.md)：十五 MIDI／四十 PCM，共 55 OGG、54 個不同 cue 雜湊 | 十八原檔完整核對，全部轉換非靜音且無削波；188 次固定時鐘成對狀態檢查通過；Linux 167 秒虛擬裝置實錄通過，暫停／靜音 RMS 0、恢復／循環非靜音、削波 0。音樂 HD 重編、語音修復及人耳驗收未做 |
| 操作與練習 | 鍵盤重綁、雙人裝置、四格配置、滿血鎖血／停時／AI 中立 | 沿 004／025／032／035 已驗限定範圍；快捷實際只開放斬四招，實體手把仍待人工 |
| 回歸與建置 | 四架構現行 workplace/bin 與 flow-study-v1/v103-bin，舊版建置保留 | 與已驗選角修正的確切編譯輸入僅 VERSION 改變；四架構來源、SHA 與檔頭核對。原二十七項 UI／成對核心及來源拒絕保持原範圍 |
| 本機交付 | dist-all/v.1.0.3-20261021：四引擎包、四完整版 | 各完整版含 125 原檔及 55 OGG；引擎包排除原版／原音。逐檔／SHA／CRC 與 Linux／Wine 四次乾淨解壓啟動通過 |
| 本版影片 | dist-all/v.1.0.3-20261021/promo/v.1.0.3-20261021-local-promo.mp4 | 75 秒，66 秒本機 Intel GPU 實錄，含 HD 標題、兩側選角與三魔王實戰及原音；解碼、音量、黑幀、戰鬥凍結與九段抽圖通過；實際 Draw 約 22.60–26.21 fps，未達穩定 60 |
| 正式發布 | [v.1.0.0-20261021](https://github.com/wicanr2/superfighter-remastered/releases/tag/v.1.0.0-20261021)，tag 固定來源 `f7f6ac667fae36d08bb5106957c1d9e560c6a390` | 四引擎 ZIP 與 manifest 的遠端大小、SHA-256 均吻合。使用者授權一次性發布容器的 AppArmor 例外，其餘權限限制保留；沒有移動或抽出 token |

清理重複 staged runtime、兩輪未發布舊 ZIP 與新建 Wine 前綴，釋放 8,175,307,949 bytes。原資料、研究收據、正式與拒絕朝向美術、第一階段／最終執行環境及歷版交付保留；清單見 cleanup-plan.json／cleanup.json。專案容器已收尾。

v.1.0.1 的封包、影片、來源與清理證據位於本版 smoke／promo 及 workplace/flow-study-v1。影片 SHA `2bfd13390f298a18bfa1dd369dc1505c6e7e8deaa2c619118b485d16a11e656d`；三場源片均來自正式二進位，原音、事件、實際繪圖與原版畫格分開留存。刪除本輪兩個已用完 Wine 前綴 1,440,803,986 bytes，逐檔清單在本版 smoke/workspace-cleanup.json；保留啟動測試資料、畫面、原始錄影及既有交付。

已發布 v1 的歷史交付證據為 `dist-all/v.1.0.0-20261021/smoke/final-audit.json` 與 `promo/promo-checks.json`。四架構相較 v.0.2.0 的編譯輸入當時只變 VERSION。三場錄影末尾對手生命為 88／84／79，未開練習或強制勝負。舊影片 SHA `07cc05854744a233ec7e57ee4e7cf0977de21e217f784bb01d347a66ed74f66e` 保持；原始錄影、原音、時間與輸入見該版各 boss-8／9／10 receipt。

遠端發布及獨立複核收據為本版 `smoke/github-publish.json`／`github-verify.json`。本輪另清理測試用 Wine 前綴 720,401,993 bytes，逐檔清單見 `smoke/workspace-cleanup.json`；啟動測試資料、畫面與日誌保留。已發布 tag 與封包不隨後續文件提交改動。

集中 HD 的既有證據根為 `workplace/hd-batch-integration-v1/`；來源入口、編譯、集中樣本與封包對應見 049／050／036；本輪共十六組、154 張，最終稽核為 final-audit.json。catalog 有 172 筆紀錄及 145 張 PNG，逐檔核對 SHA；畫面清單有 33 圖。原版與完整收據只留本機。

## 固定輸入

來源頁：<https://dos.zczc.cz/games/%E5%BF%AB%E6%89%93%E8%87%B3%E5%B0%8A/>。

下載物件：<https://binary.dos.lol/aaec980cbef5679fda8274ed3549eccc97229be48221360427718a1e635f9b1d.zip>。

本地原始檔：[快打至尊.jsdos](快打至尊.jsdos)。SHA-256：

```text
aaec980cbef5679fda8274ed3549eccc97229be48221360427718a1e635f9b1d
```

以下結果由 Docker image `python:3.13.7-slim` 的 `zipfile` 與 `hashlib` 直接讀取包內 bytes。它們是檔案事實，不代表執行行為已驗證。

| 包內路徑 | 大小 bytes | SHA-256 |
|---|---:|---|
| `SF.EXE` | 60,702 | `24b23d41c5fe6015d211b601e44b4e030677363f7232adcf9999c9ddd80d8300` |
| `SF.COM` | 876 | `f194ff7cce7975aabff3f8ec5f92a8b0ca2db0368c33ed29aba7bd7b70f6392e` |
| `NOKEY.EXE` | 1,220 | `5757324e9e4cebeda2527b60c3f04fc8628c2a67aba6123282e57eea1a1e8b8c` |
| `PLAY.BAT` | 14 | `6e9475c883e145ceb9155c6a3b197b96d4bb34153e994fb0b1791ff521b8b6b4` |
| `FIGHT.CFG` | 224 | `d545fcd56015ed8bc61bcf01758aed45cc9008fb4bb7818056bd51881cead086` |
| `AIDATA.DAT` | 576 | `72b10b129c9f557a8b9beb0a400b5636ab690fec5af97b55672980283042f4d8` |
| `CHEAT/AIDATA.DAT` | 169 | `548a2266a585df51584d2d9902a3ab93e8832b43d54dc7d52344dbdc13839593` |

包內 `.jsdos/dosbox.conf` 的 `[autoexec]`：

```text
echo off
mount c .
c:
play.bat
```

`PLAY.BAT`：

```text
nokey /y
sf
```

本輪以 dosgolem 監督佇列執行 `NOKEY.EXE /y → SF.COM`，再由 `SF.COM` 自行 EXEC `SF.EXE`。這條明示鏈已由原生雙打基準走到結果及返回標題；未執行完整 COMMAND.COM，命令解析不宣稱完整相容。`SF.COM` 的全部修改行為及必要性仍未驗證。`.jsdos/dosbox.conf` 的 `svga_s3` 與 `cycles=auto` 是包裝設定；實際已觀察到模式 13h、320×200，這些舊啟動收據不證明正式遊戲速度或音訊；現行原音接線與驗證見 050。

## 外部參考與能力邊界

- `/home/anr2/cht/zeliard/AGENTS.md`：本輪已讀。沿用工作契約，不沿用遊戲狀態、美術決定或 GitHub 授權。
- `/home/anr2/cht/dosgolem/README.md`、`CLAUDE.md`：已讀。基底 HEAD 為 `f79eab6db8c64a524a06535e53e5d32b0bbcf7c8`；接入時工作樹乾淨，1712 個追蹤檔已建立獨立副本並保存逐檔雜湊。共用來源未改動。
- 既有成功案例不能證明本作可執行。首次接入仍需正常啟動與固定預算探針。

## 後續範圍與限制

實體雙手把、Windows／macOS 真機、完整動畫、魔王單打過關與結局、人耳音訊確認集中在 [WORKLIST](WORKLIST.md)。其他角色的四格配置可保存，實際快速出招仍只開放已驗的斬四招。沒有新增 AI 難度或修改 AIDATA；練習模式沿 032。

原版核心仍使用獨立的 1719 份 dosgolem 來源。HD 與原音為只讀呈現，未知來源整格回退或拒絕播放。現代字型、手繪形體、材質換色及 MIDI 軟體音色屬近似；PCM 請求率 8000 Hz 為已證實參數，硬體牆鐘與尾端時序屬規格近似，不再深挖 driver。

## 歷史切片證據入口

以下保留各切片當時的素材數量、程式與未驗範圍，不代表目前待辦。最新正式接線及交付只以上方現況表、049／050 與 WORKLIST 為準。



### 四人特殊技光效

- [044](docs/spec/044-remaining-special-effects.md)限定 CONFORMED。remaining-special-audit-v1 保存五人 1,654 格原始來源及二十一缺件；四份 remaining-special-paired-*-v1 同格比較 1,388 格，補齊 76 格，當時鳳凰十格色盤拒絕另由 045 補齊。art-v1 保存精確請求、六 PNG 原 bytes、透明登錄、視覺／資源審查及 READY 快照。
- remaining-effects-build-v1/native-summary.json 核對四人六類新光效與四人五個代表舊光效，共 49 張；原檔、完整 CPU／HUD／陰影／CRTC、切換、恢復及後續操作通過。小丑舊包完整案例為新局分離光影；未通過的長序列及個別嘗試留原失敗，不宣稱全部輸入或 GPU 動畫。
- remaining-effects-build-v1 為現行四平台／45 份輸入與 bin。Linux SHA `5834c7b894ab51116e8ac6a58e4069c637cc4a852124564e93eeeb8853c7429d`；正式清單 SHA `164eef46667563bed1d239a2af113f95f47e7a8831f98f82ffe97e3fc13adb20`。1516 鍵／74 圖集，原版、執行器、正式 DB 及首版八包／影片不變。

### 金太極特殊光效及鬼丸缺口

- [042](docs/spec/042-kim-effects.md)限定 CONFORMED。`special-kim-v1`／`v2` 保存原檔／CPU 審查、352 格同格新舊選擇及十種第二色盤來源；新包補齊 25 格回退。`kim-effects-art-v1` 保存原 PNG、精確提示詞、透明登錄及 READY 審查快照。
- `kim-effects-native-full-v1`／`old-v2` 各十一張，原生金黃彈、青藍刀光及拳影、原貌切換／恢復、舊包原貌及繼續操作通過。實際抽測三類，不外推十種 GPU 動畫全驗。`kim-effects-build-v1` 保存真實 fixture、例行測試／vet、四平台編譯與八檔晉升；Linux SHA 為 `a6caf28092c1b499d794edbebaae1c44e370eb8d395c1d24c3bd8541ee3756c4`。
- [043](docs/spec/043-primary-palette-extra-sprites.md)已補證鬼丸來源 35 使用主色盤，原先「特效色盤未對應」拒絕，第二人另缺 4523h 返回。`special-onimaru-v3` 失敗保存；`v4` 第一人 200 格及 `primary-extra-core-p2-v1`／`duplicate-v1` 各 201 格完整通過。三組原始 Oracle、IDA、559 成對核心邊界與 Linux 新／舊各五張均已核對，原始及完整收據只留本機。
- `primary-extra-build-v1` 保存 043 四平台／45 份輸入基底，現行 bin 另見 044，Linux SHA `47ff4670d1b726f7ee94cc47be6c30ce3bbd6cb9fd6f3e64c0725cf47f657ad9`。素材 1495 鍵／68 圖集不變；P1／同角 GPU、其餘來源與完整動畫另驗。

### 背景捲動及修稿

- `background-scroll-v1` 由普通雙打與雙人左右行走產生十一景各八份完整資料；每景觀察到相機 0／159，沒有宣稱每個整數位置都已擷取。`background-scroll-preview-v1` 與 `v2` 各保存 88 格來源／候選比較，原版前景保留，並非原生 GPU 接入。
- `background-scroll-preview-v2/comparison.json` 核對 176 份角色原檔／CPU 覆蓋、背景與顯示；`visual-review.json` 記錄已實際看過的畫面及三項差異。石窟／舞廳 v2 原 PNG、精確提示詞及父稿 SHA 已在 [修稿來源](assets/hd/candidates/background-revisions-source.json)收錄，首稿保持，兩張均未定版。
- 029 格式問題已重新呈現，待使用者選擇。確認前不改 production，四平台程式與已發布首版保持；新素材只作候選。

### 同角色配色

- [041](docs/spec/041-duplicate-palettes.md)限定 CONFORMED；`duplicate-palette-research-v1/ida-v2.json` 與 `review.json` 綁定原載入端、正常來源及十一人比較。`duplicate-palette-source-v1` 的二十二格／四十四角色層已獨立核對。
- `duplicate-palette-native-new-v2`／`old-v2` 及 `duplicate-palette-win-native-v1` 各七張，由 `duplicate-comparison.json` 核對藍／綠、完整來源、切換／恢復與生命週期。`duplicate-palette-win-core-v1` 有 5,543 成對邊界與八個 WIN 取樣，時間到判勝。
- `duplicate-palette-build-v1` 保存測試、四平台四十五份實際輸入及晉升紀錄。Linux SHA 為 `23f6d7f521ddb4c8a25878975384fcb948e6dbf2a1a59c4d3cea1376f1a1791f`。跨日沿用凍結的未發行 `v.0.1.1-20261020`，首版與 040 基底保留。原 PNG 不變，HD 調色仍為近似。

### 嵐勝利與其餘九景

- [037](docs/spec/037-lan-victory.md)限定 CONFORMED；`hd-first-pass-v1/lan-diagnostic-v2` 為正常原版來源，`lan-paired-v2` 為成對狀態與獨立圖層比較。`native-lan-victory-v2`／`native-lan-victory-missing-v2` 各七張正常首勝、切換與下一回合，原貌及 raw 只留本機。
- `lan-victory-build-v1` 保存四架構、測試、43 份編譯輸入及八檔移入 bin 的 promotion.json。正式 PNG 為 `assets/hd/characters/lan-win.png`，另兩組沿用一般來源同 bytes 圖像。清單 SHA 為 e0f55d85c350aef533a7e416f597165412945765b83a3a5e3621af4e020aeaf6。首版編譯與 dist-all/v.0.1.0-20261020 不變。
- [九景候選索引](assets/hd/candidates/README.md)及 backgrounds-source.json 保存原 PNG、原來源 SHA 與精確提示詞。生成提示詞不是原版事實；I3 誤寫 lion，候選及原圖實為象，已在來源註記。九景已補原版正常場景對應及兩個 camera 取樣；HD 捲動與接入仍未驗，不把候選登錄為 runtime。

### 鍵盤與首版交付

- [035 鍵盤](docs/spec/035-keyboard-bindings.md)、[036 發行](docs/spec/036-release-packages.md)是本輪契約；`VERSION` 固定同一版號。建置位於 `workplace/keyboard-release-build-v1`，兩平台鍵盤收據位於 `keyboard-native-v1`／`keyboard-wine-v1`。
- 唯一交付根為 `dist-all/v.0.1.0-20261020/`：`patch` 供公開、`full-local` 只留本機、`promo` 為本機原曲影片、`smoke` 保存解壓啟動與操作證據。根目錄 `SHA256SUMS.json` 記錄八個 ZIP；公開 manifest 只列四個引擎 ZIP。
- `smoke/linux-startup` 與 `windows-startup` 各驗公開／本機兩種包；`linux-play-record` 驗正常雙打 HD、預設快捷、失焦、練習與真實錄影，三張畫面另由原檔重組。`workplace/release-boss-single-v1` 重驗正常魔王單打，`release-spider-hd-v1` 重驗低伏切換與回退。
- README 更新故事出處與本次鍵盤、手把、對戰、練習、蜘蛛女 HD 截圖，來源存 `docs/screenshots/source.json`。原版 raw／音樂／原貌收據均不上傳。影片有原版 MIDI 軟體演奏，沒有宣稱原機 DAC／OPL 音色或遊戲串流已完成。

### 蜘蛛女低伏

- 接入提交 `d4e940ed03f3f456cf8c0f138a1fa2c30a76fd1d` 已推送 origin/main，遠端完整提交核對相同；收尾提交只補交接紀錄。
- [034](docs/spec/034-spider-low-guard.md)限定 CONFORMED。使用者最新回覆「ok 同意這版蜘蛛女」，採已展示的相近低伏。三組正常來源與原姓名沿用已驗 124 格證據；同一張外部稿只作水平鏡像及透明留白裁切，候選原 bytes 保持。
- 034 的保留基底位於 `workplace/hd-characters-spider-low-guard-v1`，1411 鍵／65 PNG／二十來源。清單 SHA-256：`078e8a896968688a23556d03f8335252b07a7add204f9b3b8db2341683f4fd0e`。原版資料與 1719 份執行器來源不改動。
- `native-spider-low-guard-v1` 及 `native-spider-low-guard-missing-v1` 各四項、五張，兩份 spider-comparison.json 驗來源、圖層、HUD、陰影、顯示起點、移動回退與切換；README 已收錄實際 HD 擷取。沒有將離線比較圖冒稱原生畫面。
- `spider-low-guard-build-v1` 保存四平台編譯、檔頭核對、完整可用測試／vet 與八檔原封移入 bin 的 promotion.json。033 舊版保存在 first-pass-hd-build-v1/bin。外部 fixture 僅採已完成的針對測試，不宣稱整批舊動畫重驗。
- 其餘十四張外部稿尚未登錄；其他 42 組一般來源、WIN、第二側、替代色盤及完整動畫另驗。此切片未驗 Wine、真機或實體手把。

### 練習模式

- 功能提交 `38088ee6b420f43caeea64c1b146d22ceb59d868` 已推送 `origin/main` 並由 `ls-remote` 核對；程式、規格與 README 圖片均已包含。收尾提交只補交接紀錄。
- [規格 032](docs/spec/032-training-mode.md)限定 CONFORMED。使用者確認補滿並鎖滿血；工具列、F9 與 `-training` 共用請求，在可操作回合邊界啟用。關閉不倒帶回血；曾介入的執行保留 modified。
- `training-evidence-review-v1.json` 綁定 IDA 與同狀態差異探針；`training-core-v3.json`、`training-checks-v3.log` 及 `training-checks-v3.json` 保存核心、七個拒絕邊界、全套程式測試及 vet。舊 HD 外部 fixture 未另供給；訓練 HUD 由原檔獨立重組。
- `training-native-single-v1` 七項、`training-native-v4` 及 `training-wine-v2` 各八項通過。README 的 [training-hd.png](docs/screenshots/training-hd.png)為 Linux 普通雙打入口、練習中暫停的 HD 擷取；原貌單打及所有原始 sidecar 留本機。
- 四份編譯及 38 份來源在 `training-build-v1`；原版 128 檔、dosgolem 1719 來源及生成 HD 素材不因本功能修改。完整勝負過場、魔王全部動作及實體手把另驗。

### 目前鬼丸勝利整合

- 接入提交 `3c899a8f70ef68f3624db8e5cc6c17637509ded8` 已推送 `origin/main` 並由 `ls-remote` 核對。README 的鬼丸 HD 實機截圖與全部圖片均有 Git 追蹤入口，不再嵌入只存在於 workplace 的圖片。
- [規格 031](docs/spec/031-onimaru-victory.md)限定 CONFORMED。2172×724 四格原 PNG、精確內建 imagegen 請求與 DRAFT 審查在 `onimaru-victory-art-v1` 及 `onimaru-victory-evidence-review.json`。候選保留舊 1093 鍵，現行 1165 鍵／61 PNG／十六來源，亦已同步至 `assets/hd/characters`。
- `onimaru-victory-core-v1` 的 12,272 成對邊界、29 個 WIN 取樣與五張原檔重組通過，原狀態與即時 RGB 相同。Linux／Wine 與缺件三案例各七張完整通過；各案例內恢復逐點一致，GPU 勝負字圖各 5,943 變動點、1,701 金色實心點，另目視。不稱跨平台同狀態或完整動畫。
- 完整 internal／cmd 測試及 go vet 通過，記錄為 `onimaru-victory-checks-v3.log`；測試只加 GOMEMLIMIT=1GiB，容器 1.5GiB 的事件沒有 OOM。v1 測資錯誤及 v2 signal:killed 保留，後者未保留終止原因，不宣稱已證實 OOM。
- 四份二進位與 37 份編譯輸入原封移入 bin，收據為 `onimaru-victory-build-v1/promotion.json`；舊鳳凰版保留於 `phoenix-victory-build-v1/bin`。HD 圖與清單的保存變更見 `onimaru-victory-asset-promotion.json`，舊 63 PNG 不變。正常來源與候選檢查的本機工具位於 workplace 的 onimaru-victory 前綴檔案。

### 鳳凰勝利整合基底

- [規格 030](docs/spec/030-phoenix-victory.md)限定 CONFORMED。三格原 PNG、精確內建請求、原檔及初始候選來源綁定於 `phoenix-victory-evidence-review.json`。1093 鍵／60 PNG 保留舊 1021 鍵；一般、特效及前四人的 WIN 不改。
- `phoenix-victory-core-v1` 的 5,952 個成對邊界、八個 WIN 取樣及四張原檔重組通過。Linux／Wine 與缺件三案例各七張通過，勝利切換及下一回合清除完整。各平台內字圖變動 6,881 點、金色實心 1,970 點，另目視，不稱跨平台同狀態。
- 四份已驗候選原封移入 bin，37 份精確編譯輸入吻合，記錄於 `phoenix-victory-build-v1/promotion.json`；舊子彈四份留於 `bullet-victory-build-v1/bin`。自有來源及完整歷史備份為 `workplace/github-phoenix-victory-integration-progress.bundle`，核對記錄為 `github-phoenix-victory-integration-progress-source.json`。備份當時尚未推送；目前遠端見「GitHub 儲存庫與工作目錄」。

### 子彈勝利整合基底

- [規格 028](docs/spec/028-bullet-victory.md)限定 CONFORMED。候選 1021 鍵／59 PNG 保留舊 949 鍵，新增 CCWIN 四組來源與 72 個 WIN 入口。DRAFT、正常診斷與圖集身分綁定於 `bullet-victory-evidence-review.json`。
- `bullet-victory-core-v1` 的 6,018 個成對邊界、11 個 WIN 取樣及五張保存畫格通過獨立重組。Linux／Wine 與缺件三案例各七張通過，勝利切換及下一回合清除完整。兩平台各案例內字圖變動 5,109 點、金色實心 1,552 點，另目視確認；不稱跨平台同狀態。
- 四份已驗候選原封移入 bin，37 份編譯輸入吻合，記錄於 `bullet-victory-build-v1/promotion.json`；舊印第安喬四份保留於 `joe-build-v1/bin`。自有來源及完整歷史備份為 `workplace/github-bullet-victory-integration-progress.bundle`，稽核記錄為 `github-bullet-victory-integration-progress-source.json`。備份當時尚未推送；目前遠端見「GitHub 儲存庫與工作目錄」。

### 印第安喬整合基底

- [規格 027](docs/spec/027-joe-hd.md)限定 CONFORMED。四張原 PNG 與精確內建 imagegen 請求在 `joe-art-v1`，72 槽／44 組來源、949 鍵及舊 877 鍵不變由 Go 嚴格讀取驗證。補證 DRAFT 與來源身分見 `joe-evidence-review-v2.json`。
- `hd-frame-joe-v2` 正常 10／4 的 124 格，兩人完整 bytes 與屋頂吻合。只有第一人出拳時 path 27 使用 5／6／7；第一份雙人拳階段的 11／12 是 path 10，不再當拳擊期望值。原 v1 與追加勘誤保留於 `joe-punch-source-correction.json`。
- `native-joe-v2`／`windows-joe-v2` 各七項、九張完整重組與切換，缺件九張整格原貌通過；每個案例內恢復 HD 逐點一致。真實 HUD 的 INDIAN JOE／96×11 與未知拒絕通過。四個候選及 37 份實際編譯輸入已核對並原封移入 bin，舊版留在 `boss-clown-build-v2/bin`。
- 自有來源及完整 Git 歷史備份為 `workplace/github-joe-integration-progress.bundle`，逐檔與來源核對記錄為 `github-joe-integration-progress-source.json`。原版、衍生美術、研究收據及二進位不入 Git；備份當時尚未推送，目前遠端見「GitHub 儲存庫與工作目錄」。

### 已保留的角色與勝利基底

- [規格 019](docs/spec/019-sarkov-victory.md)為 READY。只新增勝負姓名角色 1，原版核心未改。`sarkov-victory-core-v1` 的 9,290 個成對比較邊界、23 個 WIN 取樣及六個保存畫格通過獨立來源重組；取樣槽 0／2／3／4，槽 1 只有原檔與登錄證據。`sarkov-victory-checks-v1.log` 記錄完整程式套件測試及 go vet 通過。
- 候選 `hd-characters-sarkov-victory-v1` 保留舊 373 鍵與十九張 PNG，新增 BBWIN 的 72 入口與一張 PNG，共 445 鍵。五張姿態、原 PNG 與內建 imagegen 精確提示詞在 `sarkov-victory-art-v1`。勝利文字實際位置為 SARORKOV (96,54,88,11)、WIN (193,54,31,11)，不改原字圖矩形。
- 三個首勝工作均已結束且容器已移除。Linux 與舊素材各七張通過完整重組；Wine 在 2400.01 秒結束，六張具名擷取通過 `animation-comparison-partial.json`，字圖各 6,890 個變動像素／1,981 個金色點。下一回合未觀察到，原失敗檔不改成成功收據；不再輪詢 71285／23441／8314。
- [規格 020](docs/spec/020-bullet-hd.md)限定 CONFORMED。`native-bullet-v1`／`windows-bullet-v1` 各七項、九張完整重組，`native-bullet-missing-v1` 九張整格原貌通過。兩平台各自切回 HD 逐點一致，設定與來源相同；不稱跨平台同狀態。Go 全套程式測試與 go vet、真實 HUD 的 BULLET／62×11 正向與未知角色拒絕測試均通過。
- 子彈在隔離 `feature/bullet-hd` 接入，只補一般戰鬥姓名，不啟用未驗快捷。舊基底不變，517 鍵／25 PNG 群組與四個已驗編譯產物已移入 bin，紀錄為 `bullet-build-v1/promotion.json`。薩爾可夫勝利的 35 份輸入及四個基底二進位另存 `native-sarkov-victory-v1/build-baseline`；019 的歷史收據不當作新二進位全流程驗收。
- 效能樣本 v1 含正常操作中 F12 的 PNG 壓縮與 GPU 讀回，不用來改遊戲。v2 正常 HD 後的 20.003 秒區間未截圖或送新輸入，推進 875 萬步／14 格；15 秒 CPU 樣本中 commandQueue.flush 至 purego.SyscallN 累計約 51.2%，Game.Draw 約 3.37%。v3 僅指定 DirectX，20.001 秒推進 1000 萬步／16 格；CPU 取樣共 9.52 秒，cgocall 5.17 秒，包含 GLFW 事件／游標呼叫。已核對固定 Ebitengine v2.9.9 的環境選項及 Windows 自動選取契約。兩個單次區間不能證明換後端解決速度，也不足以判定驅動原因；沒有修改遊戲、文字、步速或正式後端。輸入雜湊與限制見 `desktop-performance-v3/analysis.json`，兩容器均已移除，診斷不算正式平台驗收。
- 鳳凰[規格 021](docs/spec/021-phoenix-hd.md)限定 CONFORMED。六張採用 PNG、61 組姿態及九份內建 imagegen 請求存 `phoenix-art-v1`；初版 02／04 缺透明分隔，保留拒用紀錄並用 imagegen 修正留白，沒有改 PNG bytes 或放寬登錄器。589 鍵／31 PNG 群組保留原 517 鍵基底；`phoenix-candidate-checks-v1.log` 驗 72 槽、61 組來源與 124 個正常 consumer，`phoenix-integration-checks-v1.log` 完整程式及 vet 通過。真實 HUD 的 PHO HUANG／93×11 與未知拒絕另由 `phoenix-hud-checks-v1.log` 通過；來源審查在 `phoenix-evidence-review.json`。
- 鳳凰在隔離 feature/phoenix-hd 以 8f70fc5 完成，bb5adef 合入進度分支。`native-phoenix-v2`／`windows-phoenix-v1` 各七項、九張通過獨立來源重組與切換，`native-phoenix-missing-v2` 九張整格原貌；Linux／Wine 姓名各 9,207 點變動，另目視確認字形及人物。兩個 Linux v1 因映像缺 xdotool 在零步結束，僅留環境失敗；v2 使用已確認工具及函式庫的既有三平台映像。三個正常工作及容器均已結束，不再輪詢舊 handle。
- 四個鳳凰編譯產物及原編譯收據已原封移入 bin，35 份輸入吻合，記錄為 `phoenix-build-v1/promotion.json`。舊子彈四份在 `bullet-build-v1/bin`，來源身分由 `phoenix-pre-integration-baseline.json` 綁定。來源與完整 Git 歷史另存 `workplace/github-phoenix-integration-progress.bundle`，逐檔身分見 `workplace/github-phoenix-integration-progress-source.json`；原版、衍生美術及二進位不入 Git。
- 鬼丸[規格 022](docs/spec/022-onimaru-hd.md)限定 CONFORMED。六張採用 PNG 與八份內建 imagegen 請求保留於 `onimaru-art-v1`，最後六格的初稿及修正版 Alpha 最大值 254，被原門檻拒絕；獨立重生的 v3 通過，未改 PNG bytes。661 鍵／37 PNG 保留原 589 鍵與所有舊 PNG，`onimaru-candidate-checks-v1.log` 驗 72 槽、66 組來源與 124 個正常 consumer 通過。DRAFT 原文與來源身分見 `onimaru-evidence-review.json`。
- 原 NAME 槽 5 為 ONIMALU／72×11。第六字母遮罩等於 BULLET 的 L，與 SARORKOV 的 R 不同，證據在 `onimaru-source-v1/name-glyph-review.json`；設定 ID onimaru 不變。隔離 feature/onimaru-hd 的 c2f95b6 只補姓名與普通操作工具，b4f7e79 合入進度分支，未改核心、設定或快捷。完整程式測試／vet 及真實 HUD 定向測試均通過。
- `native-onimaru-v1`／`windows-onimaru-v1` 各七項、九張擷取通過獨立重組與切換，`native-onimaru-missing-v1` 九張整格原貌。各自恢復 HD 逐點一致，鬼丸輸出各 17,316 點、姓名 7,128 點變動，造型及字形另目視核對；不稱跨平台同狀態。三個工作及容器均已結束，不再輪詢舊 handle。
- 四個已驗鬼丸編譯產物及原編譯收據原封移入 bin，35 份輸入吻合，記錄為 `onimaru-build-v1/promotion.json`。舊鳳凰四份保留在 `phoenix-build-v1/bin`，由 `onimaru-pre-integration-baseline.json` 綁定。來源及完整 Git 歷史另存 `workplace/github-onimaru-integration-progress.bundle`，逐檔身分見 `workplace/github-onimaru-integration-progress-source.json`；完整 HD 與遠端上傳仍未完成。
- 鬼丸的 `hd-frame-onimaru-v2` 正常 5／4 共 124 格來源通過。v1 七次 Right 的實際對手為 1，逐步圖在 `onimaru-selection-diagnostic-v1`，不能只由非同步畫面推定每次按鍵消費。私有探針以一個普通 Left 選法蘭克，兩人完整 bytes 與屋頂均吻合；來源雜湊由收據綁定，沒有注入狀態。原生驗證工具沿用同一已驗 Left 路徑。
- 嵐[規格 023](docs/spec/023-lan-hd.md)限定 CONFORMED。`lan-source-v1` 59 組／72 入口、`hd-frame-lan-v1` 正常 6／4 的 124 格來源通過。六張採用 PNG 與七份內建 imagegen 精確請求保留於 `lan-art-v1`；八格初稿缺完整透明分隔而拒絕，重排 v2 通過同一門檻，未改原 PNG bytes。DRAFT、正常來源、候選及初始測試身分保存在 `lan-evidence-review.json`。
- 現行 733 鍵／43 PNG 保留原 661 鍵與所有舊 PNG。只新增 LAN 姓名白名單與普通操作工具，設定、快捷、核心及步速不變。完整 internal／cmd 測試及 go vet、真實 HUD 的 LAN／31×11 與未知角色拒絕通過。`native-lan-v1`／`windows-lan-v1` 各七項、九張完整重組，`native-lan-missing-v1` 九張整格原貌；每個案例切回 HD 逐點一致，嵐輸出各變動 24,372 點、姓名各 3,069 點。另目視確認字形及造型，不稱跨平台同狀態。
- 四個已驗嵐編譯產物與原編譯收據原封移入 bin，35 份輸入吻合，記錄為 `lan-build-v1/promotion.json`。舊鬼丸四份保留在 `onimaru-build-v1/bin`，由 `lan-pre-integration-baseline.json` 綁定。自有來源及完整歷史本機備份為 `workplace/github-lan-integration-progress.bundle`，身分見 `workplace/github-lan-integration-progress-source.json`；原版、衍生美術與二進位不入 Git。
- 下一角色金太極的 `kim-source-v1` 有 57 組不同來源、72 入口，固定 SFMAN08.DAT SHA-256 `5579dee3e846d65905db84d769fae4378051e1a5cec74bed509885754cef165c`。`hd-frame-kim-v1` 普通選角 7／4 共 124 格，兩人完整 bytes 與屋頂吻合；私有探針使用第二人普通 Left 三次，身分由 `kim-source-review.json` 綁定。尚無 HD 稿，不外推原生或完整動畫。
- 來源審查見 [薩爾可夫勝利](workplace/sarkov-victory-evidence-review.json)與[子彈](workplace/bullet-evidence-review.json)。子彈階段備份為 `workplace/github-bullet-integration-progress.bundle`，身分見 `workplace/github-bullet-integration-progress-source.json`。完整 HD、Wine 勝利生命週期與正式交付未完成；目前遠端見「GitHub 儲存庫與工作目錄」。

### 薩爾可夫一般姿態基底

- [規格 018](docs/spec/018-sarkov-hd.md)限定 CONFORMED。`native-sarkov-v2`／`windows-sarkov-v2` 各七項、九張擷取通過，正常選角為 1／4，普通行走、蹲、跳、拳擊及暫停切換完整。人物、屋頂、姓名、陰影同格 HD，沒有用快捷或狀態注入。
- 各目錄 `sarkov-comparison.json` 獨立重組全部九張原版來源。暫停三張的核心、來源與設定相同，恢復 HD 的遊戲區逐點一致。Linux 範例的薩爾可夫輸出變動 28,859 點、法蘭克 22,239 點；姓名矩形有 8,712 點變動。姓名另由真實 HUD 的 Go 測試及目視確認 SARORKOV，不以變動數字單獨證明字形。
- `native-sarkov-missing-v2` 使用舊 v8，九張均整張原貌，操作仍正常推進。三個 v1 目錄保留驗證腳本在落地前按拳的診斷與中止紀錄，不當通過；v2 只修輸入順序。
- `sarkov-integration-checks-v2.log` 的完整程式套件測試及 go vet 通過。四個二進位的 35 份精確編譯輸入均吻合，目前檔案在 `bin/`，原始候選編譯收據與移入紀錄在 `sarkov-build-v1/`。舊 be9a6d3 的四個二進位及來源保存在 `native-frank-victory-v1/build-baseline`。
- 本切片不證明薩爾可夫 WIN、替代色盤、快捷、所有動作、其他角色／場景或實體平台與手把完成。原始包及 dosgolem 來源保持不變；完整 HD 目標仍進行中。
- 整合核對見[收尾來源核對](workplace/sarkov-integration-audit.json)。自有來源與完整歷史保存在[Git 備份](workplace/github-sarkov-integration.bundle)，逐檔身分見[來源紀錄](workplace/github-sarkov-integration-source.json)；原版、衍生美術與二進位不入 Git。目前遠端見「GitHub 儲存庫與工作目錄」。

### 勝負切片基底

- 第二人新增證據：`victory-animation-frank-v1` 的 5,534 個成對邊界與 8 個 WIN 姿態取樣通過；`victory-animation-jaan-v1` 的 5,293 個邊界與 13 個取樣通過。五種姿態來源均由原檔重組，尚未稱原生逐格連續動畫已驗。
- `native-frank-victory-v1` 七張擷取已通過，正常時間結束後原版生命 [76,124]、winner word 8004h；抱胸、FRANK WIN、右側勝場及下一回合 [0,1] 正確。兩張 GPU 勝負字圖各有 5,130 個變動像素、1,444 個金色實心像素，原貌／HD／恢復來源相同且切回逐點一致。
- Wine 首次第二人案例在畫格觀測期限結束，原版當時仍持續推進；`windows-frank-victory-v1` 保留失敗。`windows-frank-victory-v2/failure.json` 證實在 1800 秒上限結束，最後約 11.14 億步、1527 格、計時剩 4、生命 76／124，未到勝利。容器已不存在，不再列為執行中或要求輪詢 session 95060；這是驗證期限不足，不能當成產品失敗或通過。完整兩側稽核仍未達成，後續先研究驗證效能，不盲目重跑整場。
- [兩側勝利稽核工具](tools/audit_victory_animation.py)要求兩側核心與第二人 Linux／Wine 全部收據，缺案例即拒絕，目前沒有完整通過報告。該批收據的 35 份編譯輸入及四個二進位已另存 `native-frank-victory-v1/build-baseline`，來源為 be9a6d3，與上方目前整合版分開。
- 勝利動畫研究基底備份為 `workplace/github-victory-animation-progress.bundle`，逐檔身分見 `workplace/github-victory-animation-progress-source.json`。它保存薩爾可夫接入之前的來源；現行進度以上方切片為準。

- [規格 016](docs/spec/016-hd-victory-messages.md)處理最後完整拷貝後的 NAME 直接顯示寫入。原貌也保存完整 WIN，HD 不修改原版勝負、等待或回合規則。HUD 重建的兩份暫存字圖保留在最後光柵層，不修改原背景。
- [規格 017](docs/spec/017-victory-pose-banks.md)以實際 72-entry RAM 表辨識一般／WIN 圖像來源。斬首勝仍保留原槽 3，讀取真正 46×89 的 WIN 圖，而非一般同槽姿勢。未知表拒絕整格 HD。
- `victory-core-compat-v2` 的 1,479 個正常觀測開／關邊界，原版狀態及即時 RGB 相同。首勝與下一回合兩個快照的背景、人物、HUD、陰影、WIN 文字及可見尾端由原檔獨立重組；下一回合快照清除，勝場顯示為 [1,0]。
- `native-victory-v1`／`windows-victory-v1` 均從正常對戰取得首勝，各七張具名擷取。原貌／HD／切回的來源與核心相同；GPU 字圖只寫入原來源矩形，恢復 HD 逐點一致。獨立核對結果保存為各目錄的 `victory-comparison.json`。Wine 不是 Windows 真機驗收。
- 新版 3 群組共 301 個姿態鍵、四份原來源、十五張圖集。舊 157 個鍵及十三張 PNG 不變，七張勝利姿態登錄成 144 個入口；版本 1／2 仍可讀。全套 Go 測試與 go vet 已通過，記錄為 `victory-checks-v2.log`。`native-victory-legacy-v1` 的七張擷取證實舊版 2 缺 WIN 姿態時整張原貌，下一回合可恢復 HD。
- [首勝畫面](workplace/native-victory-v1/victory-hd.png)已目視確認。正常兩側原版文字證據共有兩個不同勝利、四筆重播記錄；不是四個獨立樣本。第二人 HD 已驗 Linux，Wine、完整勝利動畫、平手及單打特殊分支仍未完成動態驗收。
- [勝負稽核工具](tools/audit_native_victory.py)輸出 `workplace/native-victory-audit.json`，核對 128 原檔、1719 份執行器來源、四份實際編譯、301 個姿態鍵及上述核心／視窗證據。自有來源完整備份為 `workplace/github-native-victory.bundle`，提交與逐檔身分見 `workplace/github-native-victory-source.json`；原版、HD 美術、研究資料與二進位不入 Git。

### 薩爾可夫候選與下一步

- [規格 018](docs/spec/018-sarkov-hd.md) READY。`hd-frame-sarkov-v2` 正常選角為角色 1／4；124 個畫格、11 個薩爾可夫槽的實際指標與完整圖像 bytes 吻合 SFMAN02，背景 RAM 全部等於屋頂。v1 的角色 1／5 保留研究身分，不作對法蘭克證據。
- `sarkov-source-v1` 保存 72 個一般入口、45 組不同來源；`sarkov-art-v1` 保存四張採用 PNG、45 張 HD 姿態、全部提示詞及未採用的留白不足稿。內建 image_gen 生成，原 PNG bytes 不修改。[採用稿提示詞](workplace/sarkov-art-v1/prompts.json)可回查。
- `hd-characters-sarkov-candidate-v1` 共 373 個姿態鍵、五份原檔、十九張 PNG。舊 301 鍵及十五張 PNG 不變，新 72 槽由現有 Go 讀取器及 124 個正常 consumer 核對；正式原生仍使用 v8，不能把候選群組稱為角色已完成。
- 姓名原字圖為八字母 SARORKOV、88×11；先前轉錄漏記第二個 R，已由逐列原始遮罩重新核對。設定識別字 sarkov、中文名與設定格式不改。下一步接入一般人物與原字圖姓名，再驗正常原生操作、缺件回退與三平台；WIN 圖像、快捷與完整動畫另驗。

### 顯示修正基底

以下為 5c1bf7c 的已驗顯示版本。現行勝負版沿用其顯示契約，舊收據與二進位分開保存。

- [規格 015](docs/spec/015-native-scanout.md) 對實測顯示配置限定 CONFORMED。`display-core-compat-v1` 的 1,508 個開／關邊界狀態、舊原貌、即時 RGB 及原圖層相同；66 個完整開場快照由原資料與真實 VRAM 尾端獨立重組。
- `native-display-opening-v2`／`windows-display-opening-v1` 各七項、十張擷取與六張 GPU 字圖核對通過。開場完整顯示原第 12 至 203 列，頂端暫存資料不再露出，底四列保留；原貌／HD／切回的來源及畫面逐點一致。
- `native-display-battle-v2` 十七項、十五張擷取及十二張陰影合成通過，含兩人攻擊、移動、跳躍／踢擊、特效扣血、設定重啟與失焦。正常跳躍及踢擊另見第 11、7 列起點，按每格 CRTC 核對。
- `native-display-legacy-v2` 十三項、十一張擷取驗舊版素材及缺件整張原貌。實體手把及其他角色快捷仍未驗。
- `display-checks-v1.log` 保存全套 Go 測試及 go vet；`display-runtime-installed-tests.log` 保存安裝後 API、17 個拒絕條件、保存還原與只讀複本測試。四個 Linux／Windows／macOS Intel／Apple Silicon 二進位已重建，`desktop-build.json` 與 `bin/*.build.json` 綁定實際來源及輸出。
- 稽核入口為 [tools/audit_native_scanout.py](tools/audit_native_scanout.py)，結果 `workplace/native-display-audit.json` 綁定 128 原檔、1719 份來源、四份實際編譯與 46 張具名映射擷取。前版 9623266 與 30 份編譯輸入保存在 `native-rounds-v1/build-baseline`。舊稽核保留當版身分。
- [目前 HD 開場](workplace/native-display-opening-v2/round-hd.png)已目視確認。自有來源備份為 `workplace/github-native-display.bundle`，逐檔身分見 `workplace/github-native-display-source.json`。原版、衍生美術、收據與二進位不入 Git；目前遠端見「GitHub 儲存庫與工作目錄」。
- 完整 HD、後續回合／勝負訊息、其他角色與場景、完整動作、其他模式、實體平台與雙手把、音訊、速度及正式封包仍未完成。正式倍率與預設模式仍未定案。

### 顯示候選基底

以下保留接入前的候選與 9623266 身分，現行以規格 015 收據為準。

- [規格 014](docs/spec/014-mode13-scanout.md) 對候選 API 限定 READY，玩家主入口未修正。原版埠設定與 VGA 公開契約確認起點 3,840 bytes、列距 320、可見高度 192，最後一點為相對 A0000 的 65,279。`display-ports-v1` 保存 67 格與全部埠，`reference.json` 為獨立硬體規格近似；[原版重組預覽](workplace/display-ports-v1/display-010.scanout.png) 不當作原生 HD 截圖。
- `display-runtime-study-v1` 在研究目錄複製正式 1715 檔，原檔逐字不變，另加四份機器／公開 API 與測試，共 1719 檔。正式來源與 `go.work` 未動；候選的 workspace 與完整檔案身分在該研究目錄。
- 候選測試及 go vet 通過，包含完整尾列、不同起點與列距、兩種保存還原、複本不共用，以及 17 種未知映射拒絕。`linear-scanout-api-v2` 由正常選單重走 67 格，逐點等於獨立顯示重組，舊 API 與呼叫前後原版狀態不變。67 格最後四列亦等於原始背景，後續仍須逐格檢查。
- 稽核入口 `tools/audit_linear_scanout.py`／`workplace/linear-scanout-audit.json` 明示原生未接線。原生下一步須將原貌、HD 全部圖層與四列尾端一起映射，不能只裁掉頂端。現行 9623266 四個二進位與 30 份編譯輸入已保存於 `native-rounds-v1/build-baseline`，既有 GUI 收據仍屬目前未修正的顯示版本。
- 候選工具與文件的自有來源備份為 `workplace/github-display-candidate.bundle`，提交與逐檔身分記於 `workplace/github-display-candidate-source.json`。候選來源副本、VRAM、原版預覽及現行二進位均留本機，不加入 Git 或遠端。

### 顯示修正前的原生開場基底

以下為修正前的 9623266 來源及視窗收據；目前程式已依規格 015 套用顯示映射。

- [規格 013](docs/spec/013-hd-round-messages.md) 限定第一回合。IDA 9.4 定位原訊息、數字、橫向窗口與部分背景；`round-draw-v3` 的 66 次訊息、66 次部分背景與 66 次完整常式返回，全部由原檔獨立重組。階段 1 最末格的頂列 FIGHT 暫存拷貝另驗，沒有把 helper 結束當整個常式完成。
- `round-core-compat-v1` 的 1,508 個開／關觀測邊界，狀態、原貌與實時 RGB 相同；保存全部 66 格分層快照，四階段與十二種窗口齊全。原檔、HUD、陰影與開場訊息可獨立重組；正式對戰後訊息與保留列 metadata 清空。其他回合索引只有靜態來源組合，沒有正常動態驗收。
- `native-rounds-v1`／`windows-rounds-v1` 各七項、十張具名擷取；部分 ROUND 窗口、完整 ROUND、FIGHT 與正式對戰清除均通過。每側六張 GPU 字圖擷取核對窗口外完全不變，三組暫停切換的來源與恢復畫面逐點相同。Wine 不代替 Windows 真機。
- 目前 Linux 一般對戰為 `native-round-battle-v1` 十七項、十五張具名擷取，另核對十二張陰影合成；舊版 1 與缺件整張原貌由 `native-round-legacy-v1` 另驗。全套測試與 go vet 使用 `round-checks-v3`，沒有跳過；最初跨平台 image 預設關閉 cgo 的編譯失敗屬環境，改用既有 Linux image 與明示 cgo 後乾淨重跑。
- 四份實際編譯來源及二進位見 `bin/*.build.json`／`desktop-build.json`，目前來源稽核入口為 `tools/audit_native_rounds.py`。陰影基底的四個二進位、26 個精確編譯輸入及舊稽核保存在 `native-shadows-v1/build-baseline`，綁定 `d04670d`；舊收據保留版本身分。
- 開場背景不覆寫頂端十二列；目前原貌與 HD 都沿 oracle 線性 A0000 契約保留此內容，因此開場頂部仍可見資料列。這是實際可見的 oracle 限制，尚未處理，不能以本切片宣稱完整 HD。
- 自有來源保存於 `workplace/github-native-rounds.bundle`，提交及逐檔雜湊見 `workplace/github-native-rounds-source.json`。原版、衍生美術、研究收據與二進位繼續排除；目前工作樹與遠端見「GitHub 儲存庫與工作目錄」。

### 陰影基底

以下陰影版收據保留 `d04670d` 的版本身分，目前版驗收以開場切片為準。

- [規格 012](docs/spec/012-hd-shadows.md) 經來源審查升 READY 後接入，驗證與稽核後限定 CONFORMED。772 次原版繪製與 19 個獨立重組樣本吻合，保留 5,002 次同值寫入。負 X 裁切及整圖跳過只有靜態邊界測試，不冒充正常樣本。
- `shadow-core-compat-v1` 的 456 個邊界在開／關新觀測時原貌、色盤、角色、狀態及步數相同，取得 448 個完整陰影快照，保存 24 個可重組的雙人原版畫格。`shadow-checks-v1` 全套測試及 go vet 通過，沒有跳過。
- `native-shadows-v1`／`windows-shadows-v1` 各十七項通過，各十五張具名擷取完整重組；各十二張高解析陰影擷取另核對原生 alpha 與 GPU 黑色合成。RGBA8 合成量化區間與切回 HD 逐點一致分開驗，沒有放寬切換比較。
- `native-shadow-overlap-v1` 普通走近取得重疊，七張具名擷取、五張陰影合成核對通過，其中三張確有透明度重疊。`native-shadow-legacy-v1` 十三項及十一張具名擷取驗舊版 1 與缺件整張原貌，沒有混入新版柔邊陰影。
- `shadow-match-core-v1` 以普通輸入走完兩次擊倒及第二回合，當時陰影快照完整；結果報紙階段快照清空。此為目前核心的生命週期證據，原生返回標題仍保留下一節基準的版本身分。
- 四個目前二進位與編譯來源由 `desktop-build.json` 及 `bin/*.build.json` 記錄。勝場版的四個二進位、精確來源、舊稽核已保存於 `native-win-markers-v1/build-baseline`，不把舊收據當目前版。最新稽核入口為 `tools/audit_native_shadows.py`，輸出 `native-shadows-audit.json`。
- 自有來源保存於 `workplace/github-native-shadows.bundle`，備份身分及逐檔雜湊見 `workplace/github-native-shadows-source.json`。原版、衍生美術與二進位不納入提交；目前工作樹與遠端見「GitHub 儲存庫與工作目錄」。

### 勝場與完整比賽基底

以下保留勝場版及完整比賽基準的來源與限制，最新陰影版以本節前方的現況為準。

- [規格 011](docs/spec/011-hd-win-markers.md) 限定 READY。獨立來源核對 33 個 HUD fixture、93 點非零拇指圖像及兩側各兩格靜態位置。原生向量重繪按鎖存的 DisplayWins 顯示，保留完整原版圖層；尚未顯示的勝場不移除原貌像素。右側及第二圖示未作正常 GUI 勝場驗收。
- `native-win-markers-v1` 使用目前 Linux 勝場版，普通移動與拳擊取得第一勝，七張擷取逐點重組原版六層。三張暫停切換的核心、色號、色盤、完整快照及即時 RGB 相同，恢復 HD 的遊戲區逐點一致；勝場區確有 HD 替換。全套測試與 go vet 見 `win-markers-checks-v2`，33 個 HUD／19 個特效 fixture 沒有跳過；新增未獲勝區域的拒絕檢查見 `win-marker-coverage-v1`。
- `native-match-v2` 使用另存的擷取診斷基準，普通選單、移動與拳擊走完兩次擊倒、結果報紙及返回標題，八張擷取通過。對戰六張完整原版分層重組一致；結果／標題整個 960×600 區域等於即時原貌，對戰快照清空。其四個二進位及精確編譯輸入保存在 `native-match-v2/build-baseline`，與目前勝場版分開。兩版 gameplay core 來源相同，僅三份前端／HD 呈現檔改變。
- 原生初次 `native-match-v1` 的 900 秒期限不足，失敗與四張部分擷取保留。1800 秒重跑已通過；部分檢查須指定 `--partial`，另寫 comparison-partial.json，不能代替完整比賽收據。直接 Docker 指令目前可用，先前複合主機指令的 socket 拒絕不再列為整個 Docker 工具鏈受阻。
- 陰影已由原檔及 IDA 9.4 追到載入、兩人位置、固定第 178 列與透明繪製端，證據在 `ida-shadow-v1/v2.json`、`sf-shadow-v1/v2.i64` 及 RESEARCH-LOG。尚未作 dosgolem 逐寫對拍或 HD 替換，不宣稱陰影完成。
- 此切片四份編譯來源、原始資料、首勝與歷史完整比賽的核對入口為 `tools/audit_native_wins.py`，輸出 `workplace/native-win-markers-audit.json`。自有來源保存於 `workplace/github-native-wins.bundle`，逐檔來源與備份身分見 `workplace/github-native-wins-source.json`。原版、衍生美術與二進位排除；目前工作樹與遠端見「GitHub 儲存庫與工作目錄」。

### 介面切片基底

下列收據保存勝場擴充之前的版本；四個基底二進位及來源身分另存於 `native-hud-frank-v2`。不能把舊稽核對四份二進位的結果外推到目前勝場版。

- [規格 010](docs/spec/010-hd-battle-hud.md) 限定生命、計時、名字與玩家標記。`hud-draw-v3` 正常雙打取得 1176 次逐點吻合的介面繪製，普通拳擊至擊倒、第二回合；`hud-reference-v5.json` 的最新 33 個 fixture 由原檔及鎖存欄位獨立重組，`hud-evidence-review.json` 通過。
- `native-hud-frank-v2`、`windows-hud-v1`、`windows-hud-frank-v1` 各十六項正常 GUI 通過，各十六張擷取完整重組及切換核對。法蘭克兩案例包含實際扣血；三個暫停案例的來源狀態與恢復後 HD 畫面相同。Linux 取樣的 27,279 個原 HUD 輸出像素已替換。
- `native-hud-legacy-v1` 十三項通過，舊版 1 群組保持原貌介面；缺件時整個 960×600 遊戲區逐點等於原版。
- `hud-core-compat-v1` 比較開／關特效與 HUD 觀測的 456 個邊界，原貌、色盤、角色、狀態與步數相同，取得 448 個完整 HUD 快照。`hud-checks-v2.log` 的全套測試及 go vet 通過，實際載入 33 個 HUD 與 19 個特效 fixture，沒有跳過。
- `desktop-build.json` 及四份 `bin/*.build.json` 核對目前介面版編譯來源、雜湊及 ELF／PE／兩種 Mach-O。`native-hud-audit.json` 核對原始 128 檔、1715 份來源、157 個素材鍵、三個十六項 GUI 與十三項舊素材回退；不代表完整 HD 或實體平台驗收。
- 早期特效二進位與精確編譯輸入保存在 `native-effects-v4`；首版介面 prototype 保存在 `native-hud-frank-v1`。前者供 GPU 取樣修正回查，後者保留玩家標記殘留與擷取側檔遺漏的歷史，不能當作目前介面驗收。

### 特效基底與來源研究

- [規格 009](docs/spec/009-hd-effects.md) 限定 READY。`effect-draw-v1`／`v2` 共 1015 次 blit、483 個完整畫格吻合；`effect-evidence-review.json` 另獨立重組 19 個保存畫格。
- `hd-characters-study-v7` 為版本 2 素材，13 張透明圖集對應 144 個正常來源槽與 13 個第二色盤特效鍵。新圖與提示詞保存在 `hd-effect-art-v1`／`v2`，原版及衍生素材不入 Git。
- `native-effects-v3/receipt.json` 十五項與 `native-frank-effects-v1/receipt.json` 十四項通過。兩次各由正常標題進入雙打，分開驗斬 R1 與法蘭克手動方向／拳特效，不代表法蘭克快捷已開放。
- 兩份 `comparison.json` 分別核對 16／15 張完整分層擷取；特效暫停切換的來源狀態一致，HD 切回逐點相同。斬 1035、法蘭克 5643 個原特效輸出像素已由 HD 替換。
- `effects-tests.log` 驗 19 個真實特效 fixture、第二色盤隔離、幾何拒絕、正常素材及設定；`effects-compatibility-tests.log` 驗舊版素材。`effect-core-compat-v1/receipt.json` 比較觀測開／關共 456 個邊界，原貌、狀態、色盤與步數相同。
- `windows-effects-v1`、`windows-frank-effects-v1` 保留初次等待逾時；單獨重跑後，v2 的畫面比對發現取樣末位差異。改用獨立 GPU 紋理後，`windows-effects-v3`／`windows-frank-effects-v3` 的原貌／HD 切換逐點相同。現行 GUI 已由上方介面版收據取代。
- 前版角色收據及原二進位另保留於 `native-actors-v6`。下列六層角色版、缺件回退與 native-character-audit 均屬前版證據，不能當成目前特效版的完整稽核。

### GitHub 儲存庫與工作目錄

2026-10-20 使用者已建立 [wicanr2/superfighter-remastered](https://github.com/wicanr2/superfighter-remastered)。`git ls-remote origin` 核對遠端 HEAD 與 main 均為 `69f91cd5513625b5942701b7ed7afc35c461cc16`，包含鳳凰首勝及建立儲存庫嘗試的文件提交。先前「遠端未建立」已是歷史狀態，失敗過程保留於 [WORKLOG.md](WORKLOG.md)。GitHub API 仍無法連線，沒有另外取得可見性欄位；授權繼續限私人設定及自有來源與文件。

完整 Git 儲存庫已從 `/tmp/kdzz-superfighter-publish` 移至 `/home/anr2/cht/快打至尊/superfighter-remastered`，不再維護同步副本。父目錄的 `.git` 受環境保護，因此在其下保存可正常操作的完整工作樹。本機 main 已快進至已核對的遠端提交並追蹤 origin/main；舊進度分支及歷史均保留，沒有重寫提交。

搬移文件提交 `c809fbe` 已推送遠端 main 並重新核對。新位置通過 128 原檔、1719 份執行器來源、四份二進位及 37 份精確編譯輸入檢查；六個 Go 套件離線解析、507 個本機 Markdown 引用及三個相容連結通過。沒有遊戲程式變更。

原版包、workplace 及 go.work 已移入本工作樹，父目錄同名符號連結維持舊路徑。這些檔案繼續被 Git 排除。後續程式、文件編輯與 Docker 的 /project 掛載都使用新工作樹，父目錄其他來源只留搬移前快照。

Git 收錄自有程式、規格、歷史整理、RRSAL-1.0、OFL 字型、不含原版畫面的手把設定截圖，以及使用者追加授權的 `assets/hd/` 生成素材與清單。原版檔案、原版色號／色盤、私有 dosgolem 來源、研究收據及二進位不入 Git，未建立 Release 或正式封包。

現行完整歷史備份為 `workplace/github-phoenix-victory-integration-progress.bundle`，核對記錄為 `github-phoenix-victory-integration-progress-source.json`。其 remote_created／pushed 欄位描述備份當時狀態，保留原檔，不改為本次遠端收據。更早的 github-initial、github-native-victory 等 bundle 亦只描述各自切片。

### 穩定文件與早期切片

下列 native-actors、native-character-audit、hd-audit 及瀏覽器收據保留當版結果。不能將其「當時通過」外推為目前勝場版驗收；目前四個二進位的入口以「最新原生勝場與正常流程」為準。

- [RESEARCH-LOG.md](RESEARCH-LOG.md)：啟動鏈、來源差異、輸入候選與重生方式。
- [VERIFICATION-MATRIX.md](VERIFICATION-MATRIX.md)：已驗範圍與未驗項。
- [規格 001](docs/spec/001-queued-entry-interrupts.md)：監督佇列入口修正，限定範圍 CONFORMED。
- [手把草案](docs/spec/002-gamepad-design.md)、[HD 草案](docs/spec/003-hd-design.md)：說明書導出的設計，均為 DRAFT。
- [原生桌面入口](README.md)：`bash tools/build_desktop.sh` 產生三平台中間二進位，玩家以 `-data` 指定原版資料。此共用主機的建置／GUI 驗證均在 Docker。
- [桌面規格 005](docs/spec/005-native-desktop.md)：限定 READY，明定原生視窗、設定、標準手把與三平台界線。
- `workplace/native-actors-v6/receipt.json`、`windows-actors-v6/receipt.json`：目前 Linux 與 Windows PE 各十四項正常入口、屋頂六層 HD、行走、雙跳、新 slot 25 空中踢擊、slot 56 退步、兩人獨立放開、R1、暫停、設定、保存重啟及失焦通過；README 截圖出自 Linux 此輪。Wine 不能代替 Windows 真機。
- 兩目錄的 `comparison.json`：各十三張原生六層擷取逐點重組回原版；各平台內暫停三張原始色號、色盤與定位相同。Linux 範例的 47,978 個原角色輸出像素已替換、489,092 個背景像素改變、35,451 個最後原貌層像素保留。HD 切回遊戲區逐點相同，不宣稱兩平台即時操作是跨平台同狀態。
- `workplace/native-actors-missing-v2/receipt.json` 與 `comparison.json`：目前 Linux 使用舊版缺件素材，十三項正常流程通過；缺件時整個 960×600 遊戲區與當格原貌逐點相同。`native-actors-fallback-v1` 另保存六層版正常道場九項回退。
- `workplace/windows-shift-v1/receipt.json`：只讀 Win32 探針確認左右 Shift 可獨立取得。限定原因與修復契約見規格 005；修復後 Windows 正常雙打已驗獨立放開。
- `workplace/desktop-build.json`：四個角色版二進位 SHA-256、ELF／PE／Mach-O 檔頭、固定依賴與字型來源；每個 `workplace/bin/*.build.json` 保存實際編譯前後一致的來源及輸出雜湊。
- `workplace/native-character-checks.log`：目前角色版的 `go test -count=1 -p 1 ./...`、`go vet -p 1 ./...` 通過，載入真實原版分層與 144 槽素材。`native-actors-v1/source` 已用獨立 module 隔離，避免其部分存檔誤當正式套件。
- `workplace/native-character-audit.json`：目前四個實際編譯收據、十四／十四／十三項 GUI、原始 128 檔、1715 份 dosgolem 及 144 槽群組核對；不包含完整 HD 或實體平台驗收。
- `workplace/hd-checks.log`：原生背景切片當輪的 `go test -count=1 -p 1 ./...` 與 `go vet` 通過，HD 測試載入 16 張原始畫格。
- `workplace/hd-audit.json`：背景版來源、二進位、GUI 收據與原始資料核對；已明確辨識二進位仍使用前版來源快照。它不驗角色試作，角色研究另以 sprite-study-audit 為準。
- [角色分層規格 008](docs/spec/008-hd-characters.md)：限定 READY，已接六層原生呈現。早期 `sprite-draw-v1`／`sprite-layers-v1` 各 1,432 次繪製吻合；後者 716 個五層歷史畫格全部逐點重組相同，與現在六層收據分開列明。
- [觀測規格 007](docs/spec/007-memory-write-observation.md)：限定 CONFORMED；`workplace/write-observer-test.jsonl` 驗同值重寫、指令起點、獨立取消及完整機器狀態不變。沒有改 CPU 或原版資料。
- `workplace/hd-sprite-art-v1/manifest.json`：四張 1448×1086 透明 PNG，共 48 姿態；提示詞及參考表逐組保存，使用內建 image_gen，僅留本機。
- `workplace/hd-actor-preview-v3/receipt.json`：16 個保存狀態、15 個雙人 HD 比較，缺斬 slot 56 時明示缺件。待機、蹲與跳圖已目視；未作原生完整動畫驗收。
- `workplace/sprite-study-audit.json`：獨立重組 16 個分層 fixture、來源不變、兩個新增觀測檔、48 個透明姿態、索引與回填核對通過。
- [即時輸入規格 004](docs/spec/004-live-input-slice.md)：限定 READY。基本輸入收據在 `workplace/input-single-v2/`、`input-versus-v2/`；兩人四招收據在 `workplace/quick-versus-v3/`，後兩者附執行前 provenance。
- `workplace/live-http-v4/receipt.json`：8 項通過，正常雙打入口、雙人拳腳、來源所有權、R1、單人斷線取消快捷、暫停、失聯清理與非法輸入拒絕；API 檢查，不是硬體驗收。
- `workplace/browser-live-v3/receipt.json`：Chromium 12 項通過，正常雙打入口、雙支合成標準手把、設定輸入隔離、R1 不連發、斷線、窄畫面、設定重載及靜態 HD 示範。沒有實體手把或動態 HD 對拍。
- `workplace/live-build.json`、`live-audit.json`：前輪 HTTP 研究入口的來源、二進位與稽核，不能作原生驗收。
- `workplace/sprite-source-v1/evidence.json`：斬／法蘭克各 72 槽圖集，61／57 個不同圖像位置。後續 IDA 與動態證據已確認本輪取樣的完整圖像 bytes；完整姿態覆蓋及錨點仍未完成。
- [背景規格 006](docs/spec/006-rooftop-background.md)：來源位址、完整畫格、背景合成及回退契約；`hd-frame-single-v2`／`hd-frame-versus-v2` 各 124 畫格，`hd-rooftop-study/manifest.json` 保存本機素材與雜湊。
- [互動配置稿](tools/gamepad-preview.html)：可獨立開啟；支援時可讀瀏覽器標準手把，亦可用方向鍵、J、K 預覽，沒有接入遊戲。
- [四招設定資料](tools/quick-moves.js)：四格驗證、逐角色資料、兩人獨立設定、文字鏡像與按下邊緣；即時入口只啟用已驗的斬四招。
- [HD 分層預覽](tools/hd-preview.html)：背景、兩張透明待機圖與展示介面；素材、尺寸、alpha、雜湊及提示詞見 `workplace/hd-layers/`。
- [遊戲資料保存](docs/game-history.md)：兩站來源、原文快照、原圖與招式差異；快照位於 `workplace/manual-reference/` 及 `workplace/spmoves-reference/`。
- [AI 研究](RESEARCH-LOG.md)：原始位址與證據等級；資料統計見 `workplace/ai-data-evidence.json`，IDA 匯出為 `workplace/ida-ai-v3.json`。
- [A 忠實精修](workplace/design/hd-a-faithful.png)、[B 街機手繪](workplace/design/hd-b-painted.png)：imagegen 概念稿，提示詞見 `workplace/design/prompts.json`，來源及雜湊見 `workplace/design/manifest.json`。
- [標題畫面](workplace/probe-startup-if-40m/screen.png)、[選角畫面](workplace/probe-single-click-60m/screen.png)：由 dosgolem 色號及色盤生成，僅留本機。
- [正常首戰](workplace/probe-fight-baseline-190m/screen.png)、[掃描碼按住／放開後](workplace/probe-fight-held-190m/screen.png)、[原版設定頁](workplace/probe-keyboard-settings-65m/screen.png)：已目視；不是手把或 HD 驗收。
- [啟動研究稽核](workplace/research-audit.json)：來源、補丁與 17 份啟動／輸入收據。
- [前輪稽核](workplace/implementation-audit.json)：來源快照及圖片、四招資料行為、文件索引與連結、素材尺寸及 alpha、IDA 輸出與擁有權通過；不涵蓋後續即時入口。

已有原生桌面切片與三平台中間二進位；沒有正式安裝包、macOS 真機收據、完整 HD、遠端或交付包。原始 jsdos 與共用 dosgolem 未改動。
