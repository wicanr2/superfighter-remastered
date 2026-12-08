# Windows 版的 Wine 無頭驗證環境（不能代替 Windows 真機驗收）。
# Rust 1.78 起的 Windows 標準庫需要 bcryptprimitives.dll，Debian bookworm 的 Wine 8.0 沒有，改用 noble 的 Wine 9.0。
# 建置：docker build -t sf-rust-wine:noble-r1 -f rust-remake/tools/docker/wine.Dockerfile rust-remake/tools/docker
FROM ubuntu:24.04
RUN apt-get update \
 && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      wine wine64 xvfb xdotool x11-apps python3 ca-certificates \
 && rm -rf /var/lib/apt/lists/*
