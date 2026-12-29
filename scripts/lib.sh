# shellcheck shell=bash
# Shared by the scripts here: set ROOT, then source. Do not run.

# The project-local toolchain, when this checkout has one.
use_local_toolchain() {
  [ -x "$ROOT/.local/toolchain/bin/cargo" ] || return 0
  export PATH="$ROOT/.local/toolchain/bin:$ROOT/.local/cargo/bin:$PATH"
  export CARGO_HOME="${CARGO_HOME:-$ROOT/.local/cargo}"
}

# FLAGS from LOCKED=1 and OFFLINE=1. OFFLINE defaults to 1 with the local toolchain.
cargo_flags() {
  if [ -x "$ROOT/.local/toolchain/bin/cargo" ]; then OFFLINE="${OFFLINE:-1}"; fi
  FLAGS=()
  if [ "${LOCKED:-0}" = 1 ]; then FLAGS+=(--locked); fi
  if [ "${OFFLINE:-0}" = 1 ]; then FLAGS+=(--offline); fi
}

# BIN: LUMEN_BIN when set, else the debug build of this checkout (built first).
build_lumen() {
  BIN="${LUMEN_BIN:-}"
  [ -z "$BIN" ] || return 0
  use_local_toolchain
  cargo_flags
  cargo build ${FLAGS[@]+"${FLAGS[@]}"} -q -p lumen
  BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug/lumen"
}

# Tests run git in their temp folder and expect no repository around it.
fix_tmpdir() {
  if git -C "${TMPDIR:-/tmp}" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    echo "TMPDIR (${TMPDIR:-/tmp}) is inside a git work tree; using /tmp" >&2
    export TMPDIR=/tmp
  fi
}

# in_batches FN ARG...: FN ARG for every ARG, GATE_JOBS (default 4) at a time.
in_batches() {
  local fn="$1" arg pid pids=() failed=0
  shift
  for arg; do
    "$fn" "$arg" &
    pids+=($!)
    [ "${#pids[@]}" -ge "${GATE_JOBS:-4}" ] || continue
    for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
    pids=()
  done
  for pid in ${pids[@]+"${pids[@]}"}; do wait "$pid" || failed=1; done
  return "$failed"
}

# The workspace version in Cargo.toml.
workspace_version() {
  local version
  version="$(awk '
    /^\[workspace\.package\]/ { inside = 1; next }
    /^\[/ { inside = 0 }
    inside && $1 == "version" { gsub(/"/, "", $3); print $3; exit }
  ' "$ROOT/Cargo.toml")"
  if [[ ! "$version" =~ ^[0-9]+(\.[0-9]+){1,3}([-+][0-9A-Za-z.-]+)?$ ]]; then
    echo "invalid workspace version '$version'" >&2
    return 2
  fi
  printf '%s\n' "$version"
}

# Release builds: the same bytes whatever the checkout and cargo home are called.
reproducible_env() {
  export CARGO_INCREMENTAL=0 ZERO_AR_DATE=1
  export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }--remap-path-prefix=$ROOT=/lumen --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
}
