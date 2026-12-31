#!/usr/bin/env python3
"""Tests of test_plan.py: what may be left out of a run, and what may not."""

import argparse
import contextlib
import io
import json
import tempfile
import unittest
from pathlib import Path

import test_plan


class Record(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.ledger = self.root / "ledger.txt"
        self.plan(2)

    def plan(self, tests, attempt=1):
        document = {"tests": tests, "attempt": attempt, "hashes": {"one": "h1", "two": "h2"}}
        (self.root / "plan.json").write_text(json.dumps(document))

    def report(self, slice_, attempt, *tests):
        cases = "".join(
            f'<testsuite name="{suite}"><testcase name="{name}">{inside}</testcase></testsuite>'
            for suite, name, inside in tests
        )
        folder = self.root / f"junit-linux-{slice_}-try{attempt}"
        folder.mkdir(exist_ok=True)
        (folder / "junit.xml").write_text(f"<testsuites>{cases}</testsuites>")

    def recorded(self, proven=False):
        args = argparse.Namespace(
            plan=self.root / "plan.json", reports=self.root, ledger=self.ledger, proven=proven
        )
        with contextlib.redirect_stdout(io.StringIO()):
            test_plan.record(args)
        return self.ledger.read_text().split()

    def test_a_crate_is_kept_when_all_its_tests_passed(self):
        self.report(1, 1, ("one", "a", ""))
        self.report(2, 1, ("two::files", "b", "<failure/>"))
        self.assertEqual(self.recorded(), ["h1"])

    def test_a_missing_report_keeps_nothing(self):
        self.report(1, 1, ("one", "a", ""))
        self.assertEqual(self.recorded(), [])

    def test_a_failure_takes_an_older_pass_back(self):
        self.ledger.write_text("other\nh1\n")
        self.report(1, 1, ("one", "a", "<failure/>"), ("two", "b", ""))
        self.assertEqual(self.recorded(), ["other", "h2"])

    def test_a_failure_counts_although_other_reports_are_missing(self):
        self.ledger.write_text("h1\n")
        self.report(1, 1, ("one", "a", "<failure/>"))
        self.assertEqual(self.recorded(), [])

    def test_a_pass_on_another_attempt_or_retry_is_not_kept(self):
        self.report(1, 1, ("one", "a", "<failure/>"), ("two", "b", "<flakyFailure/>"))
        self.report(1, 2, ("one", "a", ""))
        self.assertEqual(self.recorded(), [])

    def test_a_proven_tree_is_kept_without_reports(self):
        self.assertEqual(self.recorded(proven=True), ["h1", "h2"])

    def test_attempts_before_the_plan_do_not_count(self):
        self.plan(2, attempt=2)
        self.report(1, 1, ("one", "a", "<failure/>"), ("gone", "c", ""))
        self.report(1, 2, ("one", "a", ""), ("two", "b", ""))
        self.assertEqual(self.recorded(), ["h1", "h2"])


class Inputs(unittest.TestCase):
    def hashes(self, files, context="linux ci all()"):
        folders = {"base": "crates/base/", "top": "crates/top/", "lumen-i18n": "crates/i18n/"}
        needs = {"base": set(), "top": {"base"}, "lumen-i18n": set()}
        real, test_plan.tracked = test_plan.tracked, lambda: sorted(files.items())
        try:
            found = test_plan.inputs(folders, needs)
        finally:
            test_plan.tracked = real
        return {name: test_plan.digest(context, name, value) for name, value in found.items()}

    def changed(self, path):
        files = {
            "crates/base/a.rs": "1", "crates/top/b.rs": "1", "crates/i18n/c.rs": "1",
            "Cargo.lock": "1", "assets/x.svg": "1", "docs/schemas/s.json": "1",
            "docs/guide/g.md": "1", "README.md": "1",
        }
        before = self.hashes(files)
        after = self.hashes({**files, path: "2"})
        return {name for name in before if before[name] != after[name]}

    def test_a_change_reaches_the_crates_that_depend_on_it(self):
        self.assertEqual(self.changed("crates/base/a.rs"), {"base", "top", "lumen-i18n"})
        self.assertEqual(self.changed("crates/top/b.rs"), {"top", "lumen-i18n"})

    def test_shared_files_reach_every_crate_and_prose_none(self):
        everything = {"base", "top", "lumen-i18n"}
        for path in ("Cargo.lock", "assets/x.svg", "docs/schemas/s.json", "new/file"):
            self.assertEqual(self.changed(path), everything, path)
        for path in ("docs/guide/g.md", "README.md"):
            self.assertEqual(self.changed(path), set(), path)

    def test_another_filter_or_system_is_another_run(self):
        files = {"crates/base/a.rs": "1"}
        self.assertNotEqual(self.hashes(files), self.hashes(files, "linux ci test(x)"))


if __name__ == "__main__":
    unittest.main()
