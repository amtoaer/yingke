wait_match 'source=(Website|Catalogue) entries=1 .*episodes=[1-9]' 50
sleep 8
snap season
click 677 245
sleep .75
snap followed
# The separate official-site button is the only external action here.
listed=$(sed -n 's/^source=.*episodes=\([0-9]*\)$/\1/p' "$log" | head -n1)
# The button follows the grid. Partial lists also have a taller retry control.
y=874
if (( listed > 12 )); then y=$((y+49)); fi
if (( listed > 24 )); then y=$((y+42)); fi
if (( listed == 79 )); then y=$((y-10)); fi
click 303 "$y"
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
