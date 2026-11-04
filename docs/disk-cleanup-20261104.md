# 2026-11-04 本機磁碟清理

使用者要求只留必要檔案以節省硬碟，並裁定舊版交付只留清單與文字收據。這次沒有改遊戲程式、素材或版本。

## 結果

- 刪除 `dist-all` 六個舊版的封包、影片與截圖，共 2,174 檔，釋放 8.60 GiB。專案由 20 GB 降到 12 GB。
- 涉及版本：v.0.1.0、v.0.1.1、v.0.2.0、v.1.0.0、v.1.0.1、v.1.0.2。各版目錄留下 `SHA256SUMS` 與文字驗收收據。
- v.1.0.3 全部保留。

## 保留

- `workplace` 沒有變動。10-26 的封存檔 `workplace/maintenance-evidence-20261026.tar.gz` 與 `tools/archive-workplace.py` 仍可還原。
- 原版資料、`workplace/orig`、`workplace/bin`、`workplace/cache`、IDA 資料庫與文件直接連到的檔案都在原位。

## 驗證

- v.1.0.3 的 `SHA256SUMS` 8 項，清理前後雜湊都相符。
- 計畫內的路徑全部移除，受版控檔案刪除數為 0。
- 文件與程式的路徑引用沒有指向已刪檔案。

沒有重跑產品測試，因為程式與 `workplace` 都沒有變動。

## 限制

舊版的完整包與 `patch` 封包已不在本機。v.0.1.0 與 v.1.0.0 在 GitHub 有 tag 與 Release，引擎包可從 Release 取得。v.0.1.1、v.0.2.0、v.1.0.1、v.1.0.2 沒有 tag，封包無法取回，要重打得先從 Git 歷史找出對應 commit。

## 紀錄

逐檔清單與執行工具在本機 `workplace/cleanup-20261104/`，不進版控。作業在一次性非 root Docker 容器內執行，容器以 `--rm` 收尾，沒有動 Docker 映像或 volume。

10-26 留下的 `AGENTS.md`、`CONTEXT.md`、`WORKLIST.md`、`WORKLOG.md` 修改與 `tools/archive-workplace.py` 仍未提交，這次也沒有一併提交。
