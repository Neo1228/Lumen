#!/usr/bin/env bash
# Opt-in, macOS only: prove the real app exposes its native accessibility tree.
#
# Runs the windowed app with an isolated LUMEN_HOME and seeded data, then reads the tree the way
# VoiceOver does (the macOS accessibility API, through `osascript` and System Events). It checks:
#   1. roles and names: window title, buttons, toggles, tabs, headings, links;
#   2. painted text reaches the tree as static text (chat message paragraphs, code lines);
#   3. a text area reports its name and value;
#   4. actions travel back: AXPress opens Settings, and setting the value of a search field (a
#      field the app owns) changes the app's text.
# AXFocused is deliberately not asserted: the app re-asserts its own focus target (the composer)
# on its own schedule, so whether a focus request from outside sticks depends on timing.
# What it cannot prove: how VoiceOver speaks, orders and navigates these nodes. That needs a
# person with VoiceOver on (see docs/guide/accessibility.md, "Checking with a screen reader").
#
# Needs a logged-in desktop and Accessibility permission for the terminal that runs it
# (System Settings > Privacy & Security > Accessibility). Exits 77 when permission is missing.
#   scripts/ax_check.sh [path/to/lumen]
set -uo pipefail

if [ "$(uname -s)" != "Darwin" ]; then
  echo "ax_check.sh: macOS only"
  exit 77
fi
bin="${1:-target/debug/lumen}"
[ -x "$bin" ] || { echo "ax_check.sh: no executable at $bin (build with cargo build -p lumen)"; exit 2; }
work="$(mktemp -d "${TMPDIR:-/tmp}/lumen-ax.XXXXXX")"
LUMEN_HOME="$work/home" LUMEN_SEED_DATA=1 "$bin" >"$work/app.log" 2>&1 &
pid=$!
cleanup() {
  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  [ -n "${AX_CHECK_KEEP:-}" ] || rm -rf "$work"
}
trap cleanup EXIT

# Both scripts read each element's attributes in two bulk calls (names, values): System Events
# resolves nested elements by name, so a reference to an element that shares its name with a
# sibling can fail or land on the sibling, and the per-attribute form is several times slower.
# One line per element: role, AXIdentifier, title, value, focused (tab separated). Elements System
# Events cannot resolve come out as empty lines and are dropped by `dump`.
cat >"$work/dump.applescript" <<'APPLESCRIPT'
on run argv
  set thePid to (item 1 of argv) as integer
  set outputLines to {}
  tell application "System Events"
    set theProcess to first process whose unix id is thePid
    set theWindow to window 1 of theProcess
    set end of outputLines to "AXWindow" & tab & "" & tab & (name of theWindow) & tab & "" & tab & ""
    set theElements to entire contents of theWindow
    repeat with e in theElements
      set theNames to {}
      set theVals to {}
      try
        set theNames to name of every attribute of e
        set theVals to value of every attribute of e
      end try
      set theRow to ""
      repeat with wanted in {"AXRole", "AXIdentifier", "AXTitle", "AXValue", "AXFocused"}
        set theCell to ""
        repeat with i from 1 to count of theNames
          if item i of theNames is (contents of wanted) then
            try
              set v to item i of theVals
              if v is not missing value then set theCell to v as text
            end try
            exit repeat
          end if
        end repeat
        set theRow to theRow & theCell & tab
      end repeat
      set end of outputLines to theRow
    end repeat
  end tell
  set AppleScript's text item delimiters to linefeed
  return outputLines as text
end run
APPLESCRIPT

# Perform an action or set an attribute on the element with the given AXIdentifier.
cat >"$work/act.applescript" <<'APPLESCRIPT'
on run argv
  set thePid to (item 1 of argv) as integer
  set wanted to item 2 of argv
  set verb to item 3 of argv
  set payload to ""
  if (count of argv) > 3 then set payload to item 4 of argv
  tell application "System Events"
    set theProcess to first process whose unix id is thePid
    set theElements to entire contents of window 1 of theProcess
    repeat with e in theElements
      set ident to ""
      try
        set theNames to name of every attribute of e
        set theVals to value of every attribute of e
        repeat with i from 1 to count of theNames
          if item i of theNames is "AXIdentifier" then
            set ident to item i of theVals
            exit repeat
          end if
        end repeat
      end try
      if ident is wanted then
        if verb is "press" then
          perform action "AXPress" of e
        else if verb is "focus" then
          set focused of e to true
        else if verb is "value" then
          set value of attribute "AXValue" of e to payload
        end if
        return "done"
      end if
    end repeat
  end tell
  return "missing"
