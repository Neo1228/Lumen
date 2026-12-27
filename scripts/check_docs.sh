#!/usr/bin/env bash
# Documentation gate:
#   1. no forbidden product name (case-insensitive) in tracked/untracked non-target files or file names
#   2. every relative markdown link and image resolves
#   3. every crate and app package has a README.md
#   4. every page under docs/ is linked from docs/README.md
#   5. changelog fragments (changelog.d/<owner>-<slug>.md) are well formed
#   6. docs/development/ownership.tsv is disjoint and every tracked file has one owner
#   7. Korean site pages pin the English source they translate (website/scripts/check-ko.mjs)
#   8. every bundled asset ships a complete licence notice (scripts/check_licenses.sh)
#
# Usage: scripts/check_docs.sh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if ! command -v python3 >/dev/null 2>&1; then
  echo "python3 is required for scripts/check_docs.sh" >&2
  exit 2
fi

python3 - "$ROOT" <<'PY'
import os, re, subprocess, sys
from pathlib import Path
from urllib.parse import unquote

root = Path(sys.argv[1]).resolve()
errors = []

# ---- file list: tracked + untracked non-ignored files (falls back to a walk outside git)
try:
    out = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "-z"],
        cwd=root, stderr=subprocess.DEVNULL)
    files = [root / p for p in out.decode("utf-8", "surrogateescape").split("\0") if p]
    files = [p for p in files if p.is_file()]
except Exception:
    files = []
    skip = {"target", ".git", ".local", "node_modules"}
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = [d for d in dirnames if d not in skip]
        for name in filenames:
            files.append(Path(dirpath) / name)

def rel(p):
    try:
        return p.relative_to(root).as_posix()
    except ValueError:
        return str(p)

# ---- 1. forbidden product name (built from parts so this script stays clean)
BANNED = "or" + "ca"
for p in files:
    r = rel(p)
    if BANNED in r.lower():
        errors.append(f"forbidden name in path: {r}")
    try:
        data = p.read_bytes()
    except OSError:
        continue
    if b"\0" in data[:8192]:
        continue
    text = data.decode("utf-8", "replace")
    for n, line in enumerate(text.splitlines(), 1):
        if BANNED in line.lower():
            errors.append(f"forbidden name in file: {r}:{n}: {line.strip()[:120]}")

# ---- 2. relative markdown links
md_files = sorted((p for p in files if p.suffix.lower() == ".md" and not rel(p).startswith(("target/", ".local/"))), key=rel)
LINK_RE = re.compile(r'!?\[[^\]]*\]\(\s*<?([^)\s>]+)>?(?:\s+"[^"]*")?\s*\)')
REF_RE = re.compile(r'^\s*\[[^\]]+\]:\s*<?(\S+?)>?(?:\s+"[^"]*")?\s*$')
SKIP_SCHEMES = ("http://", "https://", "mailto:", "tel:", "data:", "irc:", "ftp:")

def strip_code(text):
    text = re.sub(r'(?ms)^\s*(```|~~~).*?^\s*\1\s*$', "", text)
    text = re.sub(r'(?ms)^\s*(```|~~~).*', "", text)
    text = re.sub(r'`[^`\n]*`', "", text)
    return text

for p in md_files:
    text = strip_code(p.read_text(encoding="utf-8", errors="replace"))
    targets = []
    targets += LINK_RE.findall(text)
    for line in text.splitlines():
        m = REF_RE.match(line)
        if m:
            targets.append(m.group(1))
    for raw in targets:
        t = raw.strip()
        if not t or t.startswith("#") or t.lower().startswith(SKIP_SCHEMES):
            continue
        t = t.split("#", 1)[0].split("?", 1)[0]
        if not t:
            continue
        t = unquote(t)
        target = (p.parent / t)
        try:
            target.resolve().relative_to(root)
        except ValueError:
            errors.append(f"link leaves repo: {rel(p)} -> {raw}")
            continue
        if not target.exists():
            errors.append(f"broken link: {rel(p)} -> {raw}")

# ---- 3. every crate/app package has a README
pkg_dirs = []
for parent in ("crates", "apps"):
    d = root / parent
    if d.is_dir():
        pkg_dirs += sorted(x for x in d.iterdir() if x.is_dir() and (x / "Cargo.toml").is_file())
for d in pkg_dirs:
    readme = d / "README.md"
    if not readme.is_file():
        errors.append(f"missing README: {rel(readme)}")

# ---- 4. every docs page is linked from docs/README.md
docs_index = root / "docs" / "README.md"
if not docs_index.is_file():
    errors.append("missing docs/README.md")
else:
    idx_text = strip_code(docs_index.read_text(encoding="utf-8", errors="replace"))
    linked = set()
    for raw in LINK_RE.findall(idx_text) + REF_RE.findall(idx_text):
        t = raw.strip()
        if not t or t.startswith("#") or t.lower().startswith(SKIP_SCHEMES):
            continue
        t = unquote(t.split("#", 1)[0].split("?", 1)[0])
        if not t:
            continue
        target = (docs_index.parent / t).resolve()
        try:
            linked.add(target.relative_to(root).as_posix())
        except ValueError:
            pass
    docs_dir = root / "docs"
    if docs_dir.is_dir():
        for p in sorted(docs_dir.rglob("*.md"), key=rel):
            r = rel(p)
            if r == "docs/README.md":
                continue
            if r not in linked:
                errors.append(f"docs page not linked from docs/README.md: {r}")

# ---- 7. CLI reference covers every spec command path; no placeholder flag help.
cli_doc = (root / "docs/reference/cli.md").read_text(encoding="utf-8", errors="replace")
for spec in [root / "crates/lumen-cli/src/cli/spec.rs", root / "crates/lumen-cli/src/cli/spec_more.rs"]:
    src = spec.read_text(encoding="utf-8", errors="replace")
    for phrase in ["Option value for this command", "Toggle option for this command"]:
        if phrase in src:
            errors.append(f"placeholder flag help in {rel(spec)}: {phrase}")
    for m in re.finditer(r'path:\s*&\[([^\]]*)\]', src):
        words = re.findall(r'"([^"]+)"', m.group(1))
        if not words:
            continue
        cmd = " ".join(words)
        if f"`{cmd}`" not in cli_doc:
            errors.append(f"CLI reference missing command path: {cmd}")

if errors:
    print(f"check_docs: {len(errors)} failure(s)", file=sys.stderr)
    for e in errors:
        print(f"  {e}", file=sys.stderr)
    sys.exit(1)
print(f"check_docs: ok ({len(md_files)} markdown files, {len(pkg_dirs)} packages, no forbidden name, all docs linked)")
PY

# ---- 5. changelog fragments and 6. ownership table (parallel-work layout)
"$ROOT/scripts/changelog_assemble.sh" --check
"$ROOT/scripts/ownership_check.sh" --lint
"$ROOT/scripts/check_licenses.sh"

# ---- 8. Korean site pages pin the English source they translate (website/scripts/check-ko.mjs)
if ! command -v node >/dev/null 2>&1; then
  echo "node is required for the Korean docs drift check" >&2
  exit 2
fi
node "$ROOT/website/scripts/check-ko.mjs"
