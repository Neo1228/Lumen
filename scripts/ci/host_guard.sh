#!/usr/bin/env bash
# Run the test suite and fail when it touches the machine it runs on: a write into the home folder,
# a call to an installed tool that holds an account or reaches the network, a device or the
# desktop (test builds refuse both, crates/common/src/host.rs; this catches what gets around it),
# or anything left behind: a process still running, a temporary file or folder not removed, or a
# branch, worktree, ref or file of this checkout changed.
#
#   scripts/ci/host_guard.sh [cargo nextest run arguments...]
#   (default arguments: --workspace --profile ci --no-fail-fast)
#   scripts/ci/host_guard.sh --strays
#     only report orphaned processes of earlier test runs of this checkout; ends nothing
#
# The run gets an empty HOME, a fresh temporary folder and logging stand-ins for the tools first on
# PATH; each test process gets a folder of its own inside the temporary folder. Processes the run
# left behind are reported and then ended; no other process is ever signalled.
# LUMEN_GUARD_SCRATCH_IN names the parent of the run's temporary folder (default /tmp).
#
# macOS and Linux. Windows would need the run inside a job object (to find and end processes, as
# neither working folder nor environment of another process is readable), a .cmd test runner that
# sets TEMP and TMP per test, and these checks in PowerShell.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"
cd "$ROOT"
# Part of the name of every run's temporary folder, so an orphan still tells which checkout it is from.
CHECKOUT="$(printf '%s' "$ROOT" | cksum | awk '{print $1}')"

# One line per fact about each process of this user: "pid ppid command and environment" and
# "pid - path" for the working folder and the marker file every test process holds open (fd 198).
processes() {
  if [ -d /proc/self/fd ]; then
    ps -u "$(id -u)" -ww -o pid=,ppid=,args= 2>/dev/null || true
    { ls -l /proc/[0-9]*/cwd /proc/[0-9]*/fd/198 2>/dev/null || true; } |
      sed -n 's|.* /proc/\([0-9]*\)/[^ ]* -> \(.*\)$|\1 - \2|p'
    { grep -a -H -e 'lumen-' -e 'hlts-' /proc/[0-9]*/environ 2>/dev/null || true; } |
      tr '\0' ' ' | sed -n 's|^/proc/\([0-9]*\)/environ:|\1 - |p'
  else
    ps -axww -E -o pid=,ppid=,command= 2>/dev/null || true
    { lsof -w -n -P -a -u "$(id -u)" -d cwd,198 -Fpn 2>/dev/null || true; } |
      awk '/^p/ { pid = substr($0, 2) } /^n/ { print pid " - " substr($0, 2) }'
  fi
}

# "pid ppid folder command" for each process that points at a folder matching the regex $1.
pointing_at() {
  PATTERN="$1" awk '
    $2 != "-" { parent[$1] = $2; line = $0; sub(/^ *[0-9]+ +[0-9]+ +/, "", line); command[$1] = line }
    !($1 in folder) && match($0, ENVIRON["PATTERN"]) { folder[$1] = substr($0, RSTART, RLENGTH) }
    END {
      for (pid in folder) if (pid in command)
        print pid, parent[pid], folder[pid], substr(command[pid], 1, 160)
    }' <<<"$(processes)"
}

# Orphans (parent 1) in a test folder of this checkout: one of an earlier guard run, or one inside
# the checkout itself. A folder whose test process still runs is a live test, not an orphan.
strays() {
  local root_regex pattern pid parent folder command owner
  root_regex="$(printf '%s' "$ROOT" | sed 's/[][\.*^$+?(){}|]/\\&/g')"
  pattern="lumen-guard-$CHECKOUT\\.[A-Za-z0-9]+/[th]/[0-9x]+"
  pattern="$pattern|$root_regex/[^ ]*(lumen|hlts)-[A-Za-z0-9._-]*-[0-9][0-9]+[A-Za-z0-9._-]*"
  pointing_at "$pattern" | while read -r pid parent folder command; do
    [ "$parent" = 1 ] || continue
    owner="$(printf '%s' "$folder" |
      sed -n -e 's|.*/[th]/\([0-9]*\)x*$|\1|p' -e 's|.*-\([0-9]*\)-[0-9]*-[0-9]*$|\1|p')"
    if [ -n "$owner" ] && kill -0 "$owner" 2>/dev/null; then continue; fi
    echo "$pid $command (in $folder)"
  done
}

if [ "${1:-}" = --strays ]; then
  found="$(strays)"
  [ -z "$found" ] && exit 0
  echo "host guard: orphaned test processes of this checkout (end them yourself):" >&2
  printf '%s\n' "$found" >&2
  exit 1
