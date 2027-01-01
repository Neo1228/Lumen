#!/usr/bin/env bash
# Behaviour-neutral refactor gate: renders every Lumen scene headlessly at 2x and
# compares sha1 hashes (PNG for static scenes, normalised --tree dump for scenes that
# show live PTY text, caret blink, elapsed time or the data directory size) against a
# recorded baseline.
#
# Scenes are read from `crates/lumen-state/src/scenes/<area>.rs`, so a new scene is covered
# without editing this script. Rendering runs in a parallel pool (GATE_JOBS workers,
# default 4) and every render is bounded by 60 seconds.
# Mismatching scenes are re-rendered up to GATE_ATTEMPTS times in total; when they
# still differ the rendered PNG/tree and `mismatches.txt` are written to
# `<target>/pixel-gate`.
#
# Structure mode compares normalised --tree hashes for every scene instead of PNGs.
# PNG hashes differ by a few +-1 channel pixels between GPU drivers/machines, so the CI
# job uses structure mode and pixel hashes are verified locally.
#
# Usage: scripts/regression_gate.sh record|check|record-structure|check-structure [BASELINE_FILE]
# Default baseline: tests/pixel-gate-baseline.txt (pixels) or
# tests/pixel-gate-structure-baseline.txt (structure)
set -euo pipefail
# The hashes are taken of text the shell tools rewrite: their locale is fixed too.
export LC_ALL=C

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SELF="$ROOT/scripts/regression_gate.sh"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"

# Scenes whose pixels depend on live data: compare a normalised tree dump. Everything else is
# hashed as pixels, so a scene may not depend on scheduling, load or the wall clock: the
# determinism tests (apps/lumen/src/view/tests/determinism.rs) render every scene under delayed
# workers and a moved clock, and `docs/development/testing.md` lists how to hunt a flicker.
# Left here: split, nested and nested-light show what a real shell printed; the Privacy pane
# shows the size of the data directory, which every persisted field changes.
is_tree_scene() {
  case "$1" in
    split | nested | nested-light | settings-privacy | light-settings-privacy) return 0 ;;
    *) return 1 ;;
  esac
}

# Run a command with a wall-clock bound. macOS has no `timeout` in the base system.
timeout_run() {
  if command -v timeout >/dev/null 2>&1; then
    timeout 60 "$@"
  else
    perl -e 'alarm 60; exec @ARGV' "$@"
  fi
}

# Live scenes: the terminal pane shows whatever the shell printed before the snapshot (prompt,
# cursor column), existing session ids embed wall-clock seconds, new-session keys carry a
# random hex suffix, approval card keys carry a numeric id and the Privacy pane shows the data
# directory size. Normalise all of those and keep every other key, label and layout rect.
normalise_tree() {
  local file="$1" home="$2" ws="${GATE_WS:?}"
  sed -e "s#/private$home#GATE_HOME#g" -e "s#$home#GATE_HOME#g" "$file" | sed -E \
    -e 's#GATE_HOME[^ "]*#GATE_HOME#g' \
    -e "s#/private$ws#GATE_WS#g" \
    -e "s#$ws#GATE_WS#g" \
    -e 's#(/private)?/tmp/lgate-[A-Za-z0-9]+/lg-[^ "]*#GATE_HOME#g' \
    -e 's#/private/tmp/lg-[^ "]*#GATE_HOME#g' \
    -e 's#/tmp/lg-[^ "]*#GATE_HOME#g' \
    -e 's/(s[0-9]+)-[0-9]{9,}/\1-T/g' \
    -e 's/(s[0-9]+-T)-[0-9a-f]{4,}/\1-X/g' \
    -e 's/(approval\.[a-z]+\.)[0-9]{5,}/\1N/g' \
    -e 's/lumen-gate-[A-Za-z0-9]+/lumen-gate-X/g' \
    -e 's/sh-[0-9.]+[$#%] *//g' \
    -e 's/· [0-9.]+ (B|KB|MB|GB)/· SIZE/g' \
    -e 's/[0-9]+s · 640 tok/Ns · 640 tok/g' \
    -e '/GATE_(HOME|WS)/ s/ \[[-0-9.]+,[-0-9.]+ [0-9.]+x[0-9.]+\]$//' | awk '
    function indent(line) { match(line, /^ */); return RLENGTH }
    {
      depth = indent($0)
      if (body >= 0 && depth > body) {
        if (rows) next                          # terminal row: volatile
        if ($0 ~ /\[[0-9.-]+,[0-9.-]+ [0-9.]+x1\]$/) rows = 1  # the divider ends the header
        # The grid is rows only (shell prompt, host name, cursor), with or without a divider.
        if ($0 ~ /key=[^ ]*terminal\.grid /) { body = depth; rows = 1 }
        print; next
      }
      body = -1; rows = 0
      if ($0 ~ /key=[^ ]*terminal\.body /) { body = depth }
      print
    }
    BEGIN { body = -1; rows = 0 }'
}

