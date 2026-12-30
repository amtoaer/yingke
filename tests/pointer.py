"""Give the private headless compositor a pointer device even without libinput."""
import os
from pathlib import Path
import socket
import struct
import sys
import time

runtime=Path(os.environ["XDG_RUNTIME_DIR"])
if runtime.parent!=Path("/tmp") or not runtime.name.startswith("yingke-test.") or os.getenv("WLR_BACKENDS")!="headless":
    raise SystemExit("This helper is only for the test compositor")
s=socket.socket(socket.AF_UNIX)
s.settimeout(5)
s.connect(str(runtime/"wayland-1"))

def uint(*args):
    return struct.pack("="+"I"*len(args),*args)
def send(obj,op,data=b""):
    s.sendall(uint(obj,((len(data)+8)<<16)|op)+data)
def string(name):
    data=name+b"\0"
    return uint(len(data))+data+b"\0"*((-len(data))%4)
def exact(n):
    buf=b""
    while len(buf)<n:
        part=s.recv(n-len(buf))
        if not part:
            raise EOFError
        buf+=part
    return buf
def timestamp():
    return int(time.monotonic()*1000) & 0xffffffff

# wl_display.get_registry + sync. No input is sent to another Wayland session.
send(1,1,uint(2))
send(1,0,uint(3))
manager=b"zwlr_virtual_pointer_manager_v1"
global_id=None
while True:
    obj,n=struct.unpack("=II",exact(8))
    payload=exact((n>>16)-8)
    if obj==3:
        break
    if obj==2 and (n&65535)==0:
        name,length=struct.unpack_from("=II",payload)
        if payload[8:8+length-1]==manager:
            global_id=name
assert global_id is not None, "missing virtual pointer protocol"
send(2,0,uint(global_id)+string(manager)+uint(1,4))
send(4,0,uint(0,5))
time.sleep(.25)
print("ready",flush=True)
w,h=map(int,sys.argv[1].split("x"))
def motion(x,y):
    send(5,1,uint(timestamp(),x,y,w,h))
    send(5,4)
    time.sleep(.08)
for line in sys.stdin:
    if line.startswith("move "):
        motion(*map(int,line.split()[1:]))
        print("done",flush=True)
        continue
    values=list(map(int,line.split()))
    if not values:
        break
    x,y=values[:2]
    motion(x,y)
    time.sleep(.1)
    send(5,2,uint(timestamp(),272,1))
    send(5,4)
    time.sleep(.15)
    if len(values)==4:
        dx,dy=values[2:]
        for index in range(1,7):
            motion(x+(dx-x)*index//6,y+(dy-y)*index//6)
    send(5,2,uint(timestamp(),272,0))
    send(5,4)
    time.sleep(.25)
    print("done",flush=True)
s.close()
