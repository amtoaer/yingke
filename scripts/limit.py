"""Keep the proof and its build on one CPU, including with sched_ext active."""

import os
from pathlib import Path
import signal
import subprocess
import sys
import time

# quiet.sh starts this controller in its own systemd user scope. All children
# inherit the same CPU mask and cgroup. Only pause the group we spawned.
scope = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
             if line.startswith("0::"))
stat = Path("/sys/fs/cgroup") / scope.lstrip("/") / "cpu.stat"
os.sched_setaffinity(0, {max(os.sched_getaffinity(0))})


def usage():
    with stat.open() as f:
        return next(int(line.split()[1]) for line in f if line.startswith("usage_usec "))


# Use cgroup CPU time, so idle time between video frames costs no budget.
# Leave headroom around the systemd 40% target for timer granularity.
rate = 0.37
interval = 0.012
initial_usage = start = usage()
initial_time = t = time.monotonic()
credit = 0.0
child = subprocess.Popen(sys.argv[1:], start_new_session=True)
try:
    while child.poll() is None:
        time.sleep(interval)
        if child.poll() is not None:
            break
        now = time.monotonic()
        current = usage()
        credit = min(interval, credit + (now - t) * rate - (current - start) / 1e6)
        start, t = current, now
        if credit < 0:
            os.killpg(child.pid, signal.SIGSTOP)
            time.sleep(min(-credit / rate, 0.1))
            os.killpg(child.pid, signal.SIGCONT)
except ProcessLookupError:
    pass
finally:
    if child.poll() is None:
        os.killpg(child.pid, signal.SIGCONT)
        os.killpg(child.pid, signal.SIGTERM)
        child.wait()
elapsed = time.monotonic() - initial_time
print(f"本次进程组平均占用单核 {(usage() - initial_usage) / 1e4 / elapsed:.1f}%", file=sys.stderr)
sys.exit(child.returncode)
