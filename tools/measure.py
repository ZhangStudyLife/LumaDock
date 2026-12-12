"""Passive sampling only. Run once per scenario, on an already running process."""
import argparse
import json
import math
import os
import time
from pathlib import Path
import psutil


def resident(proc):
    if os.name == 'nt':
        return proc.memory_full_info().uss
    with open(f'/proc/{proc.pid}/smaps_rollup') as file:
        return sum(int(line.split()[1]) * 1024 for line in file
                   if line.startswith(('Private_Clean:', 'Private_Dirty:')))


def measure(root, seconds):
    known = {}
    previous = {}
    samples = []
    cpu = 0
    start = time.monotonic()
    for i in range(seconds + 1):
        time.sleep(max(0, start + i - time.monotonic()))
        if not root.is_running():
            raise RuntimeError("Dock exited during measurement")
        for child in [root, *root.children(recursive=True)]:
            known[child.pid, child.create_time()] = child
        private = rss = 0
        for key, proc in list(known.items()):
            try:
                if not proc.is_running():
                    del known[key]
                    continue
                with proc.oneshot():
                    times = proc.cpu_times()
                    used = times.user + times.system
                    cpu += max(0, used - previous.get(key, 0 if i else used))
                    previous[key] = used
                    private += resident(proc)
                    rss += proc.memory_info().rss
            except psutil.NoSuchProcess:
                known.pop(key, None)
        if private <= 0:
            raise RuntimeError("Empty process tree")
        samples.append([round(time.monotonic() - start, 3), round(cpu, 6), private, rss, len(known)])
    mem = sorted(row[2] for row in samples)
    return dict(cpu_ms_s=cpu * 1000 / samples[-1][0],
                private_p95=mem[math.ceil(.95 * len(mem)) - 1], peak=max(mem),
                rss_peak=max(row[3] for row in samples), samples=samples)


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('pid', type=int)
    p.add_argument('platform', choices=['baseline', 'win-x64', 'win-x86', 'wsl22', 'wsl24', 'ubuntu18'])
    p.add_argument('scenario', choices=['idle', 'mixed'])
    p.add_argument('revision')
    p.add_argument('output', type=Path)
    p.add_argument('--seconds', type=int, default=600)
    p.add_argument('--warmup', type=int, default=120)
    p.add_argument('--rounds', type=int, default=3)
    args = p.parse_args()
    if args.output.exists():
        p.error('output already exists')
    proc = psutil.Process(args.pid)
    report = dict(platform=args.platform, scenario=args.scenario, revision=args.revision,
                  warmup=args.warmup, seconds=args.seconds, runs=[])
    for n in range(args.rounds):
        time.sleep(args.warmup)
        result = measure(proc, args.seconds)
        report['runs'].append(result)
        tmp = args.output.with_suffix('.tmp')
        tmp.write_text(json.dumps(report), encoding='utf8')
        tmp.replace(args.output)
        print(n + 1, result['cpu_ms_s'], result['private_p95'], flush=True)
