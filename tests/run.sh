#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="$PWD/target/fixture"
if [[ $# == 0 ]]; then set -- core; fi
filters=()
for suite in "$@"; do
    case "$suite" in
        core) filters+=(core:: worker::) ;;
        worker|ui|platform|stress) filters+=("$suite::") ;;
        idle|soak|switch) filters+=("stress::$suite") ;;
        *) echo "Unknown suite: $suite" >&2; exit 2 ;;
    esac
done
cargo build --locked --release -p yingke-mpv
cargo test --locked --release -p yingke-desktop --features test-fixture --test playback \
    -- --ignored --test-threads=1 --nocapture "${filters[@]}"
