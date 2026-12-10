# 051：Rust 原生核心與逐 tick 對拍

狀態：DRAFT。R0 函式分類完成。R1 與 R2（開機到標題選單）已達完成條件，R1 含按鍵與滑鼠注入；R3 的完成條件已達：標題選單鍵盤與逾時路徑、選角，雙打、單打、展示的對戰到整場結束，以及暫停、展示中止、平手都已逐點一致。R4 的完成條件已達：雙打結果到回標題、單打落敗後的接關與排行榜、操作設定與離開程式，以及單打難度 0、1、2 從選角到結局、排行榜、回標題的整段通關，以及八段角色結局都已逐點一致；2、3、4、6、7 號的角色結局以通關輔助錄製（規格 055），不算正常玩家路徑。R5 在 Docker 內可驗的部分完成：Linux 與 Windows（Wine）桌面版可從啟動玩到離開並播放原曲與 PCM，macOS universal 版通過靜態檢查；Windows、macOS 真機與人耳抽聽未做。決定來源見 [ADR 0001](../adr/0001-rust-native-core.md)。

## 範圍

把 `SF.EXE` 的遊戲邏輯逐函式重寫成可讀的 Rust，執行時不經 x86 模擬。對拍基準是 dosgolem 執行的正常啟動鏈。

不在範圍：`NOKEY.EXE`、`SF.COM`、`INSTALL.EXE` 的逐指令翻譯；音效 driver 中斷處理的逐週期翻譯。兩支啟動程式對 `SF.EXE` 的可見效果見[規格 052](052-launcher-chain.md)，Rust 版照該規格重現。

## 原始事實

輸入：`SF.EXE`，SHA-256 `24b23d41c5fe6015d211b601e44b4e030677363f7232adcf9999c9ddd80d8300`，60,702 bytes，MZ 表頭 512 bytes，112 筆重定位，無 overlay。工具：IDA 9.4（`ida-pro-9.4-idapython:py312-v1`），資料庫來源為 `workplace/sf-hd-draw-v2.i64`（SHA `5a122f62…`）的一次性副本。匯出工具 `rust-remake/tools/ida/export_inventory.py`、`seed_functions.py`、`seed_then_export.py`。

位址空間：IDA 線性位址，映像預設段 1000h。runtime 線性 ＝ IDA 線性 − E470h；seg000 的 `01B9:IP` 為 IDA − 10000h，seg001 的 `09E2:IP` 為 IDA − 18290h。原始檔案偏移 ＝ IDA − 10000h ＋ 200h。三者分欄記錄。

| 項目 | 值 | 等級 |
|---|---|---|
| IDA 段 | seg000 10000–1829A（CODE）、seg001 1829A–1A410（CODE）、seg002 1A410–1EB20（資料，DS）、seg003 1EB20–1F320（堆疊） | 已證實（IDA 段表） |
| 資料庫映像與原檔 | 60,190 bytes 逐 byte 相同，重定位位置除外 | 已證實 |
| 函式 | 清單 v4 共 327 個，孤立指令 0 | 已證實（IDA） |
| 編譯器 | 無 C／Pascal runtime 字串，大量 `push` 保存暫存器、`$` 結尾 DOS 字串、自修改碼 | 強推論：手寫組語 |
| 中斷掛勾 | INT 9 → seg000:524C；INT 60h 存舊 INT 9；INT 8 → seg001:034C；INT 61h → seg001:0496；INT 1 由 INT 8 處理常式改寫 | 已證實（運算元） |
| 硬體 | VGA mode 13h、3DAh 回掃輪詢、3C8h／3C9h 色盤、CRTC；PIT 40h／42h／43h；61h 喇叭；201h 搖桿；330h／331h MPU-401；INT 33h 滑鼠 | 已證實（運算元） |
| 頂層流程 | `start`（10793）以 ds:0018 分派五個分支，3 為離開 | 已證實（指令） |
| 對戰迴圈 | `sub_15D16`。檔案原碼在 15D9F 遞增 ds:001A，迴圈尾以 `mov cx, ds:22h; loop $` 延遲；正常啟動鏈由 `SF.COM` 改成每 BIOS tick 一格 | 已證實（指令、寫入監看），見規格 052 |
| 延遲校準 | `sub_10050` 讀 BIOS tick 0040:006C，算出 ds:0022；結尾的 INT 10h 觸發 `SF.COM` 補丁，之後不再呼叫 | 已證實（指令） |

## Rust 結構

```
rust-remake/
  crates/sf-machine     平台模型：1 MiB 記憶體、VGA、DOS 記憶體與檔案、MZ 載入、比較域、Host 介面
  crates/sf-game        原版函式的可讀重寫；ds.rs 記 DS 位移的語意與等級；launcher.rs 重現規格 052
  crates/sf-trace       讀 dosgolem trace，重播並比對；sf-replay 命令列工具
  crates/sf-desktop     桌面宿主：真實時間、BIOS 鍵盤、滑鼠、畫面掃描、視窗與音訊（R5）
  re/functions.json     函式分類：子系統、首次使用階段、翻譯與對拍狀態（R0）
  re/addresses.json     位址索引：原始定位、附加語意、推論等級、出處
  re/compare-domain.txt 比較域，Go 錄製器與 Rust 共用
  re/sites.json         同步點與環境讀取點，Go 錄製器與 Rust 共用
  tools/                IDA 匯出、函式印出、dosgolem 探針與錄製器、Docker 包裝、比對工具
```

函式分類見下方「R0：函式分類」。

## 記憶體模型

原記憶體佈局是正本。

- `Machine` 持有 1 MiB 位元組陣列。PSP、載入段與 DOS 配置的段值都與正常啟動鏈相同：PSP 01A9h、載入段 01B9h、SETBLOCK 1000h 段後配置 7E2Ah 段得 11AAh。段值固定，比較時直接以線性位址對位。
- 載入 SF.EXE 時套用 MZ 重定位。載入結果與 dosgolem 進入點的映像逐 byte 相同（`sf-machine/tests/loader_snapshot.rs`）。
- 具名存取：`sf-game` 以 `ds.rs` 的具名常數讀寫，原位移保留在常數上。語意未知的位址照原位移讀寫，不因沒有名稱而改寫成別的結構。

## 執行模型與同步點

原版是循序程式，以忙等迴圈等硬體。Rust 版保留同樣的循序結構，忙等改成呼叫 `Host`：

- `Host::sync(site)`：同步點。原版在此等硬體（回掃、BIOS tick）或到達檢查點。回傳在此交付的輸入事件（掃描碼、滑鼠事件）。
- `Host::read(site, kind)`：環境讀取。值取決於外界：BIOS tick、滑鼠重設與位置、BIOS 鍵盤緩衝、PCM 忙碌、音效裝置偵測。
- `Host::bios_key(code)`：INT 9 仍是 BIOS 時送達的掃描碼。BIOS 鍵盤緩衝屬於宿主，遊戲之後經 `read` 讀取。
- `Host::audio(req, m)`：音效 driver 呼叫層的請求（`AudioRequest`）。不影響遊戲狀態；對拍 Host 不處理，桌面 Host 轉成聲音。

同步點與讀取點逐一列在 `re/sites.json`，每點註明原指令位址、取值方式與證據。新增時兩端同時生效。

Host 有兩種實作：

- 對拍 Host（`sf_trace::Replay`）：依 trace 交付原版當時讀到的值與輸入，並比對狀態。
- 桌面 Host（`sf_desktop::Desktop`）：依真實時間推進 BIOS tick 與回掃，交付鍵盤與滑鼠，在回掃時把畫面送給視窗執行緒，把音效請求轉成聲音送給音訊執行緒（R5）。

按鍵只在同步點送達，交給當下 INT 9 的擁有者：

| INT 9 | 何時 | Rust 版 | dosgolem 錄製 |
|---|---|---|---|
| BIOS | 開機、標題選單、選角等選單 | `Host::bios_key`；字元由之後的 `key_buffer`／`key_read` 讀取取得 | 不送 IRQ1；按下碼以 BIOS 字元直接放進 0040:001Eh 環形緩衝，放開碼不產生字元；Shift 由錄製器追蹤，決定字母大小寫 |
| 遊戲 1524Ch | 對戰迴圈 15D16h 內：1522Ah 裝上，15370h 寫回 | `Machine::int9` 記錄擁有者，`Game::sync` 在同步點執行 ISR 翻譯 | `KeyDown`／`KeyUp` 在同步點的指令數排入，IRQ1 在同步點那條指令執行前送達 |

dosgolem 的 hook 在指令執行前觸發。若那一步改送 IRQ0 或 IRQ1，指令沒有執行，IRET 回到同一位址時 hook 會再觸發。錄製器在觸發後的下一步比較中斷計數來分辨：同步點保留第一次（快照在中斷之前，與 Rust 版在同步點先比對、再處理事件的順序相同），略過 IRET 回來那次；讀取點丟掉被搶先的那次，以指令真正執行時的值為準。錄製器沒有用到週期遠呼叫，非同步來源是 IRQ0、IRQ1 與滑鼠回呼。

滑鼠事件由錄製器在同步點呼叫 dosgolem 的 `MoveMouse`、`PressButton`、`ReleaseButton` 產生：

