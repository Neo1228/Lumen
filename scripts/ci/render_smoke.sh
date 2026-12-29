#!/usr/bin/env bash
# Render smoke: draws representative scenes headlessly with the fonts installed on this machine
# and checks each PNG (present, expected size, not one flat colour, light or dark as asked) and
# element tree (expected keys and roles). Two scenes also dump the accessibility tree. This proves
# the app renders and names its controls here; pixel hashes stay in scripts/regression_gate.sh.
#
# Software adapters need no environment variable. The headless renderer asks wgpu for the best
# adapter without reading the environment (crates/render/src/headless.rs: WGPU_BACKEND and
# WGPU_ADAPTER_NAME would be ignored), and wgpu ranks CPU adapters last but still returns one:
#   https://github.com/gfx-rs/wgpu/blob/v31.0.1/wgpu-core/src/instance.rs (accessed 2026-12-29)
# On Windows that is WARP, reported by the DX12 backend as "Microsoft Basic Render Driver":
#   https://github.com/gfx-rs/wgpu/blob/v31.0.1/wgpu-hal/src/dx12/adapter.rs (accessed 2026-12-29)
# Linux runners have no GPU, so the job installs Mesa's lavapipe (mesa-vulkan-drivers); wgpu's
# own CI renders on the same two rasterizers:
#   https://github.com/gfx-rs/wgpu/blob/trunk/.github/workflows/ci.yml (accessed 2026-12-29)
#
# Usage: scripts/ci/render_smoke.sh
# Env: LUMEN_BIN (default the dev build), SMOKE_OUT (default <target>/render-smoke),
#      SMOKE_TIMEOUT (seconds per scene, default 180).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
EXE=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) EXE=".exe" ;; esac
BIN="${LUMEN_BIN:-$TARGET/debug/lumen$EXE}"
[ -x "$BIN" ] || {
  echo "render-smoke: no binary at $BIN (cargo build -p lumen)" >&2
  exit 2
}
OUT="${SMOKE_OUT:-$TARGET/render-smoke}"
WIDTH=1512
HEIGHT=948

PY=""
for candidate in python3 python; do
  if "$candidate" -c 'import zlib' >/dev/null 2>&1; then
    PY="$candidate"
    break
  fi
done
[ -n "$PY" ] || {
  echo "render-smoke: python is needed to read the PNGs" >&2
  exit 2
}

rm -rf "$OUT"
mkdir -p "$OUT"
SCRATCH="$(mktemp -d "${TMPDIR:-/tmp}/lumen-smoke-XXXXXX")"
trap 'rm -rf "$SCRATCH"' EXIT
mkdir -p "$SCRATCH/workspace"
printf '# smoke\n' >"$SCRATCH/workspace/README.md"

native() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi
}

# check_png FILE dark|light|any: an 8-bit RGB or RGBA PNG of the asked size with real content.
# "any" is for scenes that follow the appearance of the machine.
check_png() {
  "$PY" - "$1" "$2" "$WIDTH" "$HEIGHT" <<'PY'
import struct, sys, zlib

path, theme, width, height = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])
data = open(path, "rb").read()
if data[:8] != b"\x89PNG\r\n\x1a\n":
    sys.exit("not a PNG")
pos, header, packed = 8, None, b""
while pos < len(data):
    size, kind = struct.unpack(">I4s", data[pos:pos + 8])
    body = data[pos + 8:pos + 8 + size]
    if kind == b"IHDR":
        header = struct.unpack(">IIBBBBB", body)
    elif kind == b"IDAT":
        packed += body
    pos += size + 12
w, h, depth, colour, _, _, interlace = header
if (w, h) != (width, height):
    sys.exit(f"size {w}x{h}, expected {width}x{height}")
if depth != 8 or colour not in (2, 6) or interlace:
    sys.exit(f"unexpected PNG format: depth {depth}, colour type {colour}")
bpp = 3 if colour == 2 else 4
stride = w * bpp
raw = zlib.decompress(packed)
prior = bytearray(stride)
colours, light, total = set(), 0, 0
for y in range(h):
    start = y * (stride + 1)
    mode = raw[start]
    row = bytearray(raw[start + 1:start + 1 + stride])
    if mode == 1:
        for i in range(bpp, stride):
            row[i] = (row[i] + row[i - bpp]) & 255
    elif mode == 2:
        row = bytearray((a + b) & 255 for a, b in zip(row, prior))
    elif mode == 3:
        for i in range(stride):
            left = row[i - bpp] if i >= bpp else 0
            row[i] = (row[i] + ((left + prior[i]) >> 1)) & 255
    elif mode == 4:
        for i in range(stride):
            a = row[i - bpp] if i >= bpp else 0
            b = prior[i]
            c = prior[i - bpp] if i >= bpp else 0
            pa, pb, pc = abs(b - c), abs(a - c), abs(a + b - 2 * c)
            row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
    prior = row
    # Every fourth pixel of every fourth row is plenty to judge content and theme.
    if y % 4 == 0:
        for x in range(0, stride, bpp * 4):
            pixel = bytes(row[x:x + 3])
            colours.add(pixel)
            light += sum(pixel) > 382
            total += 1
