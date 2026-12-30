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
run_player(){
    local dir=$1
    shift
    TEST_DIR="$root/$dir" python3 -B tests/contract.py "$bin" player "$@"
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
