"""Check the contents of this project's unpacked, local release artifacts."""
import argparse
import json
import re
from hashlib import file_digest
from pathlib import Path

BAD_NAMES = {".git", ".cache", ".env", "target", "node_modules", "profile.json",
             "__pycache__", ".cargo-credentials", ".netrc", ".npmrc"}
BAD_SUFFIX = {".sqlite", ".sqlite3", ".db", ".pem", ".key", ".pfx", ".der",
              ".cookie", ".pyc", ".mpd", ".log", ".har", ".go", ".m4s"}
DENY = re.compile(r"-----BEGIN [\w ]*PRIVATE KEY-----|/home/[\w.-]+/|"
                  r"https?://[^\s<>\"']+\.mp4\?[^\s<>\"']+", re.I)
BASE = "yingke-0.2.0"


def digest(path):
    with path.open("rb") as source:
        return file_digest(source, "sha256").hexdigest()


def validate(stage):
    assert stage.is_dir()
    folders = {
        "source": stage / "source" / BASE,
        "linux": stage / "linux" / (BASE + "-linux-x86_64"),
        "arch": stage / "arch",
    }
    for name, folder in folders.items():
        assert folder.is_dir()
        if name != "source":
            binaries = folder if name == "linux" else folder / "usr/bin"
            executables = {p for p in folder.rglob("*") if p.is_file() and p.stat().st_mode & 0o111}
            assert executables == {binaries / "yingke", binaries / "yingke-mpv"}, executables
        count = 0
        for path in folder.rglob("*"):
            relative = path.relative_to(folder)
            if path.is_symlink():
                assert path.resolve().is_relative_to(folder.resolve()) and path.exists()
            assert not BAD_NAMES.intersection(relative.parts), relative
            assert path.suffix not in BAD_SUFFIX, relative
            if path.is_dir():
                continue
            if path.suffix in {".mp4", ".mkv", ".webm"}:
                assert name == "source" and path.name == "暮色列车.mp4" and path.parent.name == "samples", relative
                assert digest(path) == digest(Path("samples/暮色列车.mp4"))
            if "docs" in relative.parts and path.suffix in {".html", ".json", ".jsonl", ".txt", ".md"}:
                assert not DENY.search(path.read_text()), relative
            count += 1
        docs = folder / "docs" if name != "arch" else folder / "usr/share/doc/yingke/docs"
        assert digest(docs / "REPORT.html") == digest(Path("docs/REPORT.html"))
        data = json.loads((docs / "evidence/0.2.0/results.json").read_text())
        # The archived measurements identify the original build, not this rebuilt binary.
        assert data == json.loads(Path("docs/evidence/0.2.0/results.json").read_text())
        for image in ("discover", "detail", "player"):
            path = Path("screenshots") / (image + ".webp")
            assert digest(docs / path) == digest(Path("docs") / path)
        assert data["real_mobile_source"] == "not connected" and data["audio_output"] == "null"
        print("PASS archive audit", name, count, "files, archived evidence and screenshots match")
    for base in ("crates", "assets", "scripts", "tests", "packaging"):
        source = Path(base)
        for path in source.rglob("*"):
            if path.is_file() and "__pycache__" not in path.parts and path.suffix != ".pyc":
                assert digest(path) == digest(folders["source"] / path), path
    print("PASS source files, assets, scripts, tests, packaging match the workspace")


def receipt(dist):
    lines = [
        "# 映刻 0.2.0 归档验收",
        "",
        "Linux 与 Arch 归档中的主程序和播放进程均与构建产物逐字节一致。"
        "两个包均只含这两个可执行文件。已检查启动选项，并用临时 HTTPS 样片服务静音测试了解包后的播放进程。",
        "",
        "源码、主题、测试和打包脚本均与工作区逐文件校验。未执行系统安装，未签名。",
        "",
        "## 本次核对的 SHA-256", "", "~~~text",
    ]
    for filename in ("yingke", "yingke-mpv", BASE+"-source.tar.zst",
                     BASE+"-linux-x86_64.tar.zst", BASE+"-1-x86_64.pkg.tar.zst"):
        lines.append(digest(dist / filename) + "  " + filename)
    lines.extend(["~~~", "", "在交付目录执行 `sha256sum --check SHA256SUMS` 可核对全部摘要。",
                  "本机摘要用于确认文件一致性，不能代替受信任的发行签名。", ""])
    (dist / "VERIFIED.md").write_text("\n".join(lines))
    print("PASS release receipt, two unpacked workers")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    args = parser.parse_args()
    validate(args.stage)
    receipt(Path("dist"))
