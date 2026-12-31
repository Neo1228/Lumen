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
import tomllib
from pathlib import Path

CONFIG = Path(__file__).resolve().parent.parent.parent / ".config/nextest.toml"
DAYS = 30
HUNT = "flaky-hunt"
HEADER = re.compile(r"^\[\[profile\.([\w-]+)\.overrides\]\]")


def comments(text):
    """The comment lines right above each override, in file order, per profile."""
    out, above = {}, []
    for line in text.split("\n"):
        if found := HEADER.match(line):
            out.setdefault(found[1], []).append("\n".join(above))
        above = above + [line] if line.startswith("#") else []
    return out


def retries(table):
    value = table.get("retries", 0)
    return value.get("count", 0) if isinstance(value, dict) else value


def problems(text, today):
    found, above = [], comments(text)
    for name, profile in tomllib.loads(text).get("profile", {}).items():
        if name == HUNT:
            continue
        if retries(profile):
            found.append(f"profile {name} retries every test; quarantine single tests instead")
        for number, override in enumerate(profile.get("overrides", [])):
            if not retries(override) and override.get("flaky-result") != "pass":
                continue
            what = f"profile {name}, `{override.get('filter', override.get('platform', ''))}`"
            note = above.get(name, [])[number] if number < len(above.get(name, [])) else ""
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
