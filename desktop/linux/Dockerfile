# What Tether for Linux is built in (see bundle.sh): Debian 13, because what's
# built on an older system runs on newer ones, and not the other way round.
FROM rust:1-trixie
# WebRTC wants a newer clang than Debian has.
ADD --chmod=644 https://apt.llvm.org/llvm-snapshot.gpg.key /etc/apt/keyrings/llvm.asc
RUN echo "deb [signed-by=/etc/apt/keyrings/llvm.asc] https://apt.llvm.org/trixie/ llvm-toolchain-trixie-21 main" \
    > /etc/apt/sources.list.d/llvm.list \
    && apt-get update && apt-get install -y --no-install-recommends \
    clang-21 cmake libadwaita-1-dev libdrm-dev libgbm-dev libgstreamer-plugins-base1.0-dev \
    libgstreamer1.0-dev libpipewire-0.3-dev libssl-dev libva-dev libx11-dev libxcomposite-dev \
    libxdamage-dev libxext-dev libxfixes-dev libxrandr-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
# SQLCipher's OpenSSL goes into the program, as systems have different ones.
# Under names of its own: WebRTC's BoringSSL in there has the same.
RUN mkdir /opt/crypto && cd /opt/crypto && original=/usr/lib/x86_64-linux-gnu/libcrypto.a \
    && nm --defined-only --extern-only --format=just-symbols $original | grep -E '^[A-Za-z_][A-Za-z0-9_]*$' | sort -u > original \
    && sed 's/.*/& tether_&/' original > names && objcopy --redefine-syms=names $original libcrypto.a
ENV CC=clang-21 CXX=clang++-21 OPENSSL_LIB_DIR=/opt/crypto OPENSSL_INCLUDE_DIR=/usr/include
# Which itself wants these; GTK does too, so they're everywhere.
ENV RUSTFLAGS="-C link-arg=-lz -C link-arg=-lzstd"
