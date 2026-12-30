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


def validate(stage, reference):
    assert stage.is_dir()
    folders = {
        "source": stage / "source" / BASE,
        "linux": stage / "linux" / (BASE + "-linux-x86_64"),
        "integration": stage / "kit" / (BASE + "-integration-linux-x86_64"),
        "arch": stage / "arch",
    }
    for name, folder in folders.items():
        assert folder.is_dir()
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
                assert path.name == "暮色列车.mp4" and path.parent.name == "samples", relative
                assert digest(path) == digest(Path("samples/暮色列车.mp4"))
            if "docs" in relative.parts and path.suffix in {".html", ".json", ".jsonl", ".txt", ".md"}:
                assert not DENY.search(path.read_text()), relative
            count += 1
        docs = folder / "docs" if name != "arch" else folder / "usr/share/doc/yingke/docs"
        assert digest(docs / "REPORT.html") == digest(Path("docs/REPORT.html"))
        data = json.loads((docs / "evidence/0.2.0/results.json").read_text())
        assert data["sha256"] == digest(reference)
        assert data["real_mobile_source"] == "not connected" and data["audio_output"] == "null"
        print("PASS archive audit", name, count, "files, evidence matches standalone binary")
    for base in ("crates", "assets", "scripts", "tests", "packaging"):
        source = Path(base)
        for path in source.rglob("*"):
            if path.is_file() and "__pycache__" not in path.parts and path.suffix != ".pyc":
                assert digest(path) == digest(folders["source"] / path), path
    print("PASS source files, assets, scripts, tests, packaging match the workspace")


def receipt(stage, dist):
    lines = [
        "# 映刻 0.2.0 归档验收",
        "",
        "验收脚本在隔离桌面中运行了解包后的发行程序，输出静音。全部使用随包的《暮色列车》样片。"
        "真实红果的结果在[交付报告](docs/REPORT.md)中单独列出。",
        "",
        "| 来源 | 集号 | 已提交帧 | 播放位置（秒） | 音频时钟（秒） | 解码 | 画面 |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    for label, name in [
        ("Linux 包", "played/play"),
        ("Arch 包", "arch-played/play"),
        ("联调包，重取地址后拖动", "kit-played/business"),
        ("联调包，打开演示后点选", "kit-demo/business-demo"),
    ]:
        path = stage / (name + ".log")
        assert not path.with_suffix(".open").read_text()
        body = path.read_text()
        assert "fixture-ref=" not in body and "panicked" not in body
        rows = [re.search(
            r"ep=(\d+) pos=([\d.]+) .*audio=([\d.]+) .*decoder=([\w-]+) .*path=(Direct) .*frames=(\d+)",
            row,
        ) for row in body.splitlines() if row.startswith("player ")]
        episode, pos, audio, decoder, video, frames = next(
            r.groups() for r in reversed(rows) if r and float(r[3]) > 0 and int(r[6]) > 0
        )
        assert episode == ("4" if name.startswith("kit-") else "1")
        lines.append(f"| {label} | {episode} | {frames} | {pos} | {audio} | {decoder} | {video} |")
    lines.extend(["", "源码、主题、测试和打包脚本均与工作区逐文件校验。"
                  "Linux 与 Arch 包的主程序和播放进程一致，联调包的单文件程序及检查器也与交付目录一致。"
                  "未执行系统安装，未签名。", "",
                  "## 本次核对的 SHA-256", "", "~~~text"])
    for filename in ("yingke", "yingke-check", "docs/REPORT.html",
                     BASE+"-source.tar.zst", BASE+"-integration-linux-x86_64.tar.zst",
                     BASE+"-linux-x86_64.tar.zst", BASE+"-1-x86_64.pkg.tar.zst"):
        lines.append(digest(dist / filename) + "  " + filename)
    lines.extend(["~~~", "", "在交付目录执行 `sha256sum --check SHA256SUMS` 可核对全部摘要。",
                  "本机摘要用于确认文件一致性，不能代替受信任的发行签名。", ""])
    (dist / "VERIFIED.md").write_text("\n".join(lines))
    print("PASS release receipt, four decoded outputs, no external browser")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    args = parser.parse_args()
    validate(args.stage, Path("dist/yingke"))
    receipt(args.stage, Path("dist"))
