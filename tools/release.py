"""Compute the independent release version and verify the candidate's measurements."""
import hashlib
import json
import math
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import sys

BASE = "3520caddaf2f958fad52d388becba942b7446d67"
TARGETS = ("win-x64", "win-x86", "ubuntu22", "ubuntu24")
ROOT = Path("performance")


def source_id():
    files = subprocess.check_output(["git", "ls-tree", "-r", "HEAD", "--",
        "app", "frontend", "windows", "graphics", "Cargo.toml", "Cargo.lock", "bar-layout.json", "bar-style.json",
        "folder-shortcuts.json", "settings-links.json", "luma.png", "tools",
        ".github/workflows/ci.yml", ".github/workflows/release.yml"])
    return hashlib.sha256(files).hexdigest()


def next_version(tags, labels):
    versions = [tuple(map(int, tag[1:].split("."))) for tag in tags
                if re.fullmatch(r"v[1-9][0-9]*\.[0-9]+\.[0-9]+", tag)]
    if not versions:
        return "1.0.0"
    a, b, c = max(versions)
    if "major" in labels:
        return f"{a + 1}.0.0"
    if "minor" in labels:
        return f"{a}.{b + 1}.0"
    return f"{a}.{b}.{c + 1}"


def metrics(platform, scene, revision):
    path = ROOT / f"{platform}-{scene}.json"
    data = json.loads(path.read_text(encoding="utf8"))
    if (data["platform"], data["scenario"], data["revision"], data["warmup"], data["seconds"],
        len(data["runs"])) != (platform, scene, revision, 120, 600, 3):
        raise ValueError(f"Missing or mismatched measurements in {path}")
    if data.get("desktop") is not True or not re.fullmatch(r"[0-9a-fA-F]{64}",data.get("sha256","")):
        raise ValueError(f"Missing visible desktop or binary identity: {path}")
    cpu, private = [], []
    for run in data["runs"]:
        rows = run["samples"]
        if len(rows) != 601 or any(len(row)<5 or abs(row[0] - i) > 1 or not all(
                isinstance(x, (float, int)) and math.isfinite(x) for x in row)
                or row[1] < 0 or row[2] <= 0 or row[3] < row[2] or row[4] < 1
                for i, row in enumerate(rows)):
            raise ValueError(f"Invalid samples in {path}")
        if rows[0][1] != 0 or any(a[1] > b[1] for a,b in zip(rows,rows[1:])):
            raise ValueError(f"CPU time error in {path}")
        cpu.append(rows[-1][1] * 1000 / rows[-1][0])
        private.append(sorted(r[2] for r in rows)[math.ceil(.95 * len(rows)) - 1])
    return median(cpu), median(private)


def check(version):
    revision = source_id()
    report = json.loads((ROOT / "acceptance.json").read_text(encoding="utf8"))
    if (report["revision"], report["version"]) != (revision, version):
        raise ValueError("Candidate changed since acceptance")
    if any(report[key] is not True for key in ("functional", "smooth", "rollback", "intel_linux", "visual", "hardware_writes", "latency", "gpu_accounted", "stability")):
        raise ValueError("Incomplete manual verification")
    for scene in ("idle", "mixed"):
        baseline = metrics("baseline", scene, BASE)
        if min(baseline) <= 0:
            raise ValueError("Baseline too small to evaluate")
        for target in TARGETS:
            actual = metrics(target, scene, revision)
            cpu_ms, private_bytes = actual
            if cpu_ms >= 20 or private_bytes >= 50 * 1024 * 1024:
                raise ValueError(f"{scene} {target} needs <20 ms/s and <50 MiB: {actual}")


if __name__ == "__main__":
    if sys.argv[1:] == ["source-id"]:
        print(source_id())
    elif sys.argv[1] == "check":
        check(sys.argv[2])
    else:
        tags = subprocess.check_output(["git", "tag", "--list"], text=True).splitlines()
        print(next_version(tags, os.environ.get("LABELS", "").splitlines()))