if len(colours) < 16:
    sys.exit(f"flat image: {len(colours)} colours")
if theme != "any" and (light * 2 > total) != (theme == "light"):
    sys.exit(f"expected a {theme} frame, {light * 100 // total}% of the pixels are light")
PY
}

# render SCENE [--a11y]: with a hermetic home and only the system tools on PATH (Windows keeps
# its PATH). Stdout, which carries the accessibility tree, goes to <scene>.out.
render() {
  local scene="$1" home="$SCRATCH/home-$1" limit=()
  shift
  mkdir -p "$home"
  command -v timeout >/dev/null 2>&1 && limit=(timeout "${SMOKE_TIMEOUT:-180}")
  (
    cd "$SCRATCH/workspace"
    unset LUMEN_FONTS
    [ -n "$EXE" ] || export PATH=/usr/bin:/bin:/usr/sbin:/sbin
    HOME="$(native "$home")"
    export HOME LUMEN_HOME="$HOME" USERPROFILE="$HOME" APPDATA="$HOME" LOCALAPPDATA="$HOME"
    export LUMEN_SEED_DATA=1
    ${limit[@]+"${limit[@]}"} "$BIN" --scene "$scene" --size "${WIDTH}x$HEIGHT" --scale 1 \
      --snap "$(native "$OUT/$scene.png")" --tree "$(native "$OUT/$scene.tree")" "$@" \
      >"$OUT/$scene.out" 2>"$OUT/$scene.err"
  )
}

failures=0
fail() {
  echo "FAIL $*" >&2
  failures=$((failures + 1))
}

# expect FILE REGEX...: every extended regular expression matches a line of FILE.
expect() {
  local file="$1" pattern missing=0
  shift
  for pattern in "$@"; do
    grep -Eq -- "$pattern" "$file" || {
      fail "$(basename "$file"): no line matches: $pattern"
      missing=1
    }
  done
  return "$missing"
}

# scene NAME dark|light|any REGEX... [-- A11Y_REGEX...]
scene() {
  local name="$1" theme="$2" tree=() a11y=() flags=() before=$failures why
  shift 2
  while [ $# -gt 0 ] && [ "$1" != -- ]; do
    tree+=("$1")
    shift
  done
  if [ $# -gt 0 ]; then
    shift
    a11y=("$@")
    flags=(--a11y)
  fi
  if ! render "$name" ${flags[@]+"${flags[@]}"}; then
    fail "$name: render failed"
    cat "$OUT/$name.err" >&2
    return
  fi
  if ! why="$(check_png "$OUT/$name.png" "$theme" 2>&1)"; then
    fail "$name.png: $why"
  fi
  expect "$OUT/$name.tree" "${tree[@]}" || true
  if [ ${#a11y[@]} -gt 0 ]; then
    expect "$OUT/$name.out" "${a11y[@]}" || true
  fi
  [ "$failures" -ne "$before" ] || echo "ok   $name"
}

# Chat with tool cards, in the dark theme.
scene dark-chat-subagents dark \
  'key=chat\.transcript role=list' 'key=thread\.tool\.[^ ]+ role=button label="'
# Approval of a diff.
scene approval-diff any \
  'key=approval\.card\.[0-9]+ role=alert label="Apply this patch' \
  'key=approval\.hunk\.[^ ]+ role=button label="Allow hunk"' \
  -- \
  'key=approval\.file\.[^ ]+ role=button label="Allow file"' \
  'key=approval\.file\.[^ ]+ role=button label="Deny file"' \
  'key=approval\.cancel role=button label="Stop run"'
# Settings.
scene settings any \
  'key=settings\.page ' 'key=settings\.title role=heading label="General"' \
  'key=settings\.nav\.general role=button' \
  -- \
  'key=settings\.close role=button label="Close settings"' \
  'key=settings\.back role=button label="Back to app"' \
  'key=settings\.title role=heading label="General"'
# Source control diff.
scene scm-diff-authors any \
  'key=scm\.diff\.back role=button' 'key=scm\.diff\.row\.1 role=button' \
  'key=scm\.diff\.author-filter\.all role=radio'
# Editor.
scene editor-footer any \
  'key=editor\.pane ' 'key=editor\.footer role=status' 'key=edit\.gutter\.0 role=button'
# Terminal pane before a shell starts, so no live prompt is involved.
scene terminal-empty any \
  'key=terminal\.body role=button' 'key=terminal\.start role=button label="Start terminal"'
# A dialog.
scene export-dialog any \
  'key=export\.dialog role=dialog label="Export session"' 'key=export\.redact role=switch'
# Light theme.
scene light light \
  'key=chat\.transcript role=list' 'key=composer role='

if [ "$failures" -ne 0 ]; then
  echo "render-smoke: $failures check(s) failed; outputs in $OUT" >&2
  exit 1
fi
echo "render-smoke: all scenes passed; outputs in $OUT"
