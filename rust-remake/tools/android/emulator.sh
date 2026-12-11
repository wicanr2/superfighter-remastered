#!/usr/bin/env bash
# 容器內模擬器測試（由 tools/android/build.sh emulator 呼叫，需要 /dev/kvm）。
# 每次新建 AVD 並冷開機：android-35 google_apis x86_64、無視窗、無音訊裝置、軟體 GPU。
# AVD 設成沒有實體鍵盤（hw.keyboard=no），和一般手機一樣；有實體鍵盤時輸入法不顯示軟鍵盤。
# 安裝 APK（預設 test；環境變數 SF_APK_KIND 可改 engine 或 full-local）後從啟動器的入口啟動。沒有輸入腳本時不送任何輸入，定時截圖到 watch 秒；
# 再取回程式的 stderr.log、logcat 與行程狀態。輸出在 /work/android/<版號>/emulator-<UTC 時刻>/。
#
# 輸入腳本（第二個參數，/project/rust-remake/ 之下的相對路徑）每行「秒 動作 參數」，秒數從啟動起算，
# # 起頭的行是註解。座標是螢幕像素（橫向 2400×1080），以 adb shell input 注入，只有單指：
#   tap x y [毫秒]   在 (x, y) 按住後放開（預設 150 毫秒）
#   down x y、up x y 單獨按下、放開
#   shot 名稱        截圖為 shot-名稱.png
#   pull 名稱        取回 App 存檔目錄（內部儲存的 files/）的檔案到輸出目錄
#   ime 名稱         輸入法狀態（dumpsys input_method）存成 ime-名稱.txt
#   dumpsys 服務 名稱 dumpsys 該服務，存成 dumpsys-名稱.txt
#   key 鍵碼         adb shell input keyevent，例如 HOME
#   launch           再從啟動器的入口啟動（程式已在執行時切回前景）
#   padopen 號碼     以 Android 的 uinput 指令接上一支虛擬 USB 手把（名稱「SF Test Pad 號碼」）：
#                    按鍵 304 A、305 B、307 X、308 Y、310–313 L1／R1／L2／R2、314 Select、315 Start、
#                    316 Mode；軸 0、1 左搖桿（-32768–32767）、9 GAS、10 BRAKE（0–255）、16、17 HAT（-1–1）。
#                    碼是 Linux evdev 的，Android 照 Generic.kl 換成按鍵碼與軸
#   padkey 號碼 碼 值  按鍵按下（1）或放開（0）
#   padaxis 號碼 碼 值 軸的新值
#   padclose 號碼    拔掉這支手把（關掉 uinput 的輸入，指令結束時裝置移除）
#   sync 上限 文字    等程式的 stderr.log 出現「文字」（不含空白），最多「上限」秒；之後各行的秒數改從找到的時刻起算。
#                    第一次啟動要先解出 APK 內附的檔案，等多久看主機負載，所以第一個操作前先 sync
# 秒數寫 pre 的行在啟動前執行：
#   pre push 檔案 名稱  把 /work/檔案 放進 App 存檔目錄，改成 App 的擁有者
# 安裝後以 adb root 讓 adbd 以 root 執行（google_apis 映像可以），才能讀寫 App 的內部儲存。
# 主機負載高時 System UI 常無回應，系統的對話框會擋住觸控並讓程式失焦，所以開機後設定
# hide_error_dialogs 不顯示當機與無回應的對話框；各程式的 ANR 改由 logcat 取出，存成 anr.txt。
set -euo pipefail
watch="${1:-120}"
script="${2:-}"
if [ -n "$script" ]; then
  script="/project/rust-remake/$script"
  test -f "$script" || { echo "缺輸入腳本 $script" >&2; exit 2; }
fi
version="$(tr -d '[:space:]' < /project/rust-remake/VERSION)"
pkg=io.github.wicanr2.superfighter
kind="${SF_APK_KIND:-test}"
apk="/work/android/$version/$kind/superfighter-$version-android-$kind.apk"
test -f "$apk" || { echo "缺 $apk，先跑 build.sh apk $kind" >&2; exit 2; }
out="/work/android/$version/emulator-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$out"
export ANDROID_USER_HOME=/tmp/android-user ANDROID_AVD_HOME=/tmp/avd ANDROID_EMULATOR_HOME=/tmp/android-user
mkdir -p "$ANDROID_USER_HOME" "$ANDROID_AVD_HOME"
echo no | avdmanager create avd -n sf -k "system-images;android-35;google_apis;x86_64" -d pixel_6 --force > "$out/avd.txt" 2>&1
sed -i '/^hw\.keyboard *=/d' "$ANDROID_AVD_HOME/sf.avd/config.ini"
echo "hw.keyboard=no" >> "$ANDROID_AVD_HOME/sf.avd/config.ini"
cp "$ANDROID_AVD_HOME/sf.avd/config.ini" "$out/avd-config.ini"
emulator -version | head -1 > "$out/emulator-version.txt"
emulator -avd sf -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics -gpu swiftshader_indirect \
  -memory 3072 -cores 3 -accel on > "$out/emulator.log" 2>&1 &
