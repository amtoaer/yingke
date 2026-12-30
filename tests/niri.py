"""Open only our test process on niri. Do not capture the desktop or send input events."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

def msg(command):
    return json.loads(subprocess.check_output(["niri","msg","--json",command]))

def ours(pid):
    return [w for w in msg("windows") if w.get("pid")==pid and w["app_id"]=="io.github.amtoaer.Yingke"]

if os.environ.get("XDG_CURRENT_DESKTOP","").lower()!="niri" or not os.environ.get("NIRI_SOCKET"):
    raise SystemExit("No active niri connection. Skip this test.")
for output in msg("outputs").values():
    logical=output.get("logical")
    if logical:
        print("niri output",logical.get("width"),logical.get("height"),"scale",logical.get("scale"))
with tempfile.TemporaryDirectory(prefix="yingke-desktop-") as d:
    env=dict(os.environ,XDG_DATA_HOME=d+"/data",XDG_CACHE_HOME=d+"/cache",XDG_CONFIG_HOME=d+"/config",
             YINGKE_METRICS="1",PULSE_SERVER="unix:"+d+"/pulse",PIPEWIRE_REMOTE="yingke-isolated")
    log=Path(d)/"metrics"
    with log.open("w") as f:
        proc=subprocess.Popen([sys.argv[1],"--offline","--null-audio","samples/暮色列车.mp4"],env=env,stdout=f,stderr=f)
        end=time.monotonic()+30
        window=False
        try:
            while time.monotonic()<end and proc.poll() is None:
                time.sleep(.6)
                if not window and ours(proc.pid):
                    window=True
                    print("application window registered",flush=True)
                if "path=Direct" in log.read_text():
                    time.sleep(5)
                    break
        finally:
            if proc.poll() is None:
                for win in ours(proc.pid):
                    subprocess.run(["niri","msg","action","close-window","--id",str(win["id"])],check=False)
                try:
                    proc.wait(timeout=6)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait(timeout=3)
        metrics=[x for x in log.read_text().splitlines() if x.startswith("player ")]
        for entry in metrics:
            if entry.startswith(("player error ","player open ")):print(entry)
        print("\n".join(metrics[-5:]))
        print("exit",proc.returncode)
        assert window and proc.returncode==0 and any("path=Direct" in x for x in metrics)
