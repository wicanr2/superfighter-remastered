# 054：除法溢位由 DOS 結束程式

狀態：dosgolem 專用副本、Rust 核心與對拍限定 CONFORMED（P1 為 2 號的一條路徑）；桌面版的說明畫面只做編譯與單元檢查，READY。上層規格見 [051](051-rust-native-core.md)。使用者於 2026-12-09 決定照實機 DOS 處理。

## 範圍

8086 的 `div`、`idiv` 在除數為 0 或商超過目的暫存器寬度時觸發 INT 0。程式沒有裝自己的 INT 0 處理常式時，由 DOS 的預設處理接手。本規格規定對拍基準 dosgolem 與 Rust 版在這種情況下的行為，以及 SF.EXE 走到這裡的路徑。

## 原始事實

| 事實 | 證據 | 等級 |
|---|---|---|
| MS-DOS 開機時把 INT 0 設為 `DIVOV` | MS-DOS 4.0 原始碼 `v4.0/src/DOS/MSINIT.ASM`：`MOV WORD PTR DS:[0],OFFSET DOSGROUP:DIVOV` | 已證實（原始碼） |
| `DIVOV` 經主控台印出 `DIVMES`，再跳 `ctrlc_abort` | 同上 `v4.0/src/DOS/CTRLC.ASM` 第 350–362 行：切到 DOS 的輔助堆疊，`CALL OutMes`（寫到 BCON），`JMP ctrlc_abort` | 已證實（原始碼） |
| `DIVMES` 是 CR LF「Divide overflow」CR LF | `v4.0/src/DOS/MSDOS.SKL` 與 `v4.0/src/MESSAGES/USA-MS.MSG`：`13,10,"Divide overflow",13,10` | 已證實（原始碼） |
| `ctrlc_abort` 以 EXIT、AL=0 結束程式，標為 Ctrl-C 中止 | `CTRLC.ASM` 第 343–346 行：`MOV AX,(EXIT SHL 8) + 0`、`MOV DidCTRLC,-1`、`transfer COMMAND` | 已證實（原始碼） |
| 計分畫面 13C0Eh 以 `div bx`（bx = 10）拆 6 位數，迴圈起點 13C17h | IDA 清單 v4：`loc_13C17`，`loop loc_13C17` | 已證實（運算元） |
| 總分大於 655359 時第一次除法的商超過 FFFFh | 被除數 dx:ax 是 32 位元總分，商要放進 ax | 已證實（運算元） |
| SF.EXE 沒有裝 INT 0 處理常式 | 補丁版 dosgolem 只在 INT 0 向量仍是預設時走到新分支；2 號的錄製以該分支結束（見「收據」） | 已證實（執行） |

出處：github.com/microsoft/MS-DOS，commit `2d04cacc5322951f187bb17e017c12920ac8ebe2`，MIT 授權。本專案只引用行為、行號與個別指令。

## 正常玩家路徑

單打的對手由電腦以選角游標挑選。名單 ds:12B6h 開局為 FFFFh，打敗的對手由 16376h 劃掉；電腦的游標停在名單內的任何角色都可以選，包括魔王 8–10 號（1102Dh）。難度 0 劃掉一般角色 0–7 號就進結局，難度 1 以上要劃掉 0–10 號（1070Ah）。

難度 1 以上，八名一般角色打完（名單低位元組為 0）後，111A0h 以「名單高位元組低 3 位元的 1 個數 n」設對手為 11 − n。這個算法假設魔王依 8、9、10 的順序被打敗。電腦先選了 9 號或 10 號時，算出的對手是已經打敗的魔王，打贏也不會清掉剩下的位元，於是一直重打同一名魔王，到不了結局。〔強推論（翻譯）；執行收據見下〕

每贏一回合，計分畫面把剩餘時間與血量換成獎分加進總分，再以 13C0Eh 畫出總分。重打的回合讓總分持續增加，超過 655359 時 13C17h 的第一次除法溢位，程式被 DOS 結束。

## 行為契約

| 層 | 行為 |
|---|---|
| dosgolem（Rust 對拍專用副本） | INT 0 向量仍是預設 stub 時，主控台加上 CR LF「Divide overflow」CR LF，再以結束碼 0 結束目前的程式，與 INT 21h AH=4Ch 同一條路徑。程式裝了自己的處理常式時照舊交給它 |
| Rust 核心 | `sf_machine::dos::divide_overflow()` 回傳 `Halt::Exit("\r\nDivide overflow\r\n")`；13C17h 在商溢位時呼叫它 |
| 對拍 | 原版在最後一個同步點之後結束程式時，trace 的 `END` 是 dosgolem 的離開錯誤，末尾是主控台輸出。Rust 以 `Halt::Exit` 結束、記錄全部用完、且結束訊息正是主控台的結尾，重播才算相符（`sf_trace::same_exit`） |
| 桌面版 | 遊戲結束後視窗不關，顯示「Divide overflow」與說明，Esc 或關閉視窗離開；音效靜音 |

