#!/usr/bin/env bash
# Builds the Android app: Needle's core (crates/needle-mobile) for phones, 32-bit TVs, and
# the emulator, its Kotlin bindings, then the app with Gradle (64-bit; -PneedleAbis=armeabi-v7a
# packages the 32-bit APK from the same libraries).
#   scripts/android-build.sh [debug|release|play]
# play: the Google Play bundle (PLAY.md), one unsigned .aab with all three ABIs; set
# NEEDLE_PLAY_BUILD=N for the version code <site code> * 1000 + N (2.1.0: 15001 by default).
# Needs ANDROID_HOME, ANDROID_NDK_HOME, and JAVA_HOME (see MOBILE.md), cargo-ndk, and the Rust
# targets aarch64-linux-android, armv7-linux-androideabi, and x86_64-linux-android.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
kind="${1:-debug}"
# Keys built into the app (Last.fm's, and fanart.tv's for artists' logos and pictures), from a
# private file outside the code, as for the Mac: lines such as `export NEEDLE_FANART_KEY=...`.
# Without it, people add their own in Settings.
if [ -f "$HOME/.needle-keys" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.needle-keys"
fi
app="$here/apps/android/app"
# On Windows (Git Bash), give the tools Windows paths: with MSYS_NO_PATHCONV set, a path like
# /c/Users/... would otherwise be read as C:\c\Users\...
if command -v cygpath > /dev/null; then app="$(cygpath -m "$app")"; fi

# The JavaScript engine for plugins (rquickjs) makes its bindings with bindgen on Android,
# which needs libclang (the NDK has one) and clang's own headers (stdbool.h). cargo ndk sets
# its own bindgen arguments, so the headers go in through C_INCLUDE_PATH, which it leaves alone.
ndk_llvm="$(ls -d "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/* | head -n 1)"
if command -v cygpath > /dev/null; then ndk_llvm="$(cygpath -m "$ndk_llvm")"; fi
export LIBCLANG_PATH="${LIBCLANG_PATH:-$ndk_llvm/$([ -f "$ndk_llvm/bin/libclang.dll" ] && echo bin || echo lib)}"
export C_INCLUDE_PATH="${C_INCLUDE_PATH:-$(ls -d "$ndk_llvm"/lib/clang/*/include | tail -n 1)}"

cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -P 26 -o "$app/src/main/jniLibs" \
    build --release -p needle-mobile
# Needle's Dolby decoder (see build-ffmpeg-android.sh), beside the core.
for abi in arm64-v8a armeabi-v7a x86_64; do
    cp "$here/third-party/ffmpeg/android/$abi/libneedle_ffmpeg.so" "$app/src/main/jniLibs/$abi/"
done
cargo run -q -p needle-mobile --bin uniffi-bindgen -- generate \
    --library target/x86_64-linux-android/release/libneedle_mobile.so \
    --language kotlin \
    --out-dir "$app/src/main/java" --no-format

# Discord's library is not in the repository; without it the APK has no Discord status.
if [ "$kind" != debug ] && [ ! -f "$here/apps/android/app/libs/discord_partner_sdk.aar" ]; then
    echo "warning: apps/android/app/libs/discord_partner_sdk.aar is missing: this APK has no Discord status" >&2
fi

cd "$here/apps/android"
if [ "$kind" = play ]; then
    ./gradlew --quiet :app:bundleRelease -PneedleStore=play -PneedlePlayBuild="${NEEDLE_PLAY_BUILD:-1}"
    ls -la app/build/outputs/bundle/release/*.aab
    exit 0
fi
task=$([ "$kind" = release ] && echo assembleRelease || echo assembleDebug)
./gradlew --quiet "$task"
ls -la app/build/outputs/apk/"$kind"/*.apk
