#!/bin/bash
# Prepares what the AppImage needs to play videos. Usage: tools/linux_media.sh OUT_DIR (then OUT_DIR/plugins and OUT_DIR/helpers)
# Only GStreamer plugins listed here go in, all of them LGPL. FFmpeg is built from source: the one in Ubuntu is under the GPL.
set -euo pipefail
version=4.4.9 sha256=c85dc1f9f35c34bcd1bbba3fdbb44ece296e13769f822534b28b7b1c7be302a1
plugins=(
  coreelements playback typefindfunctions app autodetect audioparsers videoparsersbad                         # the frame
  isomp4 matroska avi ogg wavparse                                                                            # containers
  libav jpeg opus vorbis                                                                                      # decoders
  audioconvert audioresample audiofx audiorate volume interleave alsa pulseaudio                              # sound
  opengl videoconvert videoscale videorate videofilter debugutilsbad subenc                                   # picture
)
decoders=h264,hevc,vp8,vp9,mpeg4,msmpeg4v1,msmpeg4v2,msmpeg4v3,h263,h263p,mjpeg,aac,aac_latm,mp3,mp2,ac3,eac3,alac,flac,amrnb,amrwb,adpcm_ima_qt,adpcm_ima_wav,adpcm_ms
mkdir -p "$1"; out=$(cd "$1" && pwd)
from=/usr/lib/$(uname -m)-linux-gnu

ffmpeg=$out/ffmpeg-$(sha256sum "$0" | cut -c1-12) # a change of this script builds it again
if [ ! -e "$ffmpeg/lib/libavcodec.so.58" ]; then
  rm -rf "$out"/ffmpeg-* "$out/src"; mkdir "$out/src"
  curl -sSfL --retry 3 -o "$out/src/ffmpeg.tar.xz" "https://ffmpeg.org/releases/ffmpeg-$version.tar.xz"
  echo "$sha256  $out/src/ffmpeg.tar.xz" | sha256sum -c -
  tar xJf "$out/src/ffmpeg.tar.xz" -C "$out/src" --strip-components=1
  # FFmpeg expects a separate buffer for each plane here, but GStreamer gives one for all. A missing reference picture, usual
  # in a damaged HEVC video, then took down the whole window. Fill only the buffers that exist, like older versions did.
  sed -i '/pixel_shift) {/{n;s/i < nb_planes; i++/i < nb_planes \&\& frame->frame->buf[i]; i++/}' "$out/src/libavcodec/hevc_refs.c"
  grep -q 'nb_planes && frame->frame->buf\[i\]' "$out/src/libavcodec/hevc_refs.c"
  # No network, no encoders and nothing from other libraries. Without --enable-gpl and --enable-nonfree the result is LGPL 2.1+.
  (cd "$out/src" && ./configure --prefix="$ffmpeg" --enable-shared --disable-static --disable-programs --disable-doc --disable-debug \
    --disable-autodetect --disable-network --disable-avdevice --disable-everything --enable-decoder="$decoders" >/dev/null
    make -j"$(nproc)" >/dev/null && make install >/dev/null)
  cp "$out/src/COPYING.LGPLv2.1" "$ffmpeg/"
  rm -rf "$out/src"
fi

rm -rf "$out/plugins" "$out/helpers"; mkdir "$out/plugins" "$out/helpers"
for p in "${plugins[@]}"; do cp "$from/gstreamer-1.0/libgst$p.so" "$out/plugins/"; done
patchelf --force-rpath --set-rpath "$ffmpeg/lib" "$out/plugins/libgstlibav.so" # linuxdeploy follows it and takes our FFmpeg
cp "$from/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" "$out/helpers/"
mkdir -p "$out/doc"; cp "$ffmpeg/COPYING.LGPLv2.1" "$out/doc/"
for p in alsa gl libav plugins-bad plugins-base plugins-good pulseaudio; do cp "/usr/share/doc/gstreamer1.0-$p/copyright" "$out/doc/gstreamer1.0-$p.txt"; done
echo "FFmpeg $version, LGPL 2.1 or later. Source: https://ffmpeg.org/releases/ffmpeg-$version.tar.xz, with a one-line fix in libavcodec/hevc_refs.c, built by tools/linux_media.sh in https://github.com/hajekjiri/suplik" > "$out/doc/README"
