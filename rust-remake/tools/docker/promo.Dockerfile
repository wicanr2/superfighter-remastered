# 《快打至尊》Rust 版推廣片的算繪與合成環境（規格 057）。
# 建置：docker build -t sf-rust-promo:1.99.1-bookworm-r1 -f rust-remake/tools/docker/promo.Dockerfile rust-remake/tools/docker
# 以桌面映像為底（同一套 glibc，可直接執行 workplace 內編好的 promo_render），
# 另加 ffmpeg（編碼與檢查）、Noto CJK 字型與 ImageMagick（字卡）。
FROM sf-rust-desktop:1.99.1-bookworm-r2
RUN apt-get update \
 && apt-get install -y --no-install-recommends ffmpeg fonts-noto-cjk imagemagick \
 && rm -rf /var/lib/apt/lists/*
