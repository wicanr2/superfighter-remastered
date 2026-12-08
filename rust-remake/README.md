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
| `crates/sf-machine` | 平台模型：1 MiB 記憶體、VGA、DOS 配置與檔案、MZ 載入、雜湊、同步介面 |
| `crates/sf-game` | SF.EXE 的可讀翻譯；`launcher.rs` 重現 SF.COM 對遊戲的補丁與 INT 62h |
| `crates/sf-trace` | 讀 dosgolem trace、重播環境值、逐同步點比對；`sf-replay` 命令列工具 |
| `re/addresses.json` | 位址的附加語意與證據等級 |
| `re/compare-domain.txt`、`re/sites.json` | 比較域與同步點，錄製器與 Rust 共用 |
| `tools/ida/` | IDA 9.4 補建入口、全量清單匯出、常駐記憶體切片反組譯 |
| `tools/re/dump_func.py` | 依清單印出函式，位址查詢併入同一份輸出 |
| `tools/oracle/` | dosgolem 端：trace 錄製器、開機狀態、函式覆蓋率、補丁寫入與常駐記憶體探針 |
| `tools/diff_dump.py` | 同一同步點兩端比較域的逐 byte 差異 |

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

對戰的按鍵腳本由 `tools/gen_battle_input.py` 產生，以對戰每格開頭 15D9Fh 計格：

```sh
rust-remake/tools/py.sh rust-remake/tools/gen_battle_input.py 15000 versus > rust-remake/re/inputs/battle-versus-v1.txt
rust-remake/tools/oracle/run.sh trace_rec trace-battle-versus-v1 -stop-at 114B5 -budget 12000000000 \
  -input /project/rust-remake/re/inputs/battle-versus-v1.txt
```

錄製器每秒約 280 萬指令，一場兩回合的雙打約 14 分鐘；Rust 重播同一份 trace 約一到兩分鐘。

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

探針、IDA 匯出與 trace 都含原版內容，只放 `workplace/rust-remake/`。

## 現況

R2 完成：Rust 從進入點跑到標題選單，52 個同步點與 dosgolem 逐 byte 相同。R3 的完成條件已達：標題選單（閒置逾時、鍵盤選擇）、選角（雙打、單打電腦對手、密技、展示），以及雙打、單打（輸與贏回合後的計分畫面）、展示四場對戰到整場結束，共十份 trace 逐點相同。R4 進行中：雙打結果報紙到回標題、單打落敗後的接關（再戰、放棄）與排行榜（未進榜、進榜輸入名字），四份 trace 逐點相同。尚未完成：單打贏下整場後打下一位的 trace、結局、標題選單第 2、3 項、滑鼠路徑、對戰中的 Esc 暫停與搖桿。
