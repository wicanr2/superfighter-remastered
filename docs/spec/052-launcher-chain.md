# 052：正常啟動鏈對 SF.EXE 的影響

狀態：開機到標題選單 CONFORMED；招式比對與對戰迴圈的補丁語意 READY，待 R3 對拍。上層規格見 [051](051-rust-native-core.md)。

## 範圍

`PLAY.BAT` 先執行 `nokey /y`，再執行 `sf`。DOS 先找到 `SF.COM`；它解密自身、掛上 INT 10h 與 INT 62h，再 EXEC `SF.EXE`。本規格只記錄 `SF.EXE` 看得到的效果，以及 Rust 版如何重現。兩支啟動程式的解壓、反除錯與等待不逐指令翻譯。

## 原始輸入

| 檔案 | 大小 | SHA-256 |
|---|---|---|
| `SF.COM` | 876 | `f194ff7cce7975aabff3f8ec5f92a8b0ca2db0368c33ed29aba7bd7b70f6392e` |
| `NOKEY.EXE` | 1,220 | `5757324e9e4cebeda2527b60c3f04fc8628c2a67aba6123282e57eea1a1e8b8c` |
| `SF.EXE` | 60,702 | `24b23d41c5fe6015d211b601e44b4e030677363f7232adcf9999c9ddd80d8300` |

## 證據來源

| 工具 | 用途 | 輸出（只留本機） |
|---|---|---|
| `rust-remake/tools/oracle/patch_probe` | dosgolem 跑正常鏈，從 SF.EXE 進入點監看 01B90h–09E2Ah 的寫入到標題選單，另記中斷向量與 PSP 鏈 | `workplace/rust-remake/oracle/patch-v1/` |
| `rust-remake/tools/oracle/resident_dump` | SF.EXE 進入點與標題選單時，存下 0–1B8Fh 的常駐記憶體 | `workplace/rust-remake/oracle/resident-v1/` |
| `rust-remake/tools/ida/disasm_blob.py` | IDA 9.4 反組譯常駐記憶體切片（檔案本身是密文或壓縮碼） | `workplace/rust-remake/ida/launcher/` |
| `rust-remake/tools/re/dump_func.py` | 列出補丁位置所在的 SF.EXE 函式並附位址索引語意 | 終端輸出 |

## SF.EXE 進入時的環境

| 項目 | 值 | 等級 |
|---|---|---|
| PSP | SF.COM 0159h；SF.EXE 01A9h，父 PSP 0159h，環境段 01A1h | 已證實（記憶體） |
| 常駐掛勾 | INT 21h → 0110:005F（NOKEY）；INT 10h → 0159:0204、INT 62h → 0159:030E（SF.COM） | 已證實（向量表） |
| SF.EXE 讀的向量 | 只有 1、8、61h，都屬自己的音效 driver | 已證實（IDA 全部 `int` 指令） |
| SF.EXE 讀 PSP | 只把 ds:0Ah 存的 PSP 段用於 SETBLOCK，不讀環境與命令列 | 已證實（IDA） |
| SF.EXE 呼叫 NOKEY 安裝檢查 | 沒有 AX=2521h 的呼叫 | 已證實（IDA） |

進入 SF.EXE 前約 907 萬指令，含 566,117 次 INT 21h AH=2Ch。這段時間只影響進入時的 BIOS tick，對拍時由 trace 交付；呼叫者未逐一歸屬。

## SF.COM

### 解密

偏移 0111h 起的迴圈以 0100h–0130h 的 49 byte 為金鑰，從 046Bh 往下逐 byte XOR 到 0131h。金鑰索引從 0130h 往下走，每 31h byte 重新開始。迴圈只設 CL，進入時 CH 為 0（DOS 啟動 COM 時 CX=00FFh）。

驗證：容器內 Python 與 Rust `launcher::decrypt` 的結果，和進入點的常駐記憶體比較只差 31 byte，位於 011Dh–0130h、0207h–0209h、0335h–0346h。其中 0207h–0209h 是執行時存入的舊 INT 10h 向量。補丁來源 02C3h–02F7h 逐 byte 相同。等級：已證實。

### INT 10h 掛勾（0159:0204，sub_1794）

1. 不是 AX=1200h、BL=36h（恢復畫面更新）就轉交 BIOS。
2. 以返回位址 IP 檢查 CS:IP+2874h 與 CS:IP+28F2h 都是 013Ah（`cmp al,[bx+di]` 的 bytes）。
3. 判斷版本：CS:004Ah 為 36B3h 時 bx=0；CS:0050h 為 36B3h 時 bx=6；都不是就轉交。
4. 片段內三個 DS 位移（SF.COM 0x2DB、0x2DF、0x2E7）各減 bx。
5. 依下表寫入 SF.EXE，再把 0204h 的 `jmp short` 位移改成 0，之後每次都直接轉交 BIOS。

本版第一次符合條件的呼叫是校準函式結尾 100B6h 的 INT 10h，返回 IP 為 00B8h，bx=6。

### 補丁表（本版，bx=6）

