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
    # dmgbuild writes the window layout itself, so it needs neither Finder nor a screen.
    python3 -m venv target/dmgbuild && target/dmgbuild/bin/pip install -q dmgbuild==2.0.0
    for attempt in 1 2 3; do # hdiutil is sometimes "busy" on build machines
      target/dmgbuild/bin/dmgbuild -s dmg/settings.py -D app="$app" -D here="$PWD/dmg" Šuplík "$out" && break
      [ "$attempt" = 3 ] && exit 1; sleep 5
    done
    hdiutil verify -quiet "$out" ;;
  Linux)
    rm -rf target/release/bundle
    bash ../tools/linux_media.sh target/media
    export GSTREAMER_PLUGINS_DIR="$PWD/target/media/plugins" GSTREAMER_HELPERS_DIR="$PWD/target/media/helpers"
    "${tauri[@]}" build --bundles appimage
    cp target/release/bundle/appimage/*.AppImage "$out" ;;
  *)
    cargo build --release --features custom-protocol
    cp target/release/suplik.exe "$out" ;;
esac
ls -l "$out"
