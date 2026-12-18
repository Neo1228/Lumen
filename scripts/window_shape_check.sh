#!/usr/bin/env bash
# Opt-in, macOS only: run the real app windowed, capture it (no shadow) and check that the shaped
# window (CompositeAlphaMode::PreMultiplied) has transparent rounded corners, an opaque body and no
# dark fringe on the antialiased corner pixels. Needs a logged-in desktop, Screen Recording
# permission for the terminal, `swiftc` and Python Pillow (PYTHONPATH may point at one).
#   scripts/window_shape_check.sh [path/to/lumen]
set -euo pipefail
bin="${1:-target/debug/lumen}"
home="$(mktemp -d /tmp/lumen-shape.XXXXXX)"
LUMEN_HOME="$home" "$bin" >"$home/log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; pgrep -f "$bin" >/dev/null && echo "WARNING: app still running" || true' EXIT
cat >"$home/win.swift" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in list where (w["kCGWindowOwnerPID"] as? Int) == pid { print(w["kCGWindowNumber"]!); break }
SWIFT
swiftc -o "$home/win" "$home/win.swift"
id=""
for _ in $(seq 1 30); do
  id="$("$home/win" "$pid" || true)"
  [ -n "$id" ] && break
  sleep 0.5
done
[ -n "$id" ] || { echo "no window opened (headless session?)"; exit 2; }
sleep 3
screencapture -x -o -l "$id" "$home/window.png"
python3 - "$home/window.png" <<'PY'
import sys
from PIL import Image
im = Image.open(sys.argv[1]).convert("RGBA"); w, h = im.size; px = im.load()
corners = {"TL": (0, 0, 1, 1), "TR": (w - 1, 0, -1, 1), "BL": (0, h - 1, 1, -1), "BR": (w - 1, h - 1, -1, -1)}
ok = True
for name, (x0, y0, dx, dy) in corners.items():
    cell = [px[x0 + dx * i, y0 + dy * j] for i in range(40) for j in range(40)]
    clear = sum(1 for p in cell if p[3] == 0)
    partial = [p for p in cell if 0 < p[3] < 255]
    dark = [p for p in partial if max(p[:3]) < 20]  # straight alpha: a fringe would be near black
    good = clear > 20 and not dark
    ok &= good
    print(name, "transparent", clear, "partial", len(partial), "dark", len(dark), "ok" if good else "FAIL")
body = [px[x, y][3] for x in range(100, w - 100, 37) for y in range(100, h - 100, 37)]
ok &= all(a == 255 for a in body)
print("body opaque:", all(a == 255 for a in body))
sys.exit(0 if ok else 1)
PY
echo "capture: $home/window.png"
