#!/bin/sh
# 在 python:3.13.7-slim 內執行 rust-remake 的 Python 工具。
# 專案唯讀掛在 /project；只有 workplace/rust-remake 可寫。無網路、有資源與時間上限。
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
OUT="$ROOT/workplace/rust-remake"
test -d "$ROOT/rust-remake" && test -d "$OUT"
exec docker run --rm --network none --memory 2g --cpus 2 --pids-limit 64 \
  --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" \
  -v "$ROOT:/project:ro" -v "$OUT:/project/workplace/rust-remake" -w /project \
  python:3.13.7-slim timeout 600 python -I "$@"
