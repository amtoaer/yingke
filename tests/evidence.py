"""Assemble an opt-in local test record. Inputs must be from the isolated test runner."""
import json
from pathlib import Path
import shutil
import sys

def write_evidence(suite,logs,output):
    out=output/"evidence"
    out.mkdir(parents=True,exist_ok=True)
    def save(name,lines):
        (out/name).write_text("\n".join(lines)+"\n")
    def safe_lines(path,prefixes):
        return [x for x in path.read_text().splitlines()
                if x.startswith(prefixes) and "://" not in x and "/home/" not in x and "/tmp/" not in x]
    for src,name in [
        ("main/chain-metrics","player"),("main/resume","resume"),
        ("web/browse","home"),("web/season","detail"),("web/actor","actor"),
        ("web/category","categories"),("web/rankings","rankings"),("web/stars","stars"),
        ("web/new-theme","themes"),("web/search-results","search"),("web/settings","settings"),
        ("web/following","favorites"),("switch/vertical","vertical"),("drag/drag","drag"),
        ("keys/full","fullscreen"),("keys/controls","controls"),("web/home","narrow"),
        ("seasons/season-resume","s02e04"),("ime/ime-compose","ime-compose"),("ime/ime-text","ime-text"),
        ("serial/serial-first","serial-first"),("serial/serial-next","serial-next"),
        ("serial/serial-fourth","serial-fourth"),("serial/serial-resume","serial-resume"),
        ("serial/public-detail","public-detail"),("denied/retry","retry"),
        ("binding/continue-entry","linked-entry"),
        *[(f"scale/scale-{s}",f"scale-{s}") for s in [100,125,150,200]]
    ]:
        file=suite/(src+".png")
        if file.is_file():
            shutil.copyfile(file,out/(name+".png"))
    records=[]
    for item in ["main/chain","main/resume","drag/drag","crash/recover","keys/controls","switch/switch",
                 "seasons/fourth","seasons/continue","nested/nested","https/chain","https/resume",
                 "serial/serial","serial/pick","serial/watch","denied/denied","scale/scale",
                 "binding/bound","binding/linked"]:
        f=suite/(item+".log")
        if f.exists():
            records.append("["+item+"]")
            records.extend(safe_lines(f,("player ","display init ","worker error ","niri output ","exit ")))
    save("playback.txt",records)
    checks=[]
    for script in ["tests","smoke","drag","worker","https","denied","web","switch","nested","seasons","ime","crash","serial","scale","binding","bind","package","source","api","schema","business","preferences","public"]:
        f=logs/(script+".log")
        if f.is_file():
            checks.append("["+script+"]")
            checks.extend(safe_lines(f,("PASS ","test ","clock ","niri ","application ","exit ",
                                        "player quit","parent_fds","fds ","gpu_process_mib","rss_mib","catalogue ok","Episode ","Scale ")))
    clicked=suite/"web/follow.open"
    if clicked.is_file() and clicked.read_text().strip()=="first":
        checks.append("PASS only the explicit official-site button opened the test handler")
    save("checks.txt",checks)
    catalogue=safe_lines(logs/"probe.log",(
        "home ","cover ","banner ","category ","search ","detail ","  total=",
        "  related=","actor ","hot-","new-drama","prestige-"))
    if (logs/"site.log").is_file():
        catalogue.extend(safe_lines(logs/"site.log",("search page HTTP",)))
    save("catalogue.txt",catalogue)
    results=[]
    for path in sorted(suite.glob("*/soak.json")):
        data=json.loads(path.read_text())
        results.append(data)
        dest=out/path.parent.name
        dest.mkdir(exist_ok=True)
        save(path.parent.name+"/playback.txt",safe_lines(path.with_suffix(".log"),("player ","display init ")))
        shutil.copyfile(path.with_suffix(".jsonl"),dest/"resources.jsonl")
    (out/"metrics.json").write_text(json.dumps(results,indent=2)+"\n")
    for name in ["idle","switch"]:
        path=suite/name/(name+".jsonl")
        if path.exists():
            shutil.copyfile(path,out/path.name)
    print("Evidence:",len(results),"runs,",len(list(out.glob("*.png"))),"screenshots")
if __name__=="__main__":
    write_evidence(Path(sys.argv[1]),Path(sys.argv[2]),Path(sys.argv[3]))
