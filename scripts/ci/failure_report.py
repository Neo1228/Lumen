#!/usr/bin/env python3
"""Say what failed in a run, where, and how to repeat it: the job summary and annotations.

  failure_report.py REPORTS --run-url URL

REPORTS holds the junit-SYSTEM-SLICE-tryN folders of all slices. It reports and never fails:
the slice that ran the test has failed already. A test that a retry or "Re-run failed jobs"
passed is shown as flaky.
"""

import argparse
import os
from pathlib import Path

import junit_reports

# GitHub shows ten annotations of one kind for a step and drops the rest without a word.
ANNOTATIONS = 10
DETAILS = 30


def data(text):
    """The message of a workflow command."""
    return text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")


def property_(text):
    return data(text).replace(":", "%3A").replace(",", "%2C")


def annotations(verdicts):
    shown = verdicts if len(verdicts) <= ANNOTATIONS else verdicts[: ANNOTATIONS - 1]
    for verdict, case in shown:
        level = "error" if verdict == "fail" else "warning"
        where = ""
        # A path out of the workspace (the standard library) points nowhere on the page.
        if case.path and not case.path.startswith("/") and ":" not in case.path:
            where = f"file={property_(case.path)},line={case.line},"
        title = property_(f"{case.system} {verdict}: {case.name}")
        yield f"::{level} {where}title={title}::{data(case.message or case.name)}"
    if len(shown) < len(verdicts):
        yield f"::error::{len(verdicts) - len(shown)} more failed tests are in the job summary"


def summary(verdicts, run_url):
    words = {"fail": "failed", "flaky": "flaky (passed when repeated)"}
    out = [f"## Tests that did not simply pass: {len(verdicts)}", ""]
    out += ["| system | test | result |", "|---|---|---|"]
    out += [f"| {c.system} | `{c.suite} {c.name}` | {words[v]} |" for v, c in verdicts]
    for verdict, case in verdicts[:DETAILS]:
        out += ["", f"<details><summary>{case.system}: {case.name}</summary>", ""]
        if case.path:
            out += [f"`{case.path}:{case.line}`", ""]
        out += ["~~~~text", case.message, "~~~~", ""]
        out += ["~~~~sh", junit_reports.command(case.suite, case.name), "~~~~", "", "</details>"]
    run = run_url.rstrip("/").rsplit("/", 1)[-1]
    out += [
        "",
        f"Full output: the `junit-*` artifacts of [this run]({run_url}#artifacts) (7 days). "
        "With the binaries of the run, on the same system and while `tests-SYSTEM` is kept: "
        f"`gh run download {run} -n tests-SYSTEM`, then `cargo nextest run "
        "--archive-file tests.tar.zst --workspace-remap . -E 'test(=NAME)'`.",
        "",
    ]
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("reports", type=Path)
    parser.add_argument("--run-url", required=True)
    args = parser.parse_args()
    verdicts = junit_reports.verdicts(junit_reports.cases(args.reports))
    if not verdicts:
        print("no test failed")
        return
    for line in annotations(verdicts):
        print(line)
    text = summary(verdicts, args.run_url)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as out:
            out.write(text)
    else:
        print(text)


if __name__ == "__main__":
    main()
