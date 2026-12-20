#!/usr/bin/env bash
# Parallel-work ownership gate.
#
#   scripts/ownership_check.sh <Owner> [--base REF]   fail when the branch touches a shared
#                                                     registry file or a file outside <Owner>'s globs
#   scripts/ownership_check.sh --lint                 check docs/development/ownership.tsv itself:
#                                                     disjoint owners, every tracked file owned
#   scripts/ownership_check.sh --list <Owner>         print <Owner>'s globs
#
# <Owner> is one of the owners in docs/development/ownership.tsv (SidebarHome, ChatAgents,
# SettingsA, SettingsB, EditorFiles, Git, TerminalBrowser, PlatformCli, A11yI18n, Pixel, Motion,
# Fixup), in any letter case or snake_case. The diff is everything that differs from the merge-base
# of HEAD and the base branch (default feat/ui-parity-round): commits, working-tree edits and
# untracked files. Fixup runs last and may touch any file; the other owners may touch only their
# own globs, `changelog.d/<owner>-*.md` and `fixup.d/<owner>-*.md`.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v python3 >/dev/null 2>&1; then
  echo "python3 is required for scripts/ownership_check.sh" >&2
  exit 2
fi

MODE=check
OWNER=""
BASE="${OWNERSHIP_BASE:-feat/ui-parity-round}"
while [ $# -gt 0 ]; do
  case "$1" in
    --lint) MODE=lint ;;
    --list) MODE=list ;;
    --base) BASE="${2:?--base needs a ref}"; shift ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    -*) echo "unknown argument: $1" >&2; exit 2 ;;
    *) OWNER="$1" ;;
  esac
  shift
done
if [ "$MODE" != lint ] && [ -z "$OWNER" ]; then
  sed -n '2,16p' "$0" >&2
  exit 2
fi

CHANGED=""
if [ "$MODE" = check ]; then
  if ! git rev-parse --verify --quiet "$BASE^{commit}" >/dev/null; then
    echo "ownership: base ref '$BASE' not found (use --base REF)" >&2
    exit 2
  fi
  MB="$(git merge-base HEAD "$BASE")"
  CHANGED="$( { git diff --name-only --no-renames "$MB"; git ls-files --others --exclude-standard; } | sort -u)"
fi

python3 - "$ROOT" "$MODE" "$OWNER" "$CHANGED" <<'PY'
import fnmatch, re, subprocess, sys
from pathlib import Path

root, mode, owner_arg, changed = Path(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]

def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()

rows = {}      # owner -> [globs]
generic = []   # globs of the `*` row, with {slug}
order = []
for n, line in enumerate((root / "docs/development/ownership.tsv").read_text(encoding="utf-8").splitlines(), 1):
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

def generic_owner(path):
    """The owner whose `*`-row glob (changelog.d, fixup.d fragments) matches `path`."""
    for o in order:
        for g in generic:
            if re.match(fnmatch.translate(g.replace("{slug}", snake(o))), path):
                return o
    return None

def owners_of(path):
    return [o for o in order if owns(o, path)]

if mode == "lint":
    out = subprocess.check_output(["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"], cwd=root)
    files = sorted(p for p in out.decode("utf-8", "surrogateescape").split("\0") if p and (root / p).exists())
    bad = []
    for path in files:
        who = owners_of(path)
        if generic_owner(path) and len(who) <= 1:
            continue
        if len(who) > 1:
            bad.append(f"overlap: {path} is owned by {', '.join(who)}")
        elif not who:
            bad.append(f"unowned: {path}")
    if bad:
        print(f"ownership lint: {len(bad)} problem(s)", file=sys.stderr)
        for b in bad[:200]:
            print(f"  {b}", file=sys.stderr)
        sys.exit(1)
    print(f"ownership lint: ok ({len(files)} files, {len(order)} owners, disjoint, none unowned)")
    sys.exit(0)

want = next((o for o in order if o.lower() == owner_arg.lower() or snake(o) == owner_arg.lower().replace("-", "_")), None)
if want is None:
    print(f"unknown owner {owner_arg!r}; owners: {', '.join(order)}", file=sys.stderr)
    sys.exit(2)

if mode == "list":
    print("\n".join(rows[want]))
    sys.exit(0)

paths = [p for p in changed.split("\n") if p]
if want == "Fixup":
    shared = [p for p in paths if not owns("Fixup", p)]
    print(f"ownership: Fixup may touch any file ({len(paths)} changed, {len(shared)} outside the Fixup globs)")
    sys.exit(0)

problems = []
for path in paths:
    if owns(want, path) or generic_owner(path) == want:
        continue
    who = owners_of(path)
    if generic_owner(path):
        problems.append(f"{path}: another owner's fragment ({generic_owner(path)})")
    elif who == ["Fixup"]:
        problems.append(f"{path}: SHARED registry file (Fixup only): ask in fixup.d/{snake(want)}-<slug>.md")
    elif who:
        problems.append(f"{path}: belongs to {who[0]}, not {want}")
    else:
        problems.append(f"{path}: not owned by anyone")
if problems:
    print(f"ownership: {want} touches {len(problems)} file(s) outside its globs:", file=sys.stderr)
    for p in problems:
        print(f"  {p}", file=sys.stderr)
    sys.exit(1)
print(f"ownership: ok ({want}: {len(paths)} changed file(s) inside its globs)")
PY
