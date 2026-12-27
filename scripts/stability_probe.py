"""Sample a running Mirai process tree on macOS, without collecting command lines."""

import argparse
from collections import defaultdict
from dataclasses import dataclass
import json
import os
import subprocess
import sys
import time


@dataclass(frozen=True)
class Process:
    parent: int
    started: str
    cpu: float
    rss_kib: int


def parse_ps(output):
    table = {}
    for line in output.splitlines():
        pid, parent, cpu, rss, state, started = line.split(None, 5)
        if state.startswith("Z"):  # Exited, but not yet reaped by the parent.
            continue
        minutes, seconds = cpu.split(":")
        table[int(pid)] = Process(int(parent), started.strip(),
                                  int(minutes) * 60 + float(seconds), int(rss))
    return table


def read_ps():
    # macOS time is accumulated CPU time (minutes:seconds), not smoothed %cpu.
    result = subprocess.run(
        ["/bin/ps", "-axo", "pid=,ppid=,time=,rss=,state=,lstart="],
        env={"LC_ALL": "C", "TZ": "UTC"}, capture_output=True, text=True,
        timeout=10, check=True,
    )
    return parse_ps(result.stdout)


def select_tree(table, roots):
    children = defaultdict(list)
    for pid, process in table.items():
        children[process.parent].append(pid)
    selected = {}
    queue = list(roots)
    while queue:
        pid = queue.pop()
        if pid not in selected:
            selected[pid] = table[pid]
            queue.extend(children[pid])
    return selected


def count_fds(output, pids):
    # Ignore cwd, executable mappings and other non-descriptor lsof records.
    seen = set()
    count = 0
    for line in output.splitlines():
        if line.startswith("p"):
            seen.add(int(line[1:]))
        elif line.startswith("f") and line[1:].isdigit():
            count += 1
    return count if seen == set(pids) else None


def read_fds(pids):
    try:
        result = subprocess.run(
            ["/usr/sbin/lsof", "-nP", "-a", "-p", ",".join(map(str, pids)), "-Fpf"],
            capture_output=True, text=True, timeout=5, check=True,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    return count_fds(result.stdout, pids)


class Stats:
    def __init__(self, interval):
        self.interval = interval
        self.previous = None
        self.samples = self.gaps = self.changes = self.missing_fds = 0
        self.cpu_seconds = self.coverage = 0.0
        self.peak_rss = self.peak_processes = 0
        self.first_rss = self.last_rss = 0
        self.first_fds = self.last_fds = None
        self.peak_fds = None

    def sample(self, now, tree, fds):
        cpu = {(pid, p.started): p.cpu for pid, p in tree.items()}
        rss = sum(p.rss_kib for p in tree.values())
        elapsed = percent = skip = None
        if self.previous is None:
            skip = "baseline"
            self.first_rss, self.first_fds = rss, fds
        else:
            last, old_cpu = self.previous
            elapsed = now - last
            if elapsed <= 0 or elapsed > 1.5 * self.interval:
                self.gaps += 1
                skip = "gap"
            elif cpu.keys() != old_cpu.keys() or any(cpu[k] < old_cpu[k] for k in cpu):
                self.changes += 1
                skip = "process_change"
            else:
                delta = sum(cpu[k] - old_cpu[k] for k in cpu)
                self.cpu_seconds += delta
                self.coverage += elapsed
                percent = round(100 * delta / elapsed, 4)
        self.previous = now, cpu
        self.samples += 1
        self.last_rss, self.last_fds = rss, fds
        self.peak_processes = max(self.peak_processes, len(tree))
        self.peak_rss = max(self.peak_rss, rss)
        if fds is None:
            self.missing_fds += 1
        else:
            self.peak_fds = max(self.peak_fds or 0, fds)
        return dict(type="sample", time=now, interval_s=elapsed, cpu_percent=percent,
                    cpu_skip=skip, processes=len(tree), rss_kib=rss, fds=fds)

    def summary(self):
        mean = round(100 * self.cpu_seconds / self.coverage, 4) if self.coverage else None
        fd_delta = None
        if self.first_fds is not None and self.last_fds is not None:
            fd_delta = self.last_fds - self.first_fds
        return dict(type="summary", samples=self.samples, mean_cpu_percent=mean,
                    cpu_coverage_s=round(self.coverage, 3), gap_count=self.gaps,
                    process_changes=self.changes, peak_processes=self.peak_processes,
                    peak_rss_kib=self.peak_rss, rss_delta_kib=self.last_rss - self.first_rss,
                    peak_fds=self.peak_fds, fd_delta=fd_delta, missing_fd_samples=self.missing_fds)


def open_report(path):
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    return os.fdopen(fd, "w", encoding="utf-8", buffering=1)


def positive(value):
    number = int(value)
    if number <= 0:
        raise argparse.ArgumentTypeError("must be a positive integer")
    return number


def sample_run(args, table, report):
    roots = {args.pid, *args.webview_pid}
    identities = {pid: table[pid].started for pid in roots}
    stats = Stats(args.interval)
    start = time.time()
    print(json.dumps(dict(type="start", time=start, scenario=args.scenario,
                          roots=len(roots), duration_s=args.duration,
                          interval_s=args.interval)), file=report)
    reason = "finished"
    next_sample = start
    last = start
    elapsed = 0.0
    try:
        while True:
            now = time.time()
            # Include sleep, but don't wait for the old deadline after a clock rollback.
            if now < last:
                next_sample = now
            elapsed += max(0, now - last)
            last = now
            if any(pid not in table or table[pid].started != stamp
                   for pid, stamp in identities.items()):
                reason = "target_changed"
                break
            tree = select_tree(table, roots)
            sample = stats.sample(now, tree, read_fds(tree))
            print(json.dumps(sample), file=report)
            if elapsed >= args.duration:
                break
            # Keep a fixed cadence without replaying missed periods after wake.
            next_sample += args.interval
            if next_sample <= now:
                next_sample = now + args.interval
            delay = min(next_sample - time.time(), args.duration - elapsed, args.interval)
            time.sleep(max(0, delay))
            table = read_ps()
    except KeyboardInterrupt:
        reason = "interrupted"
    except (OSError, ValueError, subprocess.SubprocessError):
        reason = "sampling_error"
    if reason == "finished" and not stats.coverage:
        reason = "no_cpu_coverage"
    elapsed += max(0, time.time() - last)
    summary = dict(stats.summary(), reason=reason, elapsed_s=round(elapsed, 3))
    print(json.dumps(summary), file=report)
    return summary


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", required=True, type=positive, help="Mirai main PID")
    parser.add_argument("--webview-pid", action="append", type=positive, default=[],
                        help="additional verified WebKit PID outside the tree (repeatable)")
    parser.add_argument("--duration", type=positive, default=28800, help="seconds (default: 8 hours)")
    parser.add_argument("--interval", type=positive, default=30, help="seconds (default: 30)")
    parser.add_argument("--scenario", choices=("hidden", "visible", "concurrent", "mixed"), default="mixed")
    parser.add_argument("--output", required=True, help="new JSONL file; never overwritten")
    args = parser.parse_args(argv)
    if sys.platform != "darwin":
        parser.error("macOS is required")
    if args.interval > args.duration:
        parser.error("interval must not exceed duration")

    try:
        table = read_ps()
        if not {args.pid, *args.webview_pid}.issubset(table):
            parser.error("one or more requested PIDs are not running")
        with open_report(args.output) as report:
            summary = sample_run(args, table, report)
        print(json.dumps(summary))
        return 0 if summary["reason"] == "finished" else 1
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    sys.exit(main())
