#!/usr/bin/env bash
set -euo pipefail

# Build a minimal static FFmpeg with the ByteVC2 patch for the native host.
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
ffmpeg_commit=f6e945886e17c2cf882143bd98222b1bd66ffe28
x264_commit=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
prefix="$work/x264-install"
case "$(uname -m)" in arm64|aarch64) arch=arm64 ;; x86_64|amd64) arch=x64 ;; *) echo 'Unsupported architecture' >&2; exit 1 ;; esac
case "$(uname -s)" in
  MINGW*|MSYS*) suffix=.exe; extra_ldflags=-static; cc_flags='--cc=clang --cxx=clang++'; export CC=clang CXX=clang++ ;;
  Darwin) suffix=; extra_ldflags=; cc_flags= ;;
  Linux) suffix=; extra_ldflags=; cc_flags= ;;
  *) echo 'Unsupported platform' >&2; exit 1 ;;
esac

out="$root/build/bytevc2/$arch"
mkdir -p "$out"
fetch() {
    local archive="$out/$2.tar.gz"
    if [[ -f "$archive" ]]; then
        printf '%s  %s\n' "$3" "$archive" | sha256sum --check
        return
    fi
    curl -fsSL "https://codeload.github.com/$1/tar.gz/$2" -o "$work/$2.tar.gz"
    printf '%s  %s\n' "$3" "$work/$2.tar.gz" | sha256sum --check
    mv "$work/$2.tar.gz" "$archive"
}
fetch mirror/x264 "$x264_commit" cd71a7515b0e9a012e1ac9b1f8415bebcaf6fc97d4db32286642ac4c0fbe24f9
fetch jellyfin/jellyfin-ffmpeg "$ffmpeg_commit" 05ed62f673ab735cf798870cd3eb31f3588286194fa4f000f2279e21059fd7d1
mkdir "$work/x264"
tar -xzf "$out/$x264_commit.tar.gz" -C "$work/x264" --strip-components=1
(cd "$work/x264" && ./configure --prefix="$prefix" --enable-static --disable-cli --disable-asm && make -j4 && make install)

mkdir "$work/ffmpeg"
tar -xzf "$out/$ffmpeg_commit.tar.gz" -C "$work/ffmpeg" --strip-components=1
cd "$work/ffmpeg"
patch -p1 < "$root/vendor/bytevc2/0001-add-bvc2-decoder.patch"
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
./configure --disable-everything --disable-doc --disable-debug --disable-autodetect --disable-asm \
  --disable-ffplay --disable-ffprobe --enable-ffmpeg --enable-static --disable-shared \
  --enable-protocol=file,pipe --enable-demuxer=mov --enable-muxer=mp4 \
  --enable-decoder=bvc2,hevc,aac --enable-parser=hevc --enable-encoder=libx264,aac --enable-libx264 \
  --enable-filter=scale,format,aresample --enable-gpl --enable-version3 \
  --pkg-config-flags=--static $cc_flags ${extra_ldflags:+--extra-ldflags=$extra_ldflags}
make -j4 "ffmpeg$suffix"
./ffmpeg$suffix -hide_banner -decoders 2>&1 | grep -q ' bvc2 '
./ffmpeg$suffix -hide_banner -decoders 2>&1 | grep -q ' hevc '
./ffmpeg$suffix -hide_banner -encoders 2>&1 | grep -q ' libx264 '
install -m755 "ffmpeg$suffix" "$out/yingke-bvc2-ffmpeg$suffix"

if [[ $(uname -s) == Linux && $arch == x64 ]]; then
    cd "$root"
    mkdir -p dist/bytevc2
    name=yingke-bvc2-ffmpeg-0.2.0
    tarargs=(--sort=name --numeric-owner --owner=0 --group=0 --mtime='@0')
    tar "${tarargs[@]}" --transform="s|^|$name-linux-x86_64/|" -cf - \
        LICENSE licenses/README.md vendor/bytevc2/README.md -C "$out" yingke-bvc2-ffmpeg \
        | zstd -q -T0 -3 -f -o "dist/bytevc2/$name-linux-x86_64.tar.zst"
    tar "${tarargs[@]}" --transform="s|^|$name/|" -cf - \
        LICENSE licenses/README.md vendor/bytevc2 scripts/build-bytevc2.sh \
        "build/bytevc2/x64/$x264_commit.tar.gz" "build/bytevc2/x64/$ffmpeg_commit.tar.gz" \
        | zstd -q -T0 -3 -f -o "dist/bytevc2/$name-source.tar.zst"
    cd dist/bytevc2
    sha256sum "$name-linux-x86_64.tar.zst" "$name-source.tar.zst" >SHA256SUMS
    sha256sum --check SHA256SUMS
fi
