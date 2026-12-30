"""Exercise the release IPC and libmpv clock with null sinks. No audio leaves the process."""
import json
from pathlib import Path
import select
import socket
import struct
import subprocess
import sys
import time

binary = Path(sys.argv[1]).resolve()
source = {"Https":sys.argv[2]} if sys.argv[2].startswith("https://") else {"File":str(Path(sys.argv[2]).resolve())}

def read_exact(sock, n):
    buf = bytearray()
    while len(buf) < n:
        b = sock.recv(n - len(buf))
        assert b, "unexpected EOF"
        buf += b
    return buf

def check(initial):
    with_socket, peer = socket.socketpair()
    with with_socket as s, subprocess.Popen([binary, "--worker"], stdout=peer) as proc:
        peer.close()
        session = 38
        def send(body, target=None):
            data = json.dumps(dict(version=1, session=target if target is not None else session, body=body)).encode()
            s.sendall(struct.pack(">I",len(data))+data)
        def until(predicate,limit=10):
            end = time.monotonic()+limit
            while time.monotonic()<end:
                assert select.select([s],[],[],limit)[0],"clock timed out"
                n, = struct.unpack(">I",read_exact(s,4))
                assert n<131073
                m = json.loads(read_exact(s,n))
                assert m["version"]==1
                if m["session"] < session:
                    continue
                assert m["session"] == session
                b=m["body"]
                assert not isinstance(b,dict) or not ("Error" in b or "SourceError" in b), b
                if b=="End":
                    assert predicate(b), "unexpected end in current session"
                if predicate(b):
                    return b
            raise AssertionError("deadline")
        def position(t):
            p = until(lambda x:isinstance(x,dict) and "Position" in x and x["Position"]["seconds"]>=t and x["Position"]["audio"] is not None)["Position"]
            print("clock",round(p["seconds"],3),"audio",round(p["audio"],3))
            assert abs(p["seconds"]-p["audio"])<1.1
        args=dict(source=source, output="Test", decoder="Software",position=initial,pause=False,speed=1.0,volume=45.,muted=True,null_audio=True)
        send({"Open":args})
        until(lambda x:x=="Loaded")
        position(initial+0.3)
        send("Stop",37)
        send({"Pause":True})
        until(lambda x:x=={"Pause":True})
        send({"Seek":11.})
        send({"Volume":35.})
        send({"Speed":1.5})
        send({"Pause":False})
        position(11)
        if initial > 0:
            send({"Seek":22.})
            until(lambda x:x=="End")
        else:
            send("Unload")
        session += 1
        send({"Open":dict(args,position=1.,pause=True,speed=1.)})
        send("Stop",38)
        send({"Open":args},38)
        until(lambda x:x=="Loaded")
        first=until(lambda x:isinstance(x,dict) and "Position" in x)["Position"]
        assert .8 <= first["seconds"] < 1.5, first
        send({"Pause":False})
        position(1.6)
        for t in (18., 8., 0.):
            send("Unload")
            session += 1
            send({"Open":dict(args,position=t)})
        until(lambda x:x=="Loaded")
        first=until(lambda x:isinstance(x,dict) and "Position" in x)["Position"]
        assert first["seconds"] < 1., first
        position(.4)
        send("Stop")
        assert proc.wait(4)==0
for start in [0.,6.25]:
    check(start)
print("PASS load audio pause seek volume speed restart stale-stop EOF reuse exit")
