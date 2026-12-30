# Only operate on the isolated wlroots headless output owned by headless.sh.
[[ $XDG_RUNTIME_DIR == /tmp/yingke-test.* && $SWAYSOCK == "$base/sway-ipc.$UID.$sw.sock" ]]
wait_match 'session=1 ep=1 .*path=Direct' 45
key i
output_ipc(){
    # These two commands only read or reapply the same private output state.
    local result attempt
    for attempt in 1 2 3; do
        if result=$(swaymsg "$@"); then
            printf '%s\n' "$result"
            return 0
        fi
        sleep .8
    done
    return 1
}
for step in 100 125 150 200; do
    output="$((1280*step/100))x$((800*step/100))"
    scale=$(printf "%d.%02d" "$((step/100))" "$((step%100))")
    output_ipc -q "output HEADLESS-1 mode $output scale $scale"
    sleep 1.4
    output_ipc -t get_outputs -r | python3 -c '
import json,sys
headless,=json.load(sys.stdin)
scale=float(sys.argv[1])
assert headless["name"]=="HEADLESS-1" and headless["active"]
assert abs(headless["scale"]-scale)<0.001, headless["scale"]
assert (headless["rect"]["width"],headless["rect"]["height"])==(1280,800)
print(f"Scale {scale:g}, logical 1280x800, headless mode {sys.argv[2]}")
' "$scale" "$output"
    prev=$(wc -l < "$log")
    key Right
    sleep 2.8
    grim -s 1 "$root/scale-$step.png"
    python3 - "$log" "$prev" "$step" <<'PY'
from pathlib import Path
import re,sys
lines=Path(sys.argv[1]).read_text().splitlines()
def readings(lines):
    return [(float(t),int(f)) for t,f in re.findall(r'ep=1 pos=([\d.]+) .*?size=1920x1080 path=Direct .*?frames=(\d+)',"\n".join(lines))]
old=readings(lines[:int(sys.argv[2])])
times=readings(lines[int(sys.argv[2]):])
assert old and times and times[-1][0]>old[-1][0]+4 and times[-1][1]>old[-1][1], "seek or Direct frame submission failed"
assert "path=独立窗口" not in "\n".join(lines)
print("PASS scale",sys.argv[3],"% Direct, seconds and frames",times[-1])
PY
    sleep .7
done