- 遊戲以 INT 33h AX=0Ch 登記的遮罩涵蓋該事件時，dosgolem 把回呼排進佇列，在同步點那條指令之前以遠呼叫執行。回呼開始那一步連同回呼第一道指令（104D1h 的 `sti`，不動堆疊）一起執行，之後堆疊頂端是返回哨兵 0080:0410h。錄製器以此辨認回呼搶先，處理方式與中斷相同。
- Rust 版在同步點收到 `Event::Mouse(遮罩)`，與 `Machine::mouse.handler` 登記的遮罩有交集時執行回呼的翻譯。本作在開機時由 105DAh 登記 104D1h，遮罩 1（移動），所以按下與放開不觸發回呼，只改變之後 `mouse_state` 讀到的按鍵狀態。位置沒變的移動不產生事件，遮罩記為 0。
- 同一次同步點不混用滑鼠與鍵盤動作，免得回呼與 IRQ1 的先後依 dosgolem 的實作而定。

輸入腳本放 `rust-remake/re/inputs/`，格式 `sf-rust-input/1`：每列「同步點 第幾次 down|up 掃描碼」、「同步點 第幾次 move X Y」或「同步點 第幾次 press|release 鍵號」（座標是 dosgolem 的像素座標，十進位；鍵號 0 左、1 右、2 中），次數從該同步點第一次記錄起算，同一點多列依檔案順序送出。腳本未用完時錄製器以失敗結束。

## 對拍契約

trace 由 `rust-remake/tools/oracle/trace_rec` 在 dosgolem 產生，格式 `sf-rust-trace/1`，逐行文字：

| 行 | 意義 |
|---|---|
| `meta <鍵> <值>` | SF.EXE、sites.json、compare-domain.txt 與輸入腳本（有時）的 SHA-256 |
| `I <線性> <hex>` | 進入點時比較域內、映像以外的非零初值（前一個程式留下的 bytes） |
| `S <序號> <site> <名稱> <指令數> <各區雜湊…> <DAC 雜湊> <顯示>` | 同步點 |
| `R <序號> <site> <種類> <值…>` | 環境讀取，十六進位 |
| `K <序號> <掃描碼> <bios\|int9>` | 前一個同步點快照之後送達的按鍵；放開碼 bit 7 為 1；末欄是原版當時 INT 9 的擁有者 |
| `M <序號> <事件遮罩> <x> <y>` | 前一個同步點快照之後的滑鼠事件：INT 33h 事件遮罩（十六進位）與事件後的游標座標（十進位像素） |
| `END <指令數> <原因>` | 錄製結束 |

雜湊為 FNV-1a 64。DAC 以 6 位元值計算。顯示欄為 8 byte：模式、有效旗標、起點、列距、高度，公式同 dosgolem `LinearScanout`。

Rust 端 `sf_trace::replay` 先寫入 `I` 記錄，再從進入點執行。每個同步點檢查位址序列與全部雜湊，再依序交付緊接的 `K`、`M` 記錄；每次讀取檢查位址與種類，再交付 trace 的值。`K` 標為 `bios` 的鍵必須在下一次同步或讀取前交給 `Host::bios_key`，標為 `int9` 的鍵不得交給它。第一個不符處回報不同的區域名稱。要定位到 byte 時，兩端以 `-dump-at N`／`--dump-at N` 存下同一點的比較域，再用 `rust-remake/tools/diff_dump.py` 列出不同區段及其 DS 位移與 IDA 位址。

比較域見 `re/compare-domain.txt`：

| 域 | 處理 |
|---|---|
| 程式區塊 01B90h–11A90h（含 DS） | 逐 byte 比 |
| 配置區塊 11AA0h–8FD40h | 逐 byte 比 |
| VRAM A0000h–B0000h、DAC、顯示參數 | 逐 byte 比 |
| seg001 音效 driver 程式與 CS 變數 | 排除，改比遊戲發出的音效指令序列 |
| ds:4657h–4666h driver 安裝旗標與舊向量 | 排除，理由同上 |
| seg003 堆疊 | 排除 |

排除範圍逐列附理由與證據，不以排除掩蓋差異。

## 翻譯規則

- 一個原函式對一個 Rust 函式。doc 註解寫 IDA 線性位址與功能；語意未達已證實者另加說明。
- 算術照原寬度與溢位行為：`wrapping_*`、明示的進位與旗標。條件分支依原旗標語意，不改成「看起來等價」的比較。
- 跳躍表、自修改碼、經暫存器的間接呼叫，以原始表格的位址與內容為準。
- 正常啟動鏈會改寫部分程式碼（規格 052）。受影響的函式依補丁後語意翻譯，並保留補丁前分支，讓直接執行 SF.EXE 的診斷路徑仍有定義。
- 原版疑似 bug 照錄並標注，是否修正由使用者決定。

## 速度模型

正常啟動鏈下，對戰迴圈每格開頭由 10059h 記下 BIOS tick，結尾由 10064h 等 tick 改變（規格 052）。處理不超過一個 tick 時，對戰速度等於 BIOS tick 頻率。音效 driver 把 PIT 0 設為除數 1000h，INT 8 每 16 次轉交舊處理常式一次，所以 BIOS tick 仍是 1193182 / 65536 ≈ 18.2065 Hz。桌面版依此推進 BIOS tick，常數屬 PC 平台公開規格。

選單與過場用 `wait_ticks`（1A292h）與回掃等待，同樣以 BIOS tick 與 70 Hz 回掃為準。VGA mode 13h 的點時脈 25.175 MHz、每幀 800 × 449 點，回掃頻率約 70.086 Hz。

桌面 Host 依 `re/sites.json` 的 `what` 決定同步點等什麼：`wait_retrace` 等下一次回掃開始（已在 2 掃描線的回掃脈衝內就不等），`wait_tick` 等 BIOS tick 改變，`frame_wait` 等 tick 低位字組不等於 ds:22h，原版忙碌輪詢的點（`pause_wait`、`ending_wait` 等）讓出 1 ms，回合開場一格（15CFDh，`round_intro_step`）與收場一格（136AFh）等到下一次回掃開始，其餘檢查點不等。Rust 版的計算時間近乎 0，速度全由這些等待決定。

回合開場（15D16h 的開場迴圈，每格 15CFDh）與收場（15E3Fh 的收場迴圈，每格 136AFh，倒地與勝利姿態）在原版不等任何硬體，速度取決於處理器。不加等待時，桌面版在一次回掃內跑完，玩家看不到 ROUND／FIGHT 的開合與勝利姿態。dosgolem 以指令數排程計時器（每 636,085 道指令一個 tick）；`rust-remake/tools/loop_steps.py` 量五份對拍 trace：開場 12 段共 780 格，每格 135,960–180,164 道指令（中位 162,247）；收場 8 段每段 1–29 格，共 164 格，每格 133,078–163,649 道（中位 152,421）。換算 11.5–15.6 ms，與一次回掃的 14.3 ms 相近。所以桌面版這兩種畫格每格等到下一次回掃開始（一定前進），每格顯示一次，開場 66 格約 0.94 秒，收場每回合約 0.3–0.4 秒。`rust-remake/tools/unpaced_presents.py` 在 trace 中找兩次送顯示之間沒有任何等待的間隔：除了這兩種，只有每回合一兩次的載入與重畫，以及單打結算加分（13A40h 的迴圈，每輪加 100 分）。結算加分每段 199–213 輪、每輪 5,404–8,975 道指令（中位 8,058），整段約 190 萬道，依 dosgolem 的計時約 0.16 秒；桌面版不加等待，加分在一次回掃內完成。這是桌面版的速度選擇，不影響對拍；這段期間的 BIOS tick 推進較慢或較快，只影響之後讀 tick 的值（亂數種子），與真機處理器快慢造成的差異同類。

驗證：`sf-desktop/tests/headless.rs` 以虛擬時鐘從進入點跑 90 秒。標題在 1.54 秒出現，閒置後進入展示對戰，66 格開場之後第一個對戰格在 30.22 秒；相鄰兩格開頭相隔一個 BIOS tick 的有 517／556，其餘 39 個間隔為 3 或 5 tick，是打擊停頓的 `wait_ticks(3)`、`wait_ticks(5)`（15CCAh 之後）；沒有同一個 tick 內跑兩格。畫面送出 6308 次，等於 90 秒的回掃次數。

## 階段與驗收

| 階段 | 內容 | 完成條件 | 現況 |
|---|---|---|---|
| R0 清單 | IDA 全函式匯出、中斷入口補建、函式分類 | 每個函式有分類與狀態；未定義區段有說明 | 完成：`re/functions.json`，見「R0：函式分類」 |
| R1 平台與 trace | `sf-machine`、`sf-trace`、dosgolem trace 產生器 | 一段正常啟動 trace 可被 Rust 端讀入並逐點比對 | 完成；按鍵與滑鼠注入完成 |
| R2 開機與選單 | `start`、初始化、標題 | 正常啟動到標題選單逐點一致 | 完成：trace-boot-v2 的 52 個同步點全同 |
| R3 對戰 | 標題選單、選角、對戰迴圈、角色、碰撞、AI、HUD | 單打與雙打各一場完整對戰逐點一致 | 完成條件已達：標題選單、選角、雙打／單打／展示對戰、暫停、展示中止、平手逐點一致；搖桿已翻譯，對拍環境沒有搖桿；滑鼠落點改選與點選見 R1 收據 |
| R4 全流程 | 結果、接關、魔王、結局、離開 | 每條分支至少一條 trace 逐點一致 | 已達：結果報紙、接關（再戰、放棄）、排行榜（未進榜、進榜輸入名字）、操作設定、離開程式、單打難度 0、1、2 通關（含三名魔王與結局）與八段角色結局逐點一致；2、3、4、6、7 號的角色結局以通關輔助錄製（規格 055） |
| R5 原貌前端 | 視窗、鍵盤、原音、速度模型、三平台建置 | 正常玩家從啟動玩到離開，原版檔案雜湊不變 | Docker 內可驗的部分完成：Linux 原生與 Windows（Wine）從啟動、展示對戰到離開通過，原版目錄雜湊不變；Linux 錄到實際音訊輸出；macOS universal 版通過靜態檢查。Windows、macOS 真機與人耳抽聽未做。見「R5：桌面前端」 |
| 第二期 | HD、手把、快捷、練習模式 | 另開規格 | 未開始 |

