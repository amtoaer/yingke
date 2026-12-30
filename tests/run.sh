#!/usr/bin/env bash
# Run with scripts/quiet. Every child inherits a single job, null audio and the scope limit.
set -euo pipefail
cd "$(dirname "$0")/.."
bin=${BIN:-dist/yingke}
pair=dist/yingke-0.2.0-linux-x86_64
root=${RESULTS:-"$PWD/target/results"}
mkdir -p "$root"
run_case(){
    local dir=$1 scenario=$2
    shift 2
    printf '\n-- %s/%s --\n' "$dir" "$scenario"
    TEST_DIR="$root/$dir" bash tests/headless.sh "$bin" "$scenario" "$@"
}
for suite in "$@"; do
    case "$suite" in
        check)
            cargo fmt --all --check
            cargo test --locked --workspace -j1
            ;;
        clippy)
            cargo clippy --workspace --locked --all-targets -j 1
            ;;
        api)
            python3 tests/contract.py "$(dirname "$bin")/yingke-check" check
            ;;
        business)
            TEST_DIR="$root/business" python3 tests/contract.py "$bin" full
            ;;
        manual)
            TEST_DIR="$root/manual" python3 -B tests/contract.py "$bin" manual
            ;;
        preferences)
            TEST_DIR="$root/preferences" python3 tests/contract.py "$bin" preferences
            ;;
        public)
            # Exercise website fallback without enabling a separate mode in the player.
            # BaseHTTPRequestHandler returns 501 for GET and never supplies media.
            coproc UNAVAILABLE { exec python3 -u -c '
from http.server import HTTPServer, BaseHTTPRequestHandler
with HTTPServer(("127.0.0.1", 0), BaseHTTPRequestHandler) as server:
    print(f"http://127.0.0.1:{server.server_port}")
    server.serve_forever()
' 2>/dev/null; }
            stub=$UNAVAILABLE_PID
            trap 'kill "$stub" 2>/dev/null || :' EXIT
            read -rt 5 -u "${UNAVAILABLE[0]}" api
            run_case public public-ui --api "$api"
            PUBLIC_START=public-ui run_case public public-resume --api "$api" --show 7481108346636864536 --continue --paused
            MODE=1280x1030 run_case missing public-missing --api "$api" --show 7481108346636864536 --episode 4
            run_case end public-end --api "$api" --show 7481108346636864536 --episode 1
            kill "$stub"
            wait "$stub" || :
            trap - EXIT
            ;;
        worker)
            python3 tests/worker.py "$pair/yingke-mpv" samples/暮色列车.mp4
            python3 tests/https.py "$pair/yingke-mpv"
            ;;
        https)
            TEST_DIR="$root/https" python3 tests/https.py "$bin" --gui
            ;;
        denied)
            TEST_DIR="$root/denied" python3 tests/https.py "$bin" --denied
            ;;
        serial)
            python3 tests/serial.py "$root/checked.m3u"
            cmp samples/公版默片.m3u "$root/checked.m3u"
            sleep 28
            run_case serial serial samples/公版默片.m3u
            sleep 60
            run_case serial pick --local
            sleep 60
            run_case serial watch --paused samples/公版默片.m3u
            ;;
        smoke)
            run_case main chain samples/连播测试.m3u
            run_case main resume --paused samples/连播测试.m3u
            run_case keys controls samples/暮色列车.mp4
            ;;
        drag)
            run_case drag drag samples/暮色列车.mp4
            ;;
        nested)
            run_case nested nested
            ;;
        ime)
            run_case ime ime --offline --local
            ;;
        seasons)
            series="$root/seasons/暮色列车"
            for season in S01 S02; do
                mkdir -p "$series/$season"
                for n in {1..4};do
                    ln -sf "$(realpath samples/暮色列车.mp4)" "$series/$season/E0$n.mp4"
                done
            done
            run_case seasons fourth --offline "$series/S02"
            run_case seasons continue --paused --offline "$series"
            ;;
        crash)
            run_case crash recover samples/暮色列车.mp4
            ;;
        web)
            MODE=1280x1330 run_case web follow --show 7481108346636864536
            run_case web browse
            run_case web remember --offline --show 7481108346636864536
            MODE=760x690 run_case web home --offline --local
            ;;
        idle)
            run_case idle idle --local --offline
            ;;
        fixtures)
            bash tests/fixtures.sh
            ;;
        switch)
            run_case switch switch target/test-media/switch.m3u
            ;;
        scale)
            run_case scale scale --offline target/test-media/h264-long.mp4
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
            run_case "$dir" soak --hwdec "$decoder" "target/test-media/$codec-long.mp4"
            python3 tests/summary.py "$root/$dir/soak.log"
            ;;
        *) echo "Unknown suite $suite" >&2; exit 1 ;;
    esac
done
