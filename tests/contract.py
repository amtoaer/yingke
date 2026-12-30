"""Loopback fixture for the test build and the standalone worker.
No external requests, no account or device, and no forwarding to a live platform.
Run from the source root. See docs/TESTING.md.
"""
import argparse
import collections
import http.server
import json
import os
from pathlib import Path
import re
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import threading
from urllib.parse import urlsplit, parse_qs

SID = "9000000000000000001"
LONG_SID = "9000000000000000079"
ACTOR = "9000000000000000301"
sample = Path(os.environ.get("FIXTURE_FILE", "samples/暮色列车.mp4"))
counts = collections.Counter()
# Fault injection applies only to the active fixture scenario.
fault = None
titles = ["暮色列车", "晚风过站", "远方来信", "沿途的灯", "跨江夜行", "纸上星河"]
names = ["林夏", "季南", "路星", "齐光", "白露", "周朔"]
def vid(n):
    return str(int(SID) + 100 + n)

def series(i):
    return dict(id=str(int(SID)+i), title=titles[i]+" · 样片", total=6, tags=["联调样片","短片"],
                intro="自制场景，用于验证选集、弹幕、清晰度切换和观看进度。各集使用同一段动画。")

def actor(i):
    return dict(id=str(int(ACTOR)+i), name=names[i])

def page(query):
    result = dict(source="Catalogue", items=[], banners=[], genres=[], more=False, note="")
    if query == "Home":
        result.update(items=[series(i) for i in range(6)], banners=[series(0)])
        return result
    (kind, params), = query.items()
    counts[kind] += 1
    if kind in ("Search", "Category", "Rank"):
        number = params[-1]
        rows = [series(i) for i in range(6)]
        if kind == "Search":
            rows = [s for s in rows if params[0] in s["title"]]
        if kind == "Category":
            result["genres"] = [["travel", "旅途"]]
            if params[1] == "travel":
                rows = rows[:2]
        result.update(items=rows[(number-1)*4:number*4], more=len(rows)>number*4)
    elif kind == "Stars":
        indices = {"All":range(6), "Women":(0,2,4), "Men":(1,3,5)}
        result["actors"] = [actor(i) for i in indices[params[0]]]
    elif kind == "Actor":
        i = int(params[0])-int(ACTOR)
        result.update(actor=actor(i), actors=[actor((i+1)%6),actor((i+2)%6)],
                      items=[series(j) for j in range(4)])
    elif kind == "Detail":
        i = 0 if params == LONG_SID else int(params)-int(SID)
        total, base = (79, 1000) if params == LONG_SID else (6, i*10)
        show = series(i)
        show.update(id=params, total=total,
                    people=[dict(actor(j), role=role) for j, role in enumerate(["列车长", "旅客", "站务员"])],
                    episodes=[dict(id=vid(base+j), title=f"第 {j} 集", source={"Catalogue":{"number":j}})
                              for j in range(1, total+1)])
        result["items"] = [show]
    else:
        raise AssertionError(kind)
    return result

