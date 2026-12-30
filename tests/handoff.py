"""Build a sanitized handoff from a fresh tests/run.sh public business run.

Only invoke on our isolated automated data. No screenshots of a personal session.
"""
import argparse
import hashlib
import json
import re
import shutil
from pathlib import Path

STREAM = re.compile(r"^(?:source=|stream |requested episode unavailable |display init |comments |player (?:tick|open|eof|quit|close) )")
BLOCKED = re.compile(r"://|/home/|/tmp/|fixture-ref|[?&][\w\-]+=|[0-9]{14,}|[Cc]ookie|[Bb]earer")
CLOCK = re.compile(r"ep=(\d+) pos=([\d.]+) duration=([\d.]+) audio=([\d.]+) pause=(\w+) decoder=(\S+) pix=(\S+) size=(\S+) path=Direct drops=(\d+) frames=(\d+)")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def collect(root, dest, binary):
    dest.mkdir(exist_ok=True, parents=True)

    def save(name, lines):
        assert lines and not any(BLOCKED.search(x) for x in lines), name
        (dest / name).write_text("\n".join(lines) + "\n")

    def group(label, cases):
        data = {}
        lines = []
        for case in cases:
            log = root / (case + ".log")
            outcome = log.with_suffix(".open")
            if case.startswith("business/business-error-"):
                outcome = log.with_name("business-error.open")
            assert outcome.read_text() == "", case
            rows = [x for x in log.read_text().splitlines() if STREAM.match(x)]
            assert rows and not any(BLOCKED.search(x) for x in rows)
            data[case.split("/")[-1]] = rows
            lines.extend([f"[{case}]  external_opens=0", *rows, ""])
        save(label + ".txt", lines)
        return data

    web = group("hongguo", ["public/public-ui", "public/public-resume",
                            "missing/public-missing", "end/public-end"])
    demo = group("fixture", [f"business/business{suffix}" for suffix in
                             ("", "-resume", "-chain", "-error-3", "-error-5",
                              "-error-6", "-search", "-stars", "-catalog")])

    def direct(rows, episode=1):
        clocks = []
        for line in rows:
            if (m := CLOCK.search(line)) and int(m[1]) == episode:
                clocks.append(dict(position=float(m[2]), duration=float(m[3]),
                                   audio=float(m[4]), paused=m[5] == "true",
                                   decoder=m[6], pix=m[7], size=m[8],
                                   drops=int(m[9]), frames=int(m[10])))
        assert clocks
        return clocks

    def seek_restart(first, second, episode):
        played = direct(first, episode)
        resumed = direct(second, episode)[0]
        assert resumed["paused"]
        ending = next(line for line in reversed(first) if line.startswith("player quit"))
        at = float(re.search(r" pos=([\d.]+)", ending)[1])
        assert abs(resumed["position"] - at) < 2
        paused = [t["position"] for t in played if t["paused"]]
        assert len(paused) >= 2 and max(paused) - min(paused) > 6
        return dict(before=paused[0], after=next(p for p in paused if p - paused[0] > 6),
                    saved=at, resumed=resumed["position"], sample=played[-1])

    real = seek_restart(web["public-ui"], web["public-resume"], 1)
    assert real["after"] > 85 and real["sample"]["duration"] > 200
    playback = next(x for x in web["public-ui"] if x.startswith("stream source="))
    source = re.search(r"stream source=(hongguo-public|catalogue) ", playback)[1]
    listed = next(int(x.split("episodes=")[-1]) for x in web["public-ui"] if "entries=1 " in x and "episodes=" in x)
    assert any("player eof session=1 ep=1" in x for x in web["public-end"])
    unavailable = any("stream unavailable session=2 ep=2" in x for x in web["public-end"])
    if not unavailable:
        assert direct(web["public-end"], 2)
    assert any("unavailable ep=80 listed=" in x for x in web["public-missing"])
    assert not any("player open" in x for x in web["public-missing"])
    sample = seek_restart(demo["business"], demo["business-resume"], 4)
    assert any("refreshed=true" in x for x in demo["business"])
    assert any("comments session=1 count=18" in x for x in demo["business"])
    assert any("player eof session=1 ep=1" in x for x in demo["business-chain"])
    assert direct(demo["business-chain"], 2)
    selected = [x for x in direct(demo["business-search"], 4) if not x["paused"]]
    assert len(selected) >= 2 and all(
        selected[-1][k] > selected[0][k] for k in ("audio", "position", "frames"))
    sample["playing"] = [selected[0], selected[-1]]
    moving = [x for x in direct(web["public-ui"], 1) if not x["paused"] and x["position"] > 85]
    assert len(moving) >= 2 and all(
        moving[-1][k] > moving[0][k] for k in ("audio", "position", "frames"))
    real["playing"] = [moving[0], moving[-1]]
    checksum = digest(binary)
    if (root / "release.sha256").is_file():
        assert checksum == (root / "release.sha256").read_text().split()[0]
    fixture = Path("target/fixture/release/yingke")
    report = dict(version="0.2.0", sha256=checksum,
                  worker_sha256=digest(binary.with_name("yingke-mpv")),
                  hongguo=dict(title="家里家外", listed=listed, first=real, source=source,
                                second="unavailable" if unavailable else "playing"),
                  fixture_sha256=digest(fixture),
                  fixture_worker_sha256=digest(fixture.with_name("yingke-mpv")),
                  controlled_fixture=dict(title="暮色列车 · 样片", fourth=sample,
                                          auto_next="1 -> 2", online_comments=18),
                  audio_output="null")
    (dest / "results.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    rows = (root / "logs/business.log").read_text().splitlines()
    tests = [x for x in rows if x.startswith(("PASS ", "database "))]
    assert any("PASS " in x for x in tests)
    save("business-checks.txt", tests)
    prefs = root / "logs/preferences.log"
    if prefs.exists():
        lines = [line for line in prefs.read_text().splitlines()
                 if line.startswith(("PASS ", "database "))]
        assert any("auto-next off" in x for x in lines)
        save("preferences.txt", lines)
        for name in ("business-choices", "business-after-quality", "business-no-comments",
                     "business-with-comments", "business-auto-off", "business-eof"):
            shutil.copyfile(root / "preferences" / (name + ".png"), dest / (name + ".png"))
    for name in ("actor", "following", "category", "rankings", "stars", "search-results", "remember"):
        src = root / "web" / (name + ".png")
        if src.is_file():
            shutil.copyfile(src, dest / (name + ".png"))

    for rel in ("ime/ime-compose.png", "ime/ime-text.png", "scale/scale-200.png",
                "switch/vertical.png", "episodes/episode-resume.png", "crash/recovery.png"):
        src = root / rel
        if src.is_file():
            shutil.copyfile(src, dest / src.name)

    for case in ("public/public-home", "public/public-typed", "public/public-detail",
                 "public/web-first", "public/web-clock", "public/web-seek", "public/web-resume",
                 "missing/web-missing", "end/web-stopped" if unavailable else "end/web-next", "business/business",
                 "business/business-detail", "business/business-clock", "business/business-next",
                 "business/business-selected", "business/business-playing", "business/business-quality",
                 "business/business-resume", "business/business-error-3", "business/business-error-5",
                 "business/business-error-6", "business/business-actor", "business/business-filter"):
        image = root / (case + ".png")
        shutil.copyfile(image, dest / image.name)
    logs = root / "logs"
    checks = []
    final = {}
    if (root / "status.txt").exists():
        for event in (root / "status.txt").read_text().splitlines():
            match = re.fullmatch(r"(PASS|FAIL) ([a-z]+)", event)
            if match:
                final[match[2]] = match[1]
        checks.extend(f"{state} {label}" for label, state in final.items())

    def include(path, prefixes):
        if path.is_file():
            lines = []
            for row in path.read_text().splitlines():
                row = re.sub(r"(\d+\.\d{6})\d+", r"\1", row)
                if row.startswith(prefixes) and not BLOCKED.search(row):
                    lines.append(row)
            if lines:
                checks.extend(["", "[" + path.stem + "]", *lines])

    for name in ("unit.log", "logs/tests.log"):
        include(root / name, ("test result: ok.",))
    for label in ("public", "web", "preferences",
                  "worker", "smoke", "https", "denied", "drag", "episodes", "ime", "nested",
                  "switch", "scale"):
        include(logs / (label + ".log"),
                ("PASS ", "clock ", "Scale ", "parent_fds ", "fds ", "niri output ", "exit "))
    include(root / "ime-repeat/logs/ime.log", ("PASS ",))
    if checks:
        save("checks.txt", checks)
    for label in ("switch", "idle"):
        path = root / label / (label + ".jsonl")
        if path.is_file():
            lines = path.read_text().splitlines()
            for line in lines:
                assert all(k == "label" or isinstance(v, (int, float))
                           for k, v in json.loads(line).items())
            save(label + ".jsonl", lines)
    measurements = []
    for path in sorted(root.glob("*/soak.json")):
        if not re.fullmatch(r"(nvdec|vulkan)-(h264|hevc)-\d+", path.parent.name):
            continue
        report = json.loads(path.read_text())
        assert report["test"] == path.parent.name
        measurements.append(report)
        save(report["test"] + ".jsonl", path.with_suffix(".jsonl").read_text().splitlines())
        save(report["test"] + ".txt", [s for s in path.with_suffix(".log").read_text().splitlines()
                                         if s.startswith("player ")])
    if measurements:
        save("metrics.json", json.dumps(measurements, indent=2, ensure_ascii=False).splitlines())
    print("PASS separate Hongguo and local fixture evidence, no external opens")
    print("Hongguo", real)
    print("Fixture", sample)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("dest", type=Path)
    parser.add_argument("--binary", type=Path, default=Path("dist/yingke"))
    args = parser.parse_args()
    collect(args.root, args.dest, args.binary)
