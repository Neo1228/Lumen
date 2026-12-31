#!/usr/bin/env python3
"""Tests of ci_health.py: what one run adds to the history, and what the history shows."""

import datetime
import unittest

import ci_health
import junit_reports

NOW = datetime.datetime(2026, 3, 1, tzinfo=datetime.timezone.utc)


def line(month="2026-02", event="push", branch="main", wall=600, bad=(), crates=None):
    return {
        "id": 1,
        "attempt": 1,
        "workflow": "ci",
        "event": event,
        "branch": branch,
        "created": f"{month}-10T00:00:00Z",
        "conclusion": "success",
        "wall": wall,
        "compile": {"linux": 300},
        "test": {},
        "crates": crates,
        "bad": [list(one) for one in bad],
    }


class Entry(unittest.TestCase):
    def test_times_of_a_run(self):
        run = {
            "id": 7,
            "run_attempt": 1,
            "name": "ci",
            "event": "push",
            "head_branch": "main",
            "created_at": "2026-02-10T00:00:00Z",
            "run_started_at": "2026-02-10T00:00:00Z",
            "conclusion": "success",
        }
        step = {
            "name": "Compile the tests",
            "conclusion": "success",
            "started_at": "2026-02-10T00:01:00Z",
            "completed_at": "2026-02-10T00:06:00Z",
        }
        job = {
            "name": "windows-tests / build",
            "conclusion": "success",
            "completed_at": "2026-02-10T00:12:00Z",
            "steps": [step],
        }
        case = junit_reports.Case("windows", 1, 1, "x", "t", 90.0, "pass", False)
        again = junit_reports.Case("windows", 0, 1, "x", "t", 50.0, "pass", True)
        entry = ci_health.entry(run, [job], [case, again], None)
        self.assertEqual(entry["wall"], 720)
        self.assertEqual(entry["compile"], {"windows": 300})
        # Repetitions of the stress slice are not test time of the suite.
        self.assertEqual(entry["test"], {"windows": 90})


class History(unittest.TestCase):
    def test_months_and_kinds_are_apart(self):
        rows = ci_health.monthly(
            [line(wall=600), line(wall=1200), line(event="pull_request", crates=[3, 30])]
        )
        self.assertEqual([(r["kind"], r["runs"], r["wall"]) for r in rows],
                         [("main: ci", 2, 900), ("pull request", 1, 600)])  # fmt: skip
        self.assertEqual(rows[1]["crates"], 0.1)

    def test_a_much_slower_month_is_named(self):
        self.assertEqual(ci_health.slower([line("2026-01"), line(wall=700)]), [])
        [warning] = ci_health.slower([line("2026-01"), line(wall=900)])
        self.assertIn("15 min in 2026-02, 10 min in 2026-01", warning)

    def test_a_suspect_passed_when_repeated_or_failed_on_two_branches(self):
        failed = ("fail", "linux", "x", "one_branch")
        history = [
            line(event="pull_request", branch="a", bad=[failed, ("fail", "linux", "x", "two")]),
            line(event="pull_request", branch="b", bad=[("fail", "windows", "x", "two")]),
            line(bad=[("flaky", "linux", "x", "again")]),
            line("2025-11", bad=[("flaky", "linux", "x", "old")]),
        ]
        self.assertEqual(
            [name for (_, name), _ in ci_health.suspects(history, NOW)], ["two", "again"]
        )

    def test_the_report_has_both_tables(self):
        text = ci_health.report([line(bad=[("flaky", "linux", "x", "again")])], NOW)
        self.assertIn("| 2026-02 | main: ci | 1 | 0 | 10 | 300 / - / - |", text)
        self.assertIn("| `x again` | linux | 1 | 1 | 1 | 2026-02-10 |", text)


if __name__ == "__main__":
    unittest.main()
