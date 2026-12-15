"""Regression tests for the production artifact completeness gate."""

import hashlib
import json
from pathlib import Path
import runpy
import tempfile
import unittest

STAGER = runpy.run_path(Path(__file__).with_name("stage-release.py"))
COMMIT = "a" * 40
VERSION = "1.0.0-rc.3"
LINUX = "x86_64-unknown-linux-gnu"


class ProductionStagingTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.output = Path(scratch.name) / "release"
        self.sources = Path(scratch.name) / "sources"
        self.sources.mkdir()

    def create_bundle(self, target, mode="production"):
        os_name, arch, _, suffixes = STAGER["PLATFORMS"][target]
        bundle = self.sources / target
        bundle.mkdir()
        packages = [f"fixture{suffix}" for suffix in suffixes]
        checksums = []
        for filename in packages:
            payload = filename.encode()
            (bundle / filename).write_bytes(payload)
            checksums.append(f"{hashlib.sha256(payload).hexdigest()}  {filename}\n")
        (bundle / "SHA256SUMS").write_text("".join(checksums), encoding="utf-8")
        (bundle / "BUILD_INFO.json").write_text(json.dumps({
            "product": "FlowState", "version": VERSION, "commit": COMMIT, "cloudMode": mode,
            "os": os_name, "arch": arch, "target": target, "packages": packages,
        }), encoding="utf-8")

    def stage(self):
        STAGER["stage_release"](self.sources, self.output, COMMIT, VERSION, "production")

    def test_linux_only_never_stages_a_production_release(self):
        self.create_bundle(LINUX)
        with self.assertRaisesRegex(ValueError, "Missing production targets"):
            self.stage()
        self.assertFalse(self.output.exists())

    def test_wrong_cloud_mode_fails_before_staging(self):
        for target in STAGER["PLATFORMS"]:
            self.create_bundle(target, "developer" if target == LINUX else "production")
        with self.assertRaisesRegex(ValueError, "Incorrect build identity"):
            self.stage()
        self.assertFalse(self.output.exists())

    def test_complete_production_matrix_preserves_packages_and_checksums(self):
        for target in STAGER["PLATFORMS"]:
            self.create_bundle(target)
        self.stage()
        metadata = json.loads((self.output / "BUILD_INFO.json").read_text())
        self.assertEqual(metadata["platforms"].keys(), STAGER["PLATFORMS"].keys())
        self.assertEqual(metadata["cloudMode"], "production")
        for line in (self.output / "SHA256SUMS").read_text().splitlines():
            digest, filename = line.split("  ", 1)
            self.assertEqual(hashlib.sha256((self.output / filename).read_bytes()).hexdigest(), digest)


if __name__ == "__main__":
    unittest.main()
