#!/bin/sh
# Sestaví dist/Suplik-Linux.AppImage v Dockeru (Ubuntu 22.04, x86_64). Po 10 minutách to vzdá.
set -e
cd "$(dirname "$0")/.."
docker build -q --platform linux/amd64 -t suplik-linux -f tools/linux.Dockerfile tools
docker run --rm --platform linux/amd64 -v "$PWD:/repo:ro" -v "$PWD/dist:/out" -v suplik-linux-target:/target -v suplik-linux-cargo:/root/.cargo/registry suplik-linux timeout 600 sh -ec '
  mkdir /src && cd /repo && tar c --exclude=target --exclude=target-win --exclude=.git --exclude=dist . | tar x -C /src
  cd /src/src-tauri && cargo test --quiet
  tauri="npx -y @tauri-apps/cli@2"
  $tauri build --no-bundle
  # Balicí nástroje jsou samy AppImage a emulace na Macu je kvůli značce v hlavičce ELF odmítne spustit.
  # Tauri pak skončí chybou až po přípravě složky, takže stačí značku vynulovat a balení dokončit.
  if $tauri bundle --bundles appimage; then
    cp /target/release/bundle/appimage/*.AppImage /out/.linux.AppImage
  else
    cd /target/release/bundle/appimage
    for f in tools/*.AppImage; do printf "\\000\\000\\000" | dd of=$f bs=1 seek=8 conv=notrunc status=none; done
    PATH=$PWD/tools:$PATH ARCH=x86_64 LDAI_OUTPUT=/out/.linux.AppImage tools/linuxdeploy-[0-9]*.AppImage --appdir "Šuplík.AppDir" --plugin gtk --output appimage
  fi
  mv /out/.linux.AppImage /out/Suplik-Linux.AppImage'
