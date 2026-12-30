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
        def send(body, session=38):
            data = json.dumps(dict(version=1, session=session, body=body)).encode()
            s.sendall(struct.pack(">I",len(data))+data)
        def until(predicate,limit=10):
            end = time.monotonic()+limit
            while time.monotonic()<end:
                assert select.select([s],[],[],limit)[0],"clock timed out"
                n, = struct.unpack(">I",read_exact(s,4))
                assert n<131073
                m = json.loads(read_exact(s,n))
                assert m["session"]==38 and m["version"]==1
                b=m["body"]
                assert not isinstance(b,dict) or "Error" not in b, b
                if predicate(b):
                    return b
            raise AssertionError("deadline")
        def position(t):
            p = until(lambda x:isinstance(x,dict) and "Position" in x and x["Position"]["seconds"]>=t and x["Position"]["audio"] is not None)["Position"]
            print("clock",round(p["seconds"],3),"audio",round(p["audio"],3))
            assert abs(p["seconds"]-p["audio"])<1.1
        send({"Open":dict(source=source, output="Test", decoder="Software",position=initial,pause=False,speed=1.0,volume=45.,muted=True,null_audio=True)})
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
            send("Stop")
        assert proc.wait(4)==0
for start in [0.,6.25]:
    check(start)
print("PASS load audio pause seek volume speed restart stale-stop EOF exit")