| SF.COM 來源 | 長度 | SF.EXE（IDA） | 原版 | 補丁後 |
|---|---|---|---|---|
| 02C3h | 11 | 12929h、129A7h | 招式比對的 `jmp short` 與 `cmp al,[bx+di]` | `mov al,0FFh` 與 `int 62h`，依回傳值決定是否符合 |
| 02CEh | 30 | 10050h | 校準函式開頭 | 10050h 讀 BIOS tick；10059h 把 tick 存 ds:22h 並遞增 ds:1Ah；10064h 等到 tick 不等於 ds:22h |
| 02ECh | 4 | 15D9Fh | 對戰迴圈的 `inc word ds:1Ah` | `call 10059h` |
| 02F0h | 6 | 15E36h | `mov cx,ds:22h; loop $` | `call 10064h` |
| 02F6h | 1 | 13F2Dh | 計時遞減 `and ax,7` | `and ax,0Fh` |
| 02F7h | 1 | 11639h | 檢查 ds:64Eh | 檢查 ds:650h |
| 字組 1FEBh | 2 | 100BCh | 致命錯誤的 `int 33h` | `jmp short` 到 100DDh 的 `retn` |

寫入的 64 byte 與 dosgolem 寫入監看逐 byte 相同。等級：已證實。各列對遊戲的意義：

| 效果 | 依據 | 等級 |
|---|---|---|
| 對戰每格開始記下 BIOS tick，結束時等 tick 改變。處理不超過一個 tick 時，每個 BIOS tick 恰好一格 | 補丁後指令 | 已證實 |
| 計時器每 16 格遞減一次（原為 8 格） | 指令 | 已證實 |
| 致命錯誤函式 100B9h 直接返回；15E8Fh、15E98h 的檢查與開檔失敗都不再結束程式 | 指令 | 已證實 |
| 11631h 改看 ds:650h（洗牌結果）決定是否呼叫 1814Ah | 指令 | 已證實；1814Ah 的用途未知 |

### INT 62h（0159:030E，sub_189E）

AL 為實際輸入，DS:[BX+DI] 為期待輸入，SI 為歷史索引。

1. AL 為 FFh 或等於期待值：符合。
2. 期待值為 5 或 6，且 AL 等於 DS:[BX+DI+1]：SI 加一後符合。
3. 其他：AL=0（不符）。
4. 符合時 SI 為 0 回 AL=1，否則回 2。呼叫端以 1 重設歷史索引，取代原本的 `test si` 判斷。

等級：已證實（指令）。對招式手感的影響在 R3 實測。

## NOKEY.EXE

INT 21h 掛勾做兩件事：

- AX=2521h、BX=1792h 時回 BX=9217h，供安裝檢查。
- 第一次 AH=3Dh 開檔時，若返回 IP 為 00E9h，且呼叫端 CS:80E5h 為 01BBh、CS:80E7h 為 A000h，就把自己的一段 bytes 寫進遊戲並停用此檢查。

本版開檔指令在 100EDh，返回 IP 為 00EFh；CS:80E5h 是程式碼 `74 9E`。兩個條件都不成立，而且不會改變，所以 NOKEY 不影響本版。寫入監看也沒有 NOKEY 的寫入。等級：已證實。

## Rust 版作法

| 項目 | 作法 |
|---|---|
| 來源 | `sf_game::launcher::SfCom::load` 從玩家原版目錄讀 `SF.COM`，核對 SHA-256 後解密；補丁 bytes 不收進本專案 |
| 寫入時機 | `boot::calibrate` 結尾以 AX=1200h、BL=36h、返回 IP 00B8h 呼叫 `launcher::int10`，照第 2 到 5 步檢查並寫入 |
| 記憶體 | 寫入相同 bytes，比較域保持逐 byte 一致 |
| 補丁後的函式 | 依補丁後語意翻譯。`files::fatal_error` 在補丁後直接返回；開檔失敗後的原版路徑（100F4h、1018Fh）尚未翻譯，Rust 版停在 `Unported` |
| INT 62h | `launcher::int62`，供 R3 的招式比對使用 |
| NOKEY | 不建模，理由見上節 |
| 進入點前空閒記憶體的殘值 | 對拍時由 trace 的 `I` 記錄給出；桌面版取同一組值，R5 定案 |

## 驗證

| 項目 | 結果 |
|---|---|
| 開機到標題選單 | trace-boot-v2（SHA-256 `2674e15d…`，99 筆，52 個同步點與 47 次讀取），Rust 重播 52 點全部相同，停在 102CAh |
| 反向對照 | 未寫補丁時第 48 號同步點（1A373h，第一次淡入等待）程式區不同，差異恰為上表 10 段 64 byte |
| 決定性 | 同一錄製器跑兩次，trace 逐 byte 相同 |
| 單元測試 | `launcher::tests` 驗 INT 62h 四種分支與解密的金鑰循環 |

## 限制

- INT 62h、對戰迴圈與計時器的補丁語意只靠指令閱讀，R3 對拍後才升 CONFORMED。
- 開檔失敗後的路徑未翻譯。
- 只支援上表三個 SHA-256。其他版本由 `SfCom::load` 或 `Machine::new` 拒絕。
