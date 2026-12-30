# Use the empty history page and wait for the first layout and font rasterization.
sleep 15
python3 tests/measure.py "$app" "${SECONDS_TO_MEASURE:-60}" --label idle > "$root/idle.jsonl"
tail -1 "$root/idle.jsonl"
