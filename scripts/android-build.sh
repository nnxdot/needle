#!/usr/bin/env bash
# Builds the Android app: Needle's core (crates/needle-mobile) for phones, 32-bit TVs, and
# the emulator, its Kotlin bindings, then the app with Gradle (64-bit; -PneedleAbis=armeabi-v7a
# packages the 32-bit APK from the same libraries).
#   scripts/android-build.sh [debug|release|play]
# debug: builds with the fast mobile-dev Rust profile (skips ThinLTO, keeps incremental on) and
# defaults to NEEDLE_ABIS=arm64-v8a,x86_64 (matching Gradle's default packaged ABIs; set
# NEEDLE_ABIS=arm64-v8a or x86_64 for single-ABI iteration, NEEDLE_ABIS=all for all three, or
# NEEDLE_RUST_PROFILE=release for a full release-profile core).
# release / play: always builds all three ABIs with --release --locked (release settings intact).
# play: the Google Play bundle (PLAY.md), one unsigned .aab with all three ABIs; set
# NEEDLE_PLAY_BUILD=N for the version code <site code> * 1000 + N (2.1.0: 15001 by default).
# Needs ANDROID_HOME, ANDROID_NDK_HOME, and JAVA_HOME (see MOBILE.md), cargo-ndk, and the Rust
# targets aarch64-linux-android, armv7-linux-androideabi, and x86_64-linux-android.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
kind="${1:-debug}"
case "$kind" in
    debug|release|play) ;;
    *) echo "Usage: scripts/android-build.sh [debug|release|play]" >&2; exit 2 ;;
esac
# Keys built into the app (Last.fm's, and fanart.tv's for artists' logos and pictures), from a
# private file outside the code, as for the Mac: lines such as `export NEEDLE_FANART_KEY=...`.
# Without it, people add their own in Settings.
if [ -f "$HOME/.needle-keys" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.needle-keys"
fi
app="$here/apps/android/app"
target_dir="${CARGO_TARGET_DIR:-$here/target}"
# On Windows (Git Bash), give the tools Windows paths: with MSYS_NO_PATHCONV set, a path like
# /c/Users/... would otherwise be read as C:\c\Users\...
if command -v cygpath > /dev/null; then
    app="$(cygpath -m "$app")"
    target_dir_tool="$(cygpath -m "$target_dir")"
else
    target_dir_tool="$target_dir"
fi

file_hash() {
    if command -v sha256sum > /dev/null; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum > /dev/null; then
        shasum -a 256 "$1" | awk '{print $1}'
    else
        cksum "$1" | awk '{print $1 "-" $2}'
    fi
}

copy_if_changed() {
    local src="$1" dst="$2"
    mkdir -p "$(dirname "$dst")"
    if [ ! -f "$dst" ] || ! cmp -s "$src" "$dst"; then
        cp "$src" "$dst"
    fi
}

abi_triple() {
    case "$1" in
        arm64-v8a) echo "aarch64-linux-android" ;;
        armeabi-v7a) echo "armv7-linux-androideabi" ;;
        x86_64) echo "x86_64-linux-android" ;;
        *) echo "Unsupported Android ABI: $1" >&2; exit 2 ;;
    esac
}

# The JavaScript engine for plugins (rquickjs) makes its bindings with bindgen on Android,
# which needs libclang (the NDK has one) and clang's own headers (stdbool.h).
ndk_llvm="$(ls -d "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/* | head -n 1)"
if command -v cygpath > /dev/null; then ndk_llvm="$(cygpath -m "$ndk_llvm")"; fi
export LIBCLANG_PATH="${LIBCLANG_PATH:-$ndk_llvm/$([ -f "$ndk_llvm/bin/libclang.dll" ] && echo bin || echo lib)}"
export C_INCLUDE_PATH="${C_INCLUDE_PATH:-$(ls -d "$ndk_llvm"/lib/clang/*/include | tail -n 1)}"

if [ "$kind" = debug ]; then
    rust_profile="${NEEDLE_RUST_PROFILE:-mobile-dev}"
    raw_abis="${NEEDLE_ABIS:-arm64-v8a,x86_64}"
    if [ "$raw_abis" = all ]; then
        raw_abis="arm64-v8a,armeabi-v7a,x86_64"
    fi
else
    rust_profile="release"
    raw_abis="arm64-v8a,armeabi-v7a,x86_64"
fi

if [ "$rust_profile" = release ]; then
    cargo_profile_args=(--release)
    rust_profile_dir="release"
else
    cargo_profile_args=(--profile "$rust_profile")
    rust_profile_dir="$rust_profile"
    if [ "$rust_profile" = dev ]; then rust_profile_dir=debug; fi
fi

IFS=',' read -r -a raw_abi_list <<< "$raw_abis"
abis=()
ndk_target_args=()
api_level=26
bindgen_env=()
for abi in "${raw_abi_list[@]}"; do
    abi="$(echo "$abi" | tr -d '[:space:]')"
    [ -z "$abi" ] && continue
    triple="$(abi_triple "$abi")"
    # Bindgen checks the hyphenated target key before cargo-ndk's underscored one.
    # Quote SDK paths with spaces and include the API level required by NDK r30.
    clang_target="${triple/armv7-/armv7a-}"
    bindgen_env+=("BINDGEN_EXTRA_CLANG_ARGS_$triple=--target=$clang_target$api_level --sysroot=\"$ndk_llvm/sysroot\"")
    abis+=("$abi")
    ndk_target_args+=(-t "$abi")