逐點一致只證明 trace 涵蓋的路徑。完成聲明限於已跑過的 trace。

### R0：函式分類

`re/functions.json`（`sf-rust-functions/1`）由 `tools/re/classify_functions.py` 從 IDA 清單 v4、Rust 原始碼的位址註記與覆蓋率錄製產生。覆蓋率錄製以 `trace_rec -coverage` 重跑 14 份輸入腳本，各自對應一份通過 lockstep 的 trace；錄製器在每個清單函式入口掛 hook，記下首次命中的同步點序號，首次使用階段取其前最後一個階段標記同步點。

| 翻譯狀態 | 函式數 | 說明 |
|---|---|---|
| 已翻譯 | 235 | 231 個在覆蓋率錄製中命中；4 個沒有：搖桿讀取 2 個（對拍環境沒有搖桿），1814Ah 與經 INT 9 進入的 1524Ch 各 1 個 |
| 呼叫層 | 11 | seg001 音效 driver 的遊戲呼叫介面；10 個命中，19816h 沒有（對拍環境沒有音效裝置，driver 不啟動） |
| 部分翻譯 | 1 | 1A2EAh：十六進位除錯輸出未翻譯，IDA 併入的色盤全黑、淡入淡出兩段已翻譯 |
| 未翻譯 | 80 | 音效 driver 內部 56（含 SB 偵測 3 個，結果由 Host 提供）；1814Ah 路徑的輔助 11；沒有程式碼呼叫者（17D0Bh 只被這類函式呼叫）、各份錄製都沒走到的 13 個 |

`verified` 為真的 241 個是「覆蓋率錄製命中、且該錄製對應的 lockstep trace 通過」；其中 24 個（2、3、4、6、7 號的角色結局）只由通關輔助的錄製走過（規格 055），一般錄製走過的函式一律以一般錄製為首次使用。首次使用階段：對戰 102、結局 56、開機 23、排行榜 15、操作設定 14、選角 14、標題 9、結果 8。未翻譯與未命中的函式都在 `note` 寫明原因。新增 trace 後重新產生。

### R1 收據：滑鼠

| 項目 | 值 |
|---|---|
| trace | `trace-title-select-mouse-v1`，SHA-256 `c9333cefb86dd1c4b5f73122812b8ab37838ce798ac1697b1d6da671013dc38e`；`sites.json` SHA-256 `23928411ff7599e4e0d171cf00accea4ba6086c96006ad5b6f1c9faac09f16a5` |
| 輸入 | `re/inputs/title-select-mouse-v1.txt`（SHA-256 `a1fde3d3b62f22470e7e6cb9eb8f13498662263c9864ad2bc2951277385b41d2`） |
| 路徑 | 標題：游標移到框外、第 1、3、0 框，按左鍵選定單打。選角：第一輪放開左鍵，移到第 1、7、2 格，按左鍵選 2 號，P2 由電腦代選，停在對戰迴圈入口 15D16h |
| 內容 | 260 同步點、172 讀取、11 滑鼠事件（移動 7、按下 2、放開 2）；`END 113500000 stop-at 15D16` |
| Rust 結果 | `sf-replay` 與 `lockstep` 測試 `title_select_mouse` 全部相符，停在 `TraceEnd`；7 次移動都執行 104D1h |
| 框座標 | 標題選項框 ds:800h、選角格 ds:12D7h，各 4 字組（左、上、右、下），左上含、右下不含；以橫座標除以 2 比較 |
| 翻譯範圍 | 104D1h（回呼與直接呼叫同一翻譯）、10418h、10375h–10397h、10DF6h、111EEh–11238h |

### R2 收據

| 項目 | 值 |
|---|---|
| trace | `workplace/rust-remake/oracle/trace-boot-v2/trace.txt`，SHA-256 `2674e15de0e50b55486224eddee59c6c9e6adfc4c18bb9d5926247e7c492fef0` |
| 內容 | 99 筆記錄：52 個同步點、47 次讀取；`END 27200000 stop-at 102CA` |
| 決定性 | 加 `-dump-at 48` 重錄，trace 逐 byte 相同 |
| Rust 結果 | `sf-replay` 與 `lockstep` 測試的 `boot_reaches_title`：52 點全同，停在 `TraceEnd` |
| 反向對照 | 未寫 `SF.COM` 補丁時第 48 點不同，`diff_dump.py` 列出 10 段 64 byte，與補丁表一致 |
| 翻譯範圍 | 10793、10010、101FF、10050、10152、105DA、15F06、100DE、100B9、10181、101C9、101D6、10634、1013A、1A2A4、1A34C、1A35E、1A292、102A0；音效 driver 只到呼叫層 |

### R3 收據：標題選單

兩份 trace 都以 `sites.json` SHA-256 `c2acfe5dd098ae688aac0a764bb1952c0c257ffaded2db5ac213544099af7d82` 錄製。開機 trace 以前一版錄製，新增的點都在 102CAh 之後，內容不受影響；以新錄製器重錄 trace-boot-v3 與 trace-boot-v2 逐 byte 相同。

| 項目 | 閒置 | 按鍵 |
|---|---|---|
| trace | `trace-title-idle-v1`，SHA-256 `5c9e311093e40412f5a3c2bc6cd6b525deb47dd5298c40a4237855a79aea9fc5` | `trace-title-keys-v2`，SHA-256 `9225ea5a3c4b3441d190fda788d23167c347cad01876929c0b6e09ba3dbbe343` |
| 輸入 | 無 | `re/inputs/title-menu-v1.txt`（SHA-256 `727407a73843a79efcd3b61392a8d38aaaa382c8e5693caeb0f2a5bace04db59`）：右、右、空白、左、Enter |
| 路徑 | 161 輪無輸入，ds:1Ah 超過 A0h，ds:18h=4，停在 10752h | ds:18h 0→1→2→（空白不動）→1，Enter 選定，停在 1072Bh |
| 內容 | 536 同步點、369 讀取；`END 231800000 stop-at 10752` | 171 同步點、131 讀取、9 按鍵（全部 bios）；`END 76600000 stop-at 1072B` |
| 決定性 | — | 兩次錄製逐 byte 相同（trace-title-keys-v2b） |
| Rust 結果 | `sf-replay` 與 `lockstep` 測試全部相符，停在 `TraceEnd` | 同左，9 鍵全部交給 `Host::bios_key` |
| 反向對照 | — | 一筆 `key_read` 由 4D00h 改 4B00h：第 149 點 program、vram 不同；一筆 `K` 由 bios 改 int9：重播回報路由不同 |
| 翻譯範圍 | 102CA、10479、10418、105A4、104D1、101F3、1981E（呼叫層） | 同左 |

這兩份 trace 的滑鼠固定在 (0,0) 無按鍵；10418h 的落點改選與 104D1h 回呼見「R1 收據：滑鼠」。

### R3 收據：選角