end run
APPLESCRIPT

dump() {
  osascript "$work/dump.applescript" "$pid" 2>"$work/dump.err" >"$work/tree.raw" || return 1
  awk -F'\t' 'NF > 1 && ($1 != "" || $2 != "" || $3 != "" || $4 != "")' "$work/tree.raw" >"$work/tree.tsv"
}
act() { osascript "$work/act.applescript" "$pid" "$@" 2>>"$work/act.err"; }

# Wait for the window.
ready=0
for _ in $(seq 1 60); do
  # The first query switches accessibility on and sees only a placeholder; the real tree follows.
  if dump && [ "$(wc -l <"$work/tree.tsv")" -gt 20 ]; then ready=1; break; fi
  if grep -qiE "assistive access|-25211|-1743|not authorized" "$work/dump.err" 2>/dev/null; then
    echo "ax_check.sh: Accessibility permission missing for this terminal"
    cat "$work/dump.err"
    exit 77
  fi
  sleep 0.5
done
[ "$ready" = 1 ] || { echo "ax_check.sh: the window never appeared"; cat "$work/dump.err" "$work/app.log"; exit 2; }
sleep 1
dump
# Static text lives inside list items that share a name, which System Events cannot address; the
# accessibility API itself can, so those checks read the same tree through the probe.
probe=0
if command -v swift >/dev/null 2>&1; then
  AXPROBE_VALUE_LEN=200 swift "$(dirname "$0")/axprobe.swift" "$pid" >"$work/probe.txt" 2>"$work/probe.err" && probe=1
fi

pass=0
fail=0
check() { # description, awk condition on columns $1 role, $2 id, $3 title, $4 value, $5 focused
  local what="$1" cond="$2"
  if awk -F'\t' "$cond { found = 1 } END { exit found ? 0 : 1 }" "$work/tree.tsv"; then
    pass=$((pass + 1)); printf 'ok    %s\n' "$what"
  else
    fail=$((fail + 1)); printf 'FAIL  %s\n' "$what"
  fi
}

probe_check() { # description, grep -E pattern over the probe output
  if grep -qE "$2" "$work/probe.txt"; then
    pass=$((pass + 1)); printf 'ok    %s\n' "$1"
  else
    fail=$((fail + 1)); printf 'FAIL  %s\n' "$1"
  fi
}

count=$(wc -l <"$work/tree.tsv" | tr -d ' ')
echo "elements exposed: $count"
check "window is titled Lumen" '$1 == "AXWindow" && $3 == "Lumen"'
check "sidebar toggle is a named button" '$1 == "AXButton" && $2 == "nav.sidebar_toggle" && $3 == "Toggle sidebar"'
check "rail items are toggles with state" '$1 == "AXCheckBox" && $2 == "rail.workspaces" && $4 == "true"'
check "session tab is exposed" '$2 ~ /^tab\.session\./'
check "section heading is exposed" '$2 == "section.workspaces" && $3 == "Workspaces"'
check "message composer is a text area with a name" '$1 == "AXTextArea" && $2 == "composer" && $3 == "Message composer"'
check "chat transcript is a list" '$2 == "chat.transcript"'
if [ "$probe" = 1 ]; then
  probe_check "chat message paragraph is static text" 'AXStaticText .*val=.*heartbeat'
  probe_check "code block lines are static text" 'AXStaticText .*val=.*QUIET_MS'
  probe_check "composer reports a selection range" 'AXTextArea title=Message composer .*sel=<AXValue'
else
  echo "skip  static text checks (swift is not available)"
fi
check "send button is named" '$1 == "AXButton" && $2 == "ctrl.send" && $3 == "Send"'

# Actions: press, then set a value on a field the app owns.
act rail.settings press >/dev/null
opened=0
for _ in $(seq 1 8); do
  dump
  if awk -F'\t' '$2 == "settings.field.search" { found = 1 } END { exit found ? 0 : 1 }' "$work/tree.tsv"; then
    opened=1; break
  fi
  sleep 0.5
done
if [ "$opened" = 1 ]; then
  pass=$((pass + 1)); echo "ok    AXPress on the Settings rail item opened Settings"
else
  fail=$((fail + 1)); echo "FAIL  AXPress on the Settings rail item opened Settings"
fi
if [ "$opened" = 1 ]; then
  act settings.field.search value "mcp" >/dev/null
  sleep 1
  dump
  check "setting AXValue changed the search field text" '$2 == "settings.field.search" && $4 == "mcp"'
fi

echo "passed: $pass, failed: $fail"
[ "$fail" = 0 ]
