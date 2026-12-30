# Relaunch against the same catalogue after manually switching episodes.
wait_match 'session=1 ep=4 .*pause=true .*path=Direct' 40
sleep .8
snap episode-resume
python3 - "$log" "$root"/data/yingke/service-*/library.sqlite3 <<'PY'
import re,sys,sqlite3
with sqlite3.connect(sys.argv[2]) as db:
    row=db.execute("select show_id,episode_id,idx,position,done from progress order by updated desc limit 1").fetchone()
    assert row[0]=="9000000000000000001" and row[1]==f"episode:{row[0]}:4" and row[2]==3
    assert 8 < row[3] < 20 and not row[4], row[3:]
positions=re.findall(r"session=1 ep=4 pos=([\d.]+).*?pause=true .*?path=Direct",open(sys.argv[1]).read())
assert positions and abs(float(positions[0])-row[3]) < .5, positions
print("PASS episode 4 on restart, saved",row[3],"first paused Direct",positions[0])
PY
