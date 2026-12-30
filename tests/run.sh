#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${BIN:-dist/yingke}
root=${RESULTS:-"$PWD/target/results"}
mkdir -p "$root"
run_case(){
    local dir=$1 scenario=$2
    shift 2
    printf '\n-- %s/%s --\n' "$dir" "$scenario"
    TEST_DIR="$root/$dir" bash tests/headless.sh "$bin" "$scenario" "$@"
}
fixture=target/fixture/release/yingke
run_fixture(){
    if [[ -z ${fixture_built:-} ]]; then
        YINGKE_BUNDLE_WORKER="$PWD/dist/yingke-0.2.0-linux-x86_64/yingke-mpv" \
            cargo build --locked --release --target-dir target/fixture -p yingke-desktop --features test-fixture
        fixture_built=1
    fi
    python3 -B tests/contract.py "$fixture" "$@"
}
run_player(){
    local dir=$1
    shift
    TEST_DIR="$root/$dir" run_fixture player "$@"
}
for suite in "$@"; do
    case "$suite" in
        check)
            cargo fmt --all --check
            cargo test --locked --workspace
            ;;
        clippy)
            cargo clippy --workspace --locked --all-targets
            ;;
        business)
            TEST_DIR="$root/business" run_fixture full
            ;;
        manual)
            TEST_DIR="$root/manual" run_fixture manual
            ;;
        preferences)
            TEST_DIR="$root/preferences" run_fixture preferences
            ;;
        niri)
            run_fixture niri
            ;;
        public)
            run_case public public-ui
            PUBLIC_START=public-ui run_case public public-resume --show 7481108346636864536 --continue --paused
            MODE=1280x1030 run_case missing public-missing --show 7481108346636864536 --episode 80
            run_case end public-end --show 7481108346636864536 --episode 1
            ;;
        worker)
            worker="$(dirname "$bin")/yingke-mpv"
            if [[ "$bin" == dist/yingke ]]; then worker=dist/yingke-0.2.0-linux-x86_64/yingke-mpv; fi
            python3 -B tests/contract.py "$worker" worker
            ;;
        https)
            run_player https chain
            ;;
        denied)
            run_player denied denied
            ;;
        smoke)
            run_player keys controls
            run_player main chain
            ;;
        drag)
            run_player drag drag
            ;;
        motion)
            MODE=1280x800 run_player motion motion
            ;;
        nested)
            run_player nested nested
            ;;
        ime)
            run_player ime ime
            ;;
        episodes)
            run_player episodes fourth
            ;;
        crash)
            run_player crash recover
            ;;
        web)
            MODE=1280x1330 run_case web follow --show 7481108346636864536
            run_case web browse
            run_case web remember --history
            MODE=760x690 run_case web home --history
            ;;
        idle)
            run_case idle idle --history
            ;;
        fixtures)
            bash tests/fixtures.sh
            ;;
        switch)
            FIXTURE_FILE=target/test-media/h264-long.mp4 FIXTURE_ALT=target/test-media/hevc-long.mp4 run_player switch switch
            ;;
        scale)
            FIXTURE_FILE=target/test-media/h264-long.mp4 run_player scale scale
            ;;
        nh|nv|vh|vv)
            case "$suite" in
               n*) decoder=nvdec ;;
               v*) decoder=vulkan ;;
            esac
            case "$suite" in
               ?h) codec=h264 ;;
               ?v) codec=hevc ;;
            esac
            dir="$decoder-$codec-${SECONDS_TO_MEASURE:-600}"
            FIXTURE_FILE="target/test-media/$codec-long.mp4" run_player "$dir" soak --hwdec "$decoder"
            python3 tests/summary.py "$root/$dir/soak.log"
            ;;
        *) echo "Unknown suite $suite" >&2; exit 1 ;;
    esac
done
