# 055：通關輔助（只供結局路徑的錄製）

狀態：dosgolem 錄製端、Rust 核心與對拍限定 CONFORMED（2、3、4、6、7 號的難度 1 通關，見「收據」）。上層規格見 [051](051-rust-native-core.md)。使用者於 2026-12-09 指示「鎖定 hp 修改攻擊力 加速通關」。

## 範圍

P1 為 2、3、4、6、7 號的難度 1 角色結局由通關輔助錄製。正常探索每個角色約 4–5 小時：每一回合都要從開機重錄，2、3 號另外遇到電腦提早選魔王的原版缺陷（規格 054）。通關輔助只改對戰中的傷害，讓搜尋更快找到勝法、每回合更短，用來錄出走到各角色結局的 trace。

- 只用在 trace 錄製與對拍：`trace_rec -assist`、`sf-trace` 依 trace 的 `meta assist` 套用。
- 桌面版沒有開關，原版檔案不改。
- 正常玩家路徑的通關仍以既有的一般 trace 為準：1 號難度 0、1 號難度 2、0 號難度 1；5 號難度 1 的一般探索仍在跑。

## 規則

| 設定 | 規則 |
|---|---|
| `lock-p1` | P1 受到的非零傷害改為 0 |
| `p2-min=N` | P2 受到的非零傷害小於 N 時改為 N |

本輪使用 `lock-p1,p2-min=124`。124 是生命初值（1160Fh），P2 任何一次命中都倒地。

介入點與練習模式相同（Go 版規格 032、本專案 [Rust 練習模式](../../rust-remake/crates/sf-game/src/training.rs)）：15C95h（受擊方 P1）與 15C1Ch（受擊方 P2）的 `add cx, [16A0h／16A2h]` 之前，暈眩已用原傷害累加，改的是這次要加進待扣傷害的 `cx`。

- dosgolem：`OnCall` 在該指令執行前觸發，以 `SetRegs` 改 CX（[trace_rec](../../rust-remake/tools/oracle/trace_rec/main.go)）。
- Rust：[`assist::damage`](../../rust-remake/crates/sf-game/src/assist.rs) 在 [`combat::damage`](../../rust-remake/crates/sf-game/src/combat.rs) 的同一位置，接在練習模式之後。

兩條規則對同一個值冪等。IRQ0、IRQ1 在這一步搶先時，指令沒有執行，IRET 回到同一位址後掛鉤會再觸發一次；套兩次的結果必須與一次相同。

## 錄製與對拍

- trace 表頭多一行 `meta assist lock-p1,p2-min=124`。沒有這行時全部關閉，既有 24 份 trace 不受影響。
- 探索腳本 `clear-runs/run.sh`、`finish.sh` 在 `SF_ASSIST` 給定時加上 `-assist`，名稱前綴改為 `assist-d<難度>c<角色>`，輸入腳本第 3 行註記設定。
- 探索與對拍用 `clear-assist/bin` 的 sf-explore、sf-replay，與正在跑的一般探索分開。

## 證據界線

- 用通關輔助錄的 trace 只證明：在同一份輔助規則下，Rust 與原版逐點一致，以及結局、製作群、排行榜等通關後的流程。
- 對戰的傷害與勝負與原版不同，不能當作正常玩家路徑的收據；覆蓋率與文件註明是輔助路徑。
- 結局只取決於 P1 角色與難度（174FEh），與對戰經過無關〔強推論（翻譯）〕。

## 已知影響

- 每回合的獎分最多為 99×100（剩餘時間）加 124×100（血量）＝ 22300。十一場各兩回合共 22 回合，總分最多約 490600，不會在計分畫面除法溢位（門檻 655359，規格 054）。
- 電腦選對手的方式不變。2、3、4、6 號都遇到提早選魔王，由 run.sh 延後主選單或結果報紙的 Enter 處理（規格 051 R4）。

## 驗證

6 號從開機錄到第一回合結束後一格（`assist-d1c6-r1`，trace SHA-256 `6b2f02cc68d03dee13e8030955c6124117f53878e7d127752aa3500d9096f7b4`，留在本機 `workplace/rust-remake/clear-assist/probe-v1/`）：

| 檢查 | 結果 |
|---|---|
| 第一回合長度 | 22 格倒地（一般探索的回合多為數百格） |
| `sf-replay`，保留 `meta assist` | 同步點 3651 個全部相符、讀取 457、按鍵 39，停在 trace 結尾 |
| `sf-replay`，刪掉 `meta assist` | 第 2107 個同步點（12202h）program 區不同 |

第二項證明兩端套同一份規則後一致，第三項證明規則確實改變了結果。這一份的第一個對手是 9 號，因此改為從頭以延後主選單 Enter 的方式重跑，不沿用。

## 收據

