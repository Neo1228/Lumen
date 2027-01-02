#!/usr/bin/env python3
"""Tests of changed-paths.sh: which changes run the Rust jobs."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("changed-paths.sh")


class Code(unittest.TestCase):
    def code(self, *paths):
        """What the script writes for a push that adds these files."""
        with tempfile.TemporaryDirectory() as folder:
            env = {
                "PATH": os.environ["PATH"],
                "HOME": folder,
                "GIT_CONFIG_NOSYSTEM": "1",
                "GITHUB_OUTPUT": f"{folder}/output",
                "EVENT_NAME": "push",
                "BASE_SHA": "HEAD^",
                "HEAD_SHA": "HEAD",
            }
            for who in ("AUTHOR", "COMMITTER"):
                env |= {f"GIT_{who}_NAME": "t", f"GIT_{who}_EMAIL": "t@t.test"}
            root = Path(folder, "repo")
            root.mkdir()

            def call(*args):
                subprocess.run(args, cwd=root, env=env, check=True, capture_output=True)

            call("git", "init", "-q")
            call("git", "commit", "-q", "--allow-empty", "-m", "one")
            for path in paths:
                (root / path).parent.mkdir(parents=True, exist_ok=True)
                (root / path).touch()
            call("git", "add", "-A")
            call("git", "commit", "-q", "-m", "two")
            call("bash", str(SCRIPT))
            return Path(env["GITHUB_OUTPUT"]).read_text(encoding="utf-8").strip()

    def test_prose_is_not_code(self):
        self.assertEqual(self.code("docs/guide/g.md", "crates/x/README.md"), "code=false")

    def test_what_a_test_or_the_app_reads_is_code(self):
        for path in (
            "docs/schemas/plugins/s.json",
            "crates/x/assets/plugins/p/review.md",
            "crates/x/src/lib.rs",
            ".github/workflows/ci.yml",
        ):
            self.assertEqual(self.code("README.md", path), "code=true", path)


class Threads(unittest.TestCase):
    """nextest gives each test a process of its own; one job runs them as threads of one."""

    def test_the_required_check_waits_for_a_plain_cargo_test(self):
        flow = SCRIPT.parents[2] / ".github/workflows/ci.yml"
        text = flow.read_text(encoding="utf-8")
        self.assertIn("cargo test --locked --no-fail-fast -p lumen-bots -p lumen-common", text)
        self.assertIn("needs: [changes, linux, linux-smoke, linux-threads]", text)
        self.assertIn('for result in "$TESTS" "$SMOKE" "$THREADS"; do', text)


if __name__ == "__main__":
    unittest.main()
