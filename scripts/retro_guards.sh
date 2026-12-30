#!/usr/bin/env bash
# Guards for failures that came back more than once (docs/development/retrospective.md).
#   scripts/retro_guards.sh             static checks, no build (check.sh and CI)
#   scripts/retro_guards.sh --remote    also: unpushed commits and the last `extended` run on main
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

REMOTE=0
case "${1:-}" in
  "") ;;
  --remote) REMOTE=1 ;;
  *) echo "retro_guards: unknown flag: $1" >&2; exit 2 ;;
esac

FAIL=0
fail() { printf 'retro_guards: FAIL: %s\n' "$*" >&2; FAIL=1; }

python3 - <<'PY' || FAIL=1
import re, sys
from pathlib import Path

errors = []
sources = {}
for base in ("crates", "apps"):
    for path in sorted(Path(base).glob("*/src/**/*.rs")):
        sources[path.as_posix()] = path.read_text(encoding="utf-8")

def is_test(path):
    return "/tests/" in path or path.endswith(("tests.rs", "_test.rs"))

def production(text):
    cut = re.search(r"#\[cfg\(test\)\]\s*\n(?:pub(?:\(crate\))? )?mod \w+\s*\{", text)
    return text[: cut.start()] if cut else text

# 1. Every preference has a reader that is not a settings view.
PREFS = "crates/lumen-state/src/settings/prefs/model.rs"
body = re.search(r"pub struct Prefs \{(.*?)\n\}", sources[PREFS], re.S)
fields = re.findall(r"^\s*pub (\w+):", body.group(1), re.M) if body else []
if len(fields) < 50:
    errors.append(f"could not parse struct Prefs in {PREFS}")

def has_no_effect_path(path):
    return (is_test(path) or "/view/settings" in path or "crates/lumen-i18n/" in path
            or "crates/lumen-state/src/i18n/" in path or path.endswith("/scenes.rs") or "/lumen-state/src/scenes/" in path)

readers = [production(t) for p, t in sources.items() if not has_no_effect_path(p)]
for field in fields:
    use = re.compile(rf"\.{field}\b(?!\s*\()")
    write = re.compile(rf"\.{field}\s*=(?!=)")
    read = any(
        use.search(line) and not write.search(line)
        for text in readers if field in text
        for line in text.splitlines()
    )
    if not read:
        errors.append(f"pref `{field}` has no reader outside settings views: wire it or remove it")

# 2. Raw status text in the files the i18n status lint skips (status_lint.rs SKIP_FILES/SKIP_DIRS).
# Ratchet: counts may only fall.
RAW_BASELINE = {
    "crates/lumen-state/src/session.rs": 3,
    "crates/lumen-state/src/persist/save.rs": 1,
}
RAW = re.compile(
    r'StatusMessage::(?:info|success|error|save_failed|from)\(\s*(?:format!\(\s*)?"[^"{]*[A-Za-z]{2}'
)
skipped = [
    p for p in sources
    if p.startswith("crates/lumen-state/src/") and not is_test(p)
    and ("/persist/" in p or p.endswith(("/session.rs", "/lib.rs", "/errors.rs")))
]
for path in skipped:
    count = len(RAW.findall(production(sources[path])))
    allowed = RAW_BASELINE.get(path, 0)
    if count > allowed:
        errors.append(f"{path}: {count} raw status strings (allowed {allowed}); use i18n::tr")
    elif count < allowed:
        errors.append(f"{path}: {count} raw status strings; lower RAW_BASELINE to match")

# 3. Tests never open the user's credential store or data directory.
REAL = re.compile(r"\bsecrets::global\(|\blumen_data_dir\(\)")
for path, text in sources.items():
    if not is_test(path):
        continue
    for number, line in enumerate(text.splitlines(), 1):
        if REAL.search(line) and not line.lstrip().startswith("//"):
            errors.append(f"{path}:{number}: test reaches the real user store; pass a temp dir")

for error in errors:
    print(f"retro_guards: FAIL: {error}", file=sys.stderr)
sys.exit(1 if errors else 0)
PY

# 4. The release workflow keeps signing secrets step-scoped and cannot publish past the gate.
ruby scripts/ci/release_workflow_check.rb || FAIL=1

if [ "$REMOTE" = 1 ]; then
  git fetch --quiet origin main || fail "cannot fetch origin/main"
  branch="$(git rev-parse --abbrev-ref HEAD)"
  if ahead="$(git rev-list --count '@{upstream}..HEAD' 2>/dev/null)"; then
    [ "$ahead" = 0 ] || fail "$branch has $ahead unpushed commit(s)"
  else
    fail "$branch has no upstream: nothing on it has been checked by CI"
  fi
  if command -v gh >/dev/null 2>&1; then
    last="$(gh run list --workflow extended --branch main --event push --status completed --limit 1 \
      --json conclusion,headSha,url --jq '.[0] | "\(.conclusion) \(.headSha) \(.url)"')"
    read -r conclusion sha url <<<"$last"
    if [ "$conclusion" != success ]; then
      fail "last extended run on main is ${conclusion:-missing}: ${url:-none}"
    fi
    [ "$sha" = "$(git rev-parse origin/main)" ] || fail "origin/main has no completed extended run yet"
  else
    fail "gh is required for --remote"
  fi
fi

[ "$FAIL" = 0 ] || exit 1
echo "retro_guards: ok"
