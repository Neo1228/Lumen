#!/usr/bin/env python3
"""Tests of local_disk.py: what may be removed, and what another run still needs."""

import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

import local_disk


class Candidates(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.main = Path(folder.name)
        self.other = self.folder(".local/targets/other/debug/incremental").parents[1]
        self.own = self.folder("target/debug/incremental").parents[1]
        self.old = self.folder(".local/tmp/old")
        self.new = self.folder(".local/tmp/new")
        self.age(self.old)
        self.now = time.time()

    def folder(self, path):
        (self.main / path).mkdir(parents=True)
        return self.main / path

    def age(self, top):
        then = time.time() - 3 * local_disk.IDLE
        for path in [top, *top.rglob("*")]:
            os.utime(path, (then, then))

    def offered(self, running="", everything=True):
        with mock.patch.object(local_disk, "locked", return_value=False):
            found = local_disk.candidates(self.main, self.main, everything, running, self.now)
            return {str(p.relative_to(self.main)): kept for p, kept in found}

    def test_another_checkouts_folder_waits_a_day(self):
        offered = self.offered()
        self.assertIsNone(offered["target"])
        self.assertIn("within a day", offered[".local/targets/other"])
        self.age(self.other)
        self.assertIsNone(self.offered()[".local/targets/other"])

    def test_a_folder_in_use_stays(self):
        self.age(self.other)
        running = f"rustc --out-dir {self.other}/debug/deps\nsh {self.old}/run.sh"
        offered = self.offered(running)
        self.assertEqual(offered[".local/targets/other"], "a process uses it")
        self.assertEqual(offered[".local/tmp/old"], "a process uses it")

    def test_a_locked_folder_stays(self):
        with mock.patch.object(local_disk, "locked", return_value=True):
            kept = local_disk.kept_because(self.own, True, "", self.now)
        self.assertEqual(kept, "a build holds its lock")

    def test_a_question_without_an_answer_stops_the_clean_up(self):
        (self.own / "debug/.cargo-lock").touch()

        def says(code, out="", err=""):
            done = mock.Mock(returncode=code, stdout=out, stderr=err)
            return mock.patch.object(local_disk.subprocess, "run", return_value=done)

        with mock.patch.object(local_disk.shutil, "which", return_value="lsof"):
            for code, out, held in ((1, "", False), (0, "42\n", True), (1, "42\n", True)):
                with says(code, out):
                    self.assertEqual(local_disk.locked(self.own), held)
            for code, err in ((1, "lsof: status error"), (-9, "")):
                with says(code, err=err), self.assertRaises(SystemExit):
                    local_disk.locked(self.own)
        with says(1), self.assertRaises(SystemExit):
            local_disk.commands()

    def test_without_all_only_incremental_caches_and_old_scratch(self):
        offered = self.offered(everything=False)
        self.assertIn("target/debug/incremental", offered)
        self.assertNotIn("target", offered)
        self.assertIn(".local/tmp/old", offered)
        self.assertNotIn(".local/tmp/new", offered)


if __name__ == "__main__":
    unittest.main()
