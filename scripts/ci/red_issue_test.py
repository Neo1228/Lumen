#!/usr/bin/env python3
"""Tests of red_issue.py: when an issue opens and closes, and what it says about the pull request."""

import contextlib
import io
import unittest
from pathlib import Path
from unittest import mock

import junit_reports
import red_issue

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github/workflows"
MERGED = "2026-01-02T10:00:00Z"
EARLY = "2026-01-02T09:00:00Z"
LATE = "2026-01-02T10:07:00Z"


def run(conclusion, number=5, event="push"):
    return {"id": number, "conclusion": conclusion, "run_number": number, "event": event}


def job(name, conclusion="success"):
    return {"name": name, "conclusion": conclusion}


TESTED = [job("fmt"), job("linux / build"), job("linux / run (1/2)"), job("linux / run (2/2)")]


def check(conclusion, at=EARLY):
    return {"conclusion": conclusion, "completed_at": at}


class State(unittest.TestCase):
    def test_green_needs_tests_that_ran_and_passed(self):
        self.assertEqual(red_issue.state(run("success"), TESTED), "green")
        # Documentation only: the callers of tests.yml are skipped and have no slices.
        self.assertIsNone(red_issue.state(run("success"), [job("fmt"), job("linux", "skipped")]))
        skipped = [*TESTED, job("macos / run (1/4)", "skipped")]
        self.assertIsNone(red_issue.state(run("success"), skipped))

    def test_a_cancelled_run_is_red_at_night_only(self):
        for conclusion in ("cancelled", "timed_out"):
            jobs = [*TESTED, job("nightly-windows / run (1/8)", conclusion)]
            for whole in (conclusion, "failure"):
                self.assertEqual(red_issue.state(run(whole, event="schedule"), jobs), "red")
        self.assertIsNone(red_issue.state(run("cancelled"), [job("fmt", "cancelled")]))

    def test_the_newest_run_that_tells_is_judged(self):
        docs = [job("linux", "skipped")]
        jobs = {4: TESTED, 5: TESTED, 6: docs}

        def judged(*runs):
            found, _, state = red_issue.newest(runs, lambda one: jobs[one["id"]])
            return found and found["run_number"], state

        # The old red run finished last; a newer one is green.
        self.assertEqual(judged(run("failure", 4), run("success", 5)), (5, "green"))
        # The newest changed only documents: main is still red.
        self.assertEqual(judged(run("success", 6), run("failure", 5)), (5, "red"))
        self.assertEqual(judged(run("success", 6)), (None, None))

    def test_the_slices_are_named_as_the_workflow_names_them(self):
        text = (WORKFLOWS / "tests.yml").read_text(encoding="utf-8")
        self.assertIn("\n    name: run (${{ matrix.slice }}/", text)

    def test_a_skipped_run_of_a_fork_takes_no_place_in_the_group(self):
        # The condition of a job is judged before its group, but after that of the workflow.
        text = (WORKFLOWS / "red-main.yml").read_text(encoding="utf-8")
        self.assertIn("\n    concurrency:\n      group: red-main\n", text)
        self.assertNotIn("\nconcurrency:", text)


class Action(unittest.TestCase):
    def test_a_red_run_opens_then_comments_once(self):
        self.assertEqual(red_issue.action("red", 5, None, 0), "open")
        self.assertEqual(red_issue.action("red", 5, {"number": 1}, 4), "comment")
        self.assertIsNone(red_issue.action("red", 5, {"number": 1}, 5))

    def test_only_a_newer_green_run_closes(self):
        issue = {"number": 1}
        self.assertEqual(red_issue.action("green", 6, issue, 5), "close")
        # The same run, repeated.
        self.assertEqual(red_issue.action("green", 5, issue, 5), "close")
        self.assertIsNone(red_issue.action("green", 4, issue, 5))
        self.assertIsNone(red_issue.action("green", 5, None, 0))

    def test_only_an_issue_of_the_workflow_counts(self):
        text = red_issue.marker("ci/push", 7)
        forged = {"number": 1, "user": {"login": "someone"}, "body": text}
        own = {"number": 2, "user": {"login": red_issue.BOT}, "body": text + "\nred"}
        self.assertEqual(red_issue.open_issue([forged, own], "ci/push"), (own, 7))
        self.assertEqual(red_issue.open_issue([forged, own], "extended/schedule"), (None, 0))


