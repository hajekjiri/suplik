#!/bin/sh
# Signs a file with the key in SIGNING_KEY (32 bytes of Ed25519, hex) and verifies it against the public key in the repo.
# Needs only openssl, so no other library ever touches the key. Usage: SIGNING_KEY=… sh tools/sign.sh FILE
set -eu
file=$1
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
umask 077
unhex() { python3 -I -c 'import sys; sys.stdout.buffer.write(bytes.fromhex(sys.stdin.read().strip()))'; }
{ printf 302e020100300506032b657004220420; printf %s "$SIGNING_KEY" | tr -d '[:space:]'; } | unhex > "$t/key.der"
{ printf 302a300506032b6570032100; tr -d '[:space:]' < "$(dirname "$0")/../src-tauri/data/update-key.pub"; } | unhex > "$t/pub.der"
openssl pkeyutl -sign -rawin -inkey "$t/key.der" -keyform DER -in "$file" -out "$t/sig"
openssl pkeyutl -verify -rawin -pubin -inkey "$t/pub.der" -keyform DER -in "$file" -sigfile "$t/sig" > /dev/null || { echo "The key does not belong to the public key in the program."; exit 1; }
python3 -I -c 'import sys; sys.stdout.write(open(sys.argv[1], "rb").read().hex())' "$t/sig" > "$file.sig"
