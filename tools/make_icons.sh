#!/bin/sh
# Makes the macOS and Windows icons from ui/logo.svg (run on a Mac).
set -e
cd "$(dirname "$0")/.."
t=$(mktemp -d); mkdir "$t/i.iconset"; out=src-tauri/icons
sips -s format png -Z 1024 ui/logo.svg --out "$t/1024.png" >/dev/null
for s in 16 32 48 64 128 256 512; do sips -z $s $s "$t/1024.png" --out "$t/$s.png" >/dev/null; done
for s in 16 32 128 256 512; do cp "$t/$s.png" "$t/i.iconset/icon_${s}x$s.png"; d=$((s*2)); cp "$t/$d.png" "$t/i.iconset/icon_${s}x$s@2x.png"; done
iconutil -c icns "$t/i.iconset" -o $out/icon.icns
cp "$t/512.png" $out/icon.png
python3 -I - "$t" $out/icon.ico <<'P'
import struct, sys
sizes = [16, 32, 48, 64, 128, 256]
data = [open(f'{sys.argv[1]}/{s}.png', 'rb').read() for s in sizes]
head, off = struct.pack('<HHH', 0, 1, len(sizes)), 6 + 16 * len(sizes)
for s, d in zip(sizes, data):
    head += struct.pack('<BBBBHHII', s % 256, s % 256, 0, 0, 1, 32, len(d), off); off += len(d)
open(sys.argv[2], 'wb').write(head + b''.join(data))
P
# Background of the macOS disk image, normal and Retina size in one file
sips -s format png -Z 660 src-tauri/dmg/background.svg --out "$t/bg.png" >/dev/null
sips -s format png -Z 1320 src-tauri/dmg/background.svg --out "$t/bg@2x.png" >/dev/null
tiffutil -cathidpicheck "$t/bg.png" "$t/bg@2x.png" -out src-tauri/dmg/background.tiff 2>/dev/null
