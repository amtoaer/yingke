#!/usr/bin/env bash
# Run via scripts/quiet after scripts/release. Do not nest quiet launchers.
set -euo pipefail
cd "$(dirname "$0")/.."
export RESULTS=${RESULTS:-"$PWD/target/review-$(date +%s)"}
logs=$RESULTS/logs
if [[ -e "$RESULTS" ]]; then
    printf 'Choose a new RESULTS directory to avoid reusing saved watch history.\n' >&2
    exit 2
fi
mkdir -p "$logs"
echo "Test directory $RESULTS"
logged(){
    local label=$1
    shift
    printf 'Running %s\n' "$label"
    "$@" 2>&1 | tee "$logs/$label.log"
}
logged tests tests/run.sh check
logged clippy cargo clippy --workspace --all-targets --locked -j1 -- -D warnings
logged probe cargo run --locked -p yingke-hongguo --example probe
logged site python3 tests/site_check.py
logged source cargo run --locked -j1 -p yingke-hongguo --example in_process
logged schema python3 -B tests/schema.py
for suite in api manual business preferences public worker smoke https denied drag crash seasons web ime nested fixtures idle switch scale; do
    logged "$suite" tests/run.sh "$suite"
done
if [[ ${RUN_BINDING:-0} == 1 ]]; then logged binding tests/binding.sh; fi
SECONDS_TO_MEASURE=24 logged comparison tests/run.sh nh nv vh vv
SECONDS_TO_MEASURE=600 logged endurance tests/run.sh nh nv
python3 -B tests/handoff.py "$RESULTS" "$RESULTS/evidence/0.2.0"
python3 tests/evidence.py "$RESULTS" "$logs" "$RESULTS"
echo "Record saved to $RESULTS/evidence"
