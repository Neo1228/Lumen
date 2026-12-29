#!/usr/bin/env bash
# Lint of docs/development/ownership.tsv: owners are disjoint and every tracked file has one.
#
#   scripts/ownership_check.sh
set -euo pipefail
cd "$(dirname "$0")/.."

python3 - <<'PY'
import fnmatch, re, subprocess, sys
from pathlib import Path

def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()

rows = {}      # owner -> [globs]
generic = []   # globs of the `*` row, with {slug}
order = []
for n, line in enumerate(Path("docs/development/ownership.tsv").read_text(encoding="utf-8").splitlines(), 1):
    if not line.strip() or line.lstrip().startswith("#"):
        continue
    if "\t" not in line:
        print(f"ownership.tsv:{n}: expected <Owner><TAB><glob>", file=sys.stderr)
        sys.exit(2)
    owner, glob = (part.strip() for part in line.split("\t", 1))
    if " " in glob or "[" in glob:
        print(f"ownership.tsv:{n}: a glob may not contain spaces or `[`: {glob!r}", file=sys.stderr)
        sys.exit(2)
    if owner == "*":
        generic.append(glob)
        continue
    if owner not in rows:
        rows[owner] = []
        order.append(owner)
    rows[owner].append(glob)

def compile_rows(globs):
    pos = [re.compile(fnmatch.translate(g)) for g in globs if not g.startswith("!")]
    neg = [re.compile(fnmatch.translate(g[1:])) for g in globs if g.startswith("!")]
    return pos, neg

compiled = {o: compile_rows(g) for o, g in rows.items()}

def is_cargo(path):
    return path.endswith("Cargo.toml") or path == "Cargo.lock"

def owns(owner, path):
    if is_cargo(path):
        return owner == "Fixup"
    pos, neg = compiled[owner]
    return not any(r.match(path) for r in neg) and any(r.match(path) for r in pos)

def is_fragment(path):
    """A `*`-row file (changelog.d, fixup.d): named for its owner, so never unowned."""
    return any(re.match(fnmatch.translate(g.replace("{slug}", snake(o))), path) for o in order for g in generic)

out = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"])
files = sorted(p for p in out.decode("utf-8", "surrogateescape").split("\0") if p and Path(p).exists())
bad = []
for path in files:
    who = [o for o in order if owns(o, path)]
    if len(who) > 1:
        bad.append(f"overlap: {path} is owned by {', '.join(who)}")
    elif not who and not is_fragment(path):
        bad.append(f"unowned: {path}")
if bad:
    print(f"ownership lint: {len(bad)} problem(s)", file=sys.stderr)
    for b in bad[:200]:
        print(f"  {b}", file=sys.stderr)
    sys.exit(1)
print(f"ownership lint: ok ({len(files)} files, {len(order)} owners, disjoint, none unowned)")
PY
