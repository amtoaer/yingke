"""Offline business API fixture. Serves only bundled original test material.
No external requests, no account or device, and no forwarding to a live platform.
Run from the source root. See docs/INTEGRATION.md.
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
import time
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
    return dict(series_id=str(int(SID)+i),series_title=titles[i]+" · 样片",
                cover="", episode_count=6, tags=["联调样片","短片"],
                description="自制场景，用于验证选集、弹幕、清晰度切换和观看进度。各集使用同一段动画。")
def actor(i):
    return dict(actor_id=str(int(ACTOR)+i),name=names[i],rank=i+1,score=910-i*35,
                intro="接口联调所用的虚构演员资料。",rank_change=dict(type=i%3+1,num=1+i))

def minimum_examples():
    """Use the two documented responses verbatim except for the loopback media URL."""
    manual = Path("docs/INTEGRATION.md").read_text()
    examples = re.findall(r"```json\n(.*?)\n```", manual, re.S)
    detail, stream = map(json.loads, examples)
    assert detail["series_id"] == stream["series_id"] == SID
    assert stream["vid"] == vid(4)
    assert stream["url"] == "https://catalogue.example/media/demo.mp4"
    return detail, stream


def data(path,q):
    if fault == "minimum":
        detail, stream = minimum_examples()
        if path == "/api/series/" + SID:
            return 200, detail
        if path == "/api/play/" + vid(4):
            stream["url"] = origin + "/clip.mp4?fixture-ref=manual"
            return 200, stream
        return 404, {}
    page=int(q.get("page",["1"])[0])
    if path in ("/api/search","/api/catalog"):
        tag=q.get("keyword",[""])[0]
        category=q.get("category",["hot-drama"])[0]
        assert category in {"hot-drama","real-drama","comic-drama","ai-drama",
                            "hot-real-drama","hot-comic-drama","hot-ai-drama"}
        rows=[series(i) for i in range(len(titles)) if tag in series(i)["series_title"]]
        if q.get("genre",[""])[0]=="travel": rows=rows[:2]
        if tag=="临时失败":return 429,{}
        if tag=="热播": rows=[series(i) for i in range(6)]
        return 200,dict(success=True,results=rows[(page-1)*4:page*4],page=page,
                        hasMore=len(rows)>page*4,total=len(rows),genres=[dict(slug="travel",label="旅途")])
    if path=="/api/actors/ranking":
        gender=q.get("gender",["all"])[0]
        match={"all":range(6),"female":(0,2,4),"male":(1,3,5)}
        return 200,dict(actors=[actor(i) for i in match[gender]],gender=gender,
                        has_more=False,page=page,rank_date="联调样本")
    if path.startswith("/api/actors/"):
        i=int(path.split("/")[3])-int(ACTOR)
        if path.endswith("/works"):
            return 200,dict(actor_id=str(int(ACTOR)+i), works=[series(j) for j in range(4)],
                            offset=int(q["offset"][0]),count=20,total_count=4,has_more=False)
        return 200,dict(actor={**actor(i),"related_celebrities":[actor((i+1)%6),actor((i+2)%6)]})
    if path.startswith("/api/series/"):
        sid=path.split("/")[-1]
        if sid == LONG_SID:
            show = series(0)
            show.update(series_id=sid, episode_count=79, total=79,
                        celebrities=[dict(actor(i), role=role) for i, role in enumerate(["列车长", "旅客", "站务员"])],
                        episodes=[dict(series_id=sid, vid=vid(1000+j), vid_index=j)
                                  for j in range(79, 0, -1)])
            return 200, show
        i=int(sid)-int(SID)
        show=series(i)
        return 200,dict(**show,total=6,celebrities=[dict(actor(i),role=role) for i,role in enumerate(["列车长","旅客","站务员"])],
                        episodes=[dict(series_id=sid,vid=vid(j+i*10),vid_index=j,title=f"第 {j} 集")
                                  for j in [2,1,3,4,6,5]])
    if path.startswith("/api/danmaku/"):
        sid,eid=path.split("/")[-2:]
        items=[dict(time=round(0.35+i*1.25,2),text=f"第 {(int(eid)-int(SID)-100)%10} 集 · {s}")
               for i,s in enumerate(["列车进站了","看窗外","灯亮了","到站了吗","这片晚霞真好看","下一站见"]*3)]
        return 200,dict(series_id=sid,episode_id=eid,items=items[::-1],total=len(items),success=True)
    if path.startswith("/api/play/"):
        eid=path.split("/")[-1]
        if eid == vid(1079):
            counts["play 79"] += 1
            return 404, {}
        i=int(eid)-int(SID)-100
        num=i%10
        sid=str(int(SID)+i//10)
        counts[f"play {num}"]+=1
        counter=counts[f"play {num}"]
        if fault=="gone" or (fault=="once" and counter==1): return 410,{}
        if fault=="wrong":return 200,dict(vid=vid(6),series_id=sid,encrypted=False)
        if fault=="absent":return 200,dict(vid=eid,series_id=sid)
        if fault!="player" and num==3:return 200,dict(vid=eid,series_id=sid,protected=True)
        if num==5:return 403,{}
        if num==6:return 429,{}
        expired=num==4 and counter==1
        chosen=q.get("quality",["auto"])[0]
        assert chosen=="auto" or chosen.endswith("p")
        counts[f"quality {chosen}"]+=1
        selected=720
        url=f"{origin}/clip.mp4?fixture-ref={num}-{counter}"
        return 200,dict(vid=eid,series_id=sid,url=url,encrypted=False,quality=f"{selected}p",
                        expires_at=int(time.time())+(-5 if expired else 600),
                        width=1280,height=720,duration=24)
    return 404,{}

class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args): pass
    def do_GET(self):
        u=urlsplit(self.path)
        counts[u.path.split("/")[2] if u.path.startswith("/api/") else "media"]+=1
        if u.path==f"/api/play/{vid(2)}" and args.case in ("chain","full"):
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

def check_cli(exe, env):
    """No GUI, no desktop dependencies. This calls the same Rust code as Yingke."""
    global fault
    def check(*op, error=None, **expect):
        run=subprocess.run([exe,origin,*map(str,op)],capture_output=True,env=env,timeout=30,text=True)
        assert run.returncode==(1 if error else 0),(op[0],run.returncode,run.stdout[:180])
        assert not any(item in (run.stdout+run.stderr) for item in [SID,ACTOR,origin,"fixture-ref=","列车进站了"])
        decoded=json.loads(run.stdout)
        assert decoded["ok"]==(not error)
        if error:expect["code"]=error
        for k,v in expect.items(): assert decoded[k]==v,(k,v,decoded)
        print("PASS",op[0],{k:v for k,v in decoded.items() if k!="message"})
    check("search","暮色列车",items=1)
    check("search","没有匹配结果",items=0,more=False)
    check("search","临时失败",error="RATE_LIMITED")
    check("catalog",items=4,more=True)
    check("hot",items=4)
    check("stars",actors=6)
    check("actor",ACTOR,items=4,actor=True)
    check("series",SID,listed=6,first_numbers=[1,2,3,4,5,6])
    check("comments",SID,4,count=18)
    check("play",SID,4,1080,quality=720,refreshed=True)
    assert counts["play 4"]==2 and counts["item 4-1"]==0 and counts["item 4-2"]==1
    for number,err in [(3,"PROTECTED"),(5,"AUTH_REQUIRED"),(6,"RATE_LIMITED"),(8,"UNAVAILABLE")]:
        check("play",SID,number,error=err)
        assert counts[f"play {number}"]==int(number!=8)
    for fault,err,tries in [("gone","EXPIRED",2),("wrong","INVALID_RESPONSE",1),("absent","PROTECTED",1),("once",None,2)]:
        counts["play 1"]=0
        before=counts["media"]
        check("play",SID,1,error=err,**({"refreshed":True} if not err else {}))
        assert counts["play 1"]==tries and counts["media"]==before+int(not err)
    print("PASS 18 business contract checks, local fixture only")
    fault = "minimum"
    check("series", SID, total=4, listed=2, first_numbers=[1, 4])
    check("play", SID, 4, quality=720, checked="mp4_init")
    assert counts["item manual"] == 1
    fault = None
    print("PASS 2 handbook responses, compiled Rust checker and local media")

def run(env):
    global fault
    binary=str(Path(args.binary).resolve())
    if args.case=="worker":
        subprocess.run([sys.executable,"tests/worker.py",binary,origin+"/clip.mp4?fixture-ref=worker"],
                       env=env,check=True,timeout=60)
        assert counts["range"]>0
        print("PASS HTTPS worker, range requests",counts["range"])
        return
    if args.case=="check":
        return check_cli(binary,env)
    if args.case=="niri":
        subprocess.run([sys.executable,"tests/niri.py",binary,"--api-only",origin,"--show",SID,
                        "--episode","1"],env=env,check=True,timeout=55)
        return
    if args.case=="demo":
        env.update(XDG_DATA_HOME=str(temp/"data"),XDG_CACHE_HOME=str(temp/"cache"))
        subprocess.run([binary,"--null-audio","--api-only",origin,"--show",SID],env=env,check=True)
        return
    root=Path(os.environ.get("TEST_DIR","target/business")).resolve()
    root.mkdir(exist_ok=True,parents=True)
    env["TEST_DIR"]=str(root)
    def case(name,*opts):
        subprocess.run(["bash","tests/headless.sh",binary,name,"--api-only",origin,*opts],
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
        assert counts["quality auto"]==2 and counts["quality 1080p"]==1
        case("business-stop","--show",SID,"--episode","1","--paused")
        assert counts["play 1"]==1 and counts["play 2"]==0
        print("PASS kept position and pause, 1080p requested and 720p offered, auto-next off")
    if args.case=="manual":
        case("business-manual","--catalog")
        assert counts == {"catalog": 1, "search": 2}, counts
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
        assert counts["search"] and counts["series"] and counts["actors"]>=3 and counts["catalog"]>=3
        assert counts["play"]==plays, "browsing must not prefetch media"
        before = counts["series"]
        env["MODE"] = "1280x1150"
        case("business-episodes", "--show", LONG_SID)
        assert counts["series"] == before + 1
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
    p.add_argument("case",choices=["check","demo","smoke","preferences","chain","errors","ui","full","manual","player","worker","niri"],default="full",nargs="?")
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