# Render one scene with an environment built from nothing: API keys, locale, time zone, shell,
# user name, temporary directory and `LUMEN_*` settings of the caller all change what is drawn.
# Only what a Linux runner needs to open its GPU is passed on.
render() {
  local home="$1" name
  shift
  local pass=()
  for name in DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR LD_LIBRARY_PATH LIBGL_ALWAYS_SOFTWARE \
    MESA_LOADER_DRIVER_OVERRIDE VK_ICD_FILENAMES VK_DRIVER_FILES WGPU_BACKEND \
    WGPU_ADAPTER_NAME; do
    [ -z "${!name:-}" ] || pass+=("$name=${!name}")
  done
  mkdir -p "$home/tmp"
  (cd "$WS" && timeout_run env -i ${pass[@]+"${pass[@]}"} \
    HOME="$home" LUMEN_HOME="$home" TMPDIR="$home/tmp" LUMEN_SEED_DATA=1 LUMEN_FONTS=bundled \
    PATH=/usr/bin:/bin:/usr/sbin:/sbin SHELL=/bin/sh USER=gate LOGNAME=gate \
    LANG=en_US.UTF-8 TZ=UTC TERM=xterm-256color "$BIN" "$@" >/dev/null)
}

# Worker mode: render one scene and write its hash line (plus the raw PNG/tree for
# mismatch artifacts) into GATE_OUT.
if [ "${1:-}" = "__render" ]; then
  scene="$2"
  BIN="${GATE_BIN:?}"
  WS="${GATE_WS:?}"
  OUT="${GATE_OUT:?}"
  # One directory per scene with a fixed name: several panes print this path, and the
  # width of random characters would move the pixels from run to run. Scenes render in
  # parallel, but never the same scene twice at once.
  home="${GATE_HOME:?}-$scene"
  rm -rf "$home"
  mkdir -p "$home"
  png="$home/out.png"
  tree="$home/tree.txt"
  status=0
  hash=""
  if [ "${GATE_STRUCTURE:-0}" = 1 ] || is_tree_scene "$scene"; then
    render "$home" --scene "$scene" --tree "$tree" --size 1512x948 --scale 2 || status=$?
    if [ -f "$tree" ]; then
      hash="$(normalise_tree "$tree" "$home" | shasum | cut -c1-40)"
      cp "$tree" "$OUT/$scene.tree" 2>/dev/null || true
    fi
  else
    render "$home" --scene "$scene" --snap "$png" --size 1512x948 --scale 2 || status=$?
    if [ -f "$png" ]; then
      hash="$(shasum "$png" | cut -c1-40)"
      cp "$png" "$OUT/$scene.png" 2>/dev/null || true
    fi
  fi
  [ -n "$hash" ] || hash="render-failed-$status"
  printf '%s %s\n' "$scene" "$hash" >"$OUT/$scene.hash"
  rm -rf "$home"
  exit 0
fi

MODE="${1:-check}"
STRUCTURE=0
case "$MODE" in
  record | check) BASELINE="$ROOT/tests/pixel-gate-baseline.txt" ;;
  record-structure | check-structure)
    MODE="${MODE%-structure}"
    STRUCTURE=1
    BASELINE="$ROOT/tests/pixel-gate-structure-baseline.txt"
    ;;
  *) echo "usage: $0 record|check|record-structure|check-structure [BASELINE]" >&2; exit 2 ;;
esac
BASELINE="${2:-$BASELINE}"
ARTIFACTS="${CARGO_TARGET_DIR:-$ROOT/target}/pixel-gate"
[ "$MODE" = record ] || [ -s "$BASELINE" ] || {
  echo "gate: no baseline at $BASELINE (record it on a clean main first)" >&2
  exit 1
}
cd "$ROOT"
build_lumen

