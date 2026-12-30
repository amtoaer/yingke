"""Collect package metadata and installed license texts, without vendor source or host paths."""
import json
from pathlib import Path
import subprocess

out=Path("licenses")
meta=json.loads(subprocess.check_output(
    ["cargo","metadata","--format-version=1","--locked","--offline","--filter-platform=x86_64-unknown-linux-gnu"]))
texts={}
rows=[]
for p in sorted(meta["packages"],key=lambda p:(p["name"],p["version"])):
    if p.get("source") is None:
        continue
    source=p["source"]
    if source.startswith("registry+"):
        source="https://crates.io/crates/"+p["name"]+"/"+p["version"]
    name=p["name"]+" "+p["version"]
    root=Path(p["manifest_path"]).parent
    files=[]
    if p.get("license_file"):
        files.append(Path(p["license_file"]))
    for f in root.iterdir():
        if f.is_file() and f.name.upper().startswith(("LICENSE","LICENCE","COPYING","NOTICE","UNLICENSE","COPYRIGHT")):
            files.append(f)
    refs=[]
    for f in sorted(set(files)):
        if f.exists() and f.stat().st_size<512000:
            try:
                text=f.read_text(encoding="utf-8").strip()
            except UnicodeError:
                continue
            if not text or "\0" in text:
                continue
            if text not in texts:
                texts[text]=(len(texts)+1,[])
            ref,names=texts[text]
            names.append(name)
            refs.append(str(ref))
    rows.append(" | ".join([name,p["license"] or "see package",source,",".join(refs) or "see source"]))
(out/"cargo-packages.txt").write_text("Package | license | source | reference in cargo-notices.txt\n"+"\n".join(rows)+"\n")
with (out/"cargo-notices.txt").open("w") as f:
    for text,(ref,names) in texts.items():
        print(f"\n\n===== {ref} =====\n{', '.join(names)}\n\n{text}",file=f)
print("metadata",len(rows),"distinct texts",len(texts))
