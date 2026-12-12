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
            report = dict(version="1.0.0", revision=revision, functional=True, smooth=True, rollback=True, intel_linux=True)
            (release.ROOT / "acceptance.json").write_text(json.dumps(report))
            for platform in ("baseline", *release.TARGETS):
                scale = 10 if platform == "baseline" else 1
                samples = [[i, i*scale, scale*100, 2000, 1] for i in range(601)]
                for scenario in ("mixed", "idle"):
                    data = dict(revision=release.BASE if platform == "baseline" else revision, platform=platform,
                                scenario=scenario, warmup=120, seconds=600, runs=[dict(samples=samples)]*3)
                    path = release.ROOT / f"{platform}-{scenario}.json"
                    path.write_text(json.dumps(data))
            release.check("1.0.0")
            with self.assertRaises(ValueError):
                release.check("1.0.1")
            samples[-1][1] += 1
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                release.check("1.0.0")
            samples[-1][1] -= 1
            for row in samples:
                row[2] += 1
            path.write_text(json.dumps(data))
            with self.assertRaises(ValueError):
                release.check("1.0.0")
