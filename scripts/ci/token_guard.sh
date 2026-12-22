#!/usr/bin/env bash
# Static twin of the `token_guard` test (apps/lumen/src/view/tests/token_guard.rs): the same
# rules against the same baseline, without a cargo build. Fails when a count rises above the
# baseline or a new file gets one. The test also reports counts that fell below it.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
view="$root/apps/lumen/src/view"
baseline="$view/tests/token_ratchet.txt"

[[ -f "$baseline" ]] || { echo "token guard: missing $baseline" >&2; exit 1; }

files=()
while IFS= read -r file; do
  rel="${file#"$view"/}"
  case "$rel" in
    widgets/* | tests/* | *_tests.rs | theme.rs | brand.rs | shell/window_controls.rs | i18n.rs) ;;
    *) files+=("$file") ;;
  esac
done < <(find "$view" -type f -name '*.rs' | LC_ALL=C sort)

LC_ALL=C awk -v prefix="$view/" '
  function numeric(text) {
    sub(/^[ \t]+/, "", text)
    return text ~ /^[0-9]/
  }
  function second_numeric(text,    i, c, depth) {
    depth = 0
    for (i = 1; i <= length(text); i++) {
      c = substr(text, i, 1)
      if (c == "(" || c == "[" || c == "{") depth++
      else if (c == ")" || c == "]" || c == "}") {
        if (depth == 0) return 0
        depth--
      } else if (c == "," && depth == 0) return numeric(substr(text, i + 1))
    }
    return 0
  }
  function wash_form(text,    head) {
    head = text
    sub(/,.*/, "", head)
    sub(/[ \t]+$/, "", head)
    return head ~ /\.r$/
  }
  function count(pattern, mode, rule,    i, rest, at, after, args) {
    for (i = 1; i <= n; i++) {
      rest = lines[i]
      while ((at = index(rest, pattern)) > 0) {
        after = substr(rest, at + length(pattern))
        args = after
        if (args ~ /^[ \t\r]*$/) args = (i < n) ? lines[i + 1] : ""
        if ((mode == "numeric" && numeric(args)) \
            || (mode == "second" && second_numeric(args)) \
            || (mode == "rgba" && (numeric(args) || wash_form(args))) \
            || mode == "any")
          total[rule]++
        rest = after
      }
    }
  }
  function flush(    i, name, body, rule) {
    if (file == "") return
    split("", total)
    count("Color::rgb(", "numeric", "raw-colour")
    count("Color::rgba(", "rgba", "raw-colour")
    count(".radius(", "numeric", "radius-literal")
    count("El::text(", "second", "font-literal")
    count("El::icon(", "second", "icon-literal")
    count("fg_u8(", "numeric", "alpha-literal")
    count(".button(", "any", "raw-button")
    for (i = 1; i <= n; i++) {
      body = lines[i]
      sub(/^[ \t]+/, "", body)
      sub(/^(pub\(in crate::view\) |pub\(super\) |pub\(crate\) |pub )/, "", body)
      if (body ~ /^fn (dialog_button|keycap|checkbox|menu_row|empty_state|separator)/)
        total["dup-component"]++
    }
    name = substr(file, length(prefix) + 1)
    for (rule in total) if (total[rule] > 0) print name "\t" rule "\t" total[rule]
  }
  FNR == 1 { flush(); file = FILENAME; n = 0; stopped = 0; split("", lines) }
  stopped { next }
  index($0, "#[cfg(test)]") { stopped = 1; next }
  /^[ \t]*\/\// || index($0, "// token-ignore:") { next }
  { lines[++n] = $0 }
  END { flush() }
' "${files[@]}" | LC_ALL=C sort | LC_ALL=C awk -F '\t' -v baseline="$baseline" '
  BEGIN {
    while ((getline line < baseline) > 0) {
      if (line ~ /^#/ || split(line, part, "\t") != 3) continue
      allowed[part[1] "\t" part[2]] = part[3] + 0
    }
  }
  $3 + 0 > allowed[$1 "\t" $2] + 0 {
    printf "token guard: %s: %s rose from %d to %d\n", $1, $2, allowed[$1 "\t" $2], $3
    failed = 1
  }
  END {
    if (failed) {
      print "Use a token or a shared widget, or add `// token-ignore: <reason>` on the line."
      exit 1
    }
  }
'
echo "token guard: ok"
