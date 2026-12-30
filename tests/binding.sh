#!/usr/bin/env bash
# Run after web on its isolated, already cached copy of the public catalogue.
set -euo pipefail
cd "$(dirname "$0")/.."
root=${RESULTS:-"$PWD/target/results"}
export TEST_DIR="$root/binding" TEST_PLAYER
TEST_PLAYER=$(realpath "${BIN:-dist/yingke}")
test -s "$root/web/data/yingke/library.sqlite3"
mkdir -p "$TEST_DIR"
test ! -e "$TEST_DIR/data"
cp -r "$root/web"/{data,cache} "$TEST_DIR/"
flags=(--offline --show 7481108346636864536)
MODE=1280x1030 bash tests/headless.sh tests/picker.py attach "${flags[@]}"
bash tests/headless.sh "$TEST_PLAYER" bound "${flags[@]}"
bash tests/headless.sh "$TEST_PLAYER" linked --paused "${flags[@]}"
test ! -s "$TEST_DIR/bound.open" && test ! -s "$TEST_DIR/linked.open"
echo 'PASS cached public detail, own media, episode 2 after restart without external opener'
