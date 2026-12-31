#!/usr/bin/env python3
"""Flag test code that needs Unix (/bin/sh, Unix sockets) without saying so.

Such a test builds and runs on macOS and then fails the Windows jobs. By default only the
lines this branch adds (against the merge base with main, plus untracked files) are judged;
`--all` judges every line.

A line is fine when `cfg(unix)` (or `cfg(all(unix, ...))`, or a Unix `target_os`) covers it:
on an enclosing item or statement, on the file (`#![cfg(unix)]`), or on the `mod` that
declares the file.

Usage: scripts/ci/test_portability.py [--all]
"""

import os
import re
import subprocess
import sys

NEEDS_UNIX = re.compile(r"/bin/sh\b|\bUnix(Stream|Listener|Datagram)\b|\bstd::os::unix\b")
UNIX_CFG = re.compile(
    r'^cfg\((?:all\((?:[^()]*,\s*)?)?(?:unix\b|target_os\s*=\s*"(?:macos|linux)")'
    r"|^cfg\(any\((?:\s*(?:unix|target_os\s*=\s*\"(?:macos|linux)\")\s*,?)+\)\)"
)
TEST_CFG = re.compile(r"^(?:test\b|cfg\((?:all\((?:[^()]*,\s*)?)?test\b)")
TEST_FILE = re.compile(r"(^|/)tests?/|(^|/)(tests?|tests?_\w+|\w+_tests?|testutil|testkit)\.rs$")
# Comments, raw strings, strings and char literals: their braces and brackets are not code.
LITERAL = re.compile(
    r"//[^\n]*"
    r"|/\*.*?\*/"
    r'|b?r(?P<hash>#*)".*?"(?P=hash)'
    r'|b?"(?:\\.|[^"\\])*"'
    r"|b?'(?:\\.[^'\n]*|[^'\\\n])'",
    re.S,
)


def blank(text):
    """`text` with literals and comments replaced by spaces, line for line."""
    return LITERAL.sub(lambda m: re.sub(r"[^\n]", " ", m.group(0)), text)


def scopes(source):
    """For each line, the attributes of everything that encloses it."""
    code = blank(source)
    stack = [[]]
    pending = []
    per_line = [set()]
    file_attrs = []
    i = 0
    depth_round = 0

    def note():
        for level in stack:
            per_line[-1].update(level)
        per_line[-1].update(pending)
        per_line[-1].update(file_attrs)

    while i < len(code):
        ch = code[i]
        if ch == "#" and re.match(r"#!?\[", code[i : i + 3]):
            inner = code[i + 1] == "!"
            start = code.index("[", i) + 1
            level, j = 1, start
            while j < len(code) and level:
                level += {"[": 1, "]": -1}.get(code[j], 0)
                j += 1
            attr = " ".join(source[start : j - 1].split())
            (file_attrs if inner and len(stack) == 1 else stack[-1] if inner else pending).append(attr)
            note()
            for _ in range(source.count("\n", i, j)):
                per_line.append(set())
                note()
            i = j
            continue
        if ch in "([":
            depth_round += 1
        elif ch in ")]":
            depth_round -= 1
        elif ch == "{":
            stack.append(pending)
            pending = []
        elif ch == "}" and len(stack) > 1:
            stack.pop()
            pending = []
        elif ch == ";" and depth_round <= 0:
            note()
            pending = []
        note()
        if ch == "\n":
            per_line.append(set())
            note()
        i += 1
    return per_line


def covered(attrs):
    return any(UNIX_CFG.search(attr) for attr in attrs)


def read(path):
    try:
        with open(path, encoding="utf-8") as handle:
            return handle.read()
    except OSError:
        return ""


def declaration_attrs(path, seen=()):
    """Attributes on the `mod` declarations that lead to the file at `path`."""
    folder, name = os.path.split(path)
    stem = name[:-3]
    if stem in ("lib", "main") or path in seen:
        return set()
    if stem == "mod":
        folder, stem = os.path.split(folder)
    parents = [os.path.join(folder, p) for p in ("mod.rs", "lib.rs", "main.rs")]
    parents.append(folder + ".rs")
    if folder and os.path.isdir(folder):
        parents += sorted(os.path.join(folder, p) for p in os.listdir(folder) if p.endswith(".rs"))
    for parent in parents:
        if parent == path:
            continue
        source = read(parent)
        if not source:
            continue
        declared = rf"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?mod[ \t]+{re.escape(stem)}[ \t]*;"
        by_path = rf'#\[path\s*=\s*"{re.escape(name)}"\]'
        match = re.search(declared, source, re.M) or re.search(by_path, source)
        if match:
            line = source.count("\n", 0, match.start())
            if match.re.pattern == by_path:
                line += 1
            return scopes(source)[line] | declaration_attrs(parent, seen + (path,))
    return set()


def findings(path, lines):
    source = read(path)
    text = source.split("\n")
    wanted = text if lines is None else [text[n - 1] for n in lines if n <= len(text)]
    # Reading the scopes is the slow part, and few files have a line to judge.
    if not any(NEEDS_UNIX.search(line) for line in wanted):
        return []
    per_line = scopes(source)
    outer = None
    test_file = bool(TEST_FILE.search(path))
    found = []
    for number in lines if lines is not None else range(1, len(text) + 1):
        line = text[number - 1] if number <= len(text) else ""
        stripped = line.strip()
        if not NEEDS_UNIX.search(line) or stripped.startswith("//"):
            continue
        attrs = per_line[number - 1]
        if covered(attrs):
            continue
        if outer is None:
            outer = declaration_attrs(path)
        if covered(outer):
            continue
        if test_file or any(TEST_CFG.search(attr) for attr in attrs | outer):
            found.append(f"{path}:{number}: {stripped[:100]}")
    return found


def git(*args):
    return subprocess.run(["git", *args], check=True, capture_output=True, text=True).stdout


def added_lines(base):
    """`{path: line numbers}` of what differs from the merge base with `base`."""
    since = git("merge-base", "HEAD", base).strip()
    added, path = {}, None
    for line in git("diff", "--unified=0", "--no-color", "--find-renames", since, "--", "*.rs").split("\n"):
        if line.startswith("+++ "):
            path = line[6:] if line.startswith("+++ b/") else None
        elif path and line.startswith("@@"):
            start, _, count = line.split("+", 1)[1].split(" ", 1)[0].partition(",")
            added.setdefault(path, []).extend(
                range(int(start), int(start) + int(count or 1))
            )
    for path in git("ls-files", "--others", "--exclude-standard", "--", "*.rs").split("\n"):
        if path:
            added[path] = None
    return added


def main(argv):
    if argv not in ([], ["--all"]):
        print(__doc__, file=sys.stderr)
        return 2
    everything = bool(argv)
    os.chdir(git("rev-parse", "--show-toplevel").strip())
    if everything:
        targets = {path: None for path in git("ls-files", "--", "*.rs").split("\n") if path}
        targets.update(added_lines("HEAD"))
    else:
        targets = added_lines("main")
    found = [hit for path, lines in sorted(targets.items()) for hit in findings(path, lines)]
    for hit in found:
        print(hit)
    if found:
        print(
            f"test portability: {len(found)} line(s) need Unix without cfg(unix); "
            "they fail on Windows",
            file=sys.stderr,
        )
        return 1
    print(f"test portability: {len(targets)} file(s), none need Unix without saying so")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
