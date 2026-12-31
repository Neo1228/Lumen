#!/usr/bin/env python3
"""Deal the tests out to the slices of a CI run, so that all slices take about the same time.

  slices.py filter --system S --slice I --slices N    the nextest filters of one slice
  slices.py verify REPORTS                            every test ran in exactly one slice
  slices.py learn REPORTS...                          measure again: write test_seconds.json

A few hundred tests need most of the time. test_seconds.json names them with their seconds; each
goes, longest first, to the slice with the least time so far. nextest deals out all other tests by
count (`--partition slice:I/N`). So the table only balances: a test that is new, renamed or missing
in it belongs to the others, and an old table costs time but no test.

`filter` writes `mine` (the listed tests of this slice) and `others` (every test that is not
listed) to $GITHUB_ENV as MINE and OTHERS. `verify` compares the reports of all slices with the
list of all selected tests that every slice adds to its report.
"""

import argparse
import json
import os
import re
import statistics
import sys
from collections import Counter
from pathlib import Path

import junit_reports

TABLE = Path(__file__).resolve().parent / "test_seconds.json"
# Tests under this many seconds even out by themselves.
LISTED = 5
# The file each slice adds to its report.
LIST = "tests.json"


def deal(seconds, slices):
    """{(suite, test): seconds} as one list of tests for each slice."""
    loads, dealt = [0.0] * slices, [[] for _ in range(slices)]
    for test, took in sorted(seconds.items(), key=lambda item: (-item[1], item[0])):
        least = loads.index(min(loads))
        loads[least] += took
        dealt[least].append(test)
    return dealt


def filterset(tests):
    """The nextest filter that matches exactly these tests."""
    suites = {}
    for suite, name in sorted(tests):
        suites.setdefault(suite, []).append(re.escape(name))
    return " | ".join(
        f"(binary_id(={suite}) & test(/^({'|'.join(names)})$/))" for suite, names in suites.items()
    ) or "none()"


def table(system):
    listed = json.loads(TABLE.read_text(encoding="utf-8")).get(system, {})
    return {(suite, name): took for suite, tests in listed.items() for name, took in tests.items()}


def filters(args):
    seconds = table(args.system)
    mine = deal(seconds, args.slices)[args.slice - 1]
    lines = f"MINE={filterset(mine)}\nOTHERS=not ({filterset(seconds)})\n"
    print(f"slice {args.slice} of {args.slices}: {len(mine)} of {len(seconds)} listed tests, "
          f"{sum(seconds[test] for test in mine):.0f} s")  # fmt: skip
    if env := os.environ.get("GITHUB_ENV"):
        with open(env, "a", encoding="utf-8") as out:
            out.write(lines)
    else:
        print(lines)


def expected(listing):
    """The tests a `nextest list --message-format json` selects."""
    return {
        (suite, name)
        for suite, found in listing["rust-suites"].items()
        for name, test in found["testcases"].items()
        if test["filter-match"]["status"] == "matches"
    }


def problems(wanted, ran):
    """What is wrong when the slices ran `ran`, a list with one entry for each run of a test."""
    count = Counter(ran)
    found = [("in no slice", wanted - set(count)), ("not in the list", set(count) - wanted)]
    found.append(("in more than one slice", {test for test, times in count.items() if times > 1}))
    out = [f"{len(tests)} tests {what}: {' '.join(min(tests))}" for what, tests in found if tests]
    return out if wanted else ["no test was selected", *out]


def verify(args):
    lists = sorted(args.reports.rglob(LIST), key=lambda path: junit_reports.origin(path.parent.name)[2])
    if not lists:
        sys.exit("::error::no slice made a list of the tests, so nothing shows that all of them ran")
    wanted = expected(json.loads(lists[-1].read_text(encoding="utf-8")))
    cases = junit_reports.latest(junit_reports.cases(args.reports))
    wrong = problems(wanted, [(case.suite, case.name) for case in cases if not case.stressed])
    for line in wrong:
        print(f"::error::{line}")
    if wrong:
        sys.exit(1)
    print(f"{len(wanted)} tests, each in exactly one slice")


def learn(args):
    took = {}
    for root in args.reports:
        for case in junit_reports.latest(junit_reports.cases(root)):
            if not case.stressed:
                took.setdefault(case.test, []).append(case.seconds)
    out = json.loads(TABLE.read_text(encoding="utf-8")) if TABLE.exists() else {}
    for system in sorted({system for system, _, _ in took}):
        out[system] = {}
        for (its, suite, name), all_ in sorted(took.items()):
            if its == system and (middle := statistics.median(all_)) >= LISTED:
                out[system].setdefault(suite, {})[name] = round(middle)
        print(f"{system}: {sum(map(len, out[system].values()))} tests of {LISTED} s or more")
    TABLE.write_text(json.dumps(out, indent=1, sort_keys=True) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(required=True)
    one = commands.add_parser("filter")
    one.add_argument("--system", required=True)
    one.add_argument("--slice", type=int, required=True)
    one.add_argument("--slices", type=int, required=True)
    one.set_defaults(run=filters)
    one = commands.add_parser("verify")
    one.add_argument("reports", type=Path)
    one.set_defaults(run=verify)
    one = commands.add_parser("learn")
    one.add_argument("reports", type=Path, nargs="+")
    one.set_defaults(run=learn)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
