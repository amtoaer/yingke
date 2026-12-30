sleep 3
snap before-link
# Offline summaries keep the count and omit remote per-episode links.
click 425 876
wait_match 'PASS file chooser returned test playlist' 12
sleep 2.7
snap attached
python3 - "$root/data/yingke/library.sqlite3" <<'PY'
import sqlite3, json, sys
with sqlite3.connect(sys.argv[1]) as db:
    shows = [json.loads(row[0]) for row in db.execute("select summary from shows where id like 'local:%'")]
    assert any(s.get("origin") == "7481108346636864536" for s in shows)
    assert db.execute("select count(*) from progress").fetchone()[0] == 0
    print("PASS saved link to test playlist, no playback on association")
PY
