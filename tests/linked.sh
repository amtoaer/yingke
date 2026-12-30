sleep 2.5
snap continue-entry
click 558 278
wait_match 'session=1 ep=2 .*path=Direct' 36
sleep 1
snap continued
python3 - "$root" <<'PY'
from pathlib import Path
import sqlite3,re,sys
root=Path(sys.argv[1])
saved=float(re.findall(r'player (?:quit|close) session=2 ep=2 pos=([\d.]+)', (root/"bound.log").read_text())[-1])
first=float(re.findall(r'session=1 ep=2 pos=([\d.]+).*?path=Direct', (root/"linked.log").read_text())[0])
with sqlite3.connect(root/"data/yingke/library.sqlite3") as db:
    row=db.execute("select idx,done from progress where show_id like 'local:%' order by updated desc limit 1").fetchone()
    assert row == (1,0) and 5 <= saved < 20 and abs(saved-first)<2.5, (row,saved,first)
    print("PASS own episode linked to public record, saved",saved,"first Direct",first)
PY