四份 trace 都以 `sites.json` SHA-256 `9e1f0d081865188a8c4b5650a04955de3c3dba0ba36ce0be06af6455d813d7ff` 錄製，停在對戰迴圈入口 15D16h。輸入腳本在 `re/inputs/`。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-select-versus-v1` | `select-versus-v1.txt`：標題右、Enter 進雙打。P1 左（0→7）、右五次經越界的第 8–10 格繞回 1，Enter；P2 左兩次（1→0→7），Enter | 302 同步點、249 讀取、23 按鍵；`END 127500000` | `dceaf5a1b4beebcf6a1ccae39dd6adb91b4abc0712a4ce040522400319d68db5` |
| `trace-select-single-v1` | `select-single-v1.txt`：標題 Enter 進單打。P1 右、Enter；P2 由 1102Dh 代選 | 188 同步點、108 讀取、6 按鍵；`END 82900000` | `e8e9148e192c0186624a8abe6efd89510c7ca6dd5ea3e0c08e743709135b2593` |
| `trace-select-cheat-v1` | `select-cheat-v1.txt`：雙打。P1 按住左 Shift 輸入 SUPER FIGHT，放開，按 1；P2 按 3 | 257 同步點、207 讀取、31 按鍵；`END 107200000` | `ecf10461d669dfdd8ec2ae20f8b4e87a20cb6812cbf0e1f4c633d16f7b8c74d0` |
| `trace-select-demo-v1` | 無輸入：標題閒置逾時進展示，10F9Dh 代選兩邊 | 889 同步點、474 讀取；`END 426400000` | `04ddd7f156a2d2bd5f987a852d0d27c1930c1ad9374b57d6dfdc7031370251b8` |

- Rust 結果：四份以 `sf-replay` 與 `lockstep` 測試重播，全部相符，停在 `TraceEnd`。按鍵全部經 BIOS 路徑。
- 路徑核對：在 15D16h 那一點存下比較域讀 DS。雙打 P1=1、P2=7；單打 P1=1、P2=4（電腦選）；密技 ds:12B8h=1、P1=8、P2=10；展示 P1=2、P2=7。
- 決定性：雙打腳本錄兩次逐 byte 相同（trace-select-versus-v1b）。
- 反向對照：把展示 trace 的亂數種子讀值（113E8h）由 016Dh 改 026Dh，第 907 點 program 不同。
- 第一次重播在雙打第 250 點 VRAM 不同。比較域差異落在 P1 肖像，原因是點陣起點：10E86h 第二個 `lodsb` 迴圈結束時 si 已前進 60h，再加 2A0h，點陣從 +300h 開始。修正後全部相符。
- 翻譯範圍：106B8（到對戰）、1072B（到對戰）、10752、113E4、110E0、10DA6、10DF6、10E86、10F50、10F9D、1102D、110AB、11388、1167B。11319h 沒有呼叫端，不翻譯。
- 原版行為照錄：肖像檔 BIGFIG.XBB 正好 11 張，第 8–10 張是正常肖像；格框表只有 8 項，第 8–10 格的框讀到表後的變數，全 0 時 `loop` 寫 65536 次；密技路徑的 110ABh 不設 ds:1Ah=8000h，P2 靠 ds:12B4h 分辨；ds:3EB7h、3EB8h 以字組和 4 比較。
- 未涵蓋：選角的滑鼠路徑（10DF6h 落點改選、點選）；單打 P1 回合勝數較多時沿用原角色、ds:12B6h 低位元組為 0 時指定魔王兩個分支要先有對戰結果才會走到；控制方式為電腦的 P1（ds:3EB7h 字組為 4）在現有設定下走不到。

### R3 收據：對戰

四份 trace 以 `sites.json` SHA-256 `9f829526db073c7964551a8683bf8afd9dec3f845efd611935b2a201c3072d3a` 錄製，從正常啟動走到整場結束還原顯示的 114B5h。按鍵腳本由 `tools/gen_battle_input.py` 產生，以對戰每格開頭 15D9Fh 計格。腳本比實際格數長，錄製器回報未用到的事件並以結束碼 1 結束，trace 本身完整。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-battle-versus-v1` | `battle-versus-v1.txt`（SHA-256 `f40994f89b2835ea2a581886a3a4c693ba95fc0cbbd60bacdc1d7b20b0c6803e`）：選角同 select-versus-v1（P1 1 號、P2 7 號）。兩人每 48 格一組拳、腳、蹲踢或跳擊、走近與方向序列加拳。兩回合都時間到，P2 體力較多獲勝，寫勝方名字字樣後結束 | 3168 格；60404 同步點、6599 讀取、1523 按鍵；`END 2252000000` | `403fde3651812c4b9ebe417b81ca425190a365ba5ffee228357926e89a63ddf5` |
| `trace-battle-single-v1` | `battle-single-v1.txt`（`6d77abedd7725dc9f94770e19dd495a1b25813dccd46f2caeb183782959e0b26`）：選角同 select-single-v1（P1 1 號，電腦選 4 號）。P1 用同一組動作，P2 由 11AD2h 控制。P1 兩回合都被擊倒 | 360 格；8500 同步點、842 讀取、132 按鍵；`END 476700000` | `04764d1be107bbfe22d8410e1f64b2af9c8384944e882182e19f1b328176c968` |
| `trace-battle-single-rush-v1` | `battle-single-rush-v1.txt`（`a9cdb5c1b641bf7646eb306a214edb59a4f7b38f7fd051d4a82257ecb5887392`）：同上選角。P1 按住右、每 6 格按一次拳。第 1 回合 P1 擊倒對手，進計分畫面 13A40h，總分 15400；第 2、3 回合被擊倒 | 783 格；17537 同步點、1695 讀取、267 按鍵；`END 856400000` | `0d92ac21896da17caf08e6597ebec497ccfa1e198b3189eb099b9f015f687bdd` |
| `trace-battle-demo-v1` | 無輸入：標題逾時進展示，選角同 select-demo-v1，兩邊由 11988h、11AD2h 控制。第 1 回合 P1 被擊倒，不播收場直接結束整場 | 418 格；9468 同步點、1707 讀取；`END 837300000` | `0246691afbee5b8ae24b562df1fab1827f177aef9251ef81a076a0f165694a30` |

- Rust 結果：四份以 `sf-replay` 與 `lockstep` 測試重播，全部相符，停在 `TraceEnd`。對戰按鍵經 1524Ch 的 Rust 翻譯交付。
- 決定性：rush 打法先以只差註解的試驗腳本錄過一次，兩份 trace 除輸入雜湊的 `meta` 行外逐 byte 相同。
- 反向對照：把 `trace-battle-single-v1` 第 1613 序號的按鍵由 0Fh（拳）改 2Ah（腳），下一個讀輸入點（#1616，118BEh）program 區不同。
- 找打法：單打用固定動作組、蹲踢、跳擊、方向序列加拳、後退加蹲踢、蹲姿拳腳六種打法都輸給電腦，只有按住前進連打拳贏下一回合。試驗腳本與 trace 只留 `workplace/rust-remake/exp/` 與 `oracle/exp-*`。
- 翻譯範圍：對戰迴圈與回合流程（`battle.rs`）、讀檔（`load.rs`）、鍵盤 ISR（`kbd.rs`）、讀輸入與方向歷史（`input.rs`）、電腦控制（`ai.rs`）、動作推進（`fighter.rs`）、推擠與鏡頭（`physics.rs`）、命中、傷害、招式與血條（`combat.rs`）、繪圖（`draw.rs`）、計分畫面（`score.rs`）。各函式位址與證據等級見 `re/addresses.json`。
- 原版行為照錄：
  - 收場以「體力減待扣傷害」比勝負，相同為平手，平手不加勝場。一方兩勝或打滿 9 回合結束整場。
  - 展示模式的回合結束後直接結束整場，不播收場與勝負字樣（15E3Fh）。
  - 11A73h 把對手 21h 以後的動作號加 6 再查 AI 表，P2 那份 11BBDh 沒有這一步。
  - 計分畫面第二行畫的是暫存器裡的體力獎分，不是時間與體力相加後的總和（13ADDh）。
  - 本體命中時，P2 打 P1 的牆邊判斷以 `sbb` 帶入前一個加法的進位，P1 打 P2 不帶。
- 未涵蓋：
  - 雙打 P1 獲勝的名字字樣。
  - 總分達 655360 時 13C17h 的除法例外（回報 `Unported`）、讀檔失敗。
  - 暫停、展示中止與平手見下一節；對戰之後的流程見「R4 收據：結果、接關與排行榜」。

### R3 收據：暫停、展示中止與平手