# Every scene from the state builder tables: one table per area in scenes/<area>.rs.
SCENES=()
SCENE_DIR="$ROOT/crates/lumen-state/src/scenes"
while IFS= read -r scene; do
    [ -n "$scene" ] && SCENES+=("$scene")
done < <(sed -n '/^pub(super) const SCENES:/,/^\];/p' "$SCENE_DIR"/*.rs \
    | sed -nE 's/^    \("([^"]+)".*/\1/p' | awk '!seen[$0]++')
if [ "${#SCENES[@]}" -eq 0 ]; then
  echo "gate: no scenes found in crates/lumen-state/src/scenes/" >&2
  exit 2
fi

# A structure run works in a folder of its own, so runs cannot meet. A pixel run cannot: paths are
# on screen, and random characters in them would move the pixels. Those runs share fixed names
# and wait for each other. GATE_WORKSPACE, GATE_LOCK and GATE_HOME_PREFIX move the names (a stress
# run beside another gate); pixel hashes then match only a baseline recorded under the same ones.
#
# The name is made like one of mktemp, from digits of one width: some scenes wrap this path.
RUN=""
until [ -n "$RUN" ]; do
  digits="$(od -An -N16 -tu8 /dev/urandom | tr -dc 2-9 | cut -c1-6)"
  [ "${#digits}" -eq 6 ] || continue
  if mkdir -m 700 "/tmp/lgate-$digits" 2>/dev/null; then RUN="/tmp/lgate-$digits"; fi
done
LOCK=""
if [ "$STRUCTURE" = 1 ]; then
  WS="$RUN/lumen-gate-ws"
  GATE_HOME="$RUN/lg"
else
  LOCK="${GATE_LOCK:-/tmp/lumen-gate.lock}"
  until mkdir "$LOCK" 2>/dev/null; do
    # Reclaim a lock older than 15 minutes (crashed run).
    if [ -n "$(find "$LOCK" -maxdepth 0 -mmin +15 2>/dev/null)" ]; then rmdir "$LOCK" 2>/dev/null || true; fi
    sleep 2
  done
  WS="${GATE_WORKSPACE:-/tmp/lumen-gate-ws}"
  GATE_HOME="/tmp/${GATE_HOME_PREFIX:-lg}"
fi
export GATE_HOME
TMP_OUT="$(mktemp -d "${TMPDIR:-/tmp}/lumen-gate-out-XXXXXX")"
RETRY_OUT="$TMP_OUT/retry"
mkdir "$RETRY_OUT"
cleanup() {
  rm -rf "$WS" "$WS.bin" "$TMP_OUT" "$RUN"
  [ -z "$LOCK" ] || rmdir "$LOCK" 2>/dev/null || true
}
trap cleanup EXIT

rm -rf "$WS" && mkdir -p "$WS/src" "$WS/docs" "$WS/crates/framework/src" "$WS/docs/guide" "$WS/scene-workspace" "$WS/crates/lumen-editor/src" "$WS/crates/lumen-editor/tests/fixtures"
printf '# gate\n' >"$WS/README.md"
printf 'fn main() {}\n' >"$WS/src/main.rs"
printf '[package]\nname = "gate"\n' >"$WS/Cargo.toml"
printf 'notes\n' >"$WS/docs/notes.md"
# Files the viewer and editor scenes open: small and deterministic so file jobs never
# race the snapshot and the rendered buffer content is covered by the hash.
printf 'pub fn gate() -> u32 {\n    let a = 1;\n    let b = 2;\n    a + b\n}\n' \
  >"$WS/crates/framework/src/lib.rs"
printf '# Files\n\nThe gate workspace is fixed.\n' >"$WS/docs/guide/files.md"
cat >"$WS/crates/lumen-editor/src/fold.rs" <<'RS'
pub fn fold_ranges(lines: &[String]) -> Vec<(usize, usize)> {
    let mut stack = Vec::new();
    let mut ranges = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        for ch in line.chars() {
            if ch == '{' {
                stack.push(index);
            } else if ch == '}'
                && let Some(open) = stack.pop()
            {
                ranges.push((open, index));
            }
        }
    }
    ranges
}

