# Sestavení linuxové verze (AppImage). Ubuntu 22.04 kvůli starší glibc, aby běžela i na starších distribucích.
FROM ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends build-essential curl wget file ca-certificates xz-utils pkg-config patchelf desktop-file-utils xdg-utils \
    libwebkit2gtk-4.1-dev libssl-dev librsvg2-dev libayatana-appindicator3-dev \
    xvfb imagemagick x11-apps fonts-dejavu dbus-x11 xdotool sqlite3 && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
RUN curl -sL https://nodejs.org/dist/v22.21.1/node-v22.21.1-linux-x64.tar.xz | tar xJ -C /usr/local --strip-components=1
ENV PATH=/root/.cargo/bin:$PATH APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true CARGO_TARGET_DIR=/target
