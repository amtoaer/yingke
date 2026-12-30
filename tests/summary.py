"""Summarize opt-in, anonymized application/worker counters and device-level power samples."""
import json, re, sys, statistics
from pathlib import Path
def info(log):
    path=Path(log)
    events=[]
    for line in path.read_text().splitlines():
        if not line.startswith("player ") or "path=Direct" not in line:
            continue
        d=dict(re.findall(r"(\w+)=([^\s]+)",line))
        if d.get("audio","none")=="none" or d["pause"]=="true":
            continue
        drawn,done=map(int,re.search(r"surface=\((\d+), (\d+)\)",line).groups())
        d.update(drawn=drawn,done=done)
        events.append(d)
    assert len(events)>1,"insufficient Direct observations"
    last=events[-1]
    def span(key):
        return round(float(last[key])-float(first[key]),3)
    def percentile(values):
        values=sorted(values)
        return values[min(int(len(values)*.95),len(values)-1)]
    # Stable interval starts after format detection and the first 3s of playback.
    rows=[x for x in events if float(x["pos"])>=3.0]
    first=rows[0]
    assert last["session"]==first["session"]
    elapsed=span("pos")
    assert elapsed>0
    result=dict(test=path.parent.name,decoder=last["decoder"],pixel=last["pix"],size=last["size"],path=last["path"],
        first_frame_ms=int(last.get("first_frame_ms","0")),total_drops=int(last["drops"]),
        stable_start=float(first["pos"]),stable_end=float(last["pos"]),seconds=elapsed,
        stable_drops=int(span("drops")),drop_pct_at_24fps=round(100*span("drops")/(elapsed*24),4),
        rune_push=int(span("frames")),rune_push_fps=round(span("frames")/elapsed,2),drawn=int(span("drawn")),
        completed=int(span("done")),p95_clock_diff_ms=round(percentile([1000*abs(float(x["pos"])-float(x["audio"])) for x in rows]),1))
    reads=[json.loads(row) for row in path.with_suffix(".jsonl").read_text().splitlines()]
    assert len(reads)>1 and all(r["components"]==2 for r in reads),reads[-1]
    result["samples"]=len(reads)
    result["cpu_pct"]=reads[-1]["cpu_pct"]
    for metric in ["rss_mib","fds","gpu_process_mib","gpu_total_mib","board_watts"]:
        vals=[r[metric] for r in reads]
        result[metric]=dict(start=vals[0],end=vals[-1],min=min(vals),max=max(vals),avg=round(statistics.mean(vals),2))
    path.with_suffix(".json").write_text(json.dumps(result,indent=2,ensure_ascii=False)+"\n")
    print(json.dumps(result,ensure_ascii=False))
for log in sys.argv[1:]: info(log)