pub fn line_count(text: &str) -> usize {
    text.lines().count()
}
RS
for fixture in photo.jpg photo.webp tiles.gif tiles.png; do
  cp "$ROOT/crates/lumen-editor/tests/fixtures/$fixture" \
    "$WS/crates/lumen-editor/tests/fixtures/$fixture"
done
mkdir -p "$WS/assets"
cp "$ROOT/assets/lumen-mark.svg" "$WS/assets/lumen-mark.svg"

# The Settings screen prints the path of the running binary, so it runs from a fixed one.
rm -rf "$WS.bin" && mkdir -p "$WS.bin"
cp "$BIN" "$WS.bin/lumen"
export GATE_BIN="$WS.bin/lumen" GATE_WS="$WS"
# Each render also gets bundled fonts only (`render` above): text widths, and so every layout
# rect, must not depend on the fonts installed on the machine.
# System tools only: a render must not start the agent CLIs this machine happens to have. Their
# presence changes the pictures, and one still writing into a scene's home breaks its cleanup.
export PATH=/usr/bin:/bin:/usr/sbin:/sbin
export GATE_STRUCTURE="$STRUCTURE"
export GATE_OUT="$TMP_OUT"
# Portable parallel pool: each worker invocation renders one scene. The Skills scenes install and
# delete skills in the shared workspace, so they run one by one after the pool, and what they
# leave behind is removed before anything else renders.
printf '%s\n' "${SCENES[@]}" | awk '!/skills/' | xargs -P "${GATE_JOBS:-4}" -n 1 "$SELF" __render
render_alone() {
  GATE_OUT="$2" "$SELF" __render "$1"
  case "$1" in *skills*) rm -rf "$WS/sources" "$WS/.lumen" ;; esac
}
for scene in "${SCENES[@]}"; do
  case "$scene" in *skills*) render_alone "$scene" "$TMP_OUT" ;; esac
done

# One hash line per scene, in declaration order.
out="$TMP_OUT/result"
for scene in "${SCENES[@]}"; do
  cat "$TMP_OUT/$scene.hash" 2>/dev/null || printf '%s \n' "$scene"
done >"$out"

if [ "$MODE" = record ]; then
  mkdir -p "$(dirname "$BASELINE")"
  cp "$out" "$BASELINE"
  echo "recorded ${#SCENES[@]} scenes -> $BASELINE"
  exit 0
fi

# Scenes that differ from a recorded hash are rendered again: a match on a later attempt is
# reported as unstable, a lasting difference keeps its render in ARTIFACTS.
rm -rf "$ARTIFACTS"
mismatches=()
while read -r scene expected hash; do
  if [ "$expected" != missing ]; then
    for attempt in $(seq 2 "${GATE_ATTEMPTS:-3}"); do
      rm -f "$RETRY_OUT/$scene".*
      render_alone "$scene" "$RETRY_OUT"
      hash="$(awk '{print $2}' "$RETRY_OUT/$scene.hash" 2>/dev/null || true)"
      if [ "$hash" = "$expected" ]; then
        echo "gate: unstable scene $scene (matched on attempt $attempt)" >&2
        awk -v s="$scene" -v h="$hash" '$1 == s { $2 = h } { print $1 " " $2 }' "$out" >"$out.new"
        mv "$out.new" "$out"
        break
      fi
    done
  fi
  [ "$hash" != "$expected" ] || continue
  mismatches+=("$scene")
  mkdir -p "$ARTIFACTS"
  for dir in "$TMP_OUT" "$RETRY_OUT"; do
    for file in "$dir/$scene.png" "$dir/$scene.tree"; do
      [ ! -f "$file" ] || cp "$file" "$ARTIFACTS/"
    done
  done
  printf '%s expected=%s actual=%s\n' "$scene" "$expected" "$hash" >>"$ARTIFACTS/mismatches.txt"
done < <(awk 'NR == FNR { want[$1] = $2; next }
  !($1 in want) || want[$1] != $2 { print $1, ($1 in want ? want[$1] : "missing"), $2 }' "$BASELINE" "$out")

if diff -u "$BASELINE" "$out"; then
  echo "gate: all ${#SCENES[@]} scenes identical"
else
  echo "gate: MISMATCH in ${#mismatches[@]} scene(s): ${mismatches[*]:-}" >&2
  [ ! -f "$ARTIFACTS/mismatches.txt" ] || echo "gate: rendered outputs -> $ARTIFACTS" >&2
  exit 1
fi
