# vendor

本目錄放本專案改過的第三方 crate。工作區的 `Cargo.toml` 以 `[patch.crates-io]` 指向這裡，並把本目錄排除在工作區成員之外。

## winit 0.30.13

規格 056 A3 的 Android 手把需要。上游 winit 0.30.13 把 Android 的每個 MotionEvent 都當成觸控，手把的 HAT 十字鍵與類比扳機的軸值會丟掉；手把按鍵則混在鍵盤事件裡。

| 項目 | 內容 |
|---|---|
| 上游 | crates.io `winit-0.30.13.crate`，SHA-256 `a6755fa58a9f8350bd1e472d4c3fcc25f824ec358933bba33306d0b63df5978d`，與改用本目錄前 `Cargo.lock` 記的 checksum 相同 |
| 授權 | Apache-2.0，條款全文見 `winit/LICENSE` |
| 改動 | 兩個檔，完整差異見 [winit.patch](winit.patch)；改過的地方都有「superfighter-remastered 補丁」註解。其餘檔案與 `.crate` 解開的內容逐檔相同 |
| 影響範圍 | 只有 Android 的輸入處理與 Android 專用的擴充 trait；Windows、macOS、Linux 的程式不變 |

改動內容：

- `src/platform_impl/android/mod.rs`
  - 來源屬搖桿類（`AINPUT_SOURCE_CLASS_JOYSTICK`）的 MotionEvent 不再轉成觸控，改送 `DeviceEvent::Motion`。送的軸是 X、Y、HAT_X、HAT_Y、LTRIGGER、RTRIGGER、BRAKE、GAS，軸號用 Android 的 `AXIS_*`。
  - 來源含 `AINPUT_SOURCE_GAMEPAD` 的按鍵改送 `DeviceEvent::Button`，按鈕號是 Android 按鍵碼，不送 `KeyboardInput`。按下與放開各送一次，自動重複不送；音量鍵照上游的處理。這些事件標為已處理，系統不會把 BUTTON_B 轉成返回鍵。
- `src/platform/android.rs`：新增 `DeviceIdExtAndroid::android_device_id`，取得 `DeviceId` 對應的 Android 輸入裝置編號，用來比對 `InputDevice.getDeviceIds()` 查到的手把。

換 winit 版本時，取新版 `.crate` 解開成 `winit/`，在本目錄以 `patch -p1 < winit.patch` 重套，再更新上表的版本與雜湊。重新產生差異時，以 `.crate` 解開的原檔為 `a/winit`、本目錄的為 `b/winit`，執行 `diff -ruN a/winit b/winit` 並去掉檔頭時間。
