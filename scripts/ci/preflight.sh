#!/usr/bin/env bash
# The CI gates, run locally in one command. Every step runs; the summary lists what failed.
#
#   scripts/ci/preflight.sh                 all steps
#   scripts/ci/preflight.sh clippy windows  only the named steps
#   scripts/ci/preflight.sh --list          the step names
#
# Steps: fmt guards portability clippy rustdoc tests doctests deny machete structure
# windows linux (docs/development/testing.md says what each one stands in for).
#
# Env: LOCKED=0 drops --locked, OFFLINE=0 drops --offline (default when .local/toolchain
# exists; `cargo deny` then also refreshes the advisory database).
# shellcheck disable=SC2329 # the step_ functions and their helpers are called by name
set -uo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT" || exit 2
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"

use_local_toolchain
LOCKED="${LOCKED:-1}"
cargo_flags
fix_tmpdir

ALL=(fmt guards portability clippy rustdoc tests doctests deny machete structure windows linux)
CROSS="$ROOT/target/preflight"
WINDOWS=x86_64-pc-windows-msvc
LINUX=x86_64-unknown-linux-gnu
# Linux system libraries whose headers and pkg-config files a Mac does not have.
LINUX_BLOCKERS='alsa-sys|libspa-sys|pipewire-sys'

need() {
  command -v "$1" >/dev/null 2>&1 || { echo "$1 is not installed" >&2; return 1; }
}

# Stand-ins for the C tools of another system: clippy only needs the outputs to exist.
stubs() {
  mkdir -p "$CROSS/stub" || return 1
  cat >"$CROSS/stub/stub-cc" <<'EOF'
#!/bin/sh
# Preprocessing is real (build scripts read it); compiling only creates the object file.
# cc-rs asks "-?" to tell cl.exe apart; only the Windows stand-in may say yes.
for a in "$@"; do
  [ "$a" = -E ] && exec clang "$@"
  [ "$a" = '-?' ] && [ "${PREFLIGHT_MSVC:-0}" != 1 ] && exit 1
done
prev=
for a in "$@"; do
  [ "$prev" = -o ] && : >"$a"
  case "$a" in
    -Fo* | /Fo*) : >"${a#???}" ;;
    -o?*) : >"${a#-o}" ;;
  esac
  prev=$a
done
exit 0
EOF
  cat >"$CROSS/stub/stub-ar" <<'EOF'
#!/bin/sh
for a in "$@"; do
  case "$a" in
    -out:* | /OUT:* | -OUT:* | /out:*) : >"${a#*:}" ;;
    *.a | *.lib) [ -e "$a" ] || : >"$a" ;;
  esac
done
exit 0
EOF
  # shellcheck disable=SC2016
  printf '#!/bin/sh\nprev=\nfor a in "$@"; do [ "$prev" = -o ] && : >"$a"; prev=$a; done\n' >"$CROSS/stub/nasm"
  chmod +x "$CROSS/stub/stub-cc" "$CROSS/stub/stub-ar" "$CROSS/stub/nasm"
}

# Clippy for another target with the stub C tools. $1 is the triple, the rest picks packages.
cross_clippy() {
  local triple=$1 under msvc
  shift
  under=${triple//-/_}
  if [ ! -d "$(rustc --print sysroot)/lib/rustlib/$triple" ]; then
    echo "the $triple standard library is missing (rustup target add $triple)" >&2
    return 1
  fi
  stubs || return 1
  case "$triple" in *-msvc) msvc=1 ;; *) msvc=0 ;; esac
  env PATH="$CROSS/stub:$PATH" PREFLIGHT_MSVC="$msvc" \
    "CC_$under=$CROSS/stub/stub-cc" "CXX_$under=$CROSS/stub/stub-cc" "AR_$under=$CROSS/stub/stub-ar" \
    CARGO_TARGET_DIR="$CROSS" \
    cargo clippy ${FLAGS[@]+"${FLAGS[@]}"} --target "$triple" --all-targets "$@" -- -D warnings
}

