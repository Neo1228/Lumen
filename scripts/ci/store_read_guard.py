#!/usr/bin/env python3
"""A failed read is never taken for an empty file by code that also writes.

Fails on a source file that writes files and reads one with `unwrap_or_default` and the like:
use `lumen_common::store_file` (`load_json`, `read_text`, `load_store`), which keeps a copy of
what it cannot use. A read whose loss costs nothing says so in a `// lossy-read: <why>` line
just above.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LOSSY = re.compile(
    r"(?:read_to_string|fs::read)\((?:(?!;).){0,300}?"
    r"(?:unwrap_or_default|unwrap_or_else\(\|_|unwrap_or\(|\.ok\(\)\s*\.and_then)",
    re.S,
)
WRITES = re.compile(r"write_private\w*\(|write_atomic\w*\(|fs::write\(")
TESTS = re.compile(r"/tests?/|_tests\.rs$|/tests\.rs$|testutil")
TEST_MODULE = re.compile(
    r"^#\[cfg\((?:all\()?test[^\n]*\n(?:[^\n]*\n){0,8}?(?:pub(?:\(\w+\))? )?mod \w+ \{(?s:.*?)^\}",
    re.M,
)
MARK = "// lossy-read:"


def findings(text):
    """Line numbers of unmarked lossy reads in the non-test part of `text`."""
    text = TEST_MODULE.sub(lambda module: "\n" * module[0].count("\n"), text)
    if not WRITES.search(text):
        return []
    lines = text.split("\n")
    found = []
    for match in LOSSY.finditer(text):
        line = text.count("\n", 0, match.start())
        if not any(MARK in above for above in lines[max(0, line - 4) : line + 1]):
            found.append(line + 1)
    return found


def main():
    listed = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "--", "*.rs"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    bad = [
        f"{name}:{line}"
        for name in listed
        if not TESTS.search(name) and (ROOT / name).is_file()
        for line in findings((ROOT / name).read_text(encoding="utf-8"))
    ]
    for place in bad:
        print(f"store_read_guard: {place}: a failed read is treated as empty before a write")
    print("store_read_guard: FAIL" if bad else "store_read_guard: ok")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
