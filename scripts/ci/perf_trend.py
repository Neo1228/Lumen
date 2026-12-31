#!/usr/bin/env python3
"""Append one perf_budget.py run to a history file and print the last runs as a table.

Usage: perf_trend.py <perf_budget output> <history.jsonl> <commit>
The history is one JSON object per line; the newest KEEP lines are kept. A line that this script
would not have written is dropped: one of them would fail every later run.
"""

from __future__ import annotations

import json
import os
import re
import sys
import time

KEEP = 180
SHOWN = 14


def sound(line: str) -> bool:
    try:
        row = json.loads(line)
        return bool(
            re.fullmatch(r"\d{4}-\d\d-\d\d", row["date"])
            and re.fullmatch(r"[0-9a-f]{1,10}", row["commit"])
            and all(type(value) in (int, float) for value in row["values"].values())
        )
    except (AttributeError, KeyError, TypeError, ValueError):
        return False


def main() -> int:
    log, history, commit = sys.argv[1:4]
    with open(log, encoding="utf-8", errors="replace") as handle:
        runs = [line for line in handle if line.startswith('{"failures"')]
    if not runs:
        print("perf_trend: no result line in the output", file=sys.stderr)
        return 1
    entry = {
        "date": time.strftime("%Y-%m-%d", time.gmtime()),
        "commit": commit[:10],
        "values": {row["name"]: row["value"] for row in json.loads(runs[-1])["results"]},
    }
    lines: list[str] = []
    if os.path.exists(history):
        with open(history, encoding="utf-8", errors="replace") as handle:
            lines = [line for line in handle.read().splitlines() if sound(line)]
    lines = [*lines, json.dumps(entry)][-KEEP:]
    with open(history, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")

    rows = [json.loads(line) for line in lines[-SHOWN:]]
    names = list(entry["values"])
    print("| date | commit | " + " | ".join(names) + " |")
    print("|" + " --- |" * (len(names) + 2))
    for row in rows:
        values = [str(row["values"].get(name, "-")) for name in names]
        print(f"| {row['date']} | {row['commit']} | " + " | ".join(values) + " |")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