done
if [ "${#abis[@]}" -eq 0 ]; then
    echo "NEEDLE_ABIS must specify at least one of arm64-v8a, armeabi-v7a, x86_64" >&2
    exit 2
fi
abis_csv="$(IFS=','; echo "${abis[*]}")"

# Stage cargo-ndk outputs in a per-run temp dir and sync only changed bytes so unchanged .so
# files keep their timestamps (preserving Gradle incremental/cache hits), shared CARGO_TARGET_DIR
# checkouts never collide, and no stale ABIs linger.
stage_jni="$(mktemp -d)"
gen=""
cleanup() {
    rm -rf "$stage_jni" ${gen:+"$gen"}
}
trap cleanup EXIT
if command -v cygpath > /dev/null; then stage_jni_tool="$(cygpath -m "$stage_jni")"; else stage_jni_tool="$stage_jni"; fi

env "${bindgen_env[@]}" cargo ndk "${ndk_target_args[@]}" -P "$api_level" -o "$stage_jni_tool" \
    build --locked "${cargo_profile_args[@]}" -p needle-mobile

# Remove any ABI directories not part of this build so stale .so files from another profile or
# ABI set can never bleed into the APK.
for known_abi in arm64-v8a armeabi-v7a x86_64; do
    keep=0
    for abi in "${abis[@]}"; do
        if [ "$abi" = "$known_abi" ]; then keep=1; break; fi
    done
    if [ "$keep" -eq 0 ]; then
        rm -f "$app/src/main/jniLibs/$known_abi/libneedle_mobile.so" \
              "$app/src/main/jniLibs/$known_abi/libneedle_ffmpeg.so"
    fi
done

for abi in "${abis[@]}"; do
    dst_dir="$app/src/main/jniLibs/$abi"
    mkdir -p "$dst_dir"
    [ -s "$stage_jni/$abi/libneedle_mobile.so" ] || { echo "Missing core for $abi" >&2; exit 1; }
    # Sync staged native libraries from cargo-ndk.
    for so in "$stage_jni/$abi"/*.so; do
        [ -f "$so" ] || continue
        copy_if_changed "$so" "$dst_dir/$(basename "$so")"
    done
    # Needle's Dolby decoder (see build-ffmpeg-android.sh), beside the core.
    copy_if_changed "$here/third-party/ffmpeg/android/$abi/libneedle_ffmpeg.so" "$dst_dir/libneedle_ffmpeg.so"

done

# Generate Kotlin bindings via the dedicated host-only crates/uniffi-bindgen tool. Skip work
# completely when the compiled library and generated Kotlin file match the checkout's stamp, and
# only overwrite needle_mobile.kt if its bytes actually changed (preserving Gradle Kotlin cache).
first_triple="$(abi_triple "${abis[0]}")"
bindgen_lib="$target_dir/$first_triple/$rust_profile_dir/libneedle_mobile.so"
bindgen_lib_tool="$target_dir_tool/$first_triple/$rust_profile_dir/libneedle_mobile.so"
kt_out="$app/src/main/java/fyi/nnx/needle/core/needle_mobile.kt"
kt_stamp="$here/apps/android/app/build/.needle-uniffi-kotlin.stamp"
# The generator and its configuration can change independently of the native library.
binding_inputs="$(file_hash Cargo.lock) $(file_hash crates/needle-mobile/uniffi.toml) $(file_hash crates/uniffi-bindgen/Cargo.toml) $(file_hash crates/uniffi-bindgen/src/main.rs)"
lib_hash="$binding_inputs $(file_hash "$bindgen_lib")"
need_bindgen=1
if [ -f "$kt_out" ] && [ -f "$kt_stamp" ]; then
    kt_hash="$(file_hash "$kt_out")"
    if [ "$(cat "$kt_stamp")" = "$lib_hash $kt_hash" ]; then
        need_bindgen=0
    fi
fi
if [ "$need_bindgen" -eq 1 ]; then
    gen="$(mktemp -d)"
    if command -v cygpath > /dev/null; then gen_tool="$(cygpath -m "$gen")"; else gen_tool="$gen"; fi
    cargo run -q --locked -p uniffi-bindgen -- generate \
        --library "$bindgen_lib_tool" \
        --language kotlin \
        --out-dir "$gen_tool" --no-format
    copy_if_changed "$gen/fyi/nnx/needle/core/needle_mobile.kt" "$kt_out"
    mkdir -p "$(dirname "$kt_stamp")"
    printf '%s %s\n' "$lib_hash" "$(file_hash "$kt_out")" > "$kt_stamp"
fi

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
if [ "$kind" = release ]; then
    ./gradlew --quiet :app:assembleRelease
    ls -la app/build/outputs/apk/release/*.apk
    exit 0
fi
./gradlew --quiet :app:assembleDebug -PneedleAbis="$abis_csv"
ls -la app/build/outputs/apk/debug/*.apk
