"""Opt-in Linux process metrics. Never collect media names, user arguments or window titles."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

def children(app):
    result = [app]
    # mpv is normally created by Rune's main thread. Also allow a host platform worker.
    for task in Path(f"/proc/{app}/task").iterdir():
        try:
            for pid in (task/"children").read_text().split():
                if Path(f"/proc/{pid}/comm").read_text().strip().startswith("yingke-mpv"):
                    result.append(int(pid))
        except FileNotFoundError:
            continue
    return sorted(set(result))

def data(pid):
    proc=Path(f"/proc/{pid}")
    stat=(proc/"stat").read_text().rsplit(")",1)[1].split()
    return dict(cpu_s=(int(stat[11])+int(stat[12]))/os.sysconf("SC_CLK_TCK"),
                rss_mib=round(int(stat[21])*os.sysconf("SC_PAGE_SIZE")/1048576,2),
                fds=len(list((proc/"fd").iterdir())))

def gpu_usage(pids):
    # Read only counters. Values of -1 mean that the driver did not publish a per-process value.
    try:
        output=subprocess.check_output(["nvidia-smi"],text=True,timeout=8,stderr=subprocess.DEVNULL)
        used={}
        for line in output.splitlines():
            words=line.split()
            if len(words)>7 and words[4] in set(map(str,pids)) and words[-2].endswith("MiB"):
                used[int(words[4])] = int(words[-2][:-3])
        info=subprocess.check_output(["nvidia-smi","--query-gpu=power.draw,memory.used",
            "--format=csv,noheader,nounits"],text=True,timeout=8,stderr=subprocess.DEVNULL)
        power,mem=info.splitlines()[0].split(",")
        return dict(gpu_process_mib=sum(used.values()) if used else -1,gpu_total_mib=int(mem),board_watts=float(power))
    except (OSError,ValueError,IndexError,subprocess.SubprocessError):
        return dict(gpu_process_mib=-1,gpu_total_mib=-1,board_watts=-1)

def snapshot(pid):
    pids=children(pid)
    records=[data(p) for p in pids]
    return dict(components=len(records),fds=sum(p["fds"] for p in records),parent_fds=records[0]["fds"],
        cpu_s=round(sum(p["cpu_s"] for p in records),3),rss_mib=round(sum(p["rss_mib"] for p in records),2),
        **gpu_usage(pids))

if __name__ == "__main__":
    ap=argparse.ArgumentParser()
    ap.add_argument("pid",type=int)
    ap.add_argument("seconds",type=int,nargs="?",default=0)
    ap.add_argument("--label",default="check")
    a=ap.parse_args()
    start=time.monotonic()
    previous=None
    while True:
        stamp=time.monotonic()-start
        current=snapshot(a.pid)
        if previous is None:
            previous=current
        elif stamp>0:
            current["cpu_pct"]=round((current["cpu_s"]-previous["cpu_s"])*100/stamp,3)
        print(json.dumps(dict(label=a.label,elapsed=round(stamp,2),**current)),flush=True)
        if stamp>=a.seconds:
            break
        time.sleep(max(0,min(30,a.seconds-(time.monotonic()-start))))
