# 2026-11-04 本機磁碟清理

使用者要求只留必要檔案以節省硬碟，分兩輪裁定做法。這次沒有改遊戲程式、素材或版本。專案由 20 GB 降到 11 GB。

## 結果

| 項目 | 檔數 | 釋放 |
|---|---:|---:|
| 第一輪：`dist-all` 六個舊版的封包、影片與截圖 | 2,174 | 8.60 GiB |
| 第二輪：v.1.0.3 的 smoke、promo 內 `user-data` HD 素材副本 | 231 | 184.5 MB |
| 第二輪：歷史文字收據壓縮封存 | 13,435 | 淨 402.4 MB |
| 第二輪：相同檔案改為硬連結 | 22 個路徑 | 144.8 MB |

第一輪涉及 v.0.1.0、v.0.1.1、v.0.2.0、v.1.0.0、v.1.0.1、v.1.0.2。各版目錄留下 `SHA256SUMS` 與文字驗收收據。

## 保留

- v.1.0.3 的八個封包、影片與驗收紀錄。
- 10-26 的封存檔 `workplace/maintenance-evidence-20261026.tar.gz` 與 `tools/archive-workplace.py`，仍可還原。
- 原版資料、`workplace/orig`、`workplace/bin`、`workplace/cache`、`workplace/release-v1-runtime`、`flow-study-v1` 的 `runtime`、`source`、`v103-bin`、IDA 資料庫，以及文件或程式直接連到的檔案。

## 冷資料封存

歷史 JSON 與文字收據已壓入 `workplace/cold-evidence-20261104.tar.gz`，共 13,435 檔，由 416.4 MB 壓到 14.0 MB。索引為同名 `.index.jsonl.gz`，含每檔路徑與 SHA-256。

要讀這些收據或重跑相關舊工具前先還原。在工作樹根目錄執行：

```sh
docker run --rm --network none -u "$(id -u):$(id -g)" --memory 2g --cpus 2 --pids-limit 32 \
  --log-opt max-size=10m --log-opt max-file=3 \
  -v "$PWD:/home/anr2/cht/快打至尊/superfighter-remastered" python:3.13-slim python -I \
  /home/anr2/cht/快打至尊/superfighter-remastered/workplace/cleanup-20261104/round2/round2.py \
  restore 快打至尊 --prefix workplace/flow-study-v1/v103-software-boss-8
```

可用 `--path` 指定單檔，`--destination` 指定其他目錄。省略 `--path` 與 `--prefix` 時還原全部。工具拒絕覆寫內容不同的既有檔案。

## 驗證

- v.1.0.3 的 `SHA256SUMS` 8 項，清理前後雜湊都相符。
- 封存檔先解到獨立目錄，13,435 檔逐檔核對 SHA-256、權限與時間戳記，原檔也未變動，通過後才刪散檔。之後另抽兩檔做部分還原，雜湊相符。
- 硬連結 22 個路徑都與基準檔同 inode。
- 受版控檔案刪除數為 0。文件與程式的路徑引用沒有指向已刪或已封存的檔案。

沒有重跑產品測試，因為程式沒有變動，而且本專案的 Go 測試沒有讀取 `workplace`。

## 限制

- 舊版的完整包與 `patch` 封包已不在本機。v.0.1.0 與 v.1.0.0 在 GitHub 有 tag 與 Release，引擎包可從 Release 取得。v.0.1.1、v.0.2.0、v.1.0.1、v.1.0.2 沒有 tag，封包無法取回，要重打得先從 Git 歷史找出對應 commit。
- 部分相同檔案現在是硬連結，要原地修改先複製成獨立檔案，否則其他路徑會跟著變。

## 紀錄

逐檔清單與工具在本機 `workplace/cleanup-20261104/`，不進版控。作業在一次性非 root Docker 容器內執行，容器以 `--rm` 收尾，沒有動 Docker 映像或 volume。

10-26 留下的 `AGENTS.md`、`CONTEXT.md`、`WORKLIST.md`、`WORKLOG.md` 修改與 `tools/archive-workplace.py` 仍未提交，這次也沒有一併提交。
