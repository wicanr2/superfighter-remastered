#!/usr/bin/env bash
# Rust 版本機推廣片（規格 057）：在 sf-rust-promo 映像內執行 promo.py 的子命令。
# 用法：rust-remake/tools/promo/promo.sh <script|marks|render|compose|check> [參數]
# 先以 tools/cargo.sh build --release -p sf-desktop --example promo_render 編好算繪程式（SF_RUST_IMAGE=sf-rust-desktop:1.99.1-bookworm-r2）。
# 掛載：儲存庫唯讀、workplace/rust-remake 可寫、原版 workplace/orig 唯讀、成品 dist-all/<版號>/promo 可寫。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
orig="$project/workplace/orig"
version="$(tr -d '\n' < "$here/VERSION")"
dist="$project/dist-all/$version"
test -f "$orig/SF.EXE" || { echo "缺原版：$orig/SF.EXE" >&2; exit 2; }
test -f "$work/target/release/examples/promo_render" || { echo "缺算繪程式，先編 promo_render" >&2; exit 2; }
test -f "$work/soundfont/FluidR3_GM.sf2" || { echo "缺 $work/soundfont/FluidR3_GM.sf2" >&2; exit 2; }
test -d "$dist" || { echo "缺 $dist" >&2; exit 2; }
mkdir -p "$dist/promo"
head="$(git -C "$project" rev-parse HEAD)"
dirty="$(git -C "$project" status --porcelain | wc -l)"
exec timeout 3600 docker run --rm --network none --memory 6g --cpus 4 --pids-limit 256 \
  --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" -e HOME=/tmp -e PROMO_GIT_HEAD="$head" -e PROMO_GIT_DIRTY="$dirty" \
  -v "$project:/project:ro" -v "$work:/work" -v "$orig:/orig:ro" -v "$dist/promo:/out" \
  sf-rust-promo:1.99.1-bookworm-r1 python3 -I /project/rust-remake/tools/promo/promo.py "$@"