dosgolem 的補丁只放在 `workplace/rust-remake/dosgolem-oracle`。Go 版的 `workplace/dosgolem-source` 與它的清單不變，所以 Go 版建置的逐檔核對照舊成立。

| 檔案 | 職責 |
|---|---|
| `rust-remake/tools/oracle/prepare_dosgolem.py` | 逐檔核對 Go 版副本與清單，複製成對拍專用副本，套用補丁與回歸測試，寫出清單 |
| `rust-remake/tools/oracle/dosgolem-divide-overflow.patch` | `internal/dos/dos.go` 的差異，必須與工具產生的相同 |
| `rust-remake/tools/oracle/run.sh` | 對拍工具改用專用副本 |

## 刻意不照做

| 項目 | 實機 | 本專案 |
|---|---|---|
| 訊息畫在畫面上 | 主控台經 BIOS 以 8×8 字型畫在 mode 13h 的畫面上 | dosgolem 只記在主控台字串；Rust 版不畫，桌面版另以說明畫面顯示 |
| 結束類型 | INT 21h AH=4Dh 回報 AH=1（Ctrl-C 中止） | 不模型化，回報 AH=0 |
| 程式掛上的中斷 | SF.EXE 掛的 INT 8、INT 9 沒有還原，指向已釋放的記憶體，之後的行為依機器而定 | dosgolem 照它的結束流程；桌面版直接停止遊戲 |
| 音效 | driver 沒有關閉 | 桌面版靜音 |

## 驗證

- dosgolem 副本的回歸測試 `TestDivideOverflowDefaultHandler`：預設向量時以 0 結束且主控台以訊息結尾；程式自己設了 INT 0 向量時由它處理。另跑 `internal/dos`、`internal/cpu`、`oracle` 既有測試。
- `sf-trace` 單元測試 `exit_matches_console_tail`。
- 收據：見下。桌面版在容器內編譯；說明畫面的實際顯示沒有走到（要打到總分超過 655359）。

## 收據

錄製用 `rust-remake/tools/oracle/run.sh`，dosgolem 是 `workplace/rust-remake/dosgolem-oracle`：來源 `/home/anr2/cht/dosgolem` commit `f79eab6db8c64a524a06535e53e5d32b0bbcf7c8`，母清單 `workplace/dosgolem-patched-manifest.json`（`d79cc85bc1ce29dbe54c19e7857a9ac07b2e3a1754fb342632ead9e36e619fc3`），補丁 `acfbd92c80adc7adf3790b79cbf4a936419a85d6b4356bbc76bd7ebbf6d663ae`，副本清單 `e8cf72e0d2905c1134bb89a6cdeb81b7a9af54e39eea532d9c5db213d0568b71`（1720 檔，含回歸測試）。

| trace | 輸入與路徑 | 內容 | SHA-256 |
|---|---|---|---|
| `trace-clear-d1c2-overflow-v1` | `clear-d1c2-overflow-v1.txt`（`5b9b50a26fbfbd2a60816560076d15a443ab9f67183a6c403cf8e7bac220563e`）：設定難度 1 後單打，P1 選 2 號，對戰按鍵由 sf-explore 逐回合產生。電腦依序選 6、5、4、7、2、10、8、3、0、1，名單剩 9 號（ds:12B6h = FA00h）後 111A0h 一直給 10 號。P1 贏下全部 32 回合；第 16 場第二回合贏下後的計分畫面在 13C17h 除法溢位 | 對戰 5225 格；142665 同步點、11860 讀取、3093 按鍵；`END 8802532410 error: 程式呼叫 int 21h AH=4Ch 離開，回傳碼 0`，主控台以 CR LF「Divide overflow」CR LF 結尾，錄製器結束碼 0 | `74531639b6e871d91366b41443a387c791c328cbe500261a50d6d083d01032e6` |

- Rust 結果：`lockstep` 測試 `divide_overflow_d1c2` 第一次即相符。最後一個同步點之後 Rust 在 13C17h 以 `Halt::Exit` 結束，記錄全部用完，結束訊息是主控台的結尾；顯示核對 14386 次。
- 第一次錄製的輸入多一行第 16 場結果報紙的 Enter，錄製器因「輸入腳本未用到」以結束碼 1 收尾；Rust 對那份 trace 同樣相符。刪掉該行後重錄，即上表。
- 第 11 到 16 場開打時名單都是 FA00h：16 場的對手中 10 號出現 7 次，9 號一次都沒有，與「正常玩家路徑」一節的推論一致。
