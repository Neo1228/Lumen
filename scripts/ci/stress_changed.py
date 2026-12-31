#!/usr/bin/env python3
"""Repeat the tests a pull request adds or changes, so that a flaky one fails before the merge.

  stress_changed.py select BASE HEAD            the nextest filter of those tests
  stress_changed.py run --seconds N -- COMMAND  COMMAND repeated for N seconds on a busy machine

A test is chosen when a changed line lies between its attribute and its closing brace, which
rustfmt puts at the indent of its `fn`. Tests that a macro generates, and tests whose helpers
changed, are not found. nextest never runs a test beside itself, so `run` keeps half of the
cores busy while it repeats: the flaky tests seen here failed on a busy machine.
"""

import argparse
import os
import re
import subprocess
import sys

# One pass of more tests than this takes longer than the time there is for all of them.
MOST = 200
TEST = re.compile(r"^(\s*)#\[(?:[a-z_]+::)?test[\](]")
FN = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+(\w+)")
HUNK = re.compile(r"^@@ -\S+ \+(\d+)(?:,(\d+))? @@")


def tests(source):
    """(name, first line, last line) of every test function, lines counted from 1."""
    lines = source.split("\n")
    out = []
    for at, line in enumerate(lines):
        if not TEST.match(line):
            continue
        first = at
        # Attributes and doc comments above belong to the test.
        while first and lines[first - 1].lstrip().startswith(("#[", "///")):
            first -= 1
        for fn_at in range(at + 1, len(lines)):
            if found := FN.match(lines[fn_at]):
                break
        else:
            continue
        indent, name = found[1], found[2]
        end = fn_at
        if not lines[fn_at].rstrip().endswith("}"):
            end = next(
                (n for n in range(fn_at + 1, len(lines)) if lines[n] == indent + "}"),
                len(lines) - 1,
            )
        out.append((name, first + 1, end + 1))
    return out


def changed_lines(diff):
    """The changed lines of each file of a `git diff --unified=0`, in the new file."""
    out, path = {}, None
    for line in diff.split("\n"):
        if line.startswith("+++ "):
            path = line[6:] if line.startswith("+++ b/") else None
        elif path and (hunk := HUNK.match(line)):
            start, count = int(hunk[1]), int(hunk[2] or 1)
            # A hunk that only removes sits between two lines.
            last = start + count - 1 if count else start + 1
            out.setdefault(path, []).append((start, last))
    return out


def chosen(source, ranges):
    return [
        name
        for name, first, last in tests(source)
        if any(start <= last and end >= first for start, end in ranges)
    ]


def filterset(found):
    """A nextest filter from {package: names}."""
    return " | ".join(
        f"(package({package}) & test(/(^|::)({'|'.join(sorted(names))})$/))"
        for package, names in sorted(found.items())
    )


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def package_of(path, revision, seen):
    """The name of the closest Cargo package above a file."""
    folder = os.path.dirname(path)
    while folder:
        if folder not in seen:
            done = subprocess.run(
                ["git", "show", f"{revision}:{folder}/Cargo.toml"], capture_output=True, text=True
            )
            name = re.search(r'^\[package\][^\[]*?^name\s*=\s*"([^"]+)"', done.stdout, re.M | re.S)
            seen[folder] = name[1] if name else None
        if seen[folder]:
            return seen[folder]
        folder = os.path.dirname(folder)
    return None


def select(args):
    diff = git("diff", "--unified=0", "--no-renames", "--diff-filter=AM", args.base, args.head,
               "--", "*.rs")  # fmt: skip
    found, seen, count, left = {}, {}, 0, 0
    for path, ranges in sorted(changed_lines(diff).items()):
        names = chosen(git("show", f"{args.head}:{path}"), ranges)
        package = names and package_of(path, args.head, seen)
        if not package:
            continue
        take = names[: MOST - count]
        count += len(take)
        left += len(names) - len(take)
        if take:
            found.setdefault(package, set()).update(take)
    expression = filterset(found)
    print(f"{count} new or changed tests to repeat: {expression or 'none'}")
    if left:
        print(f"::warning::{left} more changed tests are not repeated, the limit is {MOST}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as out:
            out.write(f"filter={expression}\n")


def run(args):
    # They end by themselves too, so a killed job leaves none behind.
    busy = f"import time\nend = time.monotonic() + {args.seconds + 600}\n"
    busy += "while time.monotonic() < end:\n    pass\n"
    load = [
        subprocess.Popen([sys.executable, "-c", busy])
        for _ in range(max(1, (os.cpu_count() or 2) // 2))
    ]
    try:
        return subprocess.call([*args.command, "--stress-duration", f"{args.seconds}s"])
    finally:
        for process in load:
            process.kill()
            process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands = parser.add_subparsers(required=True)
    one = commands.add_parser("select")
    one.add_argument("base")
    one.add_argument("head")
    one.set_defaults(run=select)
    one = commands.add_parser("run")
    one.add_argument("--seconds", type=int, required=True)
    one.add_argument("command", nargs="+")
    one.set_defaults(run=run)
    args = parser.parse_args()
    sys.exit(args.run(args))


if __name__ == "__main__":
    main()
