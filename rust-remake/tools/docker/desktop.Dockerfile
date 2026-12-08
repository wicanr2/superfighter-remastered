# 《快打至尊》Rust 桌面版的建置與無頭 GUI 測試環境。
# 建置：docker build -t sf-rust-desktop:1.99.1-bookworm-r2 -f rust-remake/tools/docker/desktop.Dockerfile rust-remake/tools/docker
# 內容：Linux 建置依賴（ALSA、udev 開發檔）、Windows 交叉編譯（mingw-w64 與 x86_64-pc-windows-gnu 標準庫）、
# Xvfb 與 xdotool、xwd（截圖）、winit X11 後端執行時載入的函式庫，
# 以及音訊測試用的 PulseAudio、parec 與 ALSA 的 pulse 外掛（r2 加入）。
FROM rust:1.99.1-slim-bookworm
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      pkg-config libasound2-dev libudev-dev \
      gcc-mingw-w64-x86-64 \
      xvfb xdotool x11-apps python3 \
      pulseaudio pulseaudio-utils libasound2-plugins \
      libx11-6 libx11-xcb1 libxcursor1 libxrandr2 libxi6 libxkbcommon0 libxkbcommon-x11-0 \
 && rm -rf /var/lib/apt/lists/* \
 && rustup target add x86_64-pc-windows-gnu
