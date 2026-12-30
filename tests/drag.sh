wait_match 'session=1 ep=1 .*path=Direct' 42
key space
sleep 1.2
click 220 736 892 736
sleep 2.7
snap drag
python3 - "$root/data/yingke/library.sqlite3" <<'PY'
import sqlite3,sys
t=sqlite3.connect(sys.argv[1]).execute("select position from progress order by updated desc limit 1").fetchone()
assert t and 16.0<t[0]<18.0,t
print("PASS pointer seek while paused",t[0])
PY
