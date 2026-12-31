#!/usr/bin/env python3
"""Fail when a test is allowed to fail without an owner and an end date.

  quarantine_check.py [NEXTEST_TOML]

A quarantined test is an override that retries it. Above its `[[profile.NAME.overrides]]` line
stand two comments:

  # quarantine-owner: who fixes it
  # quarantine-until: YYYY-MM-DD, at most 30 days ahead

It keeps running, and retries in a whole profile are not allowed. The flaky-hunt profile
retries everything on purpose and is left alone.
"""

import datetime
import re
import sys
from pathlib import Path

CONFIG = Path(__file__).resolve().parent.parent.parent / ".config/nextest.toml"
DAYS = 30
HUNT = "flaky-hunt"
# [profile.NAME], [profile.NAME.junit], [[profile.NAME.overrides]], [test-groups]
HEADER = re.compile(r"^\[\[?(?:(profile)(\.([\w-]+)(\.[\w-]+)?)?|[\w.-]+)\]\]?")


def tables(text):
    """(header, comment lines right above it, body) of every table of a TOML file."""
    out, above = [["", "", ""]], []
    for line in text.split("\n"):
        if found := HEADER.match(line):
            out.append([line, "\n".join(above), ""])
        else:
            out[-1][2] += line + "\n"
        above = above + [line] if line.startswith("#") else []
    return out


def retried(body):
    found = re.search(r"^retries\s*=\s*(.+)$", body, re.M)
    if not found:
        return False
    count = re.search(r"count\s*=\s*(\d+)", found[1]) or re.match(r"(\d+)", found[1])
    return bool(count and int(count[1]))


def problems(text, today):
    found = []
    for header, note, body in tables(text):
        table = HEADER.match(header)
        if not table or table[1] != "profile" or table[3] == HUNT:
            continue
        name, override = table[3], table[4] == ".overrides"
        passes = re.search(r"""^flaky-result\s*=\s*["']pass""", body, re.M)
        if not override:
            if not table[4] and (retried(body) or passes):
                found.append(f"profile {name} retries every test; quarantine single tests instead")
            continue
        if not retried(body) and not passes:
            continue
        chosen = re.search(r"^(?:filter|platform)\s*=\s*(.+)$", body, re.M)
        what = f"profile {name}, {chosen[1] if chosen else 'override'}"
        if not re.search(r"^# quarantine-owner: *\S", note, re.M):
            found.append(f"{what}: no `# quarantine-owner:` line above it")
        until = re.search(r"^# quarantine-until: *(\d{4}-\d\d-\d\d)", note, re.M)
        if not until:
            found.append(f"{what}: no `# quarantine-until: YYYY-MM-DD` line above it")
            continue
        left = (datetime.date.fromisoformat(until[1]) - today).days
        if left < 0:
            found.append(f"{what}: ended on {until[1]}; fix the test or remove it")
        elif left > DAYS:
            found.append(f"{what}: {until[1]} is more than {DAYS} days ahead")
    return found


def main():
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else CONFIG
    found = problems(path.read_text(encoding="utf-8"), datetime.date.today())
    for line in found:
        print(f"::error file=.config/nextest.toml::{line}")
    if found:
        sys.exit(1)
    print("quarantine: ok")


if __name__ == "__main__":
    main()