def data(path, q):
    if path == "/page":
        return 200, page(json.loads(q["q"][0]))
    if path.startswith("/comments/"):
        n = (int(path.split("/")[-1])-int(SID)-100)%10
        return 200, [dict(at=round(0.35+i*1.25,2), text=f"第 {n} 集 · {s}")
                     for i,s in enumerate(["列车进站了","看窗外","灯亮了","到站了吗","这片晚霞真好看","下一站见"]*3)]
    if path.startswith("/play/"):
        eid = path.split("/")[-1]
        num = 79 if eid == vid(1079) else (int(eid)-int(SID)-100)%10
        counts["play"] += 1
        counts[f"play {num}"] += 1
        counts["quality "+q["quality"][0]] += 1
        counter = counts[f"play {num}"]
        if num == 4 and counter == 1:
            return 410, {}
        if num == 3 and fault != "player":
            return 423, {}
        return {5:403, 6:429, 79:404}.get(num, 200), counter
    return 404, {}

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        u=urlsplit(self.path)
        if u.path==f"/play/{vid(2)}" and args.case in ("chain","full"):
            (temp/"requested-next").touch()
        if u.path=="/clip.mp4":
            ref=parse_qs(u.query)["fixture-ref"][0]
            counts["item "+ref]+=1
            if fault=="denied" and counts["item "+ref]>1:
                self.send_error(429)
                return
            if ref.startswith("2-") and "FIXTURE_ALT" in os.environ:
                return self.video(Path(os.environ["FIXTURE_ALT"]))
            return self.video(sample)
        status,reply=data(u.path,parse_qs(u.query))
        payload=json.dumps(reply,ensure_ascii=False,separators=(",",":")).encode()
        self.send_response(status)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(payload)))
        self.end_headers()
        try:self.wfile.write(payload)
        except (ConnectionError,ssl.SSLError):pass
    def video(self, sample):
        size=sample.stat().st_size
        start,end=0,size-1
        span=self.headers.get("Range")
        if span:
            r=re.fullmatch(r"bytes=(\d+)-(\d*)",span)
            if r:start,end=int(r[1]),min(end,int(r[2] or end))
            if not r or start>end:
                self.send_error(416)
                return
            counts["range"]+=1
        self.send_response(206 if span else 200)
        self.send_header("Content-Type","video/mp4")
        self.send_header("Accept-Ranges","bytes")
        if span:self.send_header("Content-Range",f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length",str(end-start+1))
        self.end_headers()
        try:
            with sample.open("rb") as f:
                f.seek(start)
                while start<=end:
                    chunk=f.read(min(end-start+1,65536))
                    if not chunk:break
                    self.wfile.write(chunk)
                    start+=len(chunk)
        except (ConnectionError,ssl.SSLError):pass

def run(env):
    global fault
    binary=str(Path(args.binary).resolve())
    if args.case=="worker":
        subprocess.run([sys.executable,"tests/worker.py",binary,origin+"/clip.mp4?fixture-ref=worker"],
                       env=env,check=True,timeout=60)
        assert counts["range"]>0
        print("PASS HTTPS worker, range requests",counts["range"])
        return
    env["YINGKE_FIXTURE_PORT"] = str(server.server_port)
    if args.case=="niri":
        subprocess.run([sys.executable,"tests/niri.py",binary,"--show",SID,
                        "--episode","1"],env=env,check=True,timeout=55)
        return
    root=Path(os.environ.get("TEST_DIR","target/business")).resolve()
    root.mkdir(exist_ok=True,parents=True)
    env["TEST_DIR"]=str(root)
    def case(name,*opts):
        subprocess.run(["bash","tests/headless.sh",binary,name,*opts],
                       env=env,check=True,timeout=130+(int(env.get("SECONDS_TO_MEASURE","600")) if name=="soak" else 0))
        if name!="nested":
            assert not (root/(name+".open")).read_text()
        output=(root/(name+".log")).read_text()
        assert origin not in output and 'fixture-ref=' not in output and "panicked" not in output
        return output
    if args.case=="player":
        scenario,*opts=args.options
        fault="denied" if scenario=="denied" else "player"
        if scenario=="ime":
            case(scenario,"--history")
        else:
            case(scenario,"--show",SID,"--episode","1",*opts)
        if scenario in ("chain","fourth"):
            case("resume" if scenario=="chain" else "continue","--show",SID,"--continue","--paused")
        if scenario=="denied":
            assert counts["item 1-1"]==2,counts
            print("PASS HTTP 429 after media probe, no automatic window retry")
    if args.case=="preferences":
        case("business-preferences","--show",SID,"--episode","4","--paused")
        assert counts["quality 0"]==2 and counts["quality 1080"]==1
        case("business-stop","--show",SID,"--episode","1","--paused")
        assert counts["play 1"]==1 and counts["play 2"]==0
        print("PASS kept position and pause, 1080p requested and 720p offered, auto-next off")
    if args.case=="manual":
        case("business-manual","--catalog")
        assert counts == {"Category": 1, "Search": 2}, counts
        database, = (root / "data").rglob("library.sqlite3")
        with sqlite3.connect(database) as c:
            recent, = c.execute("SELECT json FROM prefs WHERE key='recent'").fetchone()
            assert json.loads(recent) == [titles[0], titles[1]], recent
        print("PASS manual search, two submissions, no draft requests or draft history, cached history reused")
    if args.case in ("smoke","full","chain"):
        log=case("business","--show",SID,"--episode","4","--paused")
        assert counts["play 4"]==2 and counts["item 4-1"]==0 and counts["range"]>=2
        assert "comments session=1 count=18" in log
        if args.case!="smoke":
            prev=float(re.findall(r"player quit session=1 ep=4 pos=([\d.]+)",log)[-1])
            log=case("business-resume","--show",SID,"--continue","--paused")
            resumed=float(re.findall(r"player tick session=1 ep=4 pos=([\d.]+).*path=Direct",log)[0])
            assert 6<prev<22 and abs(resumed-prev)<1,(prev,resumed)
            print("PASS episode 4 saved/resumed",prev,resumed)
            env["NEXT_REQUEST"]=str(temp/"requested-next")
            case("business-chain","--show",SID,"--episode","1")
            assert counts["play 1"]==counts["play 2"]==counts["play 3"]==1, counts
            assert not counts["item 3-1"]
            print("PASS prefetch before EOF, single request per episode, no restricted media")
    if args.case in ("errors","full"):
        for n in [3,5,6]:
            before=counts[f"play {n}"]
            env["ERROR_EPISODE"]=str(n)
            output=case("business-error","--show",SID,"--episode",str(n))
            assert {3:"本集需要官方播放器或播放许可",5:"当前来源需要授权",6:"请求过于频繁"}[n] in output
            (root/f"business-error-{n}.log").write_text(output)
            assert counts[f"play {n}"]==before+1
            assert not counts[f"item {n}-1"]
    if args.case in ("ui","full"):
        previous=counts["play 4"]
        case("business-search","--search","暮色列车","--paused")
        assert counts["play 4"]==previous+(1 if previous else 2)
        plays=counts["play"]
        case("business-stars","--stars")
        case("business-catalog","--catalog")
        assert counts["Search"] and counts["Detail"] and counts["Stars"] and counts["Actor"] and counts["Category"]>=3
        assert counts["play"]==plays, "browsing must not prefetch media"
        before = counts["Detail"]
        env["MODE"] = "1280x1150"
        case("business-episodes", "--show", LONG_SID)
        assert counts["Detail"] == before + 1
        assert counts["play"] == plays + 1 and counts["play 79"] == 1
        print("PASS 79 episodes in one detail response, last button selected, no prefetch")
    for db in (root/"data").rglob("*.sqlite3"):
        with sqlite3.connect(db) as c:
            print("database",c.execute("select idx,round(position,2),done from progress order by idx").fetchall())
    for f in (root/"data").rglob("*"):
        if f.is_file():
            b=f.read_bytes()
            assert b"fixture-ref=" not in b and origin.encode() not in b and "列车进站了".encode() not in b
    print("PASS controlled fixture only",args.case,dict(counts))

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary")
    p.add_argument("case",choices=["smoke","preferences","chain","errors","ui","full","manual","player","worker","niri"],default="full",nargs="?")
    p.add_argument("options",nargs=argparse.REMAINDER)
    args=p.parse_args()
    if bool(args.options)!=(args.case=="player"):
        p.error("only player requires a scenario and accepts extra switches")
    with tempfile.TemporaryDirectory() as d,http.server.ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
        temp=Path(d)
        # A short-lived loopback CA plus a separate TLS end-entity certificate.
        # Only these subprocesses receive the CA. Never change the system trust store.
        def ssltool(*cmd):
            subprocess.run(["openssl",*cmd],cwd=d,check=True,stderr=subprocess.DEVNULL)
        key,cert=temp/"server.key",temp/"leaf.pem"
        keyopt=["-newkey","ec","-pkeyopt","ec_paramgen_curve:P-256","-noenc"]
        ssltool("req","-x509",*keyopt,"-days","1","-subj","/CN=Yingke ephemeral test root",
                "-addext","basicConstraints=critical,CA:TRUE","-keyout","root.key","-out","root.pem")
        ssltool("req","-new",*keyopt,"-subj","/CN=localhost","-keyout","server.key","-out","req.csr")
        (temp/"params").write_text("basicConstraints=critical,CA:FALSE\nsubjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n")
        ssltool("x509","-req","-in","req.csr","-CA","root.pem","-CAkey","root.key",
                "-days","1","-extfile","params","-set_serial","2","-out","leaf.pem")
        context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert,key)
        server.socket=context.wrap_socket(server.socket,server_side=True)
        origin=f"https://127.0.0.1:{server.server_port}"
        env=dict(os.environ,SSL_CERT_FILE=str(temp/"root.pem"),NO_PROXY="127.0.0.1",no_proxy="127.0.0.1")
        for name in ("http_proxy","HTTP_PROXY","https_proxy","HTTPS_PROXY","ALL_PROXY","all_proxy"):
            env.pop(name,None)
        threading.Thread(target=server.serve_forever,daemon=True).start()
        try:run(env)
        finally:server.shutdown()
