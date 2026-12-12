import unittest
import tempfile
from pathlib import Path
from unittest.mock import patch
import json
import release


class ReleaseTests(unittest.TestCase):
    def test_version(self):
        self.assertEqual(release.next_version(["v0.13.5"], []), "1.0.0")
        for labels, expected in (([], "1.3.11"), (["minor"], "1.4.0"), (["major"], "2.0.0")):
            self.assertEqual(release.next_version(["v1.3.9", "v1.3.10", "v2.0.0-rc"], labels), expected)

    def test_performance_gate(self):
        with tempfile.TemporaryDirectory() as root, patch.object(release, "ROOT", Path(root)):
            revision = release.source_id()
            with self.assertRaises(FileNotFoundError):
                release.check("1.0.0")
            report = dict(version="1.0.0", revision=revision, functional=True, smooth=True, rollback=True, intel_linux=True, visual=True, hardware_writes=True, latency=True, gpu_accounted=True, stability=True)
            (release.ROOT / "acceptance.json").write_text(json.dumps(report))
            for platform in ("baseline", *release.TARGETS):
                scale = 10 if platform == "baseline" else 1
                samples = [[i, i*scale*0.019, scale*49*1024**2, 600*1024**2, 1] for i in range(601)]
                for scenario in ("mixed", "idle"):
                    data = dict(desktop=True,sha256='a'*64,revision=release.BASE if platform == "baseline" else revision, platform=platform,
                                scenario=scenario, warmup=120, seconds=600, runs=[dict(samples=samples)]*3)
                    path = release.ROOT / f"{platform}-{scenario}.json"
                    path.write_text(json.dumps(data))
            release.check("1.0.0")
            with self.assertRaises(ValueError):
                release.check("1.0.1")
            samples[-1][1] = 12
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                release.check("1.0.0")
            samples[-1][1] = 11.4
            for row in samples:
                row[2] = 50 * 1024**2
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                release.check("1.0.0")