三份 trace 以 `sites.json` SHA-256 `e47410778828276e136f427ef5c58e174e66af843e8c9e52cd0f0336f4149cf2` 錄製，同步點 68 個、讀取點 54 個。新增的同步點 15DF0h（`pause_wait`）在暫停迴圈每輪測試 ds:3EF1h 位元 2 之前；原版這裡不等硬體，加點只為讓錄製器在暫停中送鍵。三份都以結束碼 0 結束。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-battle-pause-v1` | `battle-pause-v1.txt`（`3a19c7f3f2907b514a591ec1c4bcc6c50a8ae318576166d4d3e1baede7bd8cb4`）：`gen_battle_input.py 15000 versus mix 160` 加暫停按鍵。第 100 格開頭按 Esc，該格結尾進 15DF0h；迴圈第 1 輪放開 Esc，第 2、3 輪按放 P1 的拳，第 4 輪再按 Esc 解除；第 102 格放開 Esc。停在第 161 格 | 15DF0h 4 輪；3939 同步點、574 讀取、91 按鍵；`END 273100000` | `88c28535a07bcdf31eb3ae1ea7575a2e2fb305a85a7ded44101fae01318c0280` |
| `trace-battle-demo-abort-v1` | `battle-demo-abort-v1.txt`（`56c66a6339327e0495b66b90a468f7fc329d704746e1747c1eba4e48ef56f201`）：同 battle-demo-v1 進展示，對戰第 100 格開頭按下空白鍵。鍵盤中斷把 ds:3EF1h 設成 80h，該格經過 15DF0h 一次後整場結束，回到標題選單，停在 102CAh 第 2 次 | 100 格；3571 同步點、781 讀取、1 按鍵；`END 587600000` | `ae0a8685cdc6e86f48b888e392a47ef84836c8f7fc94988894844e784165bdc2` |
| `trace-battle-draw-v1` | `battle-draw-v1.txt`（`35300a88d5f9d0b7ef7d10fc39bb861056445770fe3d0a1e61bd621b5251294b`）：選角同 select-versus-v1，對戰中兩邊都不按鍵。時間到時兩邊血量都是 124，13963h 寫平手字樣，進第 2 回合，停在第 1700 格 | 1700 格；32550 同步點、3658 讀取、23 按鍵；`END 1271800000` | `3cc6f24a6e8790d0bfc0ad1420202dff61a0ec3a64e7a403420d2b88bbbd53d2` |

- Rust 結果：三份以 `sf-replay` 與 `lockstep` 測試重播，第一次即全部相符，停在 `TraceEnd`。
- 平手核對：在 13963h（序號 33244）存下 Rust 端比較域，ds:169Ch、169Eh 都是 124，計時 ds:2F26h 為 0，勝場 0 比 0。
- 搖桿（117A3h、11827h）已依 IDA 翻譯成 `input::joystick`，證據等級為強推論。dosgolem 的 201h 埠回 FFh，代表沒有搖桿：開機偵測（1026Ch）把 ds:28h 留在 0，操作設定的校準只能以 Esc 放棄，所以控制方式 0、1 的對戰讀值無法錄製。讀值點已列入 `sites.json`（`game_port`），桌面版接上實際裝置後另行驗證。

### R4 收據：結果、接關與排行榜

四份 trace 以 `sites.json` SHA-256 `1f938a6de4f24e8668de9a7e0c96d2f6f5881e5c0dd6f7b646a4c047fb88397b` 錄製，同步點 61 個、讀取點 38 個。對戰段由 `tools/gen_battle_input.py` 加第四個參數「截止格」產生：照 15000 格產生，丟掉晚於對戰最後一格的事件。這些事件在 R3 的腳本裡從未送出，所以對戰與 R3 相同；截掉後錄製器確認腳本每一列都用上，四份都以結束碼 0 結束。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-result-versus-v1` | `result-versus-v1.txt`（`f737f38205c753dc615af3471a7b5171a7f57e45fb040b1c83fa43c3f3e68abf`）：選角同 select-versus-v1。P1 按住右、每 6 格按一次拳，P2 不按鍵。結果報紙不按鍵，等滿 360 tick 回到標題，停在 102CAh 第 2 次 | 3168 格；60815 同步點、7323 讀取、1080 按鍵；`END 2499700000` | `48d64751b3e2655c2ae4467f6f9db8a84881b747a164385b04713fb251273670` |
| `trace-result-single-continue-v1` | `result-single-continue-v1.txt`（`9be811e5fca966e1b22e73b8ea799924db3cee5257aaf315fd34759452986450`）：對戰同 battle-single-v1，P1 兩回合被擊倒。結果報紙第 20 tick 按 Enter，接關選單選再戰，回到選角再選定，停在第二場對戰入口 15D16h | 360 格；8654 同步點、911 讀取、137 按鍵；`END 526400000` | `cfd9499c491223ba3657cee2badd4858591fd8db87ec42189e2c9ce46d843345` |
| `trace-result-single-giveup-v1` | `result-single-giveup-v1.txt`（`f7ba655b2d9cf6fdcb546550070fd98122b409157f625ee59d8907382f40bd9c`）：對戰同上。接關選單按右切到放棄再按 Enter，總分扣到 1，未進榜。排行榜在 178AFh 按 Enter 略過 30 秒等待，回到標題 | 360 格；8743 同步點、907 讀取、139 按鍵；`END 555800000` | `710c8c651b8bde3f491a4d25a66c71058e604ac99921901dc383638ab96f048d` |
| `trace-result-single-name-v1` | `result-single-name-v1.txt`（`725aade84c261c2882939957388f884cf5d970a1217bedc894a5e5a13193a911`）：對戰同 battle-single-rush-v1，P1 贏第 1 回合、輸第 2、3 回合。放棄後總分 3401，排第 3 名：逐字打出祝賀文字（含上捲），在 1774Bh 輸入 S、F、倒退、K、Enter，寫回 FIGHT.CFG，排行榜按 Enter 回到標題 | 783 格；17878 同步點、255675 讀取、285 按鍵；`END 968000000` | `1f868b2628b0726d8036db54ef7f100d09213402e3c8f269bff04a31d4833f6a` |

- Rust 結果：四份以 `sf-replay` 與 `lockstep` 測試重播，第一次即全部相符，停在 `TraceEnd`。
- 決定性：雙打、續關、放棄三份先以未截止的腳本錄過一次，續關另錄過一份多一列放開的版本。比較時除去 `meta` 的輸入與 sites 雜湊行；放棄那份的未截止版停在 17538h 入口，比到該處為止。其餘逐 byte 相同。名字輸入那份只錄一次。
- 寫回內容：dosgolem 寫進 scratch 的 FIGHT.CFG 第 3 筆是名字「SK」、分數 3401。原第 3 到第 9 筆各下移一格，原第 10 筆丟棄。寫回的 224 byte 取自 ds:10h 段，該段在比較域內，之後每個同步點都比過。
- 讀取量：名字輸入那份的讀取多半在按鍵音的 5/100 秒等待（17C71h）。祝賀文字 111 字與名字輸入 5 次各等一次，共 116 次；最後的 30 秒等待在第一輪就因按鍵結束。等待迴圈每輪讀一次 DOS 時間、一次鍵盤緩衝、一次滑鼠，每次按鍵音等待平均約 730 輪。
- 翻譯範圍：結果報紙與接關選單（`result.rs`：160AAh、15ED8h、15F49h、15F7Bh、15F98h、15FE8h、16058h、1070Ah）、排行榜（`hiscore.rs`：17538h 與 178C6h–17C71h 的輔助函式）、單打與雙打的對戰後流程（`modes.rs`）。讀值新增 `dos_time`（INT 21h AH=2Ch 的 CX、DX）。各函式位址與證據等級見 `re/addresses.json`。
- 原版行為照錄：
  - 接關選單選定時，總分低字先加 1（不進位到高字），再以 32 位元扣 12000；不夠扣時總分改成「加 1 後的低字除以 100 的餘數」。再戰與放棄都扣。
  - 名字最多存 12 字，畫面上最多 21 字；超過 12 字的部分只畫不存，倒退時先抵掉只畫的字。
  - 按鍵音的等待期間按下的鍵會被等待函式取走，不會成為名字。
  - 排行榜寫回時以 3D01h 開 FIGHT.CFG，不檢查開檔結果。
- 未涵蓋：
  - 單打贏下整場與打完全部對手的結局：見下方「R4 收據：單打通關」。
  - 滑鼠路徑：結果報紙與接關選單的滑鼠按鍵、選項框的游標判斷、排行榜的畫面按鍵。錄製器尚未注入滑鼠（worklist `r1-mouse-injection`）。
  - 排行榜 30 秒等待自然逾時：每輪一筆讀取，逾時約要數十萬輪，四份 trace 都以按鍵略過。
  - FIGHT.CFG 寫回開檔失敗、SFSIGN.RSC 開檔失敗。

### R4 收據：操作設定與離開

