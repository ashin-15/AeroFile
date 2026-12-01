#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?Set ANDROID_HOME to the Android SDK}"
ndk="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/29.0.14206865}"
toolchain="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
export CC_aarch64_linux_android="$toolchain/aarch64-linux-android34-clang"
export CXX_aarch64_linux_android="$toolchain/aarch64-linux-android34-clang++"
export AR_aarch64_linux_android="$toolchain/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CARGO_PROFILE_DEV_DEBUG=0
cargo build --locked --lib --target aarch64-linux-android -j 6
dest=android/app/src/main/jniLibs/arm64-v8a
mkdir -p "$dest"
"$toolchain/llvm-strip" -o "$dest/libaerofile.so" target/aarch64-linux-android/debug/libaerofile.so
cp "$ndk/toolchains/llvm/prebuilt/linux-x86_64/sysroot/usr/lib/aarch64-linux-android/libc++_shared.so" "$dest/"
cd android
exec ./gradlew assembleDebug "$@"