emu=$!
cleanup() {
  adb emu kill > /dev/null 2>&1 || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do kill -0 "$emu" 2> /dev/null || break; sleep 1; done
  kill "$emu" 2> /dev/null || true
  adb kill-server > /dev/null 2>&1 || true
}
trap cleanup EXIT
# 這支腳本是容器的 PID 1：沒有處理常式的 TERM 會被忽略，外層 timeout 停不了容器。
trap "exit 143" TERM INT
adb start-server > /dev/null
timeout 300 adb wait-for-device
booted=0
for _ in $(seq 1 150); do
  if [ "$(adb shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ]; then booted=1; break; fi
  sleep 2
done
test "$booted" = 1 || { echo "模擬器 300 秒內沒有開完機" >&2; exit 1; }
adb shell getprop ro.build.fingerprint > "$out/fingerprint.txt"
adb shell settings put global hide_error_dialogs 1
adb shell wm size > "$out/wm-size.txt"
printf '%s  %s\n' "$(sha256sum < "$apk" | cut -d' ' -f1)" "$(basename "$apk")" > "$out/apk.txt"
adb install -r "$apk" > "$out/install.txt"
# adbd 重啟時可能先斷線（unable to connect for root: closed），重試到 shell 是 root 為止。
for _ in 1 2 3 4 5 6 7 8 9 10; do
  adb root > /dev/null 2>&1 || true
  sleep 2
  adb wait-for-device
  [ "$(adb shell -n id -u 2> /dev/null | tr -d '\r')" = 0 ] && break
done
[ "$(adb shell -n id -u | tr -d '\r')" = 0 ] || { echo "adb root 失敗" >&2; exit 1; }
# 程式的紀錄：外部專屬目錄；外部儲存還不能用時程式改寫內部儲存。
applog() {
  adb shell -n "cat /sdcard/Android/data/$pkg/files/stderr.log 2> /dev/null || cat /data/user/0/$pkg/files/stderr.log 2> /dev/null" || true
}
# 虛擬手把：每支一個 uinput 行程，命令經 FIFO 一行一個 JSON 送進它的標準輸入。
declare -A padfd
pad_open() {
  local n="$1" fifo="/tmp/pad-$1.fifo" abs='"value":0,"fuzz":0,"flat":0,"resolution":0'
  mkfifo "$fifo"
  # 背景行程先關掉其他手把的 FIFO 寫入端，否則它們要等這個行程結束才讀到 EOF，拔不掉。
  (
    for f in "${padfd[@]}"; do exec {f}>&-; done
    exec adb shell uinput - < "$fifo" > "$out/uinput-$n.txt" 2>&1
  ) &
  exec {padfd[$n]}> "$fifo"
  printf '%s\n' "{\"id\":$n,\"command\":\"register\",\"name\":\"SF Test Pad $n\",\"vid\":4660,\"pid\":22136,\"bus\":\"usb\",\"configuration\":[{\"type\":100,\"data\":[1,3]},{\"type\":101,\"data\":[304,305,307,308,310,311,312,313,314,315,316]},{\"type\":103,\"data\":[0,1,9,10,16,17]}],\"abs_info\":[{\"code\":0,\"info\":{$abs,\"minimum\":-32768,\"maximum\":32767}},{\"code\":1,\"info\":{$abs,\"minimum\":-32768,\"maximum\":32767}},{\"code\":9,\"info\":{$abs,\"minimum\":0,\"maximum\":255}},{\"code\":10,\"info\":{$abs,\"minimum\":0,\"maximum\":255}},{\"code\":16,\"info\":{$abs,\"minimum\":-1,\"maximum\":1}},{\"code\":17,\"info\":{$abs,\"minimum\":-1,\"maximum\":1}}]}" >&"${padfd[$n]}"
}
pad_inject() {
  printf '%s\n' "{\"id\":$1,\"command\":\"inject\",\"events\":[$2,$3,$4,0,0,0]}" >&"${padfd[$1]}"
}
pad_close() {
  exec {padfd[$1]}>&-
  unset "padfd[$1]"
}
if [ -n "$script" ]; then
  while read -r t cmd a b c; do
    [ "$t" = pre ] || continue
    case "$cmd" in
      push)
        test -f "/work/$a" || { echo "缺 /work/$a" >&2; exit 2; }
        data="/data/user/0/$pkg"
        adb shell -n mkdir -p "$data/files"
        adb push "/work/$a" "$data/files/$b" > /dev/null < /dev/null
        owner="$(adb shell -n stat -c %u "$data" | tr -d "\r")"
        adb shell -n chown -R "$owner:$owner" "$data/files"
        adb shell -n restorecon -R "$data/files"
        echo "pre push $a → $data/files/$b（擁有者 $owner）" >> "$out/input-log.txt"
        ;;
      *) echo "未知的啟動前動作：$cmd" >&2; exit 2 ;;
    esac
  done < "$script"
