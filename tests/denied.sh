wait_match 'worker error .*片源加载失败' 30
sleep 3
snap retry
test "$(grep -c '^player open ' "$log")" == 1
if grep -q 'path=独立窗口' "$log"; then exit 1;fi
python3 - "$root"/data/yingke/service-*/library.sqlite3 <<'PY'
import sqlite3,sys
with sqlite3.connect(sys.argv[1]) as db:
    assert db.execute("select count(*) from progress").fetchone()[0]==0
print("PASS no watch progress for rejected source")
PY
