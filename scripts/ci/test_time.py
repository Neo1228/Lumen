#!/usr/bin/env python3
"""Show where the test time of a CI run went, and fail when one test takes too much of it, or when
no test ran at all.

Half of the tests need about 20 ms. A run is slow because of the few that need many seconds, and
those come back one at a time unless something says so.

  test_time.py REPORTS --limit SECONDS

REPORTS holds the junit.xml files of all slices. The table goes to the job summary.
"""

import argparse
import os
import sys
from collections import Counter
from pathlib import Path

import junit_reports

ROWS = 15


def cases(reports):
    """Each test once: not the repetitions of the changed ones, nor a replaced attempt."""
    for case in junit_reports.latest(junit_reports.cases(reports)):
        if not case.stressed:
            yield case.seconds, case.suite, case.name


def table(title, rows):
    lines = [f"| {title} | seconds |", "|---|---:|"]
    lines += [f"| `{name}` | {seconds:.1f} |" for name, seconds in rows]
    return "\n".join(lines) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("reports", type=Path)
    parser.add_argument("--limit", type=float, required=True)
    args = parser.parse_args()

    tests = sorted(cases(args.reports), reverse=True)
    modules = Counter()
    for seconds, suite, name in tests:
        modules[f"{suite} {'::'.join(name.split('::')[:-1])}"] += seconds
    total = sum(seconds for seconds, _, _ in tests)
    text = f"{len(tests)} tests, {total:.0f} test seconds\n\n"
    text += table("Module", modules.most_common(ROWS)) + "\n"
    text += table("Test", [(f"{suite} {name}", s) for s, suite, name in tests[:ROWS]])
    print(text)
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as out:
            out.write(text)

    # A slice may be empty, so nextest accepts a filter that matches nothing. All of them may not.
    if not tests:
        print("::error::no test ran: the filter in the workflow matches none, or no slice reported")
        sys.exit(1)
    slow = [test for test in tests if test[0] > args.limit]
    for seconds, suite, name in slow:
        print(f"::error::{suite} {name} took {seconds:.1f} s, the limit is {args.limit:.0f} s")
    if slow:
        print("Share its set-up, wait for an event instead of a time, or split its cases.")
        sys.exit(1)


if __name__ == "__main__":
    main()
