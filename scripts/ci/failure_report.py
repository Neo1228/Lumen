#!/usr/bin/env python3
"""Say what failed in a run, where, and how to repeat it: the job summary and annotations.

  failure_report.py REPORTS --run-url URL [--results "success failure"]

REPORTS holds the junit-SYSTEM-SLICE-tryN folders of all slices. It reports and never fails:
the slice that ran the test has failed already. A test that a retry or "Re-run failed jobs"
passed is shown as flaky. A slice can fail with no failed test (the host guard, a leftover
process, a crash); that is said too, so that the report never reads as green.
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


def slice_name(system, number):
    return f"{system} slice {number}" if number else f"{system} repeat of changed tests"


# Lines of the host guard's findings shown for one slice.
FINDINGS = 60


def unexplained(silent, verdicts, results, found=None):
    """What failed without a failed test to show for it."""
    why = "the host guard or its leftover check, a crash, or a step around the tests; see its log"
    told = "the host guard found what the tests left behind or called; see the job summary"
    found = found or {}
    out = [
        f"{slice_name(*key)} failed although no test in it did: {told if found.get(key) else why}"
        for key in silent
    ]
    if not out and not verdicts and "failure" in results:
        out.append("A test job failed and left no report: see its log.")
    return out


def guard_details(silent, found):
    """The findings of the host guard for each slice that has some."""
    out = []
    for key in silent:
        lines = found.get(key, "").replace("~~~", "---").splitlines()
        if not lines:
            continue
        more = [f"... and {len(lines) - FINDINGS} more lines in the log"] if len(lines) > FINDINGS else []
        out += ["", f"<details open><summary>{slice_name(*key)}</summary>", "", "~~~~text"]
        out += [*lines[:FINDINGS], *more, "~~~~", "", "</details>"]
    return out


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
    how = {(v, c): "failed when repeated on a busy machine" for v, c in verdicts if c.stressed and v == "fail"}
    how.update(
        {
            (v, c): f"flaky: failed {c.failed} {'time' if c.failed == 1 else 'times'}, then passed"
            for v, c in verdicts
            if v == "flaky" and c.failed
        }
    )
    out = [f"## Tests that did not simply pass: {len(verdicts)}", ""]
    out += ["| system | test | result |", "|---|---|---|"]
    out += [f"| {c.system} | `{c.suite} {c.name}` | {how.get((v, c), words[v])} |" for v, c in verdicts]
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


def publish(text):
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as out:
            out.write(text)
    else:
        print(text)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("reports", type=Path)
    parser.add_argument("--run-url", required=True)
    parser.add_argument("--results", default="", help="the results of the test jobs")
    args = parser.parse_args()
    verdicts = junit_reports.verdicts(junit_reports.cases(args.reports))
    silent = junit_reports.silent_failures(args.reports)
    found = {key: junit_reports.findings(args.reports, key) for key in silent}
    other = unexplained(silent, verdicts, args.results.split(), found)
    for line in other:
        print(f"::error::{data(line)}")
    if other:
        head = ["## Failed without a failed test", "", *(f"- {o}" for o in other)]
        publish("\n".join([*head, *guard_details(silent, found), "", ""]))
    if not verdicts:
        if not other:
            print("no test failed")
        return
    for line in annotations(verdicts):
        print(line)
    publish(summary(verdicts, args.run_url))


if __name__ == "__main__":
    main()
