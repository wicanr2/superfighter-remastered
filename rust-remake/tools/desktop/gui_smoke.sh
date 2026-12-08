#!/usr/bin/env bash
# Docker 內 Xvfb 跑桌面版正常玩家路徑。
# 用法：tools/desktop/gui_smoke.sh 輸出名稱 [linux|windows] [hd]
# hd：以 assets/hd 啟動並開 HD，展示對戰中核對 HD 畫格與 F12 切換。
# linux：workplace/rust-remake/target/release/sf-desktop，映像 sf-rust-desktop:1.99.1-bookworm-r2；
#   workplace/rust-remake/soundfont/FluidR3_GM.sf2 存在時另錄實際音訊輸出並量音量。
# windows：target/x86_64-pc-windows-gnu/release/sf-desktop.exe 以 Wine 執行，映像 sf-rust-wine:noble-r1；
# 不能代替 Windows 真機驗收。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
orig="$project/workplace/orig"
name="${1:?輸出名稱}"
case "${2:-linux}" in
  linux) bin=target/release/sf-desktop; image=sf-rust-desktop:1.99.1-bookworm-r2; extra=()
    if test -f "$work/soundfont/FluidR3_GM.sf2"; then extra=(--audio /work/soundfont/FluidR3_GM.sf2); fi ;;
  windows) bin=target/x86_64-pc-windows-gnu/release/sf-desktop.exe; image=sf-rust-wine:noble-r1; extra=(--wine) ;;
  *) echo "平台只能是 linux 或 windows" >&2; exit 2 ;;
esac
if [ "${3:-}" = hd ]; then
  test -f "$project/assets/hd/characters/manifest.json" || { echo "缺 assets/hd" >&2; exit 2; }
  extra+=(--hd /project/assets/hd)
fi
test -f "$work/$bin" || { echo "缺 $work/$bin" >&2; exit 2; }
test -f "$orig/SF.EXE" || { echo "缺原版 $orig" >&2; exit 2; }
mkdir -p "$work/desktop-smoke"
exec timeout 600 docker run --rm --network none --memory 3g --cpus 2 --pids-limit 256 \
  --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" \
  -v "$project:/project:ro" -v "$work:/work" -v "$orig:/orig:ro" \
  "$image" \
  python3 /project/rust-remake/tools/desktop/gui_smoke.py "/work/$bin" /orig "/work/desktop-smoke/$name" "${extra[@]}"
