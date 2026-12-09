#!/bin/sh
# 建置並執行 rust-remake/tools/oracle/<工具>，在 dosgolem-go-ebiten 容器內，無網路。
# 用法：run.sh <工具目錄名> <輸出子目錄> [工具參數…]
# 原版目錄唯讀掛在 /orig；輸出只寫 workplace/rust-remake/oracle/<輸出子目錄>。
# dosgolem 用 workplace/rust-remake/dosgolem-oracle：Go 版副本加上規格 054 的除法溢位處理，由 prepare_dosgolem.py 建立。
# 工具執行時限預設 1800 秒，可用環境變數 SF_ORACLE_TIMEOUT 調整（整局錄製需要更久）。
set -eu
ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
TOOL=$1; NAME=$2; shift 2
LIMIT=${SF_ORACLE_TIMEOUT:-1800}
case "$LIMIT" in *[!0-9]*|"") echo "SF_ORACLE_TIMEOUT 必須是秒數" >&2; exit 2 ;; esac
W="$ROOT/workplace/rust-remake"
test -d "$ROOT/rust-remake/tools/oracle/$TOOL"
test -f "$W/dosgolem-oracle-manifest.json" && test -d "$W/dosgolem-oracle" && test -d "$ROOT/workplace/orig" && test -d "$ROOT/workplace/cache"
mkdir -p "$W/bin" "$W/oracle/$NAME/scratch"
printf 'go 1.24.0\n\nuse (\n\t/project/rust-remake/tools/oracle\n\t/project/workplace/rust-remake/dosgolem-oracle\n)\n' > "$W/go.work"
exec docker run --rm --name "sfrs-oracle-$TOOL-$$" --network none --memory 3g --cpus 2 --pids-limit 128 \
  --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" \
  -v "$ROOT:/project:ro" -v "$ROOT/workplace/cache:/project/workplace/cache" -v "$W:/project/workplace/rust-remake" \
  -v "$ROOT/workplace/orig:/orig:ro" \
  -e GOCACHE=/project/workplace/cache/go-build -e GOMODCACHE=/project/workplace/cache/native-go-mod \
  -e GOPROXY=off -e GOSUMDB=off -e GOMAXPROCS=2 -e CGO_ENABLED=0 \
  -e GOWORK=/project/workplace/rust-remake/go.work -w /project/rust-remake/tools/oracle \
  dosgolem-go-ebiten:1.24-r1 sh -c '
set -eu
go build -trimpath -o /project/workplace/rust-remake/bin/'"$TOOL"' ./'"$TOOL"'
exec timeout '"$LIMIT"' /project/workplace/rust-remake/bin/'"$TOOL"' -out /project/workplace/rust-remake/oracle/'"$NAME"' -scratch /project/workplace/rust-remake/oracle/'"$NAME"'/scratch "$@"
' sh "$@"
