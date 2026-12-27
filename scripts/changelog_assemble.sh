#!/usr/bin/env bash
# Assemble changelog fragments (changelog.d/<owner>-<slug>.md) into CHANGELOG.md.
#
# Usage:
#   scripts/changelog_assemble.sh --check                         validate the fragments only
#   scripts/changelog_assemble.sh --version 0.2.0 [--date D] [--dry-run]
#                                                               write a `## [0.2.0] - D` section above
#                                                               the newest release and delete the
#                                                               fragments (D defaults to today, UTC)
#
# A fragment's first line is `section: Added|Changed|Fixed|Removed|Security`; the rest are Markdown
# bullets. A further `section:` line starts another block in the same fragment. Owner order and valid owners come from docs/development/ownership.tsv.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v python3 >/dev/null 2>&1; then
  echo "python3 is required for scripts/changelog_assemble.sh" >&2
  exit 2
fi

MODE=""
VERSION=""
DATE="$(date -u +%Y-%m-%d)"
DRY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --check) MODE=check ;;
    --version) MODE=assemble; VERSION="${2:?--version needs a value}"; shift ;;
    --date) DATE="${2:?--date needs a value}"; shift ;;
    --dry-run) DRY=1 ;;
    -h|--help) sed -n '2,14p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done
[ -n "$MODE" ] || { sed -n '2,14p' "$0" >&2; exit 2; }

python3 - "$ROOT" "$MODE" "$VERSION" "$DATE" "$DRY" <<'PY'
import re, sys
from pathlib import Path

root, mode, version, date, dry = Path(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5] == "1"
SECTIONS = ["Added", "Changed", "Fixed", "Removed", "Security"]

def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()

owners = []
tsv = root / "docs/development/ownership.tsv"
for line in tsv.read_text(encoding="utf-8").splitlines():
    if not line.strip() or line.lstrip().startswith("#"):
        continue
    name = line.split("\t", 1)[0].strip()
    if name and name != "*" and snake(name) not in owners:
        owners.append(snake(name))
if not owners:
    print("changelog: no owners in docs/development/ownership.tsv", file=sys.stderr)
    sys.exit(2)

errors = []
fragments = []  # (owner_index, filename, section, bullets)
for path in sorted((root / "changelog.d").glob("*.md")):
    if path.name == "README.md":
        continue
    stem = path.stem
    owner = next((o for o in owners if stem.startswith(o + "-") and len(stem) > len(o) + 1), None)
    if owner is None:
        errors.append(f"{path.name}: the name must be <owner>-<slug>.md with an owner from {', '.join(owners)}")
        continue
    slug = stem[len(owner) + 1:]
    if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", slug):
        errors.append(f"{path.name}: the slug must be kebab-case (lowercase letters, digits, dashes)")
    text = path.read_text(encoding="utf-8")
    lines = text.splitlines()
    head = lines[0].strip() if lines else ""
    if not re.fullmatch(r"section:\s*(\w+)", head):
        errors.append(f"{path.name}: the first line must be `section: <{'|'.join(SECTIONS)}>`")
        continue
    # A fragment may carry several blocks, each opened by its own `section:` line.
    parts = re.split(r"(?m)^section:[ \t]*(.*)$", text)
    for section, chunk in zip(parts[1::2], parts[2::2]):
        section, body = section.strip(), chunk.strip("\n")
        if section not in SECTIONS:
            errors.append(f"{path.name}: unknown section {section!r}, use {'|'.join(SECTIONS)}")
        elif not body.lstrip().startswith("- "):
            errors.append(f"{path.name}: each section body must be Markdown bullets starting with `- `")
        elif re.search(r"^#{1,6} ", body, re.M):
            errors.append(f"{path.name}: no headings inside a fragment, the section line sets it")
        else:
            fragments.append((owners.index(owner), path.name, section, body, path))

if re.search(r"(?m)^section:", (root / "CHANGELOG.md").read_text(encoding="utf-8")):
    errors.append("CHANGELOG.md: contains a fragment `section:` line; move its bullets under a heading")

if errors:
    print(f"changelog: {len(errors)} problem(s)", file=sys.stderr)
    for e in errors:
        print(f"  {e}", file=sys.stderr)
    sys.exit(1)

if mode == "check":
    print(f"changelog: ok ({len(fragments)} fragment(s))")
    sys.exit(0)

if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?", version):
    print(f"changelog: bad version {version!r}", file=sys.stderr)
    sys.exit(2)
if not fragments:
    print("changelog: no fragments to assemble", file=sys.stderr)
    sys.exit(1)

fragments.sort(key=lambda f: (f[0], f[1]))
out = [f"## [{version}] - {date}", ""]
for section in SECTIONS:
    items = [f[3] for f in fragments if f[2] == section]
    if items:
        out.append(f"### {section}")
        out.extend(items)
        out.append("")
block = "\n".join(out).rstrip("\n") + "\n\n"

changelog = root / "CHANGELOG.md"
text = changelog.read_text(encoding="utf-8")
if re.search(rf"^## \[{re.escape(version)}\]", text, re.M):
    print(f"changelog: CHANGELOG.md already has a section for {version}", file=sys.stderr)
    sys.exit(1)
first = re.search(r"^## \[", text, re.M)
if not first:
    print("changelog: no release section found in CHANGELOG.md", file=sys.stderr)
    sys.exit(1)
new_text = text[: first.start()] + block + text[first.start():]
if dry:
    sys.stdout.write(block)
    print(f"changelog: dry run, {len(fragments)} fragment(s) not written", file=sys.stderr)
    sys.exit(0)
changelog.write_text(new_text, encoding="utf-8")
for path in {f[4] for f in fragments}:
    path.unlink()
print(f"changelog: wrote [{version}] from {len(fragments)} fragment(s) and removed them")
PY
