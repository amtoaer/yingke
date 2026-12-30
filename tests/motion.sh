wait_match 'comments session=1 count=18' 20
wait_match 'player tick session=1 ep=1 pos=[5-7]\..*path=Direct' 35
# The first comment leaves at 8.35 s. Stay below the comment lanes and above the controls.
python3 - <<'PY'
import subprocess
import time

levels=[]
with subprocess.Popen(["python3","tests/pointer.py","1280x800"], stdin=subprocess.PIPE,
                      stdout=subprocess.PIPE, text=True) as pointer:
    assert pointer.stdout.readline().strip()=="ready"
    start=time.monotonic()
    while time.monotonic()-start < 7:
        x=150+60*abs(len(levels)%20-10)
        print("move",x,410,file=pointer.stdin,flush=True)
        assert pointer.stdout.readline().strip()=="done"
        ppm=subprocess.check_output(["grim","-t","ppm","-g","110,310 700x244","-"])
        rgb=ppm.split(b"\n",3)[3]
        levels.append(sum(rgb)/len(rgb))
assert len(levels)>=24 and min(levels)>30,levels
spread=max(levels)-min(levels)
assert spread<15, f"video flashed while comments changed: brightness range {min(levels):.1f}–{max(levels):.1f}"
print(f"PASS pointer motion across comment changes, {len(levels)} samples, brightness spread {spread:.1f}")
PY
wait_match 'player tick session=1 ep=1 pos=1[2-9]\..*path=Direct' 12
