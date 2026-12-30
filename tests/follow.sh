sleep 13
snap season
click 677 245
sleep .75
snap followed
# The separate official-site button is the only external action here.
click 303 890
sleep 1
grep -q '^first$' "$OUTCOME"
click 312 615
sleep 6
snap actor
click 86 339
sleep 1.5
snap following
python3 - "$root/data/yingke/library.sqlite3" <<'PY'
import sqlite3,sys
assert sqlite3.connect(sys.argv[1]).execute("select count(*) from fav where id like '%7481108346636864536'").fetchone()[0]==1
print("PASS favorites")
PY
