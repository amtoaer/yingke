# Open a new process with the same test database.
sleep 3
snap remember
python3 - "$root/data/yingke/library.sqlite3" <<'PY'
import json,sqlite3,sys
c=sqlite3.connect(sys.argv[1])
prefs=dict((key,json.loads(s)) for key,s in c.execute("select key,json from prefs"))
assert prefs["settings"]["theme"]=="dusk" and not prefs["settings"]["follow_system"],prefs.get("settings")
assert "家里家外" in prefs.get("recent",[]),prefs.get("recent")
assert c.execute("select count(*) from fav").fetchone()[0]>0
print("PASS saved theme, Chinese keyword, favorite")
PY
