#!/usr/bin/env bash
# Docker 內執行 cargo。用法：tools/cargo.sh test --workspace
# 專案唯讀掛載；建置輸出與 cargo 快取寫到 workplace/rust-remake（容器內 /work）。預設不開網路。
# SF_SOUNDFONT、SF_WAV_OUT 原樣轉入容器，路徑要寫容器內的，例如 /work/soundfont/FluidR3_GM.sf2。
# SF_HD_PAIR（只跑 HD 全角色抽樣的某一組，值為 P1 角色號）與 SF_HD_PICTURE（HD 測試的畫格大小，
# 例如 2880x2160）也原樣轉入。
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
image="${SF_RUST_IMAGE:-rust:1.99.1-slim-bookworm}"
test -d "$here/crates" || { echo "缺 $here/crates" >&2; exit 2; }
mkdir -p "$work/target" "$work/cargo-home"
orig_args=()
if [ -n "${SF_ORIG:-}" ]; then
  test -f "$SF_ORIG/SF.EXE" || { echo "SF_ORIG 內沒有 SF.EXE：$SF_ORIG" >&2; exit 2; }
  orig_args=(-v "$SF_ORIG:/orig:ro" -e SF_ORIG=/orig)
fi
exec docker run --rm --network none \
  --memory 4g --cpus 2 --pids-limit 256 \
  --log-opt max-size=10m --log-opt max-file=3 \
  -u "$(id -u):$(id -g)" \
  -v "$project:/project:ro" \
  -v "$work:/work" \
  "${orig_args[@]}" \
  -e SF_WORK=/work -e CARGO_HOME=/work/cargo-home -e CARGO_TARGET_DIR=/work/target \
  -e SF_SOUNDFONT -e SF_WAV_OUT -e SF_HD_PAIR -e SF_HD_PICTURE \
  -w /project/rust-remake \
  "$image" timeout 1200 cargo "$1" --offline --locked "${@:2}"
