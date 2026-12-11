#!/usr/bin/env bash
# Android 建置與模擬器測試（規格 056）。在 sf-rust-android 映像內執行。
# 用法：
#   tools/android/build.sh fetch            連網取 Android 目標的依賴並更新 Cargo.lock。只有這一步開網路，
#                                           並可寫 rust-remake/（Cargo.lock）。
#   tools/android/build.sh licenses         收集 Android 版的第三方授權到 workplace/rust-remake/release-licenses/<版號>-android/
#                                           （tools/release/licenses.py android；engine、full-local 要先有）
#   tools/android/build.sh apk <種類>       編 libsf_android.so 並組 APK。種類：
#                                           test       arm64-v8a 與 x86_64，內附原版與 SoundFont（模擬器用，只留本機）
#                                           full-local arm64-v8a，內附原版與 SoundFont（只留本機）
#                                           engine     arm64-v8a，只內附 SoundFont，原版由玩家放入
#   tools/android/build.sh release          把 engine 與 full-local 加進 dist-all/<版號>/，再稽核全部封包
#                                           （tools/release/package.py android、audit；桌面包要先建好）
#   tools/android/build.sh emulator [秒] [輸入腳本]
#                                           以容器內模擬器安裝 test APK、啟動並定時截圖（預設看 120 秒）。
#                                           給了輸入腳本（rust-remake/ 之下的相對路徑）時改照腳本送觸控與截圖，
#                                           格式見 tools/android/emulator.sh。環境變數 SF_APK_KIND 改裝
#                                           engine 或 full-local（arm64，模擬器以 ARM 轉譯執行）
# 輸出在 workplace/rust-remake/android/<版號>/。原版只從 workplace/orig 唯讀讀入。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
version="$(tr -d '[:space:]' < "$here/VERSION")"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
orig="$project/workplace/orig"
image="${SF_ANDROID_IMAGE:-sf-rust-android:1.99.1-ndk27d-r2}"
test -d "$here/crates/sf-android" || { echo "缺 $here/crates/sf-android" >&2; exit 2; }
test -f "$orig/SF.EXE" || { echo "缺 $orig/SF.EXE" >&2; exit 2; }
test -f "$work/soundfont/FluidR3_GM.sf2" || { echo "缺 $work/soundfont/FluidR3_GM.sf2" >&2; exit 2; }
mkdir -p "$work/target" "$work/cargo-home" "$work/android"
common=(--rm --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" -e HOME=/tmp
  -e CARGO_HOME=/work/cargo-home -e CARGO_TARGET_DIR=/work/target -v "$work:/work")
case "${1:-}" in
  fetch)
    exec timeout 1200 docker run "${common[@]}" --memory 2g --cpus 2 --pids-limit 128 \
      -v "$here:/project/rust-remake" -w /project/rust-remake "$image" \
      cargo fetch --target aarch64-linux-android --target x86_64-linux-android --target x86_64-unknown-linux-gnu
    ;;
  licenses)
    exec timeout 600 docker run "${common[@]}" --network none --memory 2g --cpus 2 --pids-limit 128 \
      -v "$project:/project:ro" -w /project/rust-remake "$image" \
      python3 -I /project/rust-remake/tools/release/licenses.py "/work/release-licenses/$version-android" android
    ;;
  release)
    dist="$project/dist-all/$version"
    test -f "$dist/SHA256SUMS.json" || { echo "缺 $dist/SHA256SUMS.json，先建桌面包" >&2; exit 2; }
    for stage in android audit; do
      timeout 1800 docker run "${common[@]}" --network none --memory 3g --cpus 2 --pids-limit 128 \
        -v "$project:/project:ro" -v "$orig:/orig:ro" -v "$project/dist-all:/dist" -w /project/rust-remake "$image" \
        python3 -I /project/rust-remake/tools/release/package.py "$stage"
    done
    ;;
  apk)
    commit="$(git -C "$project" rev-parse HEAD)"
    dirty="$(git -C "$project" status --porcelain -- rust-remake internal/gamefiles/source-manifest.json internal/hd/background-sources.json LICENSE | wc -l)"
    exec timeout 2400 docker run "${common[@]}" --network none --memory 6g --cpus 4 --pids-limit 256 \
      -e SF_COMMIT="$commit" -e SF_DIRTY="$dirty" \
      -v "$project:/project:ro" -v "$orig:/orig:ro" -w /project/rust-remake "$image" \
      bash /project/rust-remake/tools/android/apk.sh "${2:?種類：test、full-local 或 engine}"
    ;;
  emulator)
    test -e /dev/kvm || { echo "沒有 /dev/kvm" >&2; exit 2; }
    kvm_gid="$(stat -c %g /dev/kvm)"
    exec timeout 1800 docker run "${common[@]}" --network none --memory 6g --cpus 4 --pids-limit 2048 \
      --device /dev/kvm --group-add "$kvm_gid" -e SF_APK_KIND="${SF_APK_KIND:-test}" \
      -v "$project:/project:ro" -w /project/rust-remake "$image" \
      bash /project/rust-remake/tools/android/emulator.sh "${2:-120}" "${3:-}"
    ;;
  *)
    sed -n 2,16p "$0" >&2
    exit 2
    ;;
esac
