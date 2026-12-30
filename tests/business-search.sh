wait_match 'source=Catalogue entries=1 .*episodes=0' 20
sleep 2.5
snap business-search
click 351 279
wait_match 'source=Catalogue entries=1 .*episodes=6' 20
sleep 1.5
snap business-detail
# Entries came in as 2, 1, 3, 4, 6, 5. Click the visible fourth button.
click 540 704
wait_match 'stream source=catalogue session=1 ep=4' 36
wait_match 'session=1 ep=4 .*pause=true .*path=Direct' 50
sleep .8
snap business-selected
key space
wait_match 'session=1 ep=4 .*audio=[0-9].*pause=false .*path=Direct .*frames=[1-9][0-9]+' 23
sleep 2.4
key i
sleep .9
snap business-playing
key space
sleep 1.1
python3 - "$log" <<'PY'
import re, sys
clock = re.compile(r"ep=4 pos=([\d.]+) .*audio=([\d.]+) pause=false .*path=Direct .*frames=(\d+)")
rows = [tuple(map(float, m.groups())) for m in clock.finditer(open(sys.argv[1]).read())]
assert len(rows) >= 2 and all(b > a for a, b in zip(rows[0], rows[-1])), rows
print("PASS fourth fixture episode after graphical selection, picture and audio clocks", rows[0], rows[-1])
PY
