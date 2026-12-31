#!/usr/bin/env python3
"""Tests of the Actions caches: what cache_sweep.sh deletes, and the system packages action."""

import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
ACTION = ROOT / ".github/actions/system-packages/action.yml"

GH = """#!/usr/bin/env bash
case "$*" in
  *DELETE*) ;;
  *pulls*) echo 7 ;;
  *branches*) echo main ;;
  *actions/caches*) cat "$CACHES" ;;
  *) echo main ;;
esac
"""
# Cached packages do not install; everything else works and does nothing.
SUDO = """#!/usr/bin/env bash
case "$*" in *--no-download*) exit 1 ;; esac
"""


class Stubbed(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.env = {
            "PATH": f"{self.home}:{os.environ['PATH']}",
            "HOME": str(self.home),
            "USER": "someone",
            "GITHUB_REPOSITORY": "o/r",
            "GITHUB_OUTPUT": str(self.home / "output"),
        }

    def stub(self, name, text):
        (self.home / name).write_text(text)
        (self.home / name).chmod(0o755)

    def bash(self, *args, **env):
        done = subprocess.run(
            ["bash", *args], env=self.env | env, check=True, capture_output=True, text=True
        )
        return done.stdout


class Sweep(Stubbed):
    def deleted(self, *entries):
        """The keys that go, of (ref, key) from the newest to the oldest."""
        self.stub("gh", GH)
        rows = [f"{n}\t{ref}\t{key}\t1048576\n" for n, (ref, key) in enumerate(entries)]
        (self.home / "caches").write_text("".join(rows))
        said = self.bash(str(ROOT / "scripts/ci/cache_sweep.sh"), CACHES=str(self.home / "caches"))
        return re.findall(r"^delete (\S+)", said, re.M)

    def test_package_lists_and_image_versions_stay_side_by_side(self):
        main = "refs/heads/main"
        keys = [
            f"apt2-ubuntu26-x86_64-{image}-{packages}"
            for image in ("20261220411", "20261214361")
            for packages in ("d3132672fb8090fa", "d926e8e1392fa6e0")
        ]
        self.assertEqual(self.deleted(*((main, key) for key in keys)), [])

    def test_the_newest_build_cache_of_a_job_replaces_the_others(self):
        main = "refs/heads/main"
        old, new = (f"v0-rust-linux-nextest-Linux-x64-{h}-5894eb35" for h in ("8d6b66fe", "0a1b2c3d"))
        other = "v0-rust-linux-clippy-Linux-x64-8d6b66fe-5894eb35"
        self.assertEqual(self.deleted((main, new), (main, other), (main, old)), [old])

    def test_what_nobody_can_restore_goes(self):
        entries = [("refs/pull/7/merge", "a"), ("refs/pull/8/merge", "b"), ("refs/heads/gone", "c")]
        self.assertEqual(self.deleted(*entries), ["b", "c"])


class Packages(Stubbed):
    def script(self, step):
        """The `run` block of a step of the action."""
        text = ACTION.read_text(encoding="utf-8").split(f"- id: {step}\n")[1]
        block = re.search(r"\n      run: \|\n((?:        .*\n|\n)+)", text)[1]
        return re.sub(r"^        ", "", block, flags=re.M)

    def test_a_cached_entry_that_does_not_install_says_how_to_replace_it(self):
        self.stub("sudo", SUDO)
        said = self.bash("-ec", self.script("install"), CACHED="true", KEY="apt2-k", PACKAGES="p")
        self.assertIn("gh cache delete apt2-k --repo o/r", said)
        self.assertIn("downloaded=true", (self.home / "output").read_text())

    def test_the_scan_with_a_writing_token_takes_no_cache(self):
        action = ACTION.read_text(encoding="utf-8")
        for use in ("restore", "save"):
            step = action.split(f"actions/cache/{use}@")[0].rsplit("\n    - ", 1)[1]
            self.assertIn("inputs.cache == 'true'", step, use)
        codeql = (ROOT / ".github/workflows/codeql.yml").read_text(encoding="utf-8")
        self.assertRegex(codeql, r'actions/system-packages\n +with:\n +cache: "false"\n')


if __name__ == "__main__":
    unittest.main()
