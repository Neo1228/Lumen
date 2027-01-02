#!/usr/bin/env bash
# Pictures of chosen scenes, and before and after side by side.
#
# Usage: scripts/dev/shots.sh render [-t dark|light] [-l LANG] [-s WxH] [-x SCALE] OUT SCENE...
#        scripts/dev/shots.sh pairs BEFORE AFTER OUT
#
#   -t  theme (default dark); a light-* scene is light whatever is asked
#   -l  interface language: en, ko, ja, zh, ... (default en)
#   -s  window size in logical pixels (default 1512x948; narrow: 700x640)
#   -x  pixels per logical pixel (default 2)
#
# `render` writes OUT/SCENE.png. Scene names are in crates/lumen-state/src/scenes/. It builds
# the debug app of this checkout unless LUMEN_BIN names one. `pairs` writes OUT/NAME.png for
# every NAME.png that both folders hold: BEFORE left, AFTER right, a magenta bar between.
#
# Every render gets an empty environment, its own data folder and one fixed workspace, so two
# checkouts draw the same thing. Runs take turns through SHOT_ROOT (default /tmp/lumen-shots),
# because the paths are on screen.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=scripts/lib.sh
. "$ROOT/scripts/lib.sh"

usage() {
    sed -n '4,11p' "$0" >&2
    exit 2
}

# A path as the caller meant it, before this script changes folder.
absolute() {
    case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s\n' "$PWD/$1" ;; esac
}

[ $# -gt 0 ] || usage
command="$1"
shift
case "$command" in
pairs)
    [ $# -eq 3 ] || usage
    exec python3 "$ROOT/scripts/dev/png_pairs.py" "$@"
    ;;
render) ;;
*) usage ;;
esac

theme=dark lang=en size=1512x948 scale=2
while getopts 't:l:s:x:' flag; do
    case "$flag" in
    t) theme="$OPTARG" ;;
    l) lang="$OPTARG" ;;
    s) size="$OPTARG" ;;
    x) scale="$OPTARG" ;;
    *) usage ;;
    esac
done
shift $((OPTIND - 1))
[ $# -ge 2 ] || usage
case "$theme" in dark | light) ;; *) usage ;; esac
out="$(absolute "$1")"
shift
case "$lang" in
ko) locale=ko_KR ;;
ja) locale=ja_JP ;;
zh) locale=zh_CN ;;
en) locale=en_US ;;
*) locale="$lang" ;;
esac
[ -z "${LUMEN_BIN:-}" ] || LUMEN_BIN="$(absolute "$LUMEN_BIN")"
mkdir -p "$out"

cd "$ROOT"
build_lumen

shots="${SHOT_ROOT:-/tmp/lumen-shots}"
until mkdir "$shots.lock" 2>/dev/null; do sleep 1; done
# shellcheck disable=SC2329 # called by the trap below
cleanup() {
    rm -rf "$shots"
    rmdir "$shots.lock" 2>/dev/null || true
}
trap cleanup EXIT

# A small repository with fixed content, for the file tree and the editor scenes.
ws="$shots/ws"
rm -rf "$shots"
mkdir -p "$ws/src" "$ws/docs"
printf 'fn main() {}\n' >"$ws/src/main.rs"
printf '[package]\nname = "shots"\n' >"$ws/Cargo.toml"
printf '# Shots\n\nA fixed workspace.\n' >"$ws/README.md"
printf 'notes\n' >"$ws/docs/notes.md"
(
    cd "$ws"
    export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
    git init -q -b main
    git add -A
    git -c user.name=dev -c user.email=dev@localhost commit -q -m 'Initial commit'
)
cp "$BIN" "$shots/lumen"

# render HOME SCENE PNG
render() {
    (cd "$ws" && env -i HOME="$1" LUMEN_HOME="$1" TMPDIR="$1/tmp" LUMEN_SEED_DATA=1 \
        LUMEN_FONTS=bundled PATH=/usr/bin:/bin:/usr/sbin:/sbin SHELL=/bin/sh USER=shots \
        LC_ALL="$locale.UTF-8" TZ=UTC TERM=xterm-256color \
        "$shots/lumen" --scene "$2" --snap "$3" --size "$size" --scale "$scale")
}

failed=0
for scene in "$@"; do
    home="$shots/home-$scene"
    mkdir -p "$home/tmp"
    printf '{"follow_system_theme":false}\n' >"$home/preferences.json"
    # The first render writes the seeded store, which is where the theme is kept.
    render "$home" home "$home/first.png" >/dev/null
    if [ "$theme" = light ]; then
        for store in "$home"/sessions.json "$home"/sessions.log.jsonl*; do
            [ -f "$store" ] || continue
            sed 's/"theme_dark": *true/"theme_dark":false/g' "$store" >"$store.light"
            mv "$store.light" "$store"
        done
    fi
    if render "$home" "$scene" "$out/$scene.png" >/dev/null; then
        echo "wrote $out/$scene.png"
    else
        echo "FAILED $scene" >&2
        failed=1
    fi
done
exit "$failed"
