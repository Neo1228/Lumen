#!/usr/bin/env bash
# Allocation/time probe for the framework hot paths (tools/alloc-probe, release, offline).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_HOME="${CARGO_HOME:-$root/.local/cargo}"
cargo="${CARGO:-$root/.local/toolchain/bin/cargo}"
export PATH="$root/.local/toolchain/bin:$PATH"
cp -n "$root/Cargo.lock" "$root/tools/alloc-probe/Cargo.lock" 2>/dev/null || true
exec "$cargo" run --offline --release --manifest-path "$root/tools/alloc-probe/Cargo.toml" \
  --target-dir "${CARGO_TARGET_DIR:-/tmp/alloc-probe-target}"
