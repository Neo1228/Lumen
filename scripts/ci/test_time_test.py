#!/usr/bin/env python3
"""Tests of test_time.py: which runs it fails."""

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import test_time


class Main(unittest.TestCase):
    def run_with(self, *reports):
        """What main() exits with, for (folder, suite, seconds) reports; None is a pass."""
        with tempfile.TemporaryDirectory() as root, contextlib.redirect_stdout(io.StringIO()):
            for folder, suite, seconds in reports:
                case = "" if seconds is None else f'<testcase name="t" time="{seconds}"/>'
                (Path(root) / folder).mkdir()
                (Path(root) / folder / "junit.xml").write_text(
                    f'<testsuites><testsuite name="{suite}">{case}</testsuite></testsuites>'
                )
            with mock.patch.object(sys, "argv", ["test_time.py", root, "--limit", "10"]):
                with mock.patch.dict("os.environ", {"GITHUB_STEP_SUMMARY": ""}):
                    try:
                        test_time.main()
                    except SystemExit as end:
                        return end.code
        return None

    def test_one_slice_may_be_empty_but_not_all(self):
        self.assertIsNone(
            self.run_with(("junit-linux-1-try1", "x", 1), ("junit-linux-2-try1", "x", None))
        )
        self.assertEqual(self.run_with(("junit-linux-1-try1", "x", None)), 1)
        self.assertEqual(self.run_with(), 1)

    def test_repeating_the_changed_tests_is_not_running_the_suite(self):
        self.assertEqual(self.run_with(("junit-linux-0-try1", "x@stress-0", 1)), 1)

    def test_a_test_over_the_limit_fails(self):
        self.assertEqual(self.run_with(("junit-linux-1-try1", "x", 11)), 1)


if __name__ == "__main__":
    unittest.main()
