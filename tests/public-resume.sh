wait_match 'stream source=(hongguo-public|catalogue)' 45
wait_match 'session=1 ep=1 .*pause=true .*path=Direct' 55
sleep .8
snap web-resume
python3 - "$log" "$root/${PUBLIC_START:-public-watch}.log" <<'PY'
import re,sys
a,b=[open(f).read() for f in sys.argv[1:]]
last=float(re.findall(r'player quit session=1 ep=1 pos=([\d.]+)',b)[-1])
first=float(re.findall(r'player tick session=1 ep=1 pos=([\d.]+).*path=Direct',a)[0])
assert 88<last<120 and abs(first-last)<2,(last,first)
print("PASS Hongguo first episode, saved",last,"resumed",first)
PY
test ! -s "$OUTCOME"
