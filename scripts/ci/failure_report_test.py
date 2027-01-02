#!/usr/bin/env python3
"""Tests of junit_reports.py and failure_report.py: what counts as failed, and how it is said."""

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import failure_report
import junit_reports

PANIC = (
    "thread 'a::b' (7) panicked at crates\\x\\src\\lib.rs:12:5:\n"
    "assertion failed: left == right\nnote: run with `RUST_BACKTRACE=1`"
)


def case(name, inner=""):
    return f'<testcase name="{name}" time="0.5">{inner}</testcase>'


FAILED = f'<failure message="boom">{PANIC.replace("`", "")}</failure>'


class Reports(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def report(self, folder, suite, *cases):
        (self.root / folder).mkdir()
        text = f'<testsuites><testsuite name="{suite}">{"".join(cases)}</testsuite></testsuites>'
        (self.root / folder / "junit.xml").write_text(text)

    def verdicts(self):
        return junit_reports.verdicts(junit_reports.cases(self.root))

    def test_a_failure_carries_system_place_and_message(self):
        self.report("junit-windows-3-try1", "x::bin/x", case("a::b", FAILED), case("c"))
        [(verdict, failed)] = self.verdicts()
        self.assertEqual(verdict, "fail")
        self.assertEqual((failed.system, failed.slice, failed.attempt), ("windows", 3, 1))
        self.assertEqual((failed.path, failed.line), ("crates/x/src/lib.rs", 12))
        self.assertEqual(failed.message, "assertion failed: left == right")
        self.assertIn("-p x -E 'binary_id(x::bin/x) & test(=a::b)'", junit_reports.command(failed.suite, failed.name))

    def test_a_pass_on_a_later_attempt_is_flaky(self):
        self.report("junit-linux-1-try1", "x", case("t", FAILED))
        self.report("junit-linux-1-try2", "x", case("t"))
        self.assertEqual([v for v, _ in self.verdicts()], ["flaky"])

    def test_a_pass_on_a_retry_is_flaky(self):
        self.report("junit-linux-1-try1", "x", case("t", "<flakyFailure>once</flakyFailure>"))
        self.assertEqual([v for v, _ in self.verdicts()], ["flaky"])
        said = failure_report.summary(self.verdicts(), "https://h/o/r/actions/runs/9")
        self.assertIn("| `x t` | flaky: failed 1 time, then passed |", said)

    def test_a_failed_repeat_outweighs_a_flaky_pass_of_the_same_attempt(self):
        self.report("junit-linux-0-try1", "x@stress-4", case("t", FAILED))
        self.report("junit-linux-1-try1", "x", case("t", "<flakyFailure>once</flakyFailure>"))
        self.assertEqual([v for v, _ in self.verdicts()], ["fail"])

    def test_the_same_name_on_another_system_is_another_test(self):
        self.report("junit-linux-1-try1", "x", case("t"))
        self.report("junit-windows-1-try2", "x", case("t", FAILED))
        self.assertEqual([v for v, _ in self.verdicts()], ["fail"])

    def test_a_repeated_iteration_belongs_to_its_suite(self):
        self.report("junit-linux-0-try1", "x@stress-4", case("t", FAILED))
        [(_, failed)] = self.verdicts()
        self.assertEqual((failed.suite, failed.stressed), ("x", True))

    def test_a_slice_that_failed_without_a_failed_test_is_not_green(self):
        self.report("junit-linux-1-try1", "x", case("t"))
        self.report("junit-linux-2-try1", "x", case("u", FAILED))
        for folder in ("junit-linux-1-try1", "junit-linux-2-try1"):
            (self.root / folder / "slice-failed").touch()
        (self.root / "junit-linux-0-try1").mkdir()
        (self.root / "junit-linux-0-try1" / "slice-failed").touch()
        self.assertEqual(junit_reports.silent_failures(self.root), [("linux", 0), ("linux", 1)])
        said = failure_report.unexplained([("linux", 1)], self.verdicts(), ["failure"])
        self.assertIn("linux slice 1 failed although no test in it did", said[0])

    def test_what_the_host_guard_found_is_shown_for_its_slice(self):
        self.report("junit-linux-1-try1", "x", case("t"))
        marker = self.root / "junit-linux-1-try1" / "slice-failed"
        marker.write_text("host guard: the suite left 1 temporary entries\n  x t | lumen-a ~~~~\n")
        key = ("linux", 1)
        found = {key: junit_reports.findings(self.root, key)}
        [said] = failure_report.unexplained([key], [], ["failure"], found)
        self.assertIn("see the job summary", said)
        shown = "\n".join(failure_report.guard_details([key], found))
        self.assertIn("linux slice 1", shown)
        self.assertIn("x t | lumen-a", shown)
        self.assertEqual(shown.count("~~~~"), 2, "the findings cannot end the block")
        self.assertEqual(failure_report.guard_details([key], {key: ""}), [])

    def test_a_later_attempt_that_passed_clears_the_mark(self):
        self.report("junit-linux-1-try1", "x", case("t"))
        (self.root / "junit-linux-1-try1" / "slice-failed").touch()
        self.report("junit-linux-1-try2", "x", case("t"))
        self.assertEqual(junit_reports.silent_failures(self.root), [])

    def test_a_failed_job_without_any_report_is_said(self):
        [said] = failure_report.unexplained([], [], ["failure", "skipped"])
        self.assertIn("left no report", said)
        self.assertEqual(failure_report.unexplained([], [], ["success", "skipped"]), [])

    def test_both_reports_of_a_slice_count(self):
        self.report("junit-linux-1-try1", "x", case("t"))
        folder = self.root / "junit-linux-1-try1"
        (folder / "junit.xml").rename(folder / "junit-slow.xml")
        (folder / "junit.xml").write_text("<testsuites/>")
        self.assertEqual(len(junit_reports.cases(self.root)), 1)

    def test_a_name_cannot_act_as_markdown(self):
        name = "a::b`&#10;![x](https://h/i) &lt;b> | @"
        self.report("junit-linux-1-try1", "x::bin/y-z", case("m::t_1"), case(name, FAILED))
        passed, failed = junit_reports.cases(self.root)
        self.assertEqual((passed.suite, passed.name), ("x::bin/y-z", "m::t_1"))
        self.assertRegex(failed.name, r"^[\w:.@/$?-]+$")

    def fetched(self, code, said, *reports):
        """fetch() with a `gh` that leaves these reports, says this and ends with this code."""

        def gh(command, **_options):
            folder = Path(command[-1], "junit-linux-1-try1")
            folder.mkdir()
            for number, text in enumerate(reports):
                (folder / f"junit-{number}.xml").write_text(text)
            return mock.Mock(returncode=code, stderr=said)

        with mock.patch.object(junit_reports.subprocess, "run", gh):
            return junit_reports.fetch("o/r", 1)

    def test_a_run_without_a_report_has_no_cases(self):
        for said in (
            "no valid artifacts found to download",
            "no artifact matches any of the names or patterns provided",
        ):
            self.assertEqual(self.fetched(1, said), [])

    def test_what_cannot_be_read_is_not_an_empty_report(self):
        good = '<testsuites><testsuite name="x"><testcase name="t" time="1"/></testsuite></testsuites>'
        self.assertEqual(len(self.fetched(0, "", good)), 1)
        broken = [good[:40], good.replace('"1"', '"nan"'), good.replace('"1"', '"x"'), ""]
        for report in broken:
            with self.assertRaises(junit_reports.Unreadable):
                self.fetched(0, "", good, report)
        with self.assertRaises(junit_reports.Unreadable):
            self.fetched(1, "HTTP 403: API rate limit exceeded", good)

    def test_annotations_stay_within_what_github_shows(self):
        self.report("junit-linux-1-try1", "x", *(case(f"t{n:02}", FAILED) for n in range(14)))
        lines = list(failure_report.annotations(self.verdicts()))
        self.assertEqual(len(lines), 10)
        self.assertTrue(lines[0].startswith("::error file=crates/x/src/lib.rs,line=12,title=linux fail%3A t00::"))
        self.assertIn("5 more failed tests", lines[-1])

    def test_the_summary_names_the_command_and_the_artifacts(self):
        self.report("junit-linux-1-try1", "x", case("t", FAILED))
        text = failure_report.summary(self.verdicts(), "https://h/o/r/actions/runs/9")
        self.assertIn("cargo nextest run -p x -E 'binary_id(x) & test(=t)' --stress-count 20", text)
        self.assertIn("(https://h/o/r/actions/runs/9#artifacts)", text)
        self.assertIn("gh run download 9 -n tests-SYSTEM", text)


if __name__ == "__main__":
    unittest.main()
