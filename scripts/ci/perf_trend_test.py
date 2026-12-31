#!/usr/bin/env python3
"""Tests of perf_trend.py: which lines of an earlier history it takes over."""

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import perf_trend

GOOD = {"date": "2026-02-10", "commit": "0123456789", "values": {"startup": 1.5}}


class History(unittest.TestCase):
    def after(self, *lines):
        """The history and the table after one run."""
        with tempfile.TemporaryDirectory() as folder:
            log, history = Path(folder, "perf.log"), Path(folder, "history.jsonl")
            log.write_text(json.dumps({"failures": 0, "results": [{"name": "startup", "value": 2}]}))
            history.write_text("\n".join(lines) + "\n")
            table = io.StringIO()
            arguments = ["perf_trend.py", str(log), str(history), "f" * 40]
            with mock.patch.object(sys, "argv", arguments), contextlib.redirect_stdout(table):
                self.assertEqual(perf_trend.main(), 0)
            return [json.loads(line) for line in history.read_text().splitlines()], table.getvalue()

    def test_a_run_is_added_to_the_history(self):
        lines, table = self.after(json.dumps(GOOD))
        self.assertEqual([line["commit"] for line in lines], ["0123456789", "f" * 10])
        self.assertIn("| 2026-02-10 | 0123456789 | 1.5 |", table)

    def test_a_line_of_another_origin_is_dropped(self):
        bad = [
            "not json",
            "[]",
            json.dumps({"date": "2026-02-10", "commit": "0123456789"}),
            json.dumps(GOOD | {"date": "[x](https://h.test)"}),
            json.dumps(GOOD | {"commit": "<img>"}),
            json.dumps(GOOD | {"values": {"startup": "<img>"}}),
        ]
        lines, table = self.after(*bad, json.dumps(GOOD))
        self.assertEqual(len(lines), 2)
        self.assertEqual(table.count("\n"), 4)


if __name__ == "__main__":
    unittest.main()
