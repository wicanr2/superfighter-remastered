# 《快打至尊》Rust 桌面版的 macOS 交叉建置環境（x86_64、arm64）。
# 建置：docker build -t sf-rust-osxcross:1.99.1-sdk15.5-r1 -f rust-remake/tools/docker/osxcross.Dockerfile rust-remake/tools/docker
# osxcross 取預編工具鏈 crazymax/osxcross:15.5-debian（tag 即 SDK 版本）。它以 trixie 建置，需要 glibc 2.38，
# 所以基底用 trixie，不沿用 bookworm 的 desktop.Dockerfile。
# 映像含 Apple macOS SDK：只在本機使用，不推送、不匯出，也不隨任何交付物散布。
FROM crazymax/osxcross:15.5-debian AS osxcross

FROM rust:1.99.1-slim-trixie
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      clang lld llvm file libssl-dev liblzma-dev libxml2-dev zlib1g-dev \
 && rm -rf /var/lib/apt/lists/*
COPY --from=osxcross /osxcross /osxcross
# ld64 依賴 /osxcross/lib 的 libxar；少了這行，連結時 clang 只報 unable to execute command。
RUN echo /osxcross/lib > /etc/ld.so.conf.d/osxcross.conf && ldconfig \
 && rustup target add x86_64-apple-darwin aarch64-apple-darwin
ENV PATH="/osxcross/bin:${PATH}"
