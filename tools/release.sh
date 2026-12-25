#!/bin/sh
# Sestaví a vydá verzi z Cargo.toml na GitHubu. Spouštět na Macu s podpisovým klíčem v ~/.config/suplik/podpis.key.
# Před spuštěním: zvýšit verzi v Cargo.toml a tauri.conf.json, doplnit CHANGELOG.md a vše uložit do gitu.
set -e
cd "$(dirname "$0")/.."
test -z "$(git status --porcelain)" || { echo "Nejdřív uložte změny do gitu."; exit 1; }
logs=$(mktemp -d); mkdir -p dist
echo "Sestavuji, záznamy jsou v $logs"
(cd src-tauri && cargo build --release --features custom-protocol --target x86_64-pc-windows-gnu --target-dir target-win) > "$logs/windows" 2>&1 & win=$!
(cd src-tauri && cargo test && npx -y @tauri-apps/cli@2 build --bundles app --target universal-apple-darwin) > "$logs/mac" 2>&1 & mac=$!
sh tools/build_linux.sh > "$logs/linux" 2>&1 & lin=$!
wait $win || { tail "$logs/windows"; exit 1; }
wait $mac || { tail "$logs/mac"; exit 1; }
wait $lin || { tail "$logs/linux"; exit 1; }
app="src-tauri/target/universal-apple-darwin/release/bundle/macos/Šuplík.app"
codesign --verify --deep --strict "$app"
cp src-tauri/target-win/x86_64-pc-windows-gnu/release/suplik.exe dist/Suplik.exe
ditto -c -k --keepParent "$app" dist/Suplik-Mac.zip
version=$(python3 -I tools/make_update.py)
(cd src-tauri && cargo run -q --example sign -- ../dist/aktualizace.json)
# Zveřejní se najednou, až je nahrané všechno, aby aplikace nenašly půlku vydání.
git push origin HEAD
gh release create "v$version" --draft --target "$(git rev-parse HEAD)" --title "Šuplík $version" --notes-file dist/novinky.md \
  dist/Suplik.exe dist/Suplik-Mac.zip dist/Suplik-Linux.AppImage dist/aktualizace.json dist/aktualizace.json.sig
gh release edit "v$version" --draft=false --latest
git fetch -q --tags
echo "Vydáno $version"
