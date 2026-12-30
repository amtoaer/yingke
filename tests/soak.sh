wait_match 'player tick .*path=Direct' 35
sleep 3
python3 tests/measure.py "$app" "${SECONDS_TO_MEASURE:-600}" --label "$scenario" > "$root/$scenario.jsonl"
kill -0 "$app"
tail -1 "$root/$scenario.jsonl"
