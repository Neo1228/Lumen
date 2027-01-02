#!/usr/bin/env python3
"""Read the junit.xml files that the slices of a run upload.

Each lies in a folder named after its artifact, junit-SYSTEM-SLICE-tryATTEMPT; slice 0 repeats
the new and changed tests. "Re-run failed jobs" adds the folders of a further attempt beside the
earlier ones.
"""

import math
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path

FOLDER = re.compile(r"^junit(?:-([a-z]+))?-(\d+)(?:-try(\d+))?$")
PANIC = re.compile(r"panicked at ([^\n]+?):(\d+):\d+")
STRESS = "@stress-"
# The file a failed slice adds to its artifact.
FAILED_SLICE = "slice-failed"
# How `gh run download` says that a run has no reports: it failed before any test.
NO_REPORT = re.compile(r"no (valid )?artifacts? (matches|found)")


class Unreadable(Exception):
    """The reports of a run are there, but what they say is not known."""


@dataclass(frozen=True)
class Case:
    system: str
    slice: int
    attempt: int
    suite: str  # the nextest binary id
    name: str
    seconds: float
    outcome: str  # "pass", "fail" or "flaky" (failed, then passed on a retry)
    stressed: bool
    message: str = ""
    path: str = ""
    line: int = 0
    failed: int = 0  # failed tries of a test the same run then passed

    @property
    def test(self):
        return (self.system, self.suite, self.name)


def origin(folder):
    """System, slice and attempt from an artifact folder name."""
    match = FOLDER.match(folder)
    if not match:
        return "", 0, 1
    return match[1] or "", int(match[2]), int(match[3] or 1)


def explain(element):
    """What the test said, and where it panicked."""
    text = (element.text or "").strip() or element.get("message", "")
    panic = PANIC.search(element.get("message", "")) or PANIC.search(text)
    path, line = (panic[1].replace("\\", "/"), int(panic[2])) if panic else ("", 0)
    lines = text.splitlines()
    if lines and PANIC.search(lines[0]):
        lines = lines[1:]
    kept = []
    for one in lines:
        if one.startswith("note: run with") or len(kept) == 8:
            break
        kept.append(one)
    return "\n".join(kept).strip()[:600] or element.get("message", "")[:600], path, line


def safe(name):
    """A name that cannot act as Markdown or HTML where it is shown. Test names stay as they are."""
    return re.sub(r"[^\w:.@/$-]", "?", name)[:300]


def duration(text):
    value = float(text)
    if not math.isfinite(value):
        raise ValueError(f"not a duration: {text}")
    return value


def read(path):
    system, slice_, attempt = origin(path.parent.name)
    for suite in ET.parse(path).getroot().iter("testsuite"):
        binary, _, iteration = suite.get("name", "").partition(STRESS)
        for case in suite.iter("testcase"):
            bad = next((case.find(t) for t in ("failure", "error") if case.find(t) is not None), None)
            tries = [*case.findall("flakyFailure"), *case.findall("flakyError")]
            flaky = tries[0] if tries else None
            outcome = "flaky" if flaky is not None else "fail" if bad is not None else "pass"
            element = bad if bad is not None else flaky
            message, where, line = explain(element) if element is not None else ("", "", 0)
            yield Case(
                system,
                slice_,
                attempt,
                safe(binary),
                safe(case.get("name", "")),
                duration(case.get("time", 0)),
                outcome,
                bool(iteration),
                message,
                where,
                line,
                len(tries),
            )


def cases(root):
    """Every test case of every report below `root`: a slice may write more than one."""
    return [case for path in sorted(root.rglob("junit*.xml")) for case in read(path)]


def fetch(repo, run_id):
    """The test cases of a finished run, none when it has no report; or Unreadable."""
    with tempfile.TemporaryDirectory() as folder:
        done = subprocess.run(
            ["gh", "run", "download", str(run_id), "--repo", repo, "--pattern", "junit-*"]
            + ["--dir", folder],
            capture_output=True,
            text=True,
        )
        if done.returncode and not NO_REPORT.search(done.stderr):
            raise Unreadable(done.stderr.strip())
        try:
            return cases(Path(folder))
        except (ET.ParseError, LookupError, OSError, ValueError) as error:
            raise Unreadable(f"{type(error).__name__}: {error}") from error


def last_folders(root):
    """The folder of the last attempt of each (system, slice)."""
    last = {}
    for folder in root.iterdir() if root.is_dir() else []:
        system, slice_, attempt = origin(folder.name)
        if attempt >= last.get((system, slice_), (0, None))[0]:
            last[(system, slice_)] = (attempt, folder)
    return {key: folder for key, (_, folder) in sorted(last.items())}


def silent_failures(root):
    """(system, slice) of the slices whose last attempt failed although no test in it did."""
    return [
        key
        for key, folder in last_folders(root).items()
        if (folder / FAILED_SLICE).exists() and all(c.outcome == "pass" for c in cases(folder))
    ]


def findings(root, key):
    """What a failed slice wrote into its marker: the findings of the host guard."""
    folder = last_folders(root).get(key)
    try:
        return (folder / FAILED_SLICE).read_text(encoding="utf-8", errors="replace").strip()
    except (AttributeError, OSError):
        return ""


def latest(found):
    """Without the reports that a later attempt of the same slice replaced."""
    last = {}
    for case in found:
        key = (case.system, case.slice)
        last[key] = max(last.get(key, 1), case.attempt)
    return [case for case in found if case.attempt == last[(case.system, case.slice)]]


def rank(case):
    """A later attempt replaces an earlier one; in one attempt a failure outweighs a retried pass."""
    return case.attempt, case.outcome == "fail"


def verdicts(found):
    """The tests that did not simply pass: each with "fail" or "flaky" and the failing case.

    A test is flaky when a retry or a later attempt passed it, and failed when the last
    attempt that ran it did not.
    """
    bad, passed = {}, {}
    for case in found:
        if case.outcome == "pass":
            passed[case.test] = max(passed.get(case.test, 0), case.attempt)
        elif case.test not in bad or rank(case) >= rank(bad[case.test]):
            bad[case.test] = case
    out = []
    for test, case in sorted(bad.items()):
        again = case.outcome == "flaky" or passed.get(test, 0) > case.attempt
        out.append(("flaky" if again else "fail", case))
    return out


def command(suite, name):
    """One command that repeats the test."""
    package = suite.split("::")[0]
    return (
        f"cargo nextest run -p {package} -E 'binary_id({suite}) & test(={name})' --stress-count 20"
    )
