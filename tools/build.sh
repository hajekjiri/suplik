#!/bin/bash
# Builds the release program for the current system. Usage: tools/build.sh OUT_FILE
set -euo pipefail
out=$1; mkdir -p "$(dirname "$out")"; out="$(cd "$(dirname "$out")" && pwd)/$(basename "$out")"
cd "$(dirname "$0")/../src-tauri"
tauri=(npx -y @tauri-apps/cli@2.13.1)
case "$(uname -s)" in
  Darwin)
    "${tauri[@]}" build --bundles app --target universal-apple-darwin
    app="target/universal-apple-darwin/release/bundle/macos/Šuplík.app"
    codesign --verify --deep --strict "$app"
    ditto -c -k --keepParent "$app" "$out" ;;
  Linux)
    rm -rf target/release/bundle
    "${tauri[@]}" build --bundles appimage
    cp target/release/bundle/appimage/*.AppImage "$out" ;;
  *)
    cargo build --release --features custom-protocol
    cp target/release/suplik.exe "$out" ;;
esac
ls -l "$out"
