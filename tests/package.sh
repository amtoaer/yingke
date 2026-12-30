#!/usr/bin/env bash
# Check local archives without installing or signing them.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$PWD/dist
name=yingke-0.2.0
linux=$name-linux-x86_64
stage=$(mktemp -d "$PWD/target/archive-check.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage"/{arch,build,xdg}
(cd "$dir" && sha256sum --check SHA256SUMS)
bsdtar -xf "$dir/$linux.tar.zst" -C "$stage"
bsdtar -xf "$dir/$name-source.tar.zst" -C "$stage"
for file in Cargo.toml Cargo.lock README.md LICENSE samples/暮色列车.mp4; do
    cmp "$file" "$stage/$name/$file"
done
for tree in crates assets scripts tests packaging; do
    diff -qr -x __pycache__ -x '*.pyc' "$tree" "$stage/$name/$tree"
done
if find "$stage" \( -name '.git' -o -name '.env*' -o -name 'target' -o -name '*.sqlite*' \
    -o -name '*.key' -o -name '*.pem' -o -name '*.log' -o -name '*.db' -o -name 'device.json' \
    -o -name '*.cookie' -o -name 'profile.json' -o -name '*.har' -o -name '.netrc' \) -print | grep .; then
    exit 1
fi
diff -u <(printf '%s\n' "$stage/$name/samples/暮色列车.mp4") \
    <(find "$stage" -type f \( -iname '*.mp4' -o -iname '*.mkv' -o -iname '*.webm' -o -iname '*.m4s' \))
if grep -rIlE -- '-----BEGIN .*PRIVATE KEY-----|/home/[^ /]+/|https?://[^[:space:]]+\.mp4\?' "$stage/$linux/docs"; then
    exit 1
fi

check_pair() {
    local root=$1 bin=$2 help
    diff -u <(printf '%s\n' "$bin/yingke" "$bin/yingke-mpv") \
        <(find "$root" -type f -perm /111 | LC_ALL=C sort)
    cmp "$dir/yingke" "$bin/yingke"
    cmp "$dir/yingke-mpv" "$bin/yingke-mpv"
    "$bin/yingke" --version
    help=$("$bin/yingke" --help)
    [[ "$help" == *--episode* && "$help" != *--api* && "$help" != *--app* ]]
    if grep -aq 'YINGKE_FIXTURE_PORT' "$bin/yingke"; then exit 1; fi
}
check_pair "$stage/$linux" "$stage/$linux"
desktop-file-validate "$stage/$linux/packaging/io.github.amtoaer.Yingke.desktop"
test -f "$stage/$linux/licenses/LICENSE-Rune"
for file in cargo-packages.txt cargo-notices.txt; do
    test -s "$stage/$linux/licenses/$file"
    cmp "$stage/$linux/licenses/$file" "$stage/$name/licenses/$file"
done
TEST_WORKER="$stage/$linux/yingke-mpv" tests/run.sh worker
echo 'PASS Linux binary pair, worker playback and source archive'

if command -v makepkg >/dev/null; then
    cp /etc/makepkg.conf "$stage/makepkg.conf"
    printf '%s\n' 'COMPRESSZST=(zstd -c -T0 -3 -)' 'PACKAGER="Yingke local build <build@localhost.invalid>"' >> "$stage/makepkg.conf"
    cp "$dir/PKGBUILD" "$stage/build/"
    ln -s "$dir/$linux.tar.zst" "$stage/build/"
    (
        cd "$stage/build"
        export XDG_CONFIG_HOME="$stage/xdg" PKGDEST="$PWD" BUILDDIR="$PWD" SRCDEST="$PWD"
        makepkg --config "$stage/makepkg.conf" --nosign --noconfirm --clean --nocheck
    )
    bsdtar -xf "$stage/build/$name"-*.pkg.tar.zst -C "$stage/arch"
    check_pair "$stage/arch" "$stage/arch/usr/bin"
    desktop-file-validate "$stage/arch/usr/share/applications/io.github.amtoaer.Yingke.desktop"
    diff -qr "$stage/$linux/licenses" "$stage/arch/usr/share/doc/yingke/licenses"
    cp "$stage/build/$name"-*.pkg.tar.zst "$dir/"
    (cd "$dir" && sed -i '/\.pkg\.tar\.zst$/d' SHA256SUMS && sha256sum "$name"-*.pkg.tar.zst >>SHA256SUMS)
    echo 'PASS Arch binary pair and desktop entry'
else
    echo 'SKIP Arch package (makepkg not installed)'
fi

if [[ -d "$dir/bytevc2" ]]; then
    component=yingke-bvc2-ffmpeg-0.2.0
    (cd "$dir/bytevc2" && sha256sum --check SHA256SUMS)
    bsdtar -xf "$dir/bytevc2/$component-linux-x86_64.tar.zst" -C "$stage"
    bsdtar -xf "$dir/bytevc2/$component-source.tar.zst" -C "$stage"
    converter="$stage/$component-linux-x86_64/yingke-bvc2-ffmpeg"
    "$converter" -hide_banner -decoders | grep ' bvc2 '
    "$converter" -hide_banner -encoders | grep ' libx264 '
    cmp scripts/build-bytevc2.sh "$stage/$component/scripts/build-bytevc2.sh"
    cmp vendor/bytevc2/0001-add-bvc2-decoder.patch "$stage/$component/vendor/bytevc2/0001-add-bvc2-decoder.patch"
    sources=("$stage/$component"/build/bytevc2/x64/*.tar.gz)
    test "${#sources[@]}" -eq 2
    echo 'PASS optional ByteVC2 component and sources'
fi