fi
adb logcat -c
start=$(date +%s)
adb shell am start -W -n "$pkg/android.app.NativeActivity" > "$out/am-start.txt" 2>&1
if [ -n "$script" ]; then
  cp "$script" "$out/input-script.txt"
  base=$start
  while read -r t cmd a b c; do
    case "$t" in ""|"#"*|pre) continue ;; esac
    now=$(date +%s)
    [ $((base + t)) -le "$now" ] || sleep $((base + t - now))
    case "$cmd" in
      tap) adb shell -n input swipe "$a" "$b" "$a" "$b" "${c:-150}" ;;
      down) adb shell -n input motionevent DOWN "$a" "$b" ;;
      up) adb shell -n input motionevent UP "$a" "$b" ;;
      shot) adb exec-out screencap -p > "$out/shot-$a.png" < /dev/null ;;
      pull)
        adb pull "/data/user/0/$pkg/files/$a" "$out/$a" > /dev/null < /dev/null || echo "取不到 $a" >> "$out/input-log.txt"
        ;;
      ime) adb shell -n dumpsys input_method > "$out/ime-$a.txt" 2>&1 || true ;;
      dumpsys) adb shell -n dumpsys "$a" > "$out/dumpsys-$b.txt" 2>&1 || true ;;
      key) adb shell -n input keyevent "$a" ;;
      launch) adb shell -n am start -n "$pkg/android.app.NativeActivity" >> "$out/am-start.txt" 2>&1 ;;
      padopen) pad_open "$a" ;;
      padkey) pad_inject "$a" 1 "$b" "$c" ;;
      padaxis) pad_inject "$a" 3 "$b" "$c" ;;
      padclose) pad_close "$a" ;;
      sync)
        deadline=$(($(date +%s) + a))
        until log="$(applog < /dev/null)"; grep -qF -- "$b" <<< "$log"; do
          if [ "$(date +%s)" -ge "$deadline" ]; then
            echo "$(($(date +%s) - start)) $t sync 逾時：$a 秒內紀錄沒有「$b」" >> "$out/input-log.txt"
            echo "$a 秒內紀錄沒有「$b」" >&2
            break 2
          fi
          sleep 1
        done
        base=$(date +%s)
        ;;
      *) echo "未知動作：$cmd" >&2; exit 2 ;;
    esac
    echo "$(($(date +%s) - start)) $t $cmd $a $b $c" >> "$out/input-log.txt"
  done < "$script"
  adb shell -n pidof "$pkg" > "$out/pid-end.txt" 2>&1 || echo "沒有行程" > "$out/pid-end.txt"
  for n in "${!padfd[@]}"; do pad_close "$n"; done
else
  for t in 3 8 15 25 40 60 80 100 120 150 180 240 300; do
    [ "$t" -le "$watch" ] || break
    now=$(date +%s)
    [ $((start + t)) -le "$now" ] || sleep $((start + t - now))
    adb exec-out screencap -p > "$out/shot-$(printf %03d "$t").png"
    adb shell pidof "$pkg" > "$out/pid-$(printf %03d "$t").txt" 2>&1 || echo "沒有行程" > "$out/pid-$(printf %03d "$t").txt"
  done
fi
adb pull "/sdcard/Android/data/$pkg/files/stderr.log" "$out/stderr.log" > /dev/null 2>&1 \
  || adb pull "/data/user/0/$pkg/files/stderr.log" "$out/stderr.log" > /dev/null 2>&1 \
  || echo "取不到 stderr.log" > "$out/stderr.log"
adb logcat -d > "$out/logcat.txt"
grep -E "ANR in|Application Not Responding" "$out/logcat.txt" > "$out/anr.txt" || true
adb shell dumpsys gfxinfo "$pkg" > "$out/gfxinfo.txt" 2>&1 || true
echo "$out"
ls "$out"
echo "---- stderr.log"
tail -40 "$out/stderr.log"
