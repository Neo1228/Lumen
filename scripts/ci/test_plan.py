#!/usr/bin/env python3
"""Decide which crates CI has to test, and remember the ones that passed.

A crate's tests can only change their result when one of their inputs changes: the files of the
crate and of the workspace crates it depends on, and the files all of them share (lockfile,
toolchain, assets, test configuration). The inputs of each crate are hashed; a crate whose hash
is in the ledger has passed with exactly these inputs and is left out. After a failed run only
the crates that failed, or that the fix touches, run again.

  test_plan.py plan --ledger FILE --context TEXT --out plan.json    what to run
  test_plan.py record --plan plan.json --reports DIR --ledger FILE
                                                               add what passed to the ledger
  test_plan.py check                                           every file a test reads is hashed
  test_plan.py smoke --context TEXT                            one hash for the launch smoke

`smoke` writes `hash`: everything a build of the app and the doctests can read. A smoke job that
passed with that hash does not run again.

`plan` writes `any`, `packages` (arguments for cargo) and the plan file. `record` adds a crate
only when every planned test is in the reports and none of the crate's failed in any attempt of
the run: a test that passes on "Re-run failed jobs" is a flaky one and has to show itself again.
A crate that failed also leaves the ledger. `record --proven` needs no reports: ci.yml uses it on
a push to main whose tree already passed as a pull request. The nightly run of extended.yml
ignores the ledger.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
KEPT = 2000

# Crates whose tests walk through the sources of other crates.
READS_EVERY_CRATE = {"lumen", "lumen-i18n", "lumen-state"}

# Files outside the crates that no test reads. Everything else out there counts for every crate.
INERT = re.compile(
    r"^(changelog\.d/|website/|LICENSE|[^/]+\.md$|\.github/(?!workflows/tests\.yml)|\.gitignore$"
    r"|scripts/(?!ci/(host_guard\.sh|test_plan\.py)$)"
    r"|tests/pixel-gate-"
    r"|docs/(?!schemas/|reference/telemetry\.md$|development/i18n-coverage\.md$))"
)


def run(*args):
    return subprocess.run(args, cwd=ROOT, check=True, capture_output=True, text=True).stdout


def workspace():
    """Folder and direct workspace dependencies of each crate."""
    meta = json.loads(run("cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"))
    folders, needs = {}, {}
    for package in meta["packages"]:
        folder = Path(package["manifest_path"]).resolve().parent
        folders[package["name"]] = folder.relative_to(ROOT).as_posix() + "/"
        needs[package["name"]] = {d["name"] for d in package["dependencies"] if d.get("path")}
    return folders, needs


def closure(name, needs):
    found, waiting = set(), [name]
    while waiting:
        crate = waiting.pop()
        if crate not in found:
            found.add(crate)
            waiting.extend(needs[crate])
    return found


def tracked():
    """Path and content id of every file of the checked-out commit."""
    files = []
    for line in run("git", "ls-tree", "-r", "-z", "HEAD").split("\0"):
        if line:
            entry, path = line.split("\t", 1)
            files.append((path, entry))
    return files


def inputs(folders, needs):
    """The files that decide the result of each crate's tests."""
    files = tracked()
    owner = {}
    for path, _ in files:
        owner[path] = next((n for n, folder in folders.items() if path.startswith(folder)), None)
    shared = [f for f in files if owner[f[0]] is None and not INERT.match(f[0])]
    out = {}
    for name in folders:
        crates = set(folders) if name in READS_EVERY_CRATE else closure(name, needs)
        out[name] = shared + [f for f in files if owner[f[0]] in crates]
    return out


def digest(context, name, files):
    text = "\n".join([context, name, *(f"{entry} {path}" for path, entry in files)])
    return hashlib.sha256(text.encode()).hexdigest()


