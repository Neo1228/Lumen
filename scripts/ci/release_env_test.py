#!/usr/bin/env python3
"""The release workflow compiles the update key into what it ships, and into nothing it tests.

`option_env!` reads LUMEN_UPDATE_PUBKEY at compile time: a test build that sees it requires a signed
release, and the updater tests serve unsigned ones.
"""

import re
import unittest
from pathlib import Path

WORKFLOW = Path(__file__).resolve().parents[2] / ".github" / "workflows" / "release.yml"
KEY = re.compile(r"^\s*LUMEN_UPDATE_PUBKEY:")


def blocks(lines, indent):
    """Split at the keys written at `indent`: {key: the lines under it}."""
    found, name = {}, None
    for line in lines:
        head = re.match(rf"^ {{{indent}}}([\w-]+):", line)
        if head:
            name = head.group(1)
            found[name] = []
        if name is not None:
            found[name].append(line)
    return found


def steps(job):
    found = []
    for line in job:
        if line.startswith("      - "):
            found.append([])
        if found:
            found[-1].append(line)
    return found


class ReleaseKey(unittest.TestCase):
    def setUp(self):
        top = blocks(WORKFLOW.read_text(encoding="utf-8").splitlines(), 0)
        self.top = top
        self.jobs = blocks(top["jobs"][1:], 2)

    def test_the_build_embeds_the_key(self):
        self.assertTrue(any(KEY.match(line) for line in self.jobs["build"]))

    def test_no_compile_of_the_preflight_sees_the_key(self):
        self.assertFalse(any(KEY.match(line) for line in self.top.get("env", [])))
        preflight = self.jobs["preflight"]
        job_env = blocks(preflight[1:], 4).get("env", [])
        self.assertFalse(any(KEY.match(line) for line in job_env))
        for step in steps(preflight):
            if any("cargo " in line for line in step):
                self.assertFalse(any(KEY.match(line) for line in step), step[0])


if __name__ == "__main__":
    unittest.main()
