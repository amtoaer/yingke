"""Check public webpage search without cookies. Do not store HTML or strings from the response."""
import json, re, urllib.parse, urllib.request, urllib.error
url="https://hongguoduanju.com/search?"+urllib.parse.urlencode({"query":"家里家外"})
try:
    with urllib.request.urlopen(urllib.request.Request(url,headers={"User-Agent":"Yingke/0.2 (Linux; catalogue)"}),timeout=12) as f:
        data=f.read(4_000_000).decode("utf-8")
        print("search page HTTP",f.status,"series links",len(set(re.findall(r"detail\?series_id=([0-9]{7,30})",data))))
        marker=re.search(r"\b_ROUTER_DATA\s*=\s*(\{)",data)
        if marker:
            payload=json.JSONDecoder().raw_decode(data,marker.start(1))[0]
            for key,v in payload.get("loaderData",{}).items():
                if isinstance(v,dict) and "search" in key:
                    print("web search fields",list(v.keys()))
except urllib.error.HTTPError as e:
    print("search page HTTP",e.code)
except (OSError,ValueError) as e:
    print("search page unavailable",type(e).__name__)