step_fmt() { cargo fmt --all --check; }
# ui_guards.sh runs scripts/check_docs.sh.
step_guards() { scripts/ci/ui_guards.sh --static && scripts/ci/file_size_ratchet.sh && python3 scripts/ci/store_read_guard.py && scripts/ci/function_size_ratchet.sh && scripts/retro_guards.sh && scripts/ci/arch_check.sh; }
step_portability() {
    scripts/ci/test_portability.py && scripts/ci/test_plan.py check &&
        python3 -B -m unittest discover -s scripts/ci -p '*_test.py' &&
        python3 scripts/ci/quarantine_check.py && scripts/ci/workspace_cache_test.py
}
step_clippy() { cargo clippy ${FLAGS[@]+"${FLAGS[@]}"} --workspace --all-targets -- -D warnings; }
step_rustdoc() { RUSTDOCFLAGS="-D warnings" cargo doc ${FLAGS[@]+"${FLAGS[@]}"} --workspace --no-deps; }
# Tests run under a fresh temp root that is removed afterwards, so a test killed on timeout (whose
# drop guards never run) leaves nothing behind.
step_tests() {
  local run status
  need cargo-nextest || return 1
  scripts/ci/prune_build.sh
  python3 scripts/ci/local_disk.py free --min-gb 30 || return 1
  run=$(mktemp -d "${TMPDIR:-/tmp}/lumen-run.XXXXXX") || return 1
  TMPDIR="$run" LUMEN_FONTS=bundled \
    scripts/ci/host_guard.sh ${FLAGS[@]+"${FLAGS[@]}"} --workspace --profile ci --no-fail-fast
  status=$?
  rm -rf "$run"
  return "$status"
}
step_doctests() { cargo test ${FLAGS[@]+"${FLAGS[@]}"} --workspace --doc; }
step_deny() {
  local offline=()
  [ "${OFFLINE:-0}" = 1 ] && offline=(--offline)
  need cargo-deny && cargo deny ${offline[@]+"${offline[@]}"} -L error check
}
step_machete() { need cargo-machete && cargo machete; }
step_structure() { scripts/ci/prune_build.sh && scripts/regression_gate.sh check-structure; }

step_windows() {
  # Windows finds its TLS in the system; a cross build only needs the stubbed C tools.
  scripts/ci/prune_build.sh "$CROSS" && cross_clippy "$WINDOWS" --workspace
}

step_linux() {
  local prefix name checked=() skipped=()
  # openssl-sys reads headers even for a type check; any OpenSSL 3 prefix serves.
  prefix=${X86_64_UNKNOWN_LINUX_GNU_OPENSSL_DIR:-}
  if [ -z "$prefix" ]; then
    for prefix in /opt/homebrew/opt/openssl@3 /usr/local/opt/openssl@3 /usr; do
      [ -f "$prefix/include/openssl/opensslv.h" ] && break
    done
  fi
  [ -f "$prefix/include/openssl/opensslv.h" ] || {
    echo "no OpenSSL 3 headers: set X86_64_UNKNOWN_LINUX_GNU_OPENSSL_DIR" >&2
    return 1
  }
  while IFS= read -r name; do
    # Captured first: `grep -q` would close the pipe and fail the whole pipeline.
    local tree
    tree=$(cargo tree ${FLAGS[@]+"${FLAGS[@]}"} -p "$name" --target "$LINUX" -e normal,build,dev --prefix none) || return 1
    if grep -Eq "^($LINUX_BLOCKERS) " <<<"$tree"; then
      skipped+=("$name")
    else
      checked+=(-p "$name")
    fi
  done < <(cargo metadata ${FLAGS[@]+"${FLAGS[@]}"} --no-deps --format-version 1 |
    python3 -c 'import json,sys; print("\n".join(p["name"] for p in json.load(sys.stdin)["packages"]))')
  [ ${#checked[@]} -gt 0 ] || { echo "no crate to check" >&2; return 1; }
  echo "not checked for Linux here (need $LINUX_BLOCKERS headers): ${skipped[*]:-none}"
  X86_64_UNKNOWN_LINUX_GNU_OPENSSL_DIR="$prefix" cross_clippy "$LINUX" "${checked[@]}"
}

STEPS=()
for arg in "$@"; do
  case "$arg" in
    --list) printf '%s\n' "${ALL[@]}"; exit 0 ;;
    -h | --help) sed -n '2,12p' "$0"; exit 0 ;;
    *)
      declare -F "step_$arg" >/dev/null || { echo "unknown step: $arg" >&2; exit 2; }
      STEPS+=("$arg")
      ;;
  esac
done
[ ${#STEPS[@]} -gt 0 ] || STEPS=("${ALL[@]}")

SUMMARY=()
failed=0
for step in "${STEPS[@]}"; do
  printf '\n==> %s\n' "$step"
  started=$SECONDS
  if "step_$step"; then
    result=ok
  else
    result=FAILED
    failed=1
  fi
  SUMMARY+=("$(printf '%-12s %-6s %4ss' "$step" "$result" $((SECONDS - started)))")
done

printf '\npreflight:\n'
printf '  %s\n' "${SUMMARY[@]}"
exit "$failed"
