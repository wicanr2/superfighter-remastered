# 《快打至尊》Rust 版的 Android 建置與模擬器測試環境（規格 056 A1）。
# 建置：docker build -t sf-rust-android:1.99.1-ndk27d-r2 -f rust-remake/tools/docker/android.Dockerfile rust-remake/tools/docker
# 內容：Android cmdline-tools、platform-tools、build-tools（aapt2、zipalign、apksigner）、android-35 平台、
# NDK r27d（LTS）、模擬器與 android-35 google_apis x86_64 系統映像，以及 Rust 的 aarch64／x86_64 Android 目標。
# 版本與校驗碼取自 https://dl.google.com/android/repository/repository2-3.xml 與
# sys-img/google_apis/sys-img2-3.xml（2026-12-10 查詢）；cmdline-tools 的 zip 由本檔核對 SHA-1，
# 其餘套件由 sdkmanager 依同一份索引核對。安裝 SDK 套件即接受 Android SDK 授權（使用者 2026-12-10 同意開始 A1）。
# 映像只在本機使用，不推送。
FROM rust:1.99.1-slim-bookworm
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl unzip zip file python3 \
      openjdk-17-jdk-headless \
      libpulse0 libnss3 libxcomposite1 libxcursor1 libxi6 libxtst6 libasound2 libxdamage1 libxrandr2 \
      libxkbcommon0 libdbus-1-3 libgl1 libegl1 libx11-6 libx11-xcb1 libxext6 libxfixes3 libxrender1 \
      libfontconfig1 libbz2-1.0 libtinfo6 libdrm2 libgbm1 \
 && rm -rf /var/lib/apt/lists/*

ENV ANDROID_HOME=/opt/android-sdk
ENV ANDROID_SDK_ROOT=/opt/android-sdk
ARG CMDLINE_ZIP=commandlinetools-linux-17093898_latest.zip
ARG CMDLINE_SHA1=004febf4fc1c08a429c3a8bb9811ce5b48c69652
RUN mkdir -p $ANDROID_HOME/cmdline-tools \
 && curl -fsSL -o /tmp/cmdline.zip https://dl.google.com/android/repository/$CMDLINE_ZIP \
 && echo "$CMDLINE_SHA1  /tmp/cmdline.zip" | sha1sum -c - \
 && unzip -q /tmp/cmdline.zip -d /tmp/cmdline \
 && mv /tmp/cmdline/cmdline-tools $ANDROID_HOME/cmdline-tools/24.0 \
 && rm -rf /tmp/cmdline /tmp/cmdline.zip

ENV PATH=$ANDROID_HOME/cmdline-tools/24.0/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/build-tools/36.1.0:$PATH
RUN yes | sdkmanager --licenses > /dev/null \
 && sdkmanager --install \
      "platform-tools" \
      "build-tools;36.1.0" \
      "platforms;android-35" \
      "ndk;27.3.13750724" \
      "emulator" \
      "system-images;android-35;google_apis;x86_64" \
 && sdkmanager --list_installed \
 && rm -rf /root/.android /tmp/*

ENV ANDROID_NDK_HOME=$ANDROID_HOME/ndk/27.3.13750724
RUN rustup target add aarch64-linux-android x86_64-linux-android \
 && chmod -R a+rX $ANDROID_HOME

# r2：模擬器的 qemu 與 Qt 另需這三個 X11 函式庫（ldd 查出）。放在最後一層，重用前面已下載的 SDK 層。
RUN apt-get update \
 && apt-get install -y --no-install-recommends libxkbfile1 libice6 libsm6 \
 && rm -rf /var/lib/apt/lists/*