class Body(unittest.TestCase):
    RUN = run("failure") | {"head_sha": "a" * 40, "name": "ci", "html_url": "https://h/1"}

    def body(self, subject, verdicts=()):
        commit = {"commit": {"message": subject + "\n\nmore"}, "parents": [1]}
        return red_issue.body(self.RUN, commit, "said", ["linux"], verdicts)

    def test_a_commit_subject_forges_no_marker_and_mentions_nobody(self):
        forged = red_issue.marker("extended/push", 0)
        text = self.body(f"Fix `x` for @someone {forged}")
        self.assertIn(f"> `Fix x for @someone {forged}`\n", text)
        issue = {"user": {"login": red_issue.BOT}, "body": red_issue.marker("ci/push", 5) + "\n" + text}
        self.assertEqual(red_issue.open_issue([issue], "extended/push"), (None, 0))
        self.assertEqual(red_issue.open_issue([issue], "ci/push"), (issue, 5))

    def test_reports_that_cannot_be_read_are_said(self):
        self.assertIn("could not be read", self.body("x", None))
        self.assertNotIn("could not be read", self.body("x", []))


class Settle(unittest.TestCase):
    """One pass over stand-ins for the GitHub API."""

    def settle(self, issues, runs, fetch):
        sent = []

        def gh(path, *_args, payload=None):
            if payload is not None:
                sent.append((path.removeprefix("repos/o/r/"), payload))
            elif "/workflows/" in path:
                self.assertIn("branch=main&event=push&", path)
                return {"workflow_runs": runs}
            elif "/jobs?" in path:
                return {"jobs": [*TESTED]}
            elif path.endswith("/pulls"):
                return []
            return {"commit": {"message": "x"}, "parents": [1]}

        with (
            mock.patch.object(red_issue, "gh", gh),
            mock.patch.object(junit_reports, "fetch", **fetch),
            contextlib.redirect_stdout(io.StringIO()),
        ):
            red_issue.settle("o/r", "ci.yml", "push", issues, False)
        return sent

    def test_an_unreadable_report_still_opens_the_issue(self):
        broken = {"side_effect": junit_reports.Unreadable("cut off")}
        [(path, opened)] = self.settle([], [Body.RUN], broken)
        self.assertEqual((path, opened["title"]), ("issues", "main is red: ci"))
        self.assertTrue(opened["body"].startswith(red_issue.marker("ci/push", 5)))
        self.assertIn("could not be read", opened["body"])

    def test_a_green_run_closes_the_issue(self):
        text = red_issue.marker("ci/push", 4) + "\nred"
        issue = {"number": 9, "user": {"login": red_issue.BOT}, "body": text}
        green = Body.RUN | {"conclusion": "success"}
        comment, change = self.settle([issue], [green], {"return_value": []})
        self.assertEqual(comment[0], "issues/9/comments")
        self.assertEqual(change[1]["state"], "closed")
        self.assertTrue(change[1]["body"].startswith(red_issue.marker("ci/push", 5)))


class Verdict(unittest.TestCase):
    pull = {"number": 60, "merged_at": MERGED}

    def said(self, same, **checks):
        return red_issue.verdict(self.pull, same, checks)

    def test_green_on_the_same_files_points_at_a_flake(self):
        said = self.said(True, nextest=check("success"), windows=check("success"))
        self.assertIn("same files and was green", said)
        self.assertIn("flaky", said)

    def test_a_check_that_ended_after_the_merge_is_named(self):
        said = self.said(True, nextest=check("success"), windows=check("failure", LATE))
        self.assertIn("`windows` was still running at the merge (failure)", said)
        self.assertNotIn("flaky", said)

    def test_a_missing_check_is_not_green(self):
        self.assertIn("`windows` did not run", self.said(True, nextest=check("success")))

    def test_other_files_mean_main_had_moved(self):
        said = self.said(False, nextest=check("success"), windows=check("success"))
        self.assertIn("main had moved", said)

    def test_no_pull_request(self):
        self.assertIn("No merged pull request", red_issue.verdict(None, False, {}))


if __name__ == "__main__":
    unittest.main()