`trace-title-config-quit-v1` 以 `sites.json` SHA-256 `1e74ba739840f9b4de750dea7cad3627eb12c41fa9d9595f7ee50f14b033ceab` 錄製，同步點 67 個、讀取點 54 個。新增同步點：設定畫面每輪的回掃等待 10B2Ah 與兩次 tick 等待 10BC5h、10BD0h；搖桿 A、B 校準等按鈕的迴圈 1085Ah、108FFh（原版這裡不等硬體，加點只為送鍵）；離開前的 10847h。新增讀取種類 `game_port`（`in al, 201h` 的 AL）。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-title-config-quit-v1` | `title-config-quit-v1.txt`（`18f1fc768c52e4557287d66441ac29bb9105a872c8dcd03535e87ebd90f43aa1`）：標題選單移到第 2 項進設定。P1 列、P2 列各選一次搖桿，進校準後按 Esc 放棄、退回鍵盤；兩列互換鍵盤組；難度選 2、0、1；四個方向鍵各在邊界循環；空白鍵不作用；在離開框按 Enter。再進一次設定以 Esc 離開，最後選第 3 項離開程式 | 10D42h 2 次、10B2Ah 270 輪、校準等待各 5 輪；1388 同步點、782 讀取、68 按鍵；`END 556144298`，程式以 4Ch 結束 | `90bce3396e26cb24033b871d418f10dacac6cabd4bfa579e9ac4c2a554253dd6` |

- Rust 結果：以 `sf-replay` 與 `lockstep` 測試重播，第一次即相符，停在 `TraceEnd`。
- 狀態核對：在 10B2Ah 第 81 輪存下 Rust 端比較域，P1、P2 控制方式（ds:1230h、1231h）為 3、2，難度（ds:1232h）1；第 131 輪難度 2、游標 10；第 161 輪難度 0、游標 8；最後一筆 P1、P2 回到 2、3，難度 1，ds:18h 為 3。
- 結束訊息：END 的回傳碼與主控台文字屬於外層的 NOKEY 與 SF.COM。SF.EXE 的離開訊息由 1060Fh 直接寫入文字模式第 0 列（屬性 1Fh），不經 DOS 主控台，也不在比較域；Rust 版以 `Halt::Exit` 帶出同一段文字。
- 翻譯範圍：設定畫面（`config.rs`：10D42h、1026Ch、10996h–10CEAh、1084Ch、108F1h）、離開程式（`boot.rs`：10826h、1083Dh、1060Fh），音效 driver 關閉（`audio.rs`：184ADh）。各函式位址與證據等級見 `re/addresses.json`。
- 原版行為照錄：
  - P1 列選到 P2 目前的控制方式時，P2 改成 3；P1 選的正是 3 時，P2 改成 2。P2 列對 P1 同理，預設改成 2，P2 選 2 時 P1 改成 3。
  - 搖桿校準失敗（按 Esc）時不回到原值：P1 列的游標跳到第 2 欄、P2 列跳到第 3 欄（鍵盤），並重新套用一次選定。
  - 上方向在第一列時加 8、下方向在第三列時減 8，左右在列內循環。
- 未涵蓋：
  - 搖桿校準成功與量測（108AEh、10956h）：dosgolem 沒有搖桿，校準只能放棄。
  - 設定畫面的滑鼠落點與按鍵（10C89h）。
  - 記憶體不足時 10793h 直接跳 1083Dh 的離開路徑。

### R4：單打通關探索

難度 0 的單打要打完 8 位對手，至少贏 16 回合；固定按鍵腳本贏不了電腦（見「R3 收據：對戰」的找打法）。`sf-explore` 先以 dosgolem trace 走到某回合的第二格，再從該處的機器快照替 P1 逐段試動作，選出擊倒對手的按鍵接到腳本後面，然後交給 dosgolem 錄到下一回合。探索只用來挑輸入，證據仍是 dosgolem 錄製加 `sf-replay` 對拍。

- 搜尋：每段 8 格。23 種動作（走、退、蹲、拳腳、跳擊、方向序列加拳腳等）各試兩種延續（不按鍵或重複同一動作），往前看 40 格。依兩方「血量減待扣」的差評分；回合在前瞻內結束時依收場規則判勝負。P1 的方向是 8 個獨立鍵（A、Z、X、C、D、E、W、Q），換方向時先放開舊鍵再按新鍵，避免 1524Ch 依放開碼位元清掉新鍵。
- 快照之後的環境讀取照 dosgolem 回答：沒有音效裝置、滑鼠不動、201h 埠回 FFh。BIOS tick 用兩條規則推算：到 `wait_tick` 同步點加 1；每格結尾 1006Dh 若 tick 仍等於 ds:22h 就加 1。
- 以既有 trace 檢查（`sf-explore <原版> <trace> --check-clock`）：回合之內兩條規則與實際讀值完全相符。回合開頭第一格比規則多 14 到 17 tick，114F2h 的亂數種子多 1 到 11 tick，隨模式、角色與勝負而變。開場字樣動畫（15CFDh）逐步重畫而不等待，dosgolem 以指令數排程計時器（每 636,085 道指令一個 tick），這段計算長度推算不出，所以每回合都由 dosgolem 錄到第二格再搜尋。
- 一場贏下後，結果報紙第 20 輪按 Enter，下一次選角第 1 輪放開。贏下一場時選角不讀 P1 按鍵：110E0h 的每輪處理見到 ds:131Eh 大於 ds:1320h，就沿用 P1 原角色，只由電腦選對手。
- 難度 1 以上，電腦提早選了後面的魔王（比它小的魔王還在名單上）時，111A0h 之後多半會重打已劃掉的魔王，到不了結局（規格 054）。電腦的選擇取決於進選角時的 BIOS tick（113E8h 設亂數種子，1102Dh 直接讀它），所以 `clear-runs/run.sh` 在這種情況把結果報紙的 Enter 延後 1 到 5 輪重錄，取第一個不是這種選法的；名單低位元組用完後對手由 111A0h 決定，不再延後。對手已從名單劃掉時以結束碼 4 停止。2 號從第 10 份、3 號從第 14 份以 `clear-runs/requeue.sh` 接續，先前的回合留在各自的 `loop-v1/`。
- P1 為 2–7 號的角色結局改用通關輔助錄製（規格 055）：`SF_ASSIST` 給定時 run.sh、finish.sh 加上 `trace_rec -assist`，前綴為 `assist-d<難度>c<角色>`，由 `clear-runs/assist-queue.sh` 依序跑。第 0 份也會在電腦先選 9 或 10 號時延後主選單的 Enter 重錄；通關輔助下最多延後 10 輪。

### R4：結局

單打打完全部對手時，1070Ah 呼叫 174FEh，依電腦難度 ds:1232h 分三條路：

| 難度 | 順序 |
|---|---|
| 0 | 製作群（173FFh）、more3.fig（1720Eh） |
| 1 | P1 角色結局（17494h）、製作群、over.fig（17294h）、more3.fig |
| 2 | 角色結局、city3.fig（17251h）、製作群、over.fig、six.fig（172E5h） |

- 角色結局 17494h 依 P1 角色號分派八段動畫：1668Bh、168B5h、169FEh、16B1Fh、16CB4h、16E30h、16FC4h、17135h，7 以上都走 17135h。
- 17494h 的曲號取 `ds:[4263h + 角色號]` 的字。表只有 8 byte，取字時高位元組是下一項，10181h 以它乘 4、乘 2 查表，取到資料段其他位置。照錄。
- 製作群把 CRTC 索引 12h（垂直顯示終點）的低位元組設成 2，逐頁以顯示起點捲動 16 頁，最後還原。dosgolem 的 `LinearScanout` 與 Rust 版的顯示欄依同一公式，兩邊都算出無效顯示。
- 等按鍵的忙碌迴圈原版不等硬體，sites.json 在迴圈開頭各加一個 `ending_wait` 同步點讓按鍵在此交付。16CB4h、16FC4h 的迴圈每輪等 2 tick 並轉色盤，按鍵在 tick 同步點交付，不另加點。
- 164D0h 開檔失敗時把錯誤碼當 handle 一直重讀，Rust 版回報 `Halt::Unported(0x164E1)`。
- 證據：三種難度的順序與 0、1、5 號的角色結局由單打通關 trace 驗證；2、3、4、6、7 號的角色結局由通關輔助的通關 trace 驗證（規格 055）。

### R4 收據：單打通關

`trace-clear-easy-v1` 以 `sites.json` SHA-256 `23928411ff7599e4e0d171cf00accea4ba6086c96006ad5b6f1c9faac09f16a5` 錄製。輸入腳本由上節的探索迴圈逐回合接成 22 份，最後一份接上結果報紙、結尾圖與排行榜的按鍵，由 `workplace/rust-remake/clear/finish.sh` 組成並從開機重錄一次。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-clear-easy-v1` | `clear-easy-v1.txt`（`bb21920d34c9716c1cf4002ce36267d24ec8746e0a86f490df0ebd6172657286`）：設定難度 0 後單打，P1 在選角按右一次選 1 號（薩爾可夫）。電腦依序選 3、0、1、7、8、9、6、4、2、10、5，P1 每場 2:0。每場的結果報紙第 20 輪按 Enter；最後一場後進結局，製作群之後的結尾圖（17228h）按 Enter；排行榜輸入 S、F 後 Enter，再按 Enter 回到標題，停在 102CAh 第 3 次（開機、設定後、通關後） | 11 場、4085 格；113128 同步點、258589 讀取、2268 按鍵；`END 7134100000` | `f833be009f4bc1d0dce30212f2c4ecf002897ce4fecce99706df04e047053e0d` |

- Rust 結果：`lockstep` 測試 `clear_easy` 第一次即相符（release 建置 138 秒）。
- 名單：難度 0 的結束條件只看名單低 8 位元（1070Ah）。8、9、10 號（三名魔王）也從名單劃掉，但不影響結束；第 11 場打完 5 號，低 8 位元全清後呼叫 174FEh。
- 覆蓋率：同一份錄製複製為 `cov-clear-easy`。

`trace-clear-hard-v1` 以同一份 `sites.json` 錄製。探索迴圈與收尾在 `workplace/rust-remake/clear-hard/`（`loop.sh`、`finish.sh`），方法與難度 0 相同，另有三處：初始腳本在設定畫面選難度 2；每回合核對 `sf-explore` 從快照讀到的電腦難度（ds:1232h）為 2；結束條件看名單低 11 位元。某組搜尋參數贏不了回合時換下一組（每段 4 到 12 格、前瞻 40 到 100 格），22 回合都由第一組（每段 8 格、前瞻 40 格）贏下。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-clear-hard-v1` | `clear-hard-v1.txt`（`7c023f3e3c3b6422d011afba40b49511dc543e71d4c898cc08138c346432c29b`）：設定難度 2 後單打，P1 選 1 號。電腦依序選 4、3、2、0、1、5、8、7、6、9、10，P1 每場 2:0，結果報紙同上。結局依序為 1 號的角色結局（等鍵點 16956h）、city3.fig（1726Bh）、製作群、over.fig（172BCh）、six.fig（172FDh），各等鍵點第 1 輪放開、第 3 輪按 Enter；排行榜同上，停在 102CAh 第 3 次 | 11 場、4188 格；115186 同步點、258866 讀取、2177 按鍵；`END 7394900000` | `0cf909886b6fd6c49c1f38207dc180536006868bf6735c8ada6a3a823f482113` |

- Rust 結果：`lockstep` 測試 `clear_hard` 第一次即相符（81 秒），顯示核對 10745 次。
- 覆蓋率：同一份錄製複製為 `cov-clear-hard`。`re/functions.json` 重產後，已翻譯 235 個中 196 個有覆蓋率命中，verified 206；比只有難度 0 時多 12 個：17494h、1 號的角色結局 168B5h 與它的 5 個輔助、八段角色結局共用的 1654Eh、city3（17251h）、over（17294h）、six（172E5h）與 six 用的 1657Ch。未命中的都寫明原因。

難度 1 由 `workplace/rust-remake/clear-runs/` 的通用腳本錄製：`run.sh <難度> <角色>` 探索，`finish.sh` 接上結局與排行榜的按鍵後從開機重錄，`queue.sh` 依序處理多名角色並以 sf-replay 對拍。角色 4、6 的結局等鍵迴圈沒有專用同步點，`finish.sh` 先錄一次，數出第一次讀鍵盤緩衝之前 `wait_ticks`（1A2A1h）的次數，再決定按鍵的交付點。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-clear-d1c0-v1` | `clear-d1c0-v1.txt`（`b25e0f177b6f676aca275c4007dcf94b57ae84bafdf943d392b17fc77bb37978`）：設定難度 1 後單打，P1 選 0 號（斬）。電腦依序選 1、7、0、2、6、8、9、4、3、5、10，P1 每場 2:0，22 回合都由第一組參數贏下，結果報紙同上。結局依序為 0 號的角色結局（等鍵點 167BFh）、製作群、over.fig（172BCh）、more3.fig（17228h），各等鍵點第 1 輪放開、第 3 輪按 Enter；排行榜同上，停在 102CAh 第 3 次 | 11 場、4264 格；114504 同步點、258814 讀取、2927 按鍵；`END 7235300000` | `fcb1c72617c67598a0c2f1377e7ff08ea5f5216f1df1f727f46e9affb9b5d814` |

