#!/usr/bin/env python3
"""Decide which crates a pull request has to test.

A crate's tests can only change their result when one of their inputs changes: the files of the
crate and of the workspace crates it depends on, and the files all of them share (lockfile,
toolchain, assets, test configuration). The choice comes from the diff alone; nothing remembers an
earlier result, so nothing can carry a wrong one along. Pushes to main and nightly runs test
everything.

  test_plan.py plan [--since REV] [--filter EXPR]    what to run; without --since, everything
  test_plan.py touched [REV]                  the crates with a changed file, against REV's fork point
test_plan.py check                                 every file a test reads is an input

`plan` writes `any` and `filter` (which tests, for nextest). The build stays that of the whole
workspace: a part of it would compile the crates with other features.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent

# Crates whose tests walk through the sources of other crates.
READS_EVERY_CRATE = {"lumen", "lumen-i18n", "lumen-state"}

# Documents that Rust tests read. scripts/ci/changed-paths.sh and the `paths` of extended.yml list
# them too; test_plan_test.py compares the three.
DOCUMENTS = ("docs/schemas/", "docs/reference/telemetry.md", "docs/development/i18n-coverage.md")

# What chooses, runs and judges the tests: a change here has to run the tests it steers.
STEERING = (
    ".github/actions/",
    ".github/workflows/ci.yml",
    ".github/workflows/tests.yml",
    "scripts/ci/failure_report.py",
    "scripts/ci/host_guard.sh",
    "scripts/ci/junit_reports.py",
    "scripts/ci/slices.py",
    "scripts/ci/stress_changed.py",
    "scripts/ci/test_plan.py",
    "scripts/ci/test_seconds.json",
    "scripts/ci/test_time.py",
)

# Other files outside the crates that no test reads. What is in none of these lists counts for
# every crate.
INERT = re.compile(
    r"^(changelog\.d/|docs/|scripts/|website/|\.github/|\.gitignore$|LICENSE|[^/]+\.md$"
    r"|tests/pixel-gate-)"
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
    # A path dependency outside the workspace (`vendor/`) is no crate of the plan: a change to
    # its files counts for every crate.
    for name, wanted in needs.items():
        needs[name] = wanted & folders.keys()
    return folders, needs


def closure(name, needs):
    found, waiting = set(), [name]
    while waiting:
        crate = waiting.pop()
        if crate not in found:
            found.add(crate)
            waiting.extend(needs[crate])
    return found


def owner(path, folders):
    """The crate whose folder holds `path`, or None."""
    return next((n for n, folder in folders.items() if path.startswith(folder)), None)


def affected(changed, folders, needs):
    """The crates whose tests have one of the changed files as an input."""
    touched = set()
    for path in changed:
        # The tests have the features of the whole workspace, so what one manifest asks of a
        # dependency changes it for every crate.
        if Path(path).name == "Cargo.toml" or path.startswith(DOCUMENTS + STEERING):
            return set(folders)
        if crate := owner(path, folders):
            touched.add(crate)
        elif not INERT.match(path):
            return set(folders)
    return {
        name
        for name in folders
        if touched and (name in READS_EVERY_CRATE or touched & closure(name, needs))
    }


def touched(args):
    """The crates whose own files differ from the fork point with `since`, uncommitted ones too."""
    folders, _needs = workspace()
    base = run("git", "merge-base", args.since, "HEAD").strip()
    changed = run("git", "diff", "--name-only", "--no-renames", "-z", base).split("\0")
    changed += run("git", "ls-files", "--others", "--exclude-standard", "-z").split("\0")
    for name in sorted({owner(path, folders) for path in changed if path} - {None}):
        print(name)


def plan(args):
    folders, needs = workspace()
    chosen = set(folders)
    if args.since:
        # --no-renames lists both names of a moved file.
        diff = run("git", "diff", "--name-only", "--no-renames", "-z", args.since, "HEAD")
        chosen = affected([path for path in diff.split("\0") if path], folders, needs)
    crates = " | ".join(f"package(={name})" for name in sorted(chosen))
    tests = args.filter if len(chosen) == len(folders) else f"({args.filter}) & ({crates})"
    print(f"{len(chosen)} of {len(folders)} crates to test: {' '.join(sorted(chosen)) or 'none'}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as out:
            out.write(f"any={'true' if chosen else 'false'}\nfilter={tests}\n")


def unknown_reads(name, folder, path, text, covered, files):
    """The literal paths in a source file that lead to something its crate does not have as input."""
    include = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"')
    outside = re.compile(r'CARGO_MANIFEST_DIR"\)\)?(?:\s*\.join\(|,\s*)"/?((?:\.\./?)+[^"]*)"')
    for target in include.findall(text):
        full = os.path.normpath(os.path.join(os.path.dirname(path), target))
        if (ROOT / full).is_file() and Path(full).as_posix() not in covered:
            yield target
    # Two joins in a row are one path.
    for target in outside.findall(re.sub(r'"\)\s*\.join\("', "/", text)):
        full = Path(os.path.normpath(os.path.join(folder, target))).as_posix()
        # A test may write below target/. From the root, these crates go on to the sources.
        if full.split("/")[0] == "target" or (full == "." and name in READS_EVERY_CRATE):
            continue
        read = {p for p in files if p == full or p.startswith(full + "/")}
        if not read or not read <= covered:
            yield target


def check(_args):
    """Fail when a crate reads a file by a path whose change would not select the crate."""
    folders, needs = workspace()
    files = [path for path in run("git", "ls-files", "-z").split("\0") if path]
    chosen = {path: affected([path], folders, needs) for path in files}
    covered = {name: {path for path in files if name in chosen[path]} for name in folders}
    bad = []
    for name, folder in folders.items():
        for path in sorted(p for p in covered[name] if p.startswith(folder) and p.endswith(".rs")):
            text = (ROOT / path).read_text(encoding="utf-8")
            for target in unknown_reads(name, folder, path, text, covered[name], files):
                bad.append(f"{path}: {target}")
    for line in bad:
        print(f"test plan: not an input of the crate: {line}")
    if bad:
        print("Declare the file in scripts/ci/test_plan.py (DOCUMENTS, READS_EVERY_CRATE).")
        sys.exit(1)
    print(f"test plan: ok ({len(folders)} crates)")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(required=True)
    one = commands.add_parser("plan")
    one.add_argument("--since", help="test only what changed since this revision")
    one.add_argument("--filter", default="all()")
    one.set_defaults(run=plan)
    commands.add_parser("check").set_defaults(run=check)
    one = commands.add_parser("touched")
    one.add_argument("since", nargs="?", default="origin/main")
    one.set_defaults(run=touched)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
