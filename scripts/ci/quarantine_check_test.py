#!/usr/bin/env python3
"""Tests of quarantine_check.py: a retried test needs an owner and an end date."""

import datetime
import unittest

import quarantine_check

TODAY = datetime.date(2026, 1, 1)


def config(*above, retries="retries = 2"):
    note = "\n".join(above)
    return f"""\
[profile.default]
retries = 0

{note}
[[profile.default.overrides]]
filter = 'test(x)'
{retries}

[profile.flaky-hunt]
retries = 3
"""


def problems(text):
    return quarantine_check.problems(text, TODAY)


class Quarantine(unittest.TestCase):
    def test_an_owned_entry_with_a_near_end_passes(self):
        text = config("# quarantine-owner: kim", "# quarantine-until: 2026-01-20")
        self.assertEqual(problems(text), [])

    def test_owner_and_date_are_required(self):
        self.assertEqual(len(problems(config())), 2)

    def test_the_date_must_not_be_past_or_far(self):
        owner = "# quarantine-owner: kim"
        self.assertIn("ended on", problems(config(owner, "# quarantine-until: 2025-12-31"))[0])
        self.assertIn("more than 30", problems(config(owner, "# quarantine-until: 2026-03-01"))[0])

    def test_a_comment_further_up_does_not_count(self):
        text = config("# quarantine-owner: kim", "# quarantine-until: 2026-01-20", "")
        self.assertEqual(len(problems(text)), 2)

    def test_an_override_without_retries_needs_nothing(self):
        self.assertEqual(problems(config(retries="threads-required = 2")), [])

    def test_a_whole_profile_must_not_retry(self):
        for text in ("[profile.default]\nretries = 1\n", "[profile.ci]\nretries = 2\n"):
            self.assertIn("retries every test", problems(text)[0])

    def test_the_ci_profile_may_repeat_a_failed_test_once(self):
        self.assertEqual(problems('[profile.ci]\nretries = 1\nflaky-result = "pass"\n'), [])

    def test_the_repository_config_passes(self):
        text = quarantine_check.CONFIG.read_text(encoding="utf-8")
        self.assertEqual(quarantine_check.problems(text, datetime.date.today()), [])


if __name__ == "__main__":
    unittest.main()
