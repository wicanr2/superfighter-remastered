#!/usr/bin/env bash
# macOS 版交叉編譯：x86_64-apple-darwin 與 aarch64-apple-darwin 各編一次，lipo 合成 universal，再做靜態檢查。
# 用法：rust-remake/tools/desktop/build_macos.sh
# 映像見 tools/docker/osxcross.Dockerfile。輸出在 workplace/rust-remake/desktop-build/macos/。
# Linux 上執行不了 macOS 程式：靜態檢查全過只代表檔案結構正確，不代表在 Mac 上能玩。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
image="${SF_OSXCROSS_IMAGE:-sf-rust-osxcross:1.99.1-sdk15.5-r1}"
test -d "$here/crates/sf-desktop" || { echo "缺 $here/crates/sf-desktop" >&2; exit 2; }
mkdir -p "$work/target" "$work/cargo-home" "$work/desktop-build/macos"
exec docker run --rm --network none \
  --memory 4g --cpus 2 --pids-limit 256 \
  --log-opt max-size=10m --log-opt max-file=3 \
  -u "$(id -u):$(id -g)" \
  -v "$project:/project:ro" \
  -v "$work:/work" \
  -e CARGO_HOME=/work/cargo-home -e CARGO_TARGET_DIR=/work/target \
  -w /project/rust-remake \
  "$image" timeout 2400 bash -c '
set -euo pipefail
eval "$(osxcross-conf)"
t="$OSXCROSS_TARGET"
export MACOSX_DEPLOYMENT_TARGET=11.0
export CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER="x86_64-apple-$t-clang"
export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER="arm64-apple-$t-clang"
export CC_x86_64_apple_darwin="x86_64-apple-$t-clang" CC_aarch64_apple_darwin="arm64-apple-$t-clang"
export AR_x86_64_apple_darwin="x86_64-apple-$t-ar" AR_aarch64_apple_darwin="arm64-apple-$t-ar"
for target in x86_64-apple-darwin aarch64-apple-darwin; do
  cargo build --offline --locked --release -p sf-desktop --target "$target"
done
out=/work/desktop-build/macos
lipo="x86_64-apple-$t-lipo"; otool="x86_64-apple-$t-otool"
"$lipo" -create /work/target/x86_64-apple-darwin/release/sf-desktop \
                /work/target/aarch64-apple-darwin/release/sf-desktop -output "$out/sf-desktop"
{
  echo "osxcross $t，MACOSX_DEPLOYMENT_TARGET=$MACOSX_DEPLOYMENT_TARGET，$(rustc --version)"
  "$lipo" -info "$out/sf-desktop"
  sha256sum "$out/sf-desktop" | sed "s| $out/||"
} > "$out/check.txt"
fail=0
"$lipo" -info "$out/sf-desktop" | grep -q "x86_64 arm64" || { echo "不是雙架構" >> "$out/check.txt"; fail=1; }
for arch in x86_64 arm64; do
  thin="/tmp/sf-desktop-$arch"
  "$lipo" -thin "$arch" "$out/sf-desktop" -output "$thin"
  echo "== $arch" >> "$out/check.txt"
  "$otool" -l "$thin" | grep -A4 LC_BUILD_VERSION | grep -E "minos|sdk" >> "$out/check.txt"
  if "$otool" -l "$thin" | grep -q LC_CODE_SIGNATURE; then echo "有 LC_CODE_SIGNATURE" >> "$out/check.txt"
  elif [ "$arch" = arm64 ]; then echo "arm64 缺 LC_CODE_SIGNATURE" >> "$out/check.txt"; fail=1; fi
  "$otool" -L "$thin" | tail -n +2 | awk "{print \$1}" >> "$out/check.txt"
  extra=$("$otool" -L "$thin" | tail -n +2 | awk "{print \$1}" | grep -vE "^(/usr/lib/|/System/Library/)" || true)
  [ -z "$extra" ] || { echo "非系統的動態相依：$extra" >> "$out/check.txt"; fail=1; }
done
[ "$fail" = 0 ] && echo "靜態檢查通過" >> "$out/check.txt" || echo "靜態檢查失敗" >> "$out/check.txt"
cat "$out/check.txt"
exit "$fail"
'
