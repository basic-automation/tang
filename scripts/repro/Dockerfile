# Reproducible build environment for shippable Tang APKs, matching the F-Droid
# recipe (Debian trixie, OpenJDK 21, Rust 1.99.0, cargo-ndk 4.1.2). Used by
# scripts/release.sh; the SDK/NDK are mounted read-only from the host.
FROM debian:trixie
RUN apt-get update && apt-get install -y --no-install-recommends cmake python3 zip unzip curl xz-utils git ca-certificates build-essential openjdk-21-jdk-headless ninja-build && rm -rf /var/lib/apt/lists/*
RUN useradd -m -u 1000 vagrant && mkdir -p /home/vagrant/.cache && chown vagrant:vagrant /home/vagrant/.cache
USER vagrant
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.99.0 --target aarch64-linux-android
ENV PATH=/home/vagrant/.cargo/bin:$PATH
RUN cargo install cargo-ndk --version 4.1.2 --locked
