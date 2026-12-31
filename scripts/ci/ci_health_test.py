#!/usr/bin/env python3
"""Tests of ci_health.py: what one run adds to the history, and what the history shows."""

import contextlib
import datetime
import io
import subprocess
import unittest
from unittest import mock

import ci_health
import junit_reports

NOW = datetime.datetime(2026, 3, 1, tzinfo=datetime.timezone.utc)


def line(month="2026-02", event="push", wall=600, bad=()):
    return {
        "id": 1,
        "attempt": 1,
        "workflow": "ci",
        "event": event,
        "created": f"{month}-10T00:00:00Z",
        "conclusion": "success",
        "wall": wall,
        "compile": {"linux": 300},
        "test": {},
        "bad": [list(one) for one in bad],
    }


class Entry(unittest.TestCase):
    def test_times_of_a_run(self):
        run = {
            "id": 7,
            "run_attempt": 1,
            "name": "ci",
            "event": "push",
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
        entry = ci_health.entry(run, [job], [case, again])
        self.assertEqual(entry["wall"], 720)
        self.assertEqual(entry["compile"], {"windows": 300})
        # Repetitions of the stress slice are not test time of the suite.
        self.assertEqual(entry["test"], {"windows": 90})


class History(unittest.TestCase):
    def test_months_and_kinds_are_apart(self):
        rows = ci_health.monthly(
            [line(wall=600), line(wall=1200), line(event="schedule", wall=300)]
        )
        self.assertEqual([(r["kind"], r["runs"], r["wall"]) for r in rows],
                         [("main: ci", 2, 900), ("nightly", 1, 300)])  # fmt: skip

    def test_a_much_slower_month_is_named(self):
        self.assertEqual(ci_health.slower([line("2026-01"), line(wall=700)]), [])
        [warning] = ci_health.slower([line("2026-01"), line(wall=900)])
        self.assertIn("15 min in 2026-02, 10 min in 2026-01", warning)

    def test_a_suspect_passed_when_repeated(self):
        history = [
            line(bad=[("fail", "linux", "x", "broken"), ("fail", "linux", "x", "again")]),
            line(bad=[("flaky", "linux", "x", "again")]),
            line("2025-11", bad=[("flaky", "linux", "x", "old")]),
        ]
        [((_, name), found)] = ci_health.suspects(history, NOW)
        self.assertEqual((name, found["runs"], found["repeated"]), ("again", 2, 1))

    def test_the_report_has_both_tables(self):
        text = ci_health.report([line(bad=[("flaky", "linux", "x", "again")])], NOW)
        self.assertIn("| 2026-02 | main: ci | 1 | 0 | 10 | 300 / - / - |", text)
        self.assertIn("| `x again` | linux | 1 | 1 | 2026-02-10 |", text)


class Reading(unittest.TestCase):
    def test_only_runs_of_main_are_asked_for(self):
        asked = []

        def gh(path):
            asked.append(path)
            return {"workflow_runs": [{"conclusion": "success"}, {"conclusion": "cancelled"}]}

        with mock.patch.object(ci_health, "gh", gh):
            found = list(ci_health.finished("o/r", "main", "2026-02-01"))
        self.assertEqual(len(found), 3)
        self.assertEqual(len(asked), 3)
        for path in asked:
            self.assertRegex(path, r"&branch=main&event=(push|schedule)&")

    def test_a_run_that_cannot_be_read_is_left_out_and_stops_nothing(self):
        def read_run(_repo, run):
            if run["id"] == 1:
                raise junit_reports.Unreadable("rate limit")
            if run["id"] == 2:
                raise subprocess.CalledProcessError(1, "gh")
            return run

        said = io.StringIO()
        with mock.patch.object(ci_health, "read_run", read_run), contextlib.redirect_stdout(said):
            read = list(ci_health.read_runs("o/r", [{"id": n} for n in (1, 2, 3)]))
        self.assertEqual(read, [{"id": 3}])
        self.assertEqual(said.getvalue().count("::warning::"), 2)


if __name__ == "__main__":
    unittest.main()
