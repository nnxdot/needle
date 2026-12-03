#!/usr/bin/env bash
# On a Mac: builds the spike four ways, all WITHOUT an Apple team:
#   adhoc/     ad hoc, no hardened runtime
#   needle/    Needle's own key (as the Mac download), no hardened runtime
#   hardened/  Needle's own key, hardened runtime
#   sandbox/   ad hoc, in Apple's sandbox (network client + server only)
set -euo pipefail
cd "$(dirname "$0")"
swiftc -swift-version 5 -O -o spike main.swift -framework AppKit -framework WebKit -framework Network
signing="$HOME/.needle-signing"
identity=""
if [ -f "$signing/needle.keychain-db" ]; then
    security unlock-keychain -p "$(cat "$signing/keychain.pass")" "$signing/needle.keychain-db"
    identity=$(security find-identity -p codesigning "$signing/needle.keychain-db" | awk '/"Needle"/ { print $2; exit }')
fi
for v in adhoc needle hardened sandbox; do
    app="$v/Spike.app"
    rm -rf "$v"; mkdir -p "$app/Contents/MacOS"
    cp Info.plist "$app/Contents/"; cp spike "$app/Contents/MacOS/"
    case $v in
        adhoc) codesign --force --sign - "$app" ;;
        needle) codesign --force --sign "$identity" --keychain "$signing/needle.keychain-db" "$app" ;;
        hardened) codesign --force --options runtime --sign "$identity" --keychain "$signing/needle.keychain-db" "$app" ;;
        sandbox) codesign --force --sign - --entitlements sandbox.entitlements "$app" ;;
    esac
    codesign -dv "$app" 2>&1 | grep -E "^(Signature|Authority|CodeDirectory|Runtime)" | sed "s/^/$v: /" | grep -v "Authority=Needle" || true
done
