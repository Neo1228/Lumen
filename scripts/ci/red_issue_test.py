#!/usr/bin/env python3
"""Tests of red_issue.py: when an issue opens and closes, and what it says about the pull request."""

import unittest

import red_issue

MERGED = "2026-01-02T10:00:00Z"
EARLY = "2026-01-02T09:00:00Z"
LATE = "2026-01-02T10:07:00Z"


def run(conclusion, number=5, event="push"):
    return {"conclusion": conclusion, "run_number": number, "event": event}


def check(conclusion, at=EARLY):
    return {"conclusion": conclusion, "completed_at": at}


class Action(unittest.TestCase):
    def test_a_red_run_opens_then_comments(self):
        self.assertEqual(red_issue.action(run("failure"), None, 0), "open")
        self.assertEqual(red_issue.action(run("timed_out"), {"number": 1}, 4), "comment")

    def test_only_a_newer_green_run_closes(self):
        issue = {"number": 1}
        self.assertEqual(red_issue.action(run("success", 6), issue, 5), "close")
        self.assertIsNone(red_issue.action(run("success", 4), issue, 5))
        self.assertIsNone(red_issue.action(run("success"), None, 0))

    def test_a_cancelled_run_and_a_pull_request_say_nothing(self):
        self.assertIsNone(red_issue.action(run("cancelled"), {"number": 1}, 5))
        self.assertIsNone(red_issue.action(run("failure", event="pull_request"), None, 0))

    def test_only_an_issue_of_the_workflow_counts(self):
        text = red_issue.marker("ci/push", 7)
        forged = {"number": 1, "user": {"login": "someone"}, "body": text}
        own = {"number": 2, "user": {"login": red_issue.BOT}, "body": text + "\nred"}
        self.assertEqual(red_issue.open_issue([forged, own], "ci/push"), (own, 7))
        self.assertEqual(red_issue.open_issue([forged, own], "extended/schedule"), (None, 0))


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