- Rust 結果：sf-replay 與 `lockstep` 測試 `clear_d1c0` 第一次即相符，顯示核對 10640 次。
- 覆蓋率：同一份錄製複製為 `cov-clear-d1c0`。`re/functions.json` 重產後，已翻譯 235 個中 203 個有覆蓋率命中，verified 213；多出的 7 個是 0 號的角色結局 1668Bh 與它的 5 個輔助，以及附帶圖 142C0h（0 號在對戰中用到的招式第一次走到）。結局類未命中的只剩 P1 為 2–7 號的六段角色結局。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-clear-d1c5-v1` | `clear-d1c5-v1.txt`（`9f14001291cbd2e691578658bc44e2dce3a8d2250002b090d6103c39d6346467`）：設定難度 1 後單打，P1 選 5 號，未用通關輔助。電腦依序選 0、7、8、5、6、9、10、1、2、3、4，魔王照 8、9、10 的順序。結局依序為 5 號的角色結局（等鍵點 16EBBh）、製作群、over.fig、more3.fig；排行榜同上，停在 102CAh 第 3 次 | 11 場、6505 格；159738 同步點、263456 讀取、3763 按鍵；`END 9406800000` | `957218f85893b5d9e6938be39fa0f443f87662323b246b444165bfca105995bf` |

- Rust 結果：sf-replay 與 `lockstep` 測試 `clear_d1c5` 第一次即相符，顯示核對 13091 次。
- 覆蓋率：`cov-clear-d1c5`。重產後已翻譯 235 個中 207 個有覆蓋率命中，verified 217；多出的 4 個是 5 號的角色結局 16E30h 與它的 3 個輔助（16DB1h、16DD6h、16DFBh）。
- 2 號沒有通關：電腦第 6 場以游標提早選了魔王 10 號，名單用完後 111A0h 一直給已打敗的 10 號，到不了結局；第 16 場第二回合贏下後總分超過 655359，計分畫面在 13C17h 除法溢位。使用者於 2026-12-09 決定照實機 DOS 處理：對拍改用補上 MS-DOS 預設處理的 dosgolem 專用副本，原版與 Rust 都印出 Divide overflow 並結束程式，`trace-clear-d1c2-overflow-v1` 從開機到結束逐點一致（收據與證據見[規格 054](054-dos-divide-overflow.md)）。`clear-runs/run.sh` 加上檢查：電腦選到已劃掉的魔王時以結束碼 4 停止該角色。

### R5：桌面前端

`crates/sf-desktop` 分兩層：

| 檔案 | 內容 |
|---|---|
| `host.rs` | `Desktop<P: Platform>` 實作 `Host`：同步點等待（見「速度模型」）、讀值、輸入交付；`Platform` 提供時間、等待與畫面輸出 |
| `clock.rs` | BIOS tick（1193182 / 65536 Hz）、回掃（25.175 MHz / 359200）與 DOS 時間的整數換算 |
| `bios_kbd.rs` | INT 9 仍是 BIOS 時的鍵值表與 15 鍵環形緩衝（IBM PC/AT 公開規格，美式鍵盤） |
| `keyboard.rs` | 實體鍵換掃描碼第 1 組，含 E0 前綴與 500 ms／每秒 10.9 次的自動重複 |
| `mouse.rs` | INT 33h 位置、按鍵與回呼遮罩；座標為 640×200 虛擬座標 |
| `screen.rs` | 依 `Vga::geometry` 掃出 320×200 RGB，4:3 置中縮放，外圍畫邊框色 |
| `virtual_platform.rs`、`real_platform.rs` | 虛擬時鐘（測試）與實際時鐘（視窗執行緒經通道送輸入） |
| `sound.rs` | 音效請求的資料讀取與發聲：SMF 解析與逐軌循環的定序器、Compact PCM 的趟次與四位元解碼、播放控制值、混音 |
| `audio_out.rs` | cpal 0.18 預設輸出裝置、SoundFont 尋找與背景載入、錯誤訊息節流、離開時限時關閉 |
| `main.rs` | winit 0.30 視窗、softbuffer 0.4 點陣輸出；F11 全螢幕，其餘鍵依 `keymap.rs` 送給遊戲 |

按鍵在同步點交給遊戲；INT 9 是 BIOS 時，讀取當下到達的鍵直接進 BIOS 緩衝。滑鼠位置隨時更新，回呼在同步點交付，連續的滑鼠事件合併為一次回呼。遊戲連續讀取超過 256 次而不經同步點時視為忙碌輪詢（如排行榜等 30 秒），每次讀取讓出 1 ms。視窗失焦時放開全部按鍵與滑鼠鍵。

音訊：呼叫層（`sf_game::audio`，規格 050）把請求交給 `Host::audio`：初始化音樂、初始化數位、播放曲子、停止曲子、播放 PCM、關閉。桌面 Host 在請求當下從遊戲記憶體複製曲子或 PCM，轉成 `Sound` 經通道送給 cpal 的音訊執行緒，之後遊戲覆寫緩衝不影響播放中的聲音。

- 音樂：初始化請求值的低位元組 1–6 為開，數位以請求值非 0 為開。SMF（tick 計時）以 rustysynth 1.3.8 即時合成；各軌遇 FF 2F 各自回到起點（18945h），FF 51 改速度。SoundFont 依序找環境變數 `SF_SOUNDFONT`、執行檔旁、`/usr/share/sounds/sf2/` 的 `FluidR3_GM.sf2`，與規格 050 用的是同一檔（Debian fluid-soundfont-gm 3.1-5.3，SHA-256 `74594e8f…1cb0`，MIT）。找不到時只有 PCM。
- PCM：樣本由 1981Eh 依 197CEh 設定的三個庫段選取。記錄 +1Bh 為長度、+20h 起為資料；第一趟從 +21h 起，之後各趟從 +20h，長度 0 不發聲（19A0Fh）。四位元先高後低，8000 Hz，值 n 換成 (n−7.5)/8，線性內插到裝置取樣率。重複次數 0 為無限，否則取低位元組，0 當 256。
- 播放控制（199AEh–199D5h，三個裝置函式相同）：3 先停再播，播放中的是 3 時只接受 3；4 在播放中忽略；0、2 先停再播；1 排入佇列，上限 8 個。原版在 1、2 讓遊戲等，見「刻意不照做」。
- 混音：音樂增益 0.6、PCM 0.5，相加後截在 ±1。
- 輸出：預設裝置，要求每次回呼約 20 ms（48 kHz 為 960 畫格；ALSA 的緩衝是兩個週期），裝置不接受或沒給範圍時用裝置預設。合成器在載入 SoundFont 的背景執行緒建好，再送進音訊執行緒。

`tests/audio.rs` 以虛擬時鐘從入口跑 60 秒（標題與展示對戰）：曲子 3 首、PCM 請求 50 個，全部有 Compact PCM 表頭，沒有讀不出的請求；展示對戰的 48 個請求中控制值 0 有 27 個、1 有 2 個、3 有 19 個。以 48 kHz 離線合成，峰值 0.823、削波 0，標題 RMS 0.099、展示對戰 RMS 0.091。同一測試量回呼內的耗時：命令處理最長 0.03 ms，每 10 ms 一塊的合成最長 1.9–3.4 ms，60 秒音訊合計 0.55–0.92 秒（測試機負載下）。合成器原本在回呼內建立，該次命令耗時 5.68 ms，因此移出。

建置與測試都在 Docker：`tools/docker/desktop.Dockerfile`（`sf-rust-desktop:1.99.1-bookworm-r2`：Linux 建置依賴、mingw-w64、Xvfb、xdotool；r2 加入 PulseAudio 與 ALSA 的 pulse 外掛）與 `tools/docker/wine.Dockerfile`（`sf-rust-wine:noble-r1`，Wine 9.0；bookworm 的 Wine 8.0 沒有 Rust 標準庫需要的 bcryptprimitives.dll）。`tools/desktop/gui_smoke.sh` 在 Xvfb 以 XTest 鍵盤事件走正常路徑：視窗出現、標題截圖、閒置進展示對戰（以 1P 生命條判斷）、按鍵中止回標題、左鍵選離開、Enter 後以 0 結束，最後核對原版目錄雜湊不變。Linux 原生與 Windows（Wine）兩份收據都通過，存在 `workplace/rust-remake/desktop-smoke/`。Wine 容器沒有音訊裝置，程式報告沒有聲音後照常從啟動走到離開（`windows-audio-v2`），這是沒有裝置時的路徑。Wine 不能代替 Windows 真機驗收。

Linux 的 gui_smoke 另起私有 PulseAudio null sink，遊戲經 ALSA 的 pulse 外掛輸出，parec 錄 monitor，量標題與展示對戰兩段。定版程式連跑 4 次（`desktop-smoke/linux-audio-buf1`–`buf4`）都通過：標題 RMS 0.102–0.103、展示對戰 RMS 0.073–0.170（展示的角色隨機），削波 0。兩路相加後可能超過 1：音樂乘增益後峰值約 0.62、PCM 為 0.5，同時接近峰值時就會超過。輸出因此經軟膝限幅（`sound.rs` 的 `limit`）：絕對值 0.9 以下原樣，超過的部分以 tanh 收斂，在 1.3 以內轉成 16 位元都不到 32767。離線合成的峰值 0.823 與先前各次 gui_smoke 展示對戰的峰值（0.53–0.86）都在 0.9 以下，不受影響；限幅後的 HD 收據 `desktop-smoke/linux-limiter-hd-v1` 削波 0（該次展示峰值 0.828，沒有觸到限幅）。錄到的是程式實際送出的聲音，不能代替喇叭與人耳。

- 斷音：測試容器限 2 顆 CPU，PulseAudio 伺服器、Xvfb 與截圖處理都在容器內。用裝置預設緩衝時，7 次中 4 次回報欠載，5 次有 11–101 ms 的全零段；其中 3 次另有 `snd_pcm_avail_delay` 反覆回 EIO（206 到 2048 次以上），EIO 與全零段的時點不對應，之間聲音照常。改為每次回呼約 20 ms 後，4 次中 1 次回報欠載，2 次有 29–40 ms 的全零段，沒有 EIO。部分全零段沒有對應的欠載回報，可能出在伺服器端；斷音與 EIO 的原因都沒有和測試環境分離，實機的情形未知。
- 錯誤訊息：同一訊息只印第 1、2、4、8…次。
- 離開：改版途中第一次錄音（v1）按 Enter 後 15 秒內沒有結束，當時沒有記錄執行緒狀態；之後 11 次未重現。離開時主執行緒只在關閉音訊串流時等其他執行緒：cpal 要 join 音訊執行緒並關閉裝置。關閉因此移到另一執行緒，最多等 2 秒〔強推論：卡住當時的等待點沒有取得〕。gui_smoke 逾時會記下各執行緒的等待點與程式輸出。

macOS：`tools/docker/osxcross.Dockerfile`（`sf-rust-osxcross:1.99.1-sdk15.5-r1`，工具鏈取自 crazymax/osxcross:15.5-debian；映像含 Apple SDK，只供本機使用，不推送、不匯出）與 `tools/desktop/build_macos.sh` 建出 x86_64 與 arm64，以 lipo 合成 universal。靜態檢查寫進 `workplace/rust-remake/desktop-build/macos/check.txt`：兩種架構、最低系統 11.0、SDK 15.5，arm64 有 LC_CODE_SIGNATURE，動態依賴只有 `/usr/lib` 與 `/System/Library`（含 CoreAudio、AudioToolbox）；universal 檔 SHA-256 `0eb8d2a3…8b35`。Linux 上無法執行 macOS 程式，真機啟動與發聲未驗。

## 已知差異

### 刻意不照做

- 音效裝置：桌面 Host 對裝置偵測回 0、PCM 忙碌回 0，與對拍環境相同，聲音由 `Host::audio` 的請求另外發出。有裝置的實機上，遊戲會等音效：控制值 1 在 198C3h 等前一段播完，控制值 2 在 19AA9h 等這一段播完，101D6h 載入下一個 PCM 前等播完。桌面版都不等，控制值 1 改為排入佇列。有裝置的分支沒有對拍收據，照做會讓遊戲時序離開已驗的路徑。

### 對拍環境與桌面環境不同

- dosgolem 沒有音效裝置，driver 偵測回 0，driver 全程不啟動。桌面版同樣回報沒有裝置（見「刻意不照做」），遊戲只走對拍過的分支。音效依規格 050 只在呼叫層對齊。
- 進入點前空閒記憶體的殘值由 trace 的 `I` 記錄給出，全部 trace 相同：runtime 線性 1158Ch 起的 `30 01`。桌面版沿用這組值（`sf_desktop::INITIAL_MEMORY`），真機的殘值未查證。
- INT 9 是 BIOS 時，dosgolem 不送 IRQ1，按鍵直接進 BIOS 鍵盤緩衝；真機由 BIOS 的 INT 9 放進同一個緩衝。兩者對比較域沒有差別，緩衝本身不在比較域。dosgolem 這條路徑也不更新 BDA 的 Shift 旗標（0040:0017h），錄製器自行追蹤 Shift；IDA 清單中 SF.EXE 沒有任何指令引用 0040:0017h。桌面版的 `bios_key` 依 IBM BIOS 鍵盤表與 Shift 狀態把掃描碼換成字元。
- 排行榜以 INT 21h AH=2Ch 的 DOS 時間等待（17C71h）。dosgolem 的時間是固定起點加 BIOS tick 數乘 5.493 百分之一秒，隨指令數前進；真機隨實際時間前進。對拍時讀到的時間由 trace 給出。桌面版的 BIOS tick 從主機的 UTC 時刻換算起點，之後隨實際時間前進，DOS 時間由同一計數換算；只影響亂數初值與相對等待。
- 排行榜寫回 FIGHT.CFG（17792h）。dosgolem 寫進每份錄製各自的 scratch 目錄；Rust 版寫進寫入層，原版目錄不動，`replay()` 要求寫入層一開始是空的。
- dosgolem 的遊戲埠 201h 沒有接裝置，讀值固定 FFh：四軸單穩態一直在計時、四個按鈕都沒按。開機偵測（1026Ch）因此判定沒有搖桿，設定畫面的校準只能以 Esc 放棄，搖桿的量測與對戰讀值錄不到。桌面版目前同樣回 FFh（沒有搖桿）；接實際裝置屬第二期的手把工作。
- dosgolem 的 INT 10h AH=12h BL=36h（關閉、恢復畫面更新）不做事。製作群每頁先關閉再恢復；Rust 版記在 `vga.refresh_enabled`，不在比較域。桌面版依 VGA 序列器 01h 位元 5 的公開規格，在關閉期間整個畫面為黑色。
- dosgolem 的 INT 33h AX=0 不移動游標，初值 (0,0)。真實滑鼠驅動程式重設後的游標位置尚未查證。標題選單每輪以游標位置判斷落點，初值若在選項框內會改選；桌面版依 Microsoft Mouse 公開規格把重設後的游標放在畫面中央 (320, 100)〔強推論：未以實機驅動程式查證〕；這個位置在標題選單的四個選項框外，不會改選。
- 鍵盤：灰色鍵在 NumLock 開啟或按住 Shift 時，實機鍵盤會另送假 Shift（E0 2A、E0 AA 等），遊戲的 1524Ch 會把其中的 2Ah、AAh 當成 P1 的左 Shift。桌面版不送假 Shift，等同 NumLock 關閉且沒按 Shift 時的實機。Pause、Print Screen 與 Windows 鍵不送給遊戲，F11 留給前端切換全螢幕。

- 除法例外：Go 版使用的 dosgolem 對未裝處理常式的 INT 0 記一筆後返回，遊戲照常往下跑。Rust 對拍改用補上 MS-DOS 預設處理的專用副本，原版與 Rust 都印出 Divide overflow 並結束程式（[規格 054](054-dos-divide-overflow.md)）。實機上 SF.EXE 掛的 INT 8、INT 9 沒有還原，之後的行為不模型化。

### remake-owned

- 音效 driver 的硬體時序：依 MPU-401、PIT、喇叭的公開規格近似。
- 桌面版的發聲：音樂以 FluidR3_GM 合成（不是原機音源），PCM 線性內插到裝置取樣率，音樂與 PCM 的增益 0.6、0.5，兩路相加後絕對值超過 0.9 的部分以 tanh 軟膝限幅，控制值 1 的佇列上限 8 個，每次回呼約 20 ms。
- 桌面版的錯誤處理：音訊錯誤訊息的節流（同一訊息印第 2 的冪次），離開時關閉音訊最多等 2 秒。
- 桌面版的忙碌輪詢讓出時間（1 ms）與判定門檻（連續 256 次讀取），以及鍵盤自動重複在批次交付時的時刻：真機的忙碌迴圈不讓出處理器，這些值不影響遊戲狀態的演進順序，只影響處理器用量與按鍵到達的同步點。
- 桌面版回合開場與收場每格一次回掃（約 14.3 ms）：原版這兩段不等硬體，速度隨處理器；取值依據見「速度模型」。

## 權利

原版檔案、記憶體快照、trace 內的原版 bytes 只留本機 `workplace/rust-remake/`。Git 只收程式、位址索引、比較域與同步點定義，以及不含原版內容的文件。`SF.COM` 補丁 bytes 在執行時從玩家的原檔解密取得。