fi
[ $# -gt 0 ] || set -- --workspace --profile ci --no-fail-fast

# HOME and the stand-ins must lie outside the scratch folders, or test builds would accept them.
TEMP="${TMPDIR:-/tmp}"
case "$ROOT/" in
  /tmp/* | /private/tmp/* | "${TEMP%/}"/*)
    echo "host guard: the checkout must not be inside a temporary folder: $ROOT" >&2
    exit 2
    ;;
esac
GUARD="$ROOT/target/host-guard"
rm -rf "$GUARD"
mkdir -p "$GUARD/home" "$GUARD/bin"
SCRATCH="$(mktemp -d "${LUMEN_GUARD_SCRATCH_IN:-/tmp}/lumen-guard-$CHECKOUT.XXXXXX")"
# t/<id>: a test's temporary folder; h/<id>: its marker file; n/<id>: its name.
mkdir "$SCRATCH/t" "$SCRATCH/h" "$SCRATCH/n"
# Only this run's test processes and what they started point into these two folders.
OURS="$(basename "$SCRATCH" | sed 's/\./\\./g')/[th]/[0-9x]+"

# End every process of this run. Looks again each round: a dying shell may have started another.
end_processes() {
  local pids round
  for round in 1 2 3 4 5; do
    pids="$(pointing_at "$OURS" | awk '{print $1}')"
    [ -n "$pids" ] || return 0
    # shellcheck disable=SC2086
    if [ "$round" = 1 ]; then kill -TERM $pids 2>/dev/null || true; else kill -KILL $pids 2>/dev/null || true; fi
    sleep 0.2
  done
}
cleanup() {
  [ -n "${checked:-}" ] || end_processes
  rm -rf "$SCRATCH" 2>/dev/null || { chmod -R u+rwx "$SCRATCH" && rm -rf "$SCRATCH"; }
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

CALLS="$GUARD/calls.log"
cat >"$GUARD/bin/stand-in" <<EOF
#!/bin/sh
printf '%s | %s %s\n' "\${NEXTEST_TEST_NAME:-?}" "\${0##*/}" "\$(printf '%s' "\$*" | tr '\n' ' ' | cut -c1-160)" >>"$CALLS"
exit 127
EOF
chmod +x "$GUARD/bin/stand-in"
for tool in claude codex gemini opencode omp pi gh glab adb emulator npx npm ssh scp tailscale \
  security secret-tool osascript open xdg-open pbcopy pbpaste afplay paplay say screencapture \
  docker defaults gsettings notify-send gdbus dbus-send xdotool login-shell \
  git-credential-osxkeychain git-credential-manager git-credential-libsecret \
  git-credential-store git-credential-cache; do
  ln -s stand-in "$GUARD/bin/$tool"
done

# nextest starts each test process through this (a target runner). It lives in the scratch folder
# because nextest splits the runner setting at spaces.
{
  echo '#!/bin/bash'
  printf 'scratch=%q\n' "$SCRATCH"
  cat <<'EOF'
# The system shell drops DYLD_ variables; nextest keeps a copy.
[ -z "${NEXTEST_DYLD_FALLBACK_LIBRARY_PATH:-}" ] ||
  export DYLD_FALLBACK_LIBRARY_PATH="$NEXTEST_DYLD_FALLBACK_LIBRARY_PATH"
for arg in "$@"; do [ "$arg" != --list ] || exec "$@"; done
id=$$
while [ -e "$scratch/n/$id" ]; do id="${id}x"; done
printf '%s %s\n' "${NEXTEST_BINARY_ID:-}" "${NEXTEST_TEST_NAME:-?}" >"$scratch/n/$id"
mkdir "$scratch/t/$id"
exec 198>"$scratch/h/$id"
TMPDIR="$scratch/t/$id" exec "$@"
EOF
} >"$SCRATCH/test-runner"
chmod +x "$SCRATCH/test-runner"
host="$(rustc -vV | sed -n 's/^host: //p')"
export "CARGO_TARGET_$(printf '%s' "$host" | tr 'a-z.-' 'A-Z__')_RUNNER=$SCRATCH/test-runner"

# What the suite could change in this checkout without git: the files of this worktree. Other
# worktrees are other people's work.
files_state() {
  git -C "$ROOT" diff --cached --raw --no-abbrev
  git -C "$ROOT" -c core.quotePath=false ls-files -m -o --exclude-standard | sort -u |
    while IFS= read -r file; do
      printf '%s %s\n' "$(git -C "$ROOT" hash-object -- "$file" 2>/dev/null || echo gone)" "$file"
    done
}
refs_state() { git -C "$ROOT" for-each-ref --format='%(refname) %(objectname)'; }
worktrees_state() { git -C "$ROOT" worktree list --porcelain | sed -n 's/^worktree //p'; }
checkout=""
if git -C "$ROOT" rev-parse --git-dir >/dev/null 2>&1; then
  checkout=1
  files_state >"$GUARD/files.before"
  refs_state >"$GUARD/refs.before"
  worktrees_state >"$GUARD/worktrees.before"
