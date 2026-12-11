# Rust 版真機與手把驗收清單

對應 `rust-remake/worklist.json` 的六項人工驗收：桌面的 `r5-real-machines`、`phase2-gamepad-device`，以及 Android 的 `android-a1-device`、`android-a3-pad-lifecycle`、`android-a4-hd`、`android-a5-package`（見文末「Android」）。這些只能在實體機器上做，容器內的 Linux、Wine 煙霧測試、macOS 靜態檢查與 Android 模擬器都不能代替。

## 封包

用 `dist-all/v.2.1.1-20261211/full-local/` 的完整包。包內含原版資料，只在自己的機器上用，不上傳、不轉給別人。

| 平台 | 檔案 | SHA-256 |
|---|---|---|
| Windows x86_64 | `Superfighter-Rust-v.2.1.1-20261211-windows-x86_64-full-local.zip` | `3ee5e7da259ae8612d3835cb209400a2b61ced829e4e223e5589c08deab4cfe9` |
| macOS（Intel 與 Apple Silicon 共用） | `Superfighter-Rust-v.2.1.1-20261211-macos-universal-full-local.zip` | `24c32d9272134b9ffcc594b8df9c345cbc22400eeda14105c093af69ec39bd29` |

複製到測試機後先核對雜湊：Windows 用 `certutil -hashfile <檔名> SHA256`，macOS 用 `shasum -a 256 <檔名>`。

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

## Android

一支 arm64 手機依序做完下面四段，就涵蓋 Android 的四項。有平板時可另做第 1 段，平板會改用疊在畫面下方兩角的觸控配置。

### 封包

在 `dist-all/v.2.1.1-20261211/`。兩個 APK 的套件名都是 `io.github.wicanr2.superfighter`，以本機除錯金鑰簽章。

| 種類 | 檔案 | SHA-256 |
|---|---|---|
| full-local（含原版，只裝在自己的手機） | `full-local/Superfighter-Rust-v.2.1.1-20261211-android-arm64-full-local.apk` | `f37cb69f203207a2889ac8e89f673f30e059f5c2bb46a25fa2799a2ff387f41f` |
| engine（不含原版） | `patch/Superfighter-Rust-v.2.1.1-20261211-android-arm64-engine.apk` | `c18e6290a31dacba342700f2fc1ff321048c67273bd2cae6eb3a744701dda2b2` |

安裝方式二選一：

- 電腦裝 Android platform-tools，手機開啟 USB 偵錯，執行 `adb install -r <檔名>`。
- 把 APK 複製到手機，用檔案管理員開啟，依提示允許安裝未知來源的應用程式。

### 1. 啟動、聲音與觸控（android-a1-device、android-a5-package）

1. 安裝 full-local 並啟動。第一次啟動會先解出原版資料、SoundFont 與 HD 素材，之後看到標題，聽得到標題音樂。
2. 在標題不按任何按鈕，等展示對戰開始。聽對戰音樂、語音與打擊音效，注意有沒有破音或斷音。
3. 用十字鍵選「單打」，按「腳」確認。對戰外「腳」等於 Enter。
4. 選一名角色與電腦對戰。試八個方向、拳、腳、同時按方向與攻擊、斜方向，以及 1 到 4 的快捷（選斬時依序出四招）。留意按鈕大小與位置好不好按。
5. 輸掉後在接關畫面選「放棄」。進入輸入名字的畫面時，應該跳出系統軟鍵盤。

### 2. HD 速度（android-a4-hd）

1. 進單打對戰後，按左上的選單鈕，選「練習模式（開／關）」。電腦會停著不動，計時也停住。
2. 原貌畫面待 40 秒以上。從選單選「原貌／HD 切換」切到 HD，待 40 秒以上，再切回原貌待 40 秒。HD 可能要過幾秒才出現。
3. 取回速度紀錄：`adb pull /sdcard/Android/data/io.github.wicanr2.superfighter/files/stderr.log`。程式每 20 秒寫一行，記錄這段時間的每秒對戰格數與 HD 重畫耗時，整個檔案附在回報即可。

### 3. 手把與切到背景（android-a3-pad-lifecycle）

1. 藍牙手把先在系統設定配對。對戰中試方向、West 拳、South 腳、R1／R2／L1／L2 四格快捷，以及 Start 暫停再繼續。按鍵名稱同桌面版的「手把」一節。
2. 對戰中拔掉 USB 線或關掉手把的藍牙，再接回。斷線期間角色不能自己一直移動或出招；接回後回到原來的玩家，能繼續操作。
3. 有兩支手把時選「雙打」，第 2 支應操作 2P，兩支不互相干擾。
4. 對戰中按 Home 鍵切到背景，這時應該沒有聲音。回到遊戲後畫面是暫停，按右上的暫停鈕或手把的 Start 繼續，比賽接著進行、不重新開始。

### 4. engine 包（android-a5-package）

1. 先解除安裝。這會清掉 full-local 解出的原版資料，engine 才看得出缺資料。
2. 安裝 engine 並啟動，應出現說明畫面，寫明原版資料要放的位置。
3. 可選：依說明畫面放入原版的 125 個檔案後重新啟動，應進到標題。Android 11 起要經電腦 USB 傳檔或 `adb push`。

### Android 回報

```
機型、Android 版本：例如 Pixel 7（Android 15）
APK SHA-256 核對：相符
1. 啟動與聲音：通過／失敗；觸控按鈕好不好按、哪裡不順；軟鍵盤：有出現／沒有
2. HD 速度：附 stderr.log
3. 手把：型號、USB 或藍牙；對戰、四格、Start、斷線重連、雙打、切背景各自通過或失敗
4. engine：說明畫面有出現／沒有
```

失敗時附螢幕截圖或錄影最有幫助。
