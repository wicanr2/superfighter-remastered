# Rust 版真機與手把驗收清單

對應 `rust-remake/worklist.json` 的 `r5-real-machines` 與 `phase2-gamepad-device`。這兩項只能在實體機器上做，容器內的 Linux、Wine 煙霧測試與 macOS 靜態檢查不能代替。

## 封包

用 `dist-all/v.2.0.1-20261210/full-local/` 的完整包。包內含原版資料，只在自己的機器上用，不上傳、不轉給別人。

| 平台 | 檔案 | SHA-256 |
|---|---|---|
| Windows x86_64 | `Superfighter-Rust-v.2.0.1-20261210-windows-x86_64-full-local.zip` | `d489a666d27e47204f6769a3b763930a0dfc31b7765c06e20b10ea85014b2ef5` |
| macOS（Intel 與 Apple Silicon 共用） | `Superfighter-Rust-v.2.0.1-20261210-macos-universal-full-local.zip` | `0b63e6668accc0674f0004c2c0e4571928213e6ceaf185fe82d71d53fc735239` |

複製到測試機後先核對雜湊：Windows 用 `certutil -hashfile <檔名> SHA256`，macOS 用 `shasum -a 256 <檔名>`。

包內 `README-zh-TW.txt` 有一段過時：寫著結局難度 1、2 與八段角色結局沒有對拍。實際上都已對拍，下一版封包會更正。這段只是說明文字，不影響測試。

## 每台機器

Windows、macOS Intel、macOS Apple Silicon 各做一次。

1. 解壓縮。macOS 第一次開啟時，在 Finder 對 `Superfighter Rust.app` 按右鍵選「打開」，或在終端機執行 `xattr -dr com.apple.quarantine "Superfighter Rust.app"`。程式未簽章，這一步是預期的。
2. 啟動：Windows 執行 `sf-desktop.exe`，macOS 開啟 `Superfighter Rust.app`。看到標題畫面，聽得到標題音樂。
3. 在標題不按鍵，等展示對戰開始。聽對戰音樂、語音與打擊音效，注意有沒有破音、斷音或畫面與聲音不同步。
4. F12 切到 HD 再切回原貌，F11 切全螢幕再切回。
5. 鍵盤打一場：標題選「單打」，選一名角色，與電腦打到分出勝負。P1 的鍵是 QWE／A D／ZXC 八方向、Tab 拳、左 Shift 腳。
6. 回到標題選「結束」，程式正常關閉。
7. 再啟動一次。啟動時程式會逐檔核對 125 個原版檔案的大小與 SHA-256；能正常進到標題、沒有出現「原版資料與已驗證的版本不同，無法啟動」的說明畫面，就表示上一輪沒有改到原版資料。

## 手把

任一台機器做即可，有兩種連線方式就各做一次。按鍵名稱依 gilrs 的標準配置：West 是 Xbox 的 X、PlayStation 的方塊；South 是 Xbox 的 A、PlayStation 的叉。

1. 藍牙手把先在作業系統配對。程式開著時接上手把。
2. 在標題用方向鍵選「單打」，按 South 確認。對戰外 South 等於 Enter。
3. 選「斬」進入對戰。試八個方向、West 拳、South 腳，以及方向加攻擊。
4. R1、R2、L1、L2 依序出斬的四招。其他角色的四格可以設定，但不會出招。
5. 對戰中按 Start 暫停，再按一次恢復。
6. 對戰中拔掉 USB 線或關掉藍牙，再接回。斷線期間角色不能自己一直移動或出招；接回後能繼續操作。
7. 按 F10 開設定面板，F8 換到「手把／角色四格」頁，確認看得到手把名稱與指派給哪位玩家。Esc 關閉。

有兩支手把時，另選「雙打」，確認兩支手把各自操作一名玩家、不會互相干擾。

## 回報

每台機器回報一段，例如：

```
平台：macOS 15.x，Apple M2（或 Windows 11 23H2，CPU／顯示卡型號）
封包 SHA-256 核對：相符
啟動、展示對戰、單打一場、結束：通過／失敗（寫在哪一步、畫面上出現什麼）
聲音：標題音樂、對戰音樂、語音與音效都正常／有問題（描述）
重開後原版資料核對：正常進到標題
手把：型號、USB 或藍牙；選單、對戰、四招、Start、斷線重連各自通過或失敗
```

失敗時附截圖或錄影最有幫助。設定與排行榜在 Windows 的 `%APPDATA%\superfighter-rust`、macOS 的 `~/Library/Application Support/superfighter-rust`；不需要附原版資料。