fi

# The toolchain keeps its own folders once HOME moves.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"
export RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export PATH="$GUARD/bin:$PATH"
export HOME="$GUARD/home" TMPDIR="$SCRATCH" SHELL="$GUARD/bin/login-shell"
# git finds its own helpers before PATH, so name the stand-in as the only credential helper.
export GIT_TERMINAL_PROMPT=0 GIT_CONFIG_COUNT=2 \
  GIT_CONFIG_KEY_0=credential.helper GIT_CONFIG_VALUE_0='' \
  GIT_CONFIG_KEY_1=credential.helper GIT_CONFIG_VALUE_1="$GUARD/bin/git-credential-store"
unset LUMEN_TEST_REAL_HOST LUMEN_CHROME_E2E
# The Linux graphics driver caches compiled shaders under HOME; that is not the suite's write.
export MESA_SHADER_CACHE_DISABLE=true

# Every git the suite starts records its repository, command and test here.
TRACE="$GUARD/git-trace.jsonl"
status=0
GIT_TRACE2_EVENT="$TRACE" GIT_TRACE2_EVENT_NESTING=1 GIT_TRACE2_ENV_VARS=NEXTEST_TEST_NAME \
  cargo nextest run "$@" || status=$?
ran=$SECONDS

# What the end check finds goes to the terminal and to a file: the report of a CI run reads it.
# The file is outside the guard folder, which the next run of the guard empties.
FINDINGS="${LUMEN_GUARD_FINDINGS:-$ROOT/target/host-guard-findings.txt}"
found() { tee -a "$FINDINGS" >&2; }

if [ -s "$CALLS" ]; then
  echo "host guard: the suite called installed tools:" | found
  sort "$CALLS" | uniq -c | found
  status=1
fi
# Writes into HOME itself, and into the stand-in a test build uses for the default home.
written="$(
  find "$GUARD/home" -mindepth 1
  find "$SCRATCH/t" -maxdepth 5 -path '*/lumen-test-home-*'
)"
if [ -n "$written" ]; then
  echo "host guard: the suite wrote into the home folder (first 50 paths):" | found
  printf '%s\n' "$written" | head -n 50 | found
  status=1
fi

# The test a folder of this run belongs to, from the id in its path.
test_of() { cat "$SCRATCH/n/$1" 2>/dev/null || echo '?'; }

# Processes still running. A helper that is just ending gets a moment first.
left="$(pointing_at "$OURS")"
if [ -n "$left" ]; then
  sleep 2
  left="$(pointing_at "$OURS")"
