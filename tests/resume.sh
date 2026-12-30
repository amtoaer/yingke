wait_match 'session=1 ep=2 .*path=Direct' 32
sleep 1
snap resume
python3 - "$log" "$root"/data/yingke/service-*/library.sqlite3 <<'PY'
import re,sys,sqlite3
log=open(sys.argv[1]).read()
prev=open(sys.argv[1].replace("resume.log","chain.log")).read()
close=re.findall(r"player (?:close|quit) session=2 ep=2 pos=([\d.]+)",prev)
assert close,prev[-500:]
clock=float(close[-1])
assert 8<=clock<21,clock
rows=sqlite3.connect(sys.argv[2]).execute("select idx,position,done from progress order by idx").fetchall()
assert rows[0][0]==0 and rows[0][2] and rows[1][0]==1 and not rows[1][2],rows
tick=re.findall(r"session=1 ep=2 pos=([\d.]+).*?path=Direct",log)
assert tick and abs(float(tick[0])-clock)<2.5,(clock,tick)
print("PASS EOF to episode 2, exit and reopen",rows,"saved",clock,"first Direct",tick[0])
PY
