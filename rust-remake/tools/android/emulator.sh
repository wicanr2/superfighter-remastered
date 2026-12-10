#!/usr/bin/env bash
# 容器內模擬器測試（由 tools/android/build.sh emulator 呼叫，需要 /dev/kvm）。
# 每次新建 AVD 並冷開機：android-35 google_apis x86_64、無視窗、無音訊裝置、軟體 GPU。
# 安裝 test APK 後從啟動器的入口啟動。沒有輸入腳本時不送任何輸入，定時截圖到 watch 秒；
# 再取回程式的 stderr.log、logcat 與行程狀態。輸出在 /work/android/<版號>/emulator-<UTC 時刻>/。
#
# 輸入腳本（第二個參數，/project/rust-remake/ 之下的相對路徑）每行「秒 動作 參數」，秒數從啟動起算，
# # 起頭的行是註解。座標是螢幕像素（橫向 2400×1080），以 adb shell input 注入，只有單指：
#   tap x y [毫秒]   在 (x, y) 按住後放開（預設 150 毫秒）
#   down x y、up x y 單獨按下、放開
#   shot 名稱        截圖為 shot-名稱.png
set -euo pipefail
watch="${1:-120}"
script="${2:-}"
if [ -n "$script" ]; then
  script="/project/rust-remake/$script"
  test -f "$script" || { echo "缺輸入腳本 $script" >&2; exit 2; }
fi
version="$(tr -d '[:space:]' < /project/rust-remake/VERSION)"
pkg=io.github.wicanr2.superfighter
apk="/work/android/$version/test/superfighter-$version-android-test.apk"
test -f "$apk" || { echo "缺 $apk，先跑 build.sh apk test" >&2; exit 2; }
out="/work/android/$version/emulator-$(date -u +%Y%m%dT%H%M%SZ)"
mkdir -p "$out"
export ANDROID_USER_HOME=/tmp/android-user ANDROID_AVD_HOME=/tmp/avd ANDROID_EMULATOR_HOME=/tmp/android-user
mkdir -p "$ANDROID_USER_HOME" "$ANDROID_AVD_HOME"
echo no | avdmanager create avd -n sf -k "system-images;android-35;google_apis;x86_64" -d pixel_6 --force > "$out/avd.txt" 2>&1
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
adb start-server > /dev/null
timeout 300 adb wait-for-device
booted=0
for _ in $(seq 1 150); do
  if [ "$(adb shell getprop sys.boot_completed 2> /dev/null | tr -d '\r')" = 1 ]; then booted=1; break; fi
  sleep 2
done
test "$booted" = 1 || { echo "模擬器 300 秒內沒有開完機" >&2; exit 1; }
adb shell getprop ro.build.fingerprint > "$out/fingerprint.txt"
adb shell wm size > "$out/wm-size.txt"
adb install -r "$apk" > "$out/install.txt"
adb logcat -c
start=$(date +%s)
adb shell am start -W -n "$pkg/android.app.NativeActivity" > "$out/am-start.txt" 2>&1
if [ -n "$script" ]; then
  cp "$script" "$out/input-script.txt"
  while read -r t cmd a b c; do
    case "$t" in ""|"#"*) continue ;; esac
    now=$(date +%s)
    [ $((start + t)) -le "$now" ] || sleep $((start + t - now))
    case "$cmd" in
      tap) adb shell -n input swipe "$a" "$b" "$a" "$b" "${c:-150}" ;;
      down) adb shell -n input motionevent DOWN "$a" "$b" ;;
      up) adb shell -n input motionevent UP "$a" "$b" ;;
      shot) adb exec-out screencap -p > "$out/shot-$a.png" < /dev/null ;;
      *) echo "未知動作：$cmd" >&2; exit 2 ;;
    esac
    echo "$(($(date +%s) - start)) $t $cmd $a $b $c" >> "$out/input-log.txt"
  done < "$script"
  adb shell -n pidof "$pkg" > "$out/pid-end.txt" 2>&1 || echo "沒有行程" > "$out/pid-end.txt"
else
  for t in 3 8 15 25 40 60 80 100 120 150 180 240 300; do
    [ "$t" -le "$watch" ] || break
    now=$(date +%s)
    [ $((start + t)) -le "$now" ] || sleep $((start + t - now))
    adb exec-out screencap -p > "$out/shot-$(printf %03d "$t").png"
    adb shell pidof "$pkg" > "$out/pid-$(printf %03d "$t").txt" 2>&1 || echo "沒有行程" > "$out/pid-$(printf %03d "$t").txt"
  done
fi
adb pull "/sdcard/Android/data/$pkg/files/stderr.log" "$out/stderr.log" > /dev/null 2>&1 || echo "取不到 stderr.log" > "$out/stderr.log"
adb logcat -d > "$out/logcat.txt"
adb shell dumpsys gfxinfo "$pkg" > "$out/gfxinfo.txt" 2>&1 || true
echo "$out"
ls "$out"
echo "---- stderr.log"
tail -40 "$out/stderr.log"
