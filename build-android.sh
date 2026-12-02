#!/usr/bin/env bash
# Builds the Rust core for Android and drops the .so files where Gradle expects them.
# Needs: rustup targets, Android NDK, and `cargo install cargo-ndk`.
# NOT run in the environment this was written in (no Android SDK/NDK there).
set -euo pipefail
cd "$(dirname "$0")/core"
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo ndk -t arm64-v8a -t armeabi-v7a \
  -o ../android/app/src/main/jniLibs build --release
echo "Done. Now open ./android in Android Studio and run."
