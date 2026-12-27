#!/usr/bin/env bash
# Build and drive computer use on a real X server inside a container. From the repository root:
#   docker run --rm -v "$PWD":/src:ro -v lumen-linux-target:/target rust:1 bash /src/scripts/linux_computer_live.sh
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive CARGO_TARGET_DIR=/target CARGO_BUILD_JOBS=2 LANG=C.UTF-8
export LUMEN_TEST_REAL_HOST=1 # the live tests drive the real helpers

apt-get update -qq >/dev/null
apt-get install -y -qq pkg-config libclang-dev libpipewire-0.3-dev libxkbcommon-dev libwayland-dev \
    libxcb1-dev libxrandr-dev libdbus-1-dev libegl-dev libgbm-dev \
    xvfb openbox xterm xdotool x11-xserver-utils sway swaybg foot wtype >/dev/null

mkdir -p /work && cd /work
tar -C /src --exclude=./.local --exclude=./target --exclude=./.git -cf - . | tar -xf -

cargo clippy -p lumen-computer --all-targets -- -D warnings
cargo test -p lumen-computer

export DISPLAY=:99
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
openbox >/dev/null 2>&1 &
sleep 1
xsetroot -solid '#ff0000'
xterm -geometry 80x20+100+100 -u8 -e bash -c 'cat > /tmp/typed; sleep 600' &
sleep 2

cargo test -p lumen-computer live_x11_desktop -- --ignored --nocapture
sleep 1
echo "typed: $(cat /tmp/typed)"
[ "$(cat /tmp/typed)" = "Lumen 한글 a+b(c)" ]
xdotool getmouselocation | grep -q "x:321 y:234 "
cargo test -p lumen-computer live_x11_hotkey -- --ignored

# Wayland: a headless wlroots compositor. Focus cannot be read there, so typing is unguarded.
unset DISPLAY
export XDG_RUNTIME_DIR=/tmp/runtime WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
mkdir -p -m 700 "$XDG_RUNTIME_DIR"
printf "%s\n" "output * bg #ff0000 solid_color" "default_border none" \
    "for_window [app_id=\"foot\"] floating enable, resize set 600 300" \
    "exec foot sh -c \"cat > /tmp/wayland; sleep 600\"" >/tmp/sway.conf
sway --unsupported-gpu -c /tmp/sway.conf >/tmp/sway.log 2>&1 &
sleep 4
export WAYLAND_DISPLAY=$(basename "$(ls "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
# A headless seat has no keyboard and so no keymap; a real desktop has one.
wtype -s 600000 -k Shift_L &
sleep 1
cargo test -p lumen-computer live_wayland -- --ignored --nocapture
sleep 1
echo "typed on wayland: $(cat /tmp/wayland)"
[ "$(cat /tmp/wayland)" = "Lumen 한글 a+b(c)" ]
echo LINUX-LIVE-OK
