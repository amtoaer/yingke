measure="$root/$scenario.jsonl"
: >"$measure"
for ((i=1;i<=21;i++));do
    ep=$((2-(i%2)))
    wait_match "session=$i ep=$ep .*path=Direct" 25
    if ((i%2==1));then mode=1216x768; else mode=1024x704;fi
    swaymsg -q "output HEADLESS-1 mode $mode"
    key Right
    sleep .55
    python3 tests/measure.py "$app" --label "$i" >>"$measure"
    if ((i==2));then snap vertical; fi
    if ((i==21));then break; fi
    if ((ep==1));then key n; else key p; fi
done
python3 - "$measure" <<'PY'
import json,sys
values=[json.loads(row) for row in open(sys.argv[1])]
for metric in ["parent_fds","fds","gpu_process_mib","rss_mib"]:
    series=[x[metric] for x in values]
    print(metric, "first, last, min, max",series[0],series[-1],min(series),max(series))
assert len(values)==21
assert all(row["components"]==2 for row in values)
assert values[-1]["parent_fds"] <= values[0]["parent_fds"]+4, "GUI descriptor leak after switches"
assert values[-1]["fds"] <= values[0]["fds"]+6, "descriptor leak after switches"
print("PASS 20 episode switches, resizes and seeks, bounded descriptor count")
PY
