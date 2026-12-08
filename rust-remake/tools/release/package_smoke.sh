#!/usr/bin/env bash
# 發行包內啟動測試（規格 053 F）：解開 dist-all/<版號> 的 ZIP，在 Docker 的 Xvfb 中從包內啟動。
# 用法：rust-remake/tools/release/package_smoke.sh
# - Linux、Windows（Wine）的 engine 包：沒有原版資料，應出現說明畫面，Esc 後以 2 結束。
# - Linux、Windows（Wine）的 full-local 包：不帶路徑參數，以包內 original、assets/hd 與 SoundFont
#   走 gui_smoke.py 的正常玩家路徑，並以 --hd-on 核對 HD；Linux 另錄實際音訊輸出。
# - macOS universal：Linux 上不能執行，只核對包內 .app 結構、Info.plist 與二進位（見 macos_check.py）。
# 解開的檔案在 workplace/rust-remake/package-smoke/<版號>/，結果寫到 dist-all/<版號>/smoke/。Wine 不代替真機。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
version="$(tr -d '\n' < "$here/VERSION")"
dist="$project/dist-all/$version"
test -f "$dist/SHA256SUMS.json" || { echo "缺 $dist/SHA256SUMS.json" >&2; exit 2; }
unpacked="$work/package-smoke/$version"
test ! -e "$unpacked" || { echo "已存在：$unpacked" >&2; exit 2; }
mkdir -p "$unpacked"
linux=sf-rust-desktop:1.99.1-bookworm-r2
wine=sf-rust-wine:noble-r1
run() {
  local image="$1"; shift
  timeout 900 docker run --rm --network none --memory 3g --cpus 2 --pids-limit 256 \
    --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" \
    -v "$project:/project:ro" -v "$work:/work" -v "$dist/smoke:/smoke" \
    "$image" "$@"
}
# 解開（保留 ZIP 中的執行權限位元），並核對每個檔案與包內 manifest.json 相同。
run "$linux" python3 -I /project/rust-remake/tools/release/unpack.py "/project/dist-all/$version" "/work/package-smoke/$version"
top="Superfighter-Rust-$version"
for platform in linux-x86_64 windows-x86_64; do
  for kind in patch full-local; do
    dir="/work/package-smoke/$version/$kind/$top-$platform"
    case "$platform" in
      linux-x86_64) image="$linux"; bin="$dir/sf-desktop"; extra=() ;;
      windows-x86_64) image="$wine"; bin="$dir/sf-desktop.exe"; extra=(--wine) ;;
    esac
    if [ "$kind" = patch ]; then
      extra+=(--packaged --expect-notice)
    else
      extra+=(--packaged --hd auto)
      [ "$platform" = linux-x86_64 ] && extra+=(--audio packaged)
    fi
    echo "== $kind $platform" >&2
    run "$image" python3 /project/rust-remake/tools/desktop/gui_smoke.py "$bin" "$dir/original" "/smoke/$kind-$platform" "${extra[@]}" \
      > "$work/package-smoke/$version/$kind-$platform.log" 2>&1 || { tail -20 "$work/package-smoke/$version/$kind-$platform.log" >&2; exit 1; }
    tail -1 "$work/package-smoke/$version/$kind-$platform.log" >&2
  done
done
run "$linux" python3 -I /project/rust-remake/tools/release/macos_check.py "/work/package-smoke/$version" /smoke/macos-universal.json
