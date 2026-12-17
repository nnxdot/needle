#!/usr/bin/env bash
# Builds the Mac app (apps/macos, SwiftUI with Liquid Glass) on a Mac with Xcode: Needle's core
# (crates/needle-mobile with its "desktop" feature) for Apple silicon, its Swift bindings, the
# icon and title fonts, then the app with xcodebuild, signed with Needle's own key (see
# mac-sign.sh; no Apple account, so nothing about one is in it).
#   scripts/build-mac-app.sh [release|debug|core]
# The app lands in apps/macos/build/<Release|Debug>/Needle.app, with its Dolby decoder
# (needle-ffmpeg, see build-ffmpeg-mac.sh) beside it when that has been built.
# Needs the Rust target aarch64-apple-darwin (ONNX Runtime, for stems, has no prebuilt library
# for Intel Macs).
set -euo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
# Keys built into the app (fanart.tv's, for artists' logos), from a private file outside the
# code: lines such as `export NEEDLE_FANART_KEY=...`. Without it, people add their own in Settings.
if [ -f "$HOME/.needle-keys" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.needle-keys"
fi
kind="${1:-release}"
mac="$here/apps/macos"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
export MACOSX_DEPLOYMENT_TARGET=15.0
# No home folder's name in the app (panic messages carry source paths).
unset RUSTFLAGS
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/build"
target_dir="${CARGO_TARGET_DIR:-$here/target}"

# The updater only installs a Needle signed with the same key as this one (see mac-sign.sh):
# the key's certificate fingerprint goes into the core. Ad hoc builds have none.
signing="${NEEDLE_SIGNING_DIR:-$HOME/.needle-signing}"
if [ -f "$signing/cert.pem" ]; then
    NEEDLE_MAC_SIGNER=$(openssl x509 -in "$signing/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g' | tr 'A-F' 'a-f')
    export NEEDLE_MAC_SIGNER
else
    unset NEEDLE_MAC_SIGNER
fi

case "$kind" in
    release)
        rust_profile="release"
        ;;
    debug)
        rust_profile="${NEEDLE_RUST_PROFILE:-mobile-dev}"
        ;;
    core)
        rust_profile="${NEEDLE_RUST_PROFILE:-release}"
        ;;
    *)
        echo "Usage: scripts/build-mac-app.sh [release|debug|core]" >&2
        exit 2
        ;;
esac
if [ "$rust_profile" = release ]; then
    cargo_profile_args=(--release)
    rust_profile_dir="release"
else
    cargo_profile_args=(--profile "$rust_profile")
    rust_profile_dir="$rust_profile"
    if [ "$rust_profile" = dev ]; then rust_profile_dir=debug; fi
fi

file_hash() {
    shasum -a 256 "$1" | awk '{print $1}'
}

copy_if_changed() {
    local src="$1" dst="$2"
    mkdir -p "$(dirname "$dst")"
    if [ ! -f "$dst" ] || ! cmp -s "$src" "$dst"; then
        cp "$src" "$dst"
    fi
}

triple=aarch64-apple-darwin
rustup target add "$triple" > /dev/null
cargo rustc "${cargo_profile_args[@]}" --locked -p needle-mobile --lib --crate-type staticlib --features desktop --target "$triple"
lib="$target_dir/$triple/$rust_profile_dir/libneedle_mobile.a"

# The Swift bindings, and the C header and module map the Swift side imports.
# Skip regenerating and recreating NeedleCore.xcframework when the static library and generated
# Swift file match the last stamp (preserving Xcode incremental compilation caches).
xcf_stamp="$mac/build/.needle-xcframework.stamp"
swift_out="$mac/Needle/Core/needle_mobile.swift"
lib_hash="$(file_hash "$lib")"
# The generator and its configuration can change independently of the native library.
binding_inputs="$(file_hash Cargo.lock) $(file_hash crates/needle-mobile/uniffi.toml) $(file_hash crates/uniffi-bindgen/Cargo.toml) $(file_hash crates/uniffi-bindgen/src/main.rs)"
# A deleted or modified slice, header or module map invalidates the cache.
binding_outputs() {
    (cd "$mac/NeedleCore.xcframework" && find . -type f -print | LC_ALL=C sort | while IFS= read -r path; do
        shasum -a 256 "$path"
    done) | shasum -a 256 | awk '{print $1}'
}
need_bindings=1
if [ -f "$swift_out" ] && [ -f "$mac/NeedleCore.xcframework/Info.plist" ] && [ -f "$xcf_stamp" ]; then
    if [ "$(cat "$xcf_stamp")" = "$rust_profile_dir $lib_hash $(file_hash "$swift_out") $binding_inputs $(binding_outputs)" ]; then
        need_bindings=0
    fi
