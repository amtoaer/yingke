#!/usr/bin/env bash
# Local Arch packaging and verification. Never installs or signs the package.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$PWD/dist
name=yingke-0.2.0
linux=$name-linux-x86_64
test -f "$dir/$linux.tar.zst"
test -f "$dir/$name-source.tar.zst"
stage=$(mktemp -d "$PWD/target/archive-check.XXXXXXXX")
printf 'Staging in %s\n' "$stage"
mkdir -p "$stage"/{arch,source,linux,build,xdg}
# Use a private copy so packaging does not change the user's makepkg configuration.
cp /etc/makepkg.conf "$stage/makepkg.conf"
printf '%s\n' 'COMPRESSZST=(zstd -c -T0 -3 -)' 'PACKAGER="Yingke local build <build@localhost.invalid>"' >> "$stage/makepkg.conf"
cp "$dir/PKGBUILD" "$stage/build/"
ln -s "$dir/$linux.tar.zst" "$stage/build/"
(
    cd "$stage/build"
    export XDG_CONFIG_HOME="$stage/xdg" PKGDEST="$PWD" BUILDDIR="$PWD" SRCDEST="$PWD"
    makepkg --config "$stage/makepkg.conf" --nosign --noconfirm --clean --nocheck
    cp "$name"-*.pkg.tar.zst "$dir/"
)
(
    cd "$dir"
    sed -i -e '/\.pkg\.tar\.zst$/d' -e '/ VERIFIED\.md$/d' SHA256SUMS
    sha256sum "$name"-*.pkg.tar.zst >>SHA256SUMS
    sha256sum --check SHA256SUMS
)
bsdtar -xf "$dir/$linux.tar.zst" -C "$stage/linux"
bsdtar -xf "$dir/$name-source.tar.zst" -C "$stage/source"
bsdtar -xf "$dir/$name"-*.pkg.tar.zst -C "$stage/arch"
for exe in yingke yingke-mpv; do
    cmp "$dir/$linux/$exe" "$stage/linux/$linux/$exe"
    cmp "$dir/$linux/$exe" "$stage/arch/usr/bin/$exe"
done
for item in Cargo.lock Cargo.toml README.md docs/REPORT.md docs/REPORT.html; do
    cmp "$item" "$stage/source/$name/$item"
done
test -f "$stage/arch/usr/share/doc/yingke/licenses/LICENSE-Rune"
for folder in "$stage/linux/$linux" "$stage/arch/usr/share/doc/yingke";do
    cmp docs/REPORT.html "$folder/docs/REPORT.html"
    cmp docs/evidence/0.2.0/results.json "$folder/docs/evidence/0.2.0/results.json"
done
desktop-file-validate "$stage/arch/usr/share/applications/io.github.amtoaer.Yingke.desktop"
for exe in "$dir/yingke" "$stage/linux/$linux/yingke" "$stage/arch/usr/bin/yingke";do
    "$exe" --version
    help=$("$exe" --help)
    [[ "$help" == *--episode* && "$help" != *--api* && "$help" != *--app* ]]
    if grep -aq 'YINGKE_FIXTURE_PORT' "$exe"; then exit 1; fi
done
for folder in "$stage/linux/$linux" "$stage/arch/usr/bin"; do
    python3 -B tests/contract.py "$folder/yingke-mpv" worker
done
python3 -B tests/audit.py "$stage"
(
    cd "$dir"
    sha256sum VERIFIED.md >>SHA256SUMS
    sha256sum --check SHA256SUMS
)
echo 'PASS Linux and Arch binary pair, source manifest, desktop files and worker playback'