fi
if [ -n "$left" ]; then
  echo "host guard: processes the suite left running (ended now):" | found
  while read -r pid _ folder command; do
    printf '  %s | pid %s: %s\n' "$(test_of "${folder##*/}")" "$pid" "$command"
  done <<<"$left" | sort | found
  status=1
fi
end_processes
checked=1

# Temporary files and folders still there.
entries="$(find "$SCRATCH/t" -mindepth 2 -maxdepth 2 ! -name 'lumen-test-home-*' | sort)"
if [ -n "$entries" ]; then
  echo "host guard: the suite left $(wc -l <<<"$entries" | tr -d ' ') temporary entries. By name:" | found
  sed -e 's|.*/||' -e 's/-[0-9][0-9-]*.*$//' <<<"$entries" | sort | uniq -c | sort -rn | head -n 30 | found
  while IFS= read -r entry; do
    id="${entry%/*}"
    holds="$(find "$entry" -mindepth 1 2>/dev/null | head -n 4 | while IFS= read -r file; do
      printf ' %s' "${file#"$entry"/}"
    done || true)"
    printf '  %s | %s%s\n' "$(test_of "${id##*/}")" "${entry##*/}" "${holds:+ (holds$holds)}"
  done <<<"$entries" >"$GUARD/left.txt"
  echo "host guard: by test (first 50; all in target/host-guard/left.txt):" | found
  head -n 50 "$GUARD/left.txt" | found
  status=1
fi

if [ -n "$checkout" ]; then
  # git commands of the suite that write, run in a worktree of this checkout.
  wrote="$(
    [ ! -f "$TRACE" ] || WORKTREES="$(cat "$GUARD/worktrees.before")" awk '
      function field(key,   at) {
        if (!match($0, "\"" key "\":\"([^\"\\\\]|\\\\.)*\"")) return ""
        return substr($0, RSTART + length(key) + 4, RLENGTH - length(key) - 5)
      }
      # Whether the arguments after the subcommand change anything.
      function writes(name, args, n,   i, a, positional, listing) {
        if (name ~ /^(add|am|apply|checkout|cherry-pick|clean|commit|fetch|gc|init|merge|mv|pull|push|rebase|reset|restore|revert|rm|switch|update-ref|prune|repack|maintenance|notes|replace|read-tree)$/) return 1
        for (i = 1; i <= n; i++) {
          a = args[i]
          if (a !~ /^-/) positional++
          if (a ~ /^(--list|--contains|--merged|--no-merged|--points-at|--get|--get-all|--get-regexp|-l|list|get)$/) listing = 1
        }
        if (name == "branch" || name == "tag") {
          for (i = 1; i <= n; i++) if (args[i] ~ /^(-d|-D|-m|-M|--delete|--move|--copy|--unset-upstream|--set-upstream-to.*)$/) return 1
          return positional && !listing
        }
        if (name == "config") {
          for (i = 1; i <= n; i++) if (args[i] ~ /^(--unset.*|--add|--replace-all|--remove-section|--rename-section|unset|set)$/) return 1
          return positional > 1 && !listing
        }
        if (name == "stash") return args[1] !~ /^(list|show)$/
        if (name == "worktree") return args[1] != "list"
        if (name == "remote") return args[1] ~ /^(add|remove|rm|rename|set-url|set-head|prune|update)$/
        if (name == "symbolic-ref") return positional > 1 || args[1] ~ /^(-d|--delete)$/
        if (name == "reflog") return args[1] ~ /^(expire|delete)$/
        return 0
      }
      BEGIN { split(ENVIRON["WORKTREES"], list, "\n"); for (i in list) ours[list[i]] = 1 }
      /"event":"start"/ {
        line = $0; sub(/.*"argv":\["/, "", line); sub(/"\].*/, "", line); argv[field("sid")] = line
      }
      /"event":"def_repo"/ { tree = field("worktree"); if (tree in ours) repo[field("sid")] = tree }
      /"event":"def_param"/ && /"NEXTEST_TEST_NAME"/ { test[field("sid")] = field("value") }
      /"event":"cmd_name"/ { name[field("sid")] = field("name") }
      END {
        for (sid in repo) {
          total = split(argv[sid], words, "\",\"")
          n = 0; seen = 0; delete args
          for (i = 2; i <= total; i++) {
            if (seen) args[++n] = words[i]
            else if (words[i] == name[sid]) seen = 1
          }
          if (writes(name[sid], args, n)) {
            command = argv[sid]; gsub(/","/, " ", command)
            print (sid in test ? test[sid] : "?") " | " substr(command, 1, 200) " (in " repo[sid] ")"
          }
        }
      }' "$TRACE" | sort | uniq -c
  )"
  # Without the trace (a child with a cleared environment): refs written as the tests' own
  # identity, and worktrees that lie in this run's scratch folder. Refs others changed while
  # the suite ran carry their own names.
  refs_state >"$GUARD/refs.after"
  refs="$(
    { comm -13 <(sort "$GUARD/refs.before") <(sort "$GUARD/refs.after") || true; } |
      while read -r ref _; do
        if git -C "$ROOT" log -g -1 --format=%ge "$ref" -- 2>/dev/null | grep -q '@lumen\.invalid$'; then
          echo "$ref"
        fi
      done
  )"
  worktrees="$(worktrees_state | grep -F "/$(basename "$SCRATCH")/" || true)"
  files="$(comm -13 <(sort "$GUARD/files.before") <(files_state | sort))"
  if [ -n "$wrote$refs$worktrees" ]; then
    echo "host guard: the suite changed branches, worktrees or refs of this checkout:" | found
    [ -z "$wrote" ] || printf '%s\n' "$wrote" | found
    [ -z "$refs" ] || sed 's/^/  ref /' <<<"$refs" | found
    [ -z "$worktrees" ] || printf '  worktree %s\n' "$worktrees" | found
    status=1
  fi
  if [ -n "$files" ]; then
    echo "host guard: files of this worktree changed while the suite ran (your own edits count):" | found
    printf '%s\n' "$files" | head -n 50 | found
    status=1
  fi
fi

echo "host guard: end check took $((SECONDS - ran))s"
[ "$status" -eq 0 ] && echo "host guard: nothing left behind, no home writes, no host tool calls"
exit "$status"
