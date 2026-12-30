"""Serve only our own animated sample via a one-use loopback TLS fixture."""
import http.server
import os
from pathlib import Path
import re
import ssl
import subprocess
import sys
import tempfile
import threading

sample=Path("samples/暮色列车.mp4")
requests=[]
class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self,*args):
        pass
    def do_GET(self):
        if self.path.split("?",1)[0]!="/clip.mp4":
            self.send_error(404)
            return
        if sys.argv[2:]==["--denied"]:
            requests.append(False)
            self.send_response(429)
            self.send_header("Retry-After","600")
            self.send_header("Content-Length","0")
            self.end_headers()
            return
        size=sample.stat().st_size
        end=size-1
        start=0
        partial=self.headers.get("Range")
        if partial:
            m=re.fullmatch(r"bytes=(\d+)-(\d*)",partial)
            if not m:
                self.send_error(416)
                return
            start=int(m[1])
            if m[2]:
                end=min(end,int(m[2]))
            if start>end:
                self.send_error(416)
                return
        requests.append(bool(partial))
        self.send_response(206 if partial else 200)
        self.send_header("Content-Type","video/mp4")
        self.send_header("Accept-Ranges","bytes")
        if partial:
            self.send_header("Content-Range",f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length",str(end-start+1))
        self.end_headers()
        try:
            with sample.open("rb") as f:
                f.seek(start)
                left=end-start+1
                while left>0:
                    data=f.read(min(65536,left))
                    if not data: break
                    self.wfile.write(data)
                    left-=len(data)
        except (ConnectionError,ssl.SSLError):
            pass

with tempfile.TemporaryDirectory() as d, http.server.ThreadingHTTPServer(("127.0.0.1",0),Handler) as server:
    key,cert=Path(d)/"key.pem",Path(d)/"cert.pem"
    subprocess.run(["openssl","req","-x509","-newkey","ec","-pkeyopt","ec_paramgen_curve:P-256",
                    "-noenc","-days","1","-subj","/CN=localhost","-addext","subjectAltName=IP:127.0.0.1",
                    "-keyout",key,"-out",cert],check=True,stderr=subprocess.DEVNULL)
    context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(cert,key)
    server.socket=context.wrap_socket(server.socket,server_side=True)
    threading.Thread(target=server.serve_forever,daemon=True).start()
    env=dict(os.environ,SSL_CERT_FILE=str(cert),NO_PROXY="127.0.0.1",no_proxy="127.0.0.1")
    for name in ("http_proxy","HTTP_PROXY","https_proxy","HTTPS_PROXY","ALL_PROXY","all_proxy"):
        env.pop(name,None)
    try:
        url=f"https://127.0.0.1:{server.server_port}/clip.mp4"
        if sys.argv[2:]==["--denied"]:
            playlist=Path(d)/"unavailable.m3u"
            playlist.write_text("#EXTM3U\n#PLAYLIST:网络测试\n"+url+"\n")
            subprocess.run(["bash","tests/headless.sh",sys.argv[1],"denied",playlist],env=env,check=True,timeout=55)
            assert len(requests)==1,len(requests)
            print("PASS HTTP 429, one request, no automatic window retry")
            sys.exit(0)
        elif sys.argv[2:]==["--gui"]:
            out=Path(env["TEST_DIR"])
            playlist=Path(d)/"network.m3u"
            for scenario,args in [("chain",[]),("resume",["--paused"])]:
                # The URL query changes at restart. Episode identity must stay stable.
                playlist.write_text("#EXTM3U\n#PLAYLIST:网络样片\n"+"".join(
                    f"#EXTINF:24,第 {i} 集\n{url}?test-value=fixture-{scenario}-{i}\n" for i in range(1,5)))
                subprocess.run(["bash","tests/headless.sh",sys.argv[1],scenario,*args,playlist],
                               env=env,check=True,timeout=110)
            persisted=(out/"data/yingke/library.sqlite3").read_bytes()
            assert b"test-value" not in persisted and url.encode() not in persisted
            assert len(requests)>=3
            print("PASS HTTPS playlist with rotating query, EOF and resume, URL query absent from SQLite")
        else:
            subprocess.run([sys.executable,"tests/worker.py",sys.argv[1],url],env=env,check=True,timeout=60)
        assert any(requests),requests
        print("PASS own HTTPS sample, requests",len(requests),"range",sum(requests))
    finally:
        server.shutdown()
