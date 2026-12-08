#!/usr/bin/env bash
# Rust 版發行包的三平台建置（規格 053 F）：Linux x86_64、Windows x86_64（mingw-w64）、macOS universal。
# 用法：rust-remake/tools/release/build.sh
# 以 dist 編譯設定（release 最佳化、不帶除錯資訊）建置，再把三個二進位與建置收據放到
# workplace/rust-remake/release-bin/<版號>/（版號取自 rust-remake/VERSION）。輸出目錄已存在時拒絕覆寫。
# 全部在 Docker 內進行；主機只取 Git 提交與工作樹狀態寫進收據。
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
project="$(cd "$here/.." && pwd)"
work="$project/workplace/rust-remake"
version="$(tr -d '\n' < "$here/VERSION")"
[[ "$version" =~ ^v\.[0-9]+\.[0-9]+\.[0-9]+-[0-9]{8}$ ]] || { echo "VERSION 格式不符：$version" >&2; exit 2; }
out="$work/release-bin/$version"
test ! -e "$out" || { echo "已存在：$out" >&2; exit 2; }
image="${SF_RUST_IMAGE:-sf-rust-desktop:1.99.1-bookworm-r2}"
commit="$(git -C "$project" rev-parse HEAD)"
dirty="$(git -C "$project" status --porcelain -- rust-remake internal/gamefiles/source-manifest.json internal/hd/background-sources.json internal/desktop/assets | wc -l)"
mkdir -p "$work/target" "$work/cargo-home"
run() {
  timeout 2400 docker run --rm --network none --memory 4g --cpus 2 --pids-limit 256 \
    --log-opt max-size=10m --log-opt max-file=3 -u "$(id -u):$(id -g)" \
    -v "$project:/project:ro" -v "$work:/work" \
    -e CARGO_HOME=/work/cargo-home -e CARGO_TARGET_DIR=/work/target \
    -w /project/rust-remake "$image" "$@"
}
run cargo build --offline --locked --profile dist -p sf-desktop
run cargo build --offline --locked --profile dist -p sf-desktop --target x86_64-pc-windows-gnu
SF_CARGO_PROFILE=dist "$here/tools/desktop/build_macos.sh"
run env SF_COMMIT="$commit" SF_DIRTY="$dirty" python3 -I /project/rust-remake/tools/release/receipt.py "/work/release-bin/$version"
