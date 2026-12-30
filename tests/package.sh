#!/usr/bin/env bash
# Local Arch packaging and verification. Never installs or signs the package.
set -euo pipefail
cd "$(dirname "$0")/.."
dir=$PWD/dist
name=yingke-0.2.0
linux=$name-linux-x86_64
kit=$name-integration-linux-x86_64
test -f "$dir/$linux.tar.zst"
test -f "$dir/$name-source.tar.zst"
stage=$(mktemp -d "$PWD/target/archive-check.XXXXXXXX")
printf 'Staging in %s\n' "$stage"
mkdir -p "$stage"/{arch,source,linux,build,xdg,kit}
# Use a private copy so packaging does not change the user's makepkg configuration.
cp /etc/makepkg.conf "$stage/makepkg.conf"
printf '%s\n' 'COMPRESSZST=(zstd -c -T1 -3 -)' 'PACKAGER="Yingke local build <build@localhost.invalid>"' >> "$stage/makepkg.conf"
cp "$dir/PKGBUILD" "$stage/build/"
ln -s "$dir/$linux.tar.zst" "$stage/build/"
(
    cd "$stage/build"
    export XDG_CONFIG_HOME="$stage/xdg" PKGDEST="$PWD" BUILDDIR="$PWD" SRCDEST="$PWD"
    export MAKEFLAGS=-j1 ZSTD_NBTHREADS=1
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
bsdtar -xf "$dir/$kit.tar.zst" -C "$stage/kit"
cmp "$dir/yingke" "$stage/kit/$kit/yingke"
cmp "$dir/yingke-check" "$stage/kit/$kit/yingke-check"
(
    cd "$stage/kit/$kit"
    test -x scripts/integration
    python3 -B tests/contract.py ./yingke-check check
    TEST_DIR="$stage/kit-played" python3 -B tests/contract.py ./yingke smoke
    # Keep one CPU group: invoke the identical Python demo entry point under
    # this script's quiet scope, without nesting another systemd-run.
    cat >"$stage/start-demo" <<'DEMO'
#!/usr/bin/env bash
exec python3 -B tests/contract.py ./yingke demo
DEMO
    chmod 755 "$stage/start-demo"
    TEST_DIR="$stage/kit-demo" bash tests/headless.sh "$stage/start-demo" business-demo
)
echo "PASS extracted integration kit, offline checker and episode four of the synthetic fixture"
bsdtar -xf "$dir/$name"-*.pkg.tar.zst -C "$stage/arch"
for exe in yingke yingke-mpv; do
    cmp "$dir/$linux/$exe" "$stage/linux/$linux/$exe"
    cmp "$dir/$linux/$exe" "$stage/arch/usr/bin/$exe"
done
for item in Cargo.lock Cargo.toml README.md docs/REPORT.md docs/REPORT.html docs/INTEGRATION.md scripts/handbook.py scripts/handbook.html crates/hongguo/examples/in_process.rs docs/business.openapi.json tests/review.sh tests/contract.py tests/schema.py scripts/integration crates/desktop/src/sources.rs crates/hongguo/src/service.rs crates/hongguo/src/service/decode.rs crates/hongguo/examples/check_api.rs;do
    cmp "$item" "$stage/source/$name/$item"
done
cmp scripts/limit.py "$stage/arch/usr/share/yingke/scripts/limit.py"
cmp scripts/yingke-quiet "$stage/arch/usr/bin/yingke-quiet"
test -f "$stage/arch/usr/share/doc/yingke/licenses/LICENSE-Rune"
for folder in "$stage/linux/$linux" "$stage/kit/$kit" "$stage/arch/usr/share/doc/yingke";do
    cmp docs/REPORT.html "$folder/docs/REPORT.html"
    cmp docs/evidence/0.2.0/results.json "$folder/docs/evidence/0.2.0/results.json"
done
desktop-file-validate "$stage/arch/usr/share/applications/io.github.amtoaer.Yingke.desktop"
for exe in "$dir/yingke" "$stage/linux/$linux/yingke" "$stage/arch/usr/bin/yingke";do
    "$exe" --version
done
TEST_DIR="$stage/played" bash tests/headless.sh "$stage/linux/$linux/yingke" play \
    --offline "$stage/linux/$linux/samples/暮色列车.mp4"
grep -q 'path=Direct' "$stage/played/play.log"
TEST_DIR="$stage/arch-played" bash tests/headless.sh "$stage/arch/usr/bin/yingke" play \
    --offline "$stage/arch/usr/share/doc/yingke/samples/暮色列车.mp4"
grep -q 'path=Direct' "$stage/arch-played/play.log"
python3 -B tests/audit.py "$stage"
(
    cd "$dir"
    sha256sum VERIFIED.md >>SHA256SUMS
    sha256sum --check SHA256SUMS
)
echo 'PASS extracted Arch application, packaged sample, Direct video'
echo 'PASS Linux and Arch binary pair, source manifest, launcher, desktop files and archive playback'
