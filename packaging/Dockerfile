FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential cmake clang curl file ca-certificates pkg-config git \
      libfontconfig1-dev libxkbcommon-x11-dev libwayland-dev libxcb1-dev \
      libasound2-dev libssl-dev libvulkan-dev libz-dev libdbus-1-dev \
      rpm squashfs-tools && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.1
ENV PATH=/root/.cargo/bin:$PATH
RUN curl -fsSL https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 -o /runtime && \
    echo '617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  /runtime' | sha256sum -c -
