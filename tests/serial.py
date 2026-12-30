"""Check original, public-domain silent video tracks on Wikimedia Commons. No account, cookies, audio or downloaded media files."""
import html
from html.parser import HTMLParser
from pathlib import Path
import json
import re
import subprocess
import sys
import time
from urllib.parse import urlparse,unquote,quote
from urllib.request import Request,urlopen
from urllib.error import HTTPError

FILES = [
    "La_t%C3%AAte_coup%C3%A9e_%281915%29",
    "La_Bague_qui_tue_%281915%29",
    "Le_Cryptogramme_rouge_%281915%29",
    "Le_Spectre_%281916%29",
]
class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.files=[]
    def handle_starttag(self,tag,attributes):
        if tag not in ("a","source","video"):return
        a=dict(attributes)
        u=a.get("href") or a.get("src") or ""
        if u.startswith("//"):u="https:"+u
        p=urlparse(u)
        if p.scheme=="https" and p.netloc=="upload.wikimedia.org":
            self.files.append(u.split("?")[0].split("#")[0])

def read(url,headers,n):
    request=Request(url,headers={"User-Agent":"Yingke/0.2 (local media player test; Linux)",**headers})
    with urlopen(request, timeout=16) as f:
        assert urlparse(f.geturl()).netloc==urlparse(url).netloc
        return f.read(n),f.status
def original(name):
    file="Les_Vampires_-_"+name+".webm"
    page="https://commons.wikimedia.org/wiki/File%3A"+file
    raw,status=read(page,{"Accept-Language":"en"},800000)
    content=raw.decode()
    assert status==200 and "public domain" in content.lower()
    assert "silent serial" in content.lower() and "VP8, length" in html.unescape(re.sub("<[^>]*>","",content))
    links=Links()
    links.feed(content)
    def eligible(u):
        p=urlparse(u)
        path=unquote(p.path)
        return (p.netloc=="upload.wikimedia.org" and p.scheme=="https"
                and "/thumb/" not in path and "/transcoded/" not in path
                and path.endswith("/"+unquote(file)))
    originals=[u for u in links.files if eligible(u)]
    if not originals:
        request=Request("https://commons.wikimedia.org/wiki/Special:FilePath/"+file,method="HEAD",
                        headers={"User-Agent":"Yingke/0.2 (local media player test; Linux)"})
        with urlopen(request,timeout=14) as response:
            u=response.geturl()
            if eligible(u):
                originals.append(u)
    assert originals, "original not linked"
    u=quote(originals[0],safe=":/%()-_.~")
    # Inspect track headers only. Never select a version with a soundtrack.
    header,code=read(u,{"Range":"bytes=0-16383"},16384)
    assert header[:4]==b"\x1a\x45\xdf\xa3" and b"V_VP8" in header,"not VP8"
    assert b"\x1f\x43\xb6\x75" in header and b"A_" not in header.split(b"\x1f\x43\xb6\x75")[0]
    data=subprocess.run(["ffprobe","-v","quiet","-show_entries","stream=codec_type,codec_name",
                         "-of","json","pipe:0"],input=header,capture_output=True,timeout=10)
    tracks=json.loads(data.stdout).get("streams")
    assert tracks==[{"codec_type":"video","codec_name":"vp8"}], "expected one silent VP8 track"
    return u,code

def make(dest):
    rows=["#EXTM3U","#PLAYLIST:吸血鬼 · Les Vampires"]
    for i,name in enumerate(FILES,1):
        if i>1:
            time.sleep(13)
        try:
            url,status=original(name)
        except HTTPError as e:
            print("Source",i,"HTTP",e.code,"Retry-After",e.headers.get("Retry-After","unknown"),flush=True)
            return 1
        except Exception as e:
            print("Source",i,"unavailable",type(e).__name__,getattr(e,"code",""))
            raise
        print("Episode",i,"public domain page, original VP8 only, header HTTP",status,flush=True)
        rows.extend([f"#EXTINF:-1,第 {i} 集 · "+unquote(name).rsplit("_",1)[0].replace("_"," "),url])
    dest.write_text("\n".join(rows)+"\n")
    return 0
if __name__=="__main__":
    sys.exit(make(Path(sys.argv[1])))