def smoke(args):
    """Hash of what the smoke jobs of ci.yml compile and run."""
    folders, needs = workspace()
    # Integration tests and benchmarks are targets of their own, which no smoke step builds.
    # Their data stays: code of the app includes some of it.
    apart = tuple(folder + name for folder in folders.values() for name in ("tests/", "benches/"))
    files = {
        (path, entry)
        for crate in inputs(folders, needs).values()
        for path, entry in crate
        if not (path.startswith(apart) and path.endswith(".rs"))
    }
    # The steps themselves.
    files.update(f for f in tracked() if f[0] == ".github/workflows/ci.yml")
    value = digest(args.context, "smoke", sorted(files))
    print(f"smoke inputs: {value}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as out:
            out.write(f"hash={value}\n")


def read_ledger(path):
    try:
        return path.read_text().split()
    except FileNotFoundError:
        return []


def plan(args):
    folders, needs = workspace()
    passed = set(read_ledger(args.ledger))
    hashes = {n: digest(args.context, n, files) for n, files in inputs(folders, needs).items()}
    chosen = sorted(n for n, value in hashes.items() if value not in passed)
    attempt = int(os.environ.get("GITHUB_RUN_ATTEMPT", "1"))
    document = {"tests": 0, "attempt": attempt, "hashes": {n: hashes[n] for n in chosen}}
    args.out.write_text(json.dumps(document))
    everything = len(chosen) == len(folders)
    packages = "--workspace" if everything else " ".join(f"-p {name}" for name in chosen)
    print(f"{len(chosen)} of {len(folders)} crates to test: {' '.join(chosen) or 'none'}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as out:
            out.write(f"any={'true' if chosen else 'false'}\npackages={packages}\n")


def count(args):
    """Note in the plan how many tests the slices have to report; reads `nextest list` JSON."""
    listed = json.load(sys.stdin)
    tests = sum(
        case["filter-match"]["status"] == "matches"
        for suite in listed["rust-suites"].values()
        for case in suite["testcases"].values()
    )
    document = json.loads(args.plan.read_text())
    document["tests"] = tests
    args.plan.write_text(json.dumps(document))
    print(f"{tests} tests planned")


# What nextest writes for a test that failed at least once, also when a retry passed.
BAD = ("failure", "error", "flakyFailure", "flakyError", "rerunFailure", "rerunError")


def record(args):
    document = json.loads(args.plan.read_text())
    seen, failed = set(), set()
    reports = [] if args.proven else sorted(args.reports.glob("junit-*/junit.xml"))
    for report in reports:
        # junit-SYSTEM-SLICE-tryATTEMPT; attempts before the plan ran other tests.
        if int(report.parent.name.rsplit("-try", 1)[1]) < document["attempt"]:
            continue
        for suite in ET.parse(report).getroot().iter("testsuite"):
            name = suite.get("name", "")
            for case in suite.iter("testcase"):
                seen.add((name, case.get("name")))
                if any(case.find(tag) is not None for tag in BAD):
                    failed.add(name.split("::")[0])
    hashes = document["hashes"]
    complete = args.proven or (document["tests"] and len(seen) == document["tests"])
    good = [value for name, value in hashes.items() if complete and name not in failed]
    gone = {hashes[name] for name in failed if name in hashes} | set(good)
    kept = [value for value in read_ledger(args.ledger) if value not in gone] + good
    args.ledger.write_text("\n".join(kept[-KEPT:]) + "\n")
    if not complete:
        print(f"nothing recorded: {len(seen)} of {document['tests']} tests reported")
    print(f"{len(good)} crates passed and will not run again unless their inputs change")
    if failed:
        print(f"to run again: {' '.join(sorted(failed))}")


def check(_args):
    """Fail when a crate reads a file by a path that its hash does not cover."""
    folders, needs = workspace()
    covered = {name: {path for path, _ in files} for name, files in inputs(folders, needs).items()}
    include = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"')
    outside = re.compile(r'CARGO_MANIFEST_DIR"\)\)?(?:\s*\.join\(|,\s*)"/?((?:\.\./?)+[^"]*)"')
    bad = []
    for name, folder in folders.items():
        for path in sorted(p for p in covered[name] if p.startswith(folder) and p.endswith(".rs")):
            text = (ROOT / path).read_text(encoding="utf-8")
            for target in include.findall(text):
                full = os.path.normpath(os.path.join(os.path.dirname(path), target))
                if (ROOT / full).is_file() and Path(full).as_posix() not in covered[name]:
                    bad.append(f"{path}: {target}")
            for target in outside.findall(text):
                full = Path(os.path.normpath(os.path.join(folder, target))).as_posix()
                # A test may write below target/; nothing there is an input.
                known = full.startswith("target") or any(
                    p == full or p.startswith(full + "/") for p in covered[name]
                )
                if name not in READS_EVERY_CRATE and not known:
                    bad.append(f"{path}: {target}")
    for line in bad:
        print(f"test plan: not an input of the crate: {line}")
    if bad:
        print("Hash the file in scripts/ci/test_plan.py (INERT, READS_EVERY_CRATE).")
        sys.exit(1)
    print(f"test plan: ok ({len(folders)} crates)")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(required=True)
    one = commands.add_parser("plan")
    one.add_argument("--ledger", type=Path, required=True)
    one.add_argument("--context", required=True, help="system, profile and filter of the run")
    one.add_argument("--out", type=Path, required=True)
    one.set_defaults(run=plan)
    one = commands.add_parser("count")
    one.add_argument("--plan", type=Path, required=True)
    one.set_defaults(run=count)
    one = commands.add_parser("record")
    one.add_argument("--plan", type=Path, required=True)
    one.add_argument("--reports", type=Path, required=True)
    one.add_argument("--ledger", type=Path, required=True)
    one.add_argument("--proven", action="store_true")
    one.set_defaults(run=record)
    one = commands.add_parser("smoke")
    one.add_argument("--context", required=True)
    one.set_defaults(run=smoke)
    commands.add_parser("check").set_defaults(run=check)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