由 `clear-runs/assist-queue.sh` 以 `lock-p1,p2-min=124` 錄製，輸入腳本在 `rust-remake/re/inputs/assist-d1c<角色>-v1.txt`，trace 與覆蓋率錄製留在本機 `workplace/rust-remake/oracle/`。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-assist-d1c2-v1` | `assist-d1c2-v1.txt`（`7ea88806f52596186b035c260400524d53e1abd1a3ce32ef2c63882d42f5797b`）：設定難度 1 後單打，P1 選 2 號。電腦依序選 6、5、7、2、4、8、9、3、10、1、0；第 1 場贏下後電腦先選了 9 號，結果報紙延後 1 輪重錄後改選 5 號。結局依序為 2 號的角色結局（等鍵點 16A89h）、製作群、over.fig、more3.fig，排行榜輸入名字後回到標題，停在 102CAh 第 3 次 | 11 場、528 格；55396 同步點、251459 讀取、153 按鍵；`END 4902800000` | `aee47a1127edf139f1bc762cc8f6538e4d68b5e7789c7f755ba344c5d1eb8588` |
| `trace-assist-d1c3-v1` | `assist-d1c3-v1.txt`（`985d152e4b637ad337b5848fa0c8bd6cc40b6c6e3d666eac2ddf47de4494ebbc`）：同上，P1 選 3 號。電腦依序選 5、7、4、3、6、8、9、2、10、0、1；第 1 場贏下後電腦先選了 10 號，結果報紙延後 1 輪重錄後改選 7 號。結局依序為 3 號的角色結局（等鍵點 16B99h）、製作群、over.fig、more3.fig，排行榜同上 | 11 場、526 格；54649 同步點、251536 讀取、153 按鍵；`END 4747600000` | `62c18fa60dafe3ea2ca102c3083996d9419d2cf341249ec4d53c53ed64623d0c` |
| `trace-assist-d1c4-v1` | `assist-d1c4-v1.txt`（`444c346898d4bf50e265cbfb114b65bad14e7fae88d3519199ec85919d4ea1cf`）：同上，P1 選 4 號。電腦依序選 4、7、3、5、8、9、10、6、0、2、1；第 1 場贏下後電腦先選了 10 號，結果報紙延後 3 輪後改選 7 號；第 2 個對手贏下後先選了 9 號，延後 2 輪後改選 3 號。結局依序為 4 號的角色結局、製作群、over.fig、more3.fig，排行榜同上 | 11 場、545 格；55249 同步點、251495 讀取、175 按鍵；`END 4832800000` | `8243a3de3e2bfdba868034a7867a762e8f3a8adaebe4b5d9932bf19fc093ade8` |
| `trace-assist-d1c6-v1` | `assist-d1c6-v1.txt`（`6b22bdb5e6bf4fc509e1bece3afdfa0036ba74e1d4c335ea329d179f9458995d`）：同上，P1 選 6 號。電腦依序選 0、3、5、7、8、6、4、2、9、10、1；主選單第 60 輪按 Enter 時第一個對手是 9 號，延後 1 輪後改為 0 號；第 6 個對手贏下後先選了 10 號，結果報紙延後 1 輪後改選 4 號。結局依序為 6 號的角色結局、製作群、over.fig、more3.fig，排行榜同上 | 11 場、564 格；55932 同步點、251574 讀取、183 按鍵；`END 4841100000` | `10f296eb052c0f1fdc1c31f62ae31da8c43c497c8b98b8eb0f1f6e326d88b9b8` |
| `trace-assist-d1c7-v1` | `assist-d1c7-v1.txt`（`69a39afe99d434bf78a06d5bef2ac9c88d2fd2291c7fb768896a2f679e5a850e`）：同上，P1 選 7 號。電腦依序選 6、3、7、8、9、10、0、5、1、2、4，魔王照 8、9、10 的順序，沒有延後重錄。結局依序為 7 號的角色結局（等鍵點 171C0h）、製作群、over.fig、more3.fig，排行榜同上 | 11 場、508 格；58359 同步點、251384 讀取、185 按鍵；`END 4794600000` | `1c07d3a90b4318c50f367872482b23b2d97e0389a20edd726f0c8f6495744e9b` |

- 2 號：sf-replay 與 `lockstep` 測試 `assist_d1c2` 相符，顯示核對 8212 次；`cov-assist-d1c2` 新命中 2 號的角色結局 169FEh 與 3 個輔助（1697Fh、169A4h、169C9h）。`classify_functions.py` 讓一般錄製優先：一般錄製走過的函式不以通關輔助的錄製為首次使用。
- 3 號：sf-replay 與 `lockstep` 測試 `assist_d1c3` 相符，顯示核對 8148 次；`cov-assist-d1c3` 新命中 3 號的角色結局 16B1Fh 與 2 個輔助（16AB2h、16AE7h）。
- 4 號：sf-replay 與 `lockstep` 測試 `assist_d1c4` 相符，顯示核對 8182 次；`cov-assist-d1c4` 新命中 4 號的角色結局 16CB4h 與 6 個輔助（16BC2h、16BE4h、16C0Dh、16C32h、16C57h、16C7Ch）。4 號結局的等鍵迴圈沒有自己的同步點，每輪經 wait_ticks（1A2A1h）兩次後讀鍵盤緩衝 16D8Ch；finish.sh 先不送結局按鍵錄一次探測，數出第一次讀 16D8Ch 之前 1A2A1h 共 4302 次，再依此接上按鍵。
- 6 號：sf-replay 與 `lockstep` 測試 `assist_d1c6` 相符，顯示核對 8242 次；`cov-assist-d1c6` 新命中 6 號的角色結局 16FC4h 與 5 個輔助（16EE4h、16F06h、16F42h、16F67h、16F8Ch）。等鍵迴圈同 4 號沒有自己的同步點，探測數出第一次讀 17091h 之前 1A2A1h 共 4281 次。
- 7 號：sf-replay 與 `lockstep` 測試 `assist_d1c7` 相符，顯示核對 8593 次；`cov-assist-d1c7` 新命中 7 號的角色結局 17135h 與 3 個輔助（170B6h、170DBh、17100h）。至此 `re/functions.json` 結局類的函式全部命中。