fi
if [ "$need_bindings" -eq 1 ]; then
    gen="$(mktemp -d /tmp/needle-mac.XXXXXX)"
    trap 'rm -rf "$gen"' EXIT
    cargo run -q --locked -p uniffi-bindgen -- generate \
        --library "$lib" --language swift --out-dir "$gen" --no-format
    copy_if_changed "$gen/needle_mobile.swift" "$swift_out"
    mkdir -p "$gen/headers"
    cp "$gen/needle_mobileFFI.h" "$gen/headers/"
    cp "$gen/needle_mobileFFI.modulemap" "$gen/headers/module.modulemap"
    rm -rf "$mac/NeedleCore.xcframework"
    xcodebuild -create-xcframework -library "$lib" -headers "$gen/headers" \
        -output "$mac/NeedleCore.xcframework" > /dev/null
    rm -rf "$gen"
    trap - EXIT
    mkdir -p "$(dirname "$xcf_stamp")"
    printf '%s %s %s\n' "$rust_profile_dir" "$lib_hash" "$(file_hash "$swift_out") $binding_inputs $(binding_outputs)" > "$xcf_stamp"
fi
[ "$kind" = core ] && exit 0

# The icon and the fonts, in the app's resources.
resources="$mac/Needle/Resources"
mkdir -p "$resources"
# The icon: apps/macos/Needle.iconset, made from assets/icon by scripts/make-apple-icons.py.
if [ ! -f "$resources/Needle.icns" ] || [ -n "$(find "$mac/Needle.iconset" -newer "$resources/Needle.icns" -print -quit)" ]; then
    iconutil -c icns "$mac/Needle.iconset" -o "$resources/Needle.icns"
fi
# Needle's fonts for titles and text (SIL Open Font License; see assets/fonts).
for font in assets/fonts/*.ttf assets/fonts/*-OFL.txt; do
    [ -f "$font" ] || continue
    copy_if_changed "$font" "$resources/$(basename "$font")"
done

config=$([ "$kind" = debug ] && echo Debug || echo Release)
out="$mac/build/$config"
cd "$mac"
app="$out/Needle.app"
# A fresh app each time, and Xcode's own verdict: an app left from an earlier build must not
# pass for this one.
rm -rf "$app"
log="$(mktemp /tmp/needle-xcodebuild.XXXXXX)"
if ! xcodebuild -project Needle.xcodeproj -scheme Needle -configuration "$config" \
    -destination 'platform=macOS,arch=arm64' -derivedDataPath build/derived \
    MARKETING_VERSION="$version" CONFIGURATION_BUILD_DIR="$out" build > "$log" 2>&1; then
    grep -E "error:|BUILD" "$log" | head -40
    rm -f "$log"
    echo "The app was not built"
    exit 1
fi
grep -E "warning:|BUILD" "$log" | grep -vE "appintentsmetadataprocessor|ExplicitPrecompiledModules" || true
rm -f "$log"
[ -x "$app/Contents/MacOS/Needle" ] || { echo "The app was not built"; exit 1; }

# Next to Needle, where its core looks for the decoder.
ffmpeg="$here/third-party/ffmpeg/needle-ffmpeg-macos"
if [ -f "$ffmpeg" ]; then
    lipo -thin arm64 -output "$app/Contents/MacOS/needle-ffmpeg" "$ffmpeg" 2>/dev/null || cp "$ffmpeg" "$app/Contents/MacOS/needle-ffmpeg"
    chmod 755 "$app/Contents/MacOS/needle-ffmpeg"
fi
# The Apple Music player page (its one source is assets/apple-music-player), for
# AppleMusicWebPlayer.swift. Apple's MusicKit script is not in it: the page loads it from Apple.
page="$app/Contents/Resources/AppleMusicPlayer"
rm -rf "$page"
mkdir -p "$page"
cp "$here/assets/apple-music-player/index.html" "$here/assets/apple-music-player/player.js" "$page/"
xattr -cr "$app"
source "$here/scripts/mac-sign.sh"
mac_sign "$app"
echo "Built $app ($version)"
