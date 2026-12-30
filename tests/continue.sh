# Relaunch with the parent directory. S01 and S02 share the same sample bytes.
wait_match 'session=1 ep=4 .*pause=true .*path=Direct' 40
sleep .8
snap season-resume
python3 - "$log" "$root/data/yingke/library.sqlite3" <<'PY'
import re,sys,sqlite3
with sqlite3.connect(sys.argv[2]) as db:
    row=db.execute("select show_id,episode_id,idx,position,done from progress order by updated desc limit 1").fetchone()
    assert row[0].endswith("/S02") and row[1].endswith("/S02/E04.mp4") and row[2]==3
    assert 8 < row[3] < 20 and not row[4], row[3:]
positions=re.findall(r"session=1 ep=4 pos=([\d.]+).*?pause=true .*?path=Direct",open(sys.argv[1]).read())
assert positions and abs(float(positions[0])-row[3]) < .5, positions
print("PASS S02 E04, series root on restart, saved",row[3],"first paused Direct",positions[0])
PY
