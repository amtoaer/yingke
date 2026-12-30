wait_match 'session=1 ep=4 .*pause=true .*size=352x256 path=Direct' 44
sleep .8
snap serial-resume
python3 - "$log" "$root/data/yingke/library.sqlite3" <<'PY'
from pathlib import Path
import re,sys,sqlite3
log=Path(sys.argv[1])
prior=log.parent/"pick.log"
if not prior.exists():
    prior=log.parent/"serial.log"
saved=re.findall(r"player (?:quit|close) session=\d+ ep=4 pos=([\d.]+)",prior.read_text())
first=re.findall(r"session=1 ep=4 pos=([\d.]+).*?pause=true .*?path=Direct",log.read_text())
with sqlite3.connect(sys.argv[2]) as db:
    row=db.execute("select idx,position,done from progress order by updated desc limit 1").fetchone()
assert saved and first and row[0]==3 and not row[2] and 8<float(saved[-1])<35
assert abs(row[1]-float(saved[-1]))<.5 and abs(float(first[0])-float(saved[-1]))<.5
print("PASS public silent serial, episode 4, saved",saved[-1],"first paused Direct",first[0])
PY
