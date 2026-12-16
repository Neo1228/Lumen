#!/bin/sh
# No caller-supplied commands, files, image names, contexts or fallback execution.
set -eu
unavailable() {
  printf 'probe unavailable: %s\n' "$1" >&2
  exit 77
}
[ "$#" -eq 0 ] || exit 64
[ "$(uname -sm)" = "Darwin arm64" ] || unavailable host
cd -P "$(dirname "$0")" || exit 66
[ -f probe.c ] && [ ! -L probe.c ] || exit 66
source_sha=67929d054b9d14a4de78de438e735f2d2e9c5b9b507f6e413cf3d3e996f70a69
[ "$(/usr/bin/stat -f %z probe.c)" -le 65536 ] || exit 66
[ "$(/usr/bin/shasum -a 256 < probe.c)" = "$source_sha  -" ] || exit 66

# Pin the local socket, not the active context. Do not import CLI proxy settings.
case "${HOME-}" in /*) ;; *) unavailable home ;; esac
socket="$HOME/.colima/default/docker.sock"
[ -S "$socket" ] && [ ! -L "$socket" ] || unavailable socket
[ -d /var/empty ] && [ ! -w /var/empty ] && [ ! -e /var/empty/config.json ] ||
  unavailable cli_config
cli=$(command -v docker) || unavailable docker
case "$cli" in /*) ;; *) unavailable docker ;; esac
set -- /usr/bin/env -i HOME=/var/empty PATH=/usr/bin:/bin \
  "$cli" --config /var/empty --host "unix://$socket"
image=docker.io/library/rust@sha256:84f97561042dd55e7468b69947699e96dd6bbc2471f7b7912f0623a3a7baf5b8
guest=$("$@" version --format '{{.Server.Os}}/{{.Server.Arch}}') || unavailable daemon
[ "$guest" = linux/arm64 ] || unavailable guest
platform=$("$@" image inspect "$image" --format '{{.Os}}/{{.Architecture}}') || unavailable cache
[ "$platform" = linux/arm64 ] || unavailable image

# The inner shell expands its own positionals and checksums, never host variables.
# shellcheck disable=SC2016
exec "$@" run -i --rm --pull=never --platform linux/arm64 \
  --label hearth.probe=fixed-arm64 --network none --read-only \
  --cap-drop ALL --security-opt no-new-privileges=true --user 65534:65534 \
  --pids-limit 64 --memory 512m --cpus 1 \
  --tmpfs /probe:rw,nosuid,nodev,exec,size=64m,mode=1777 \
  --env TMPDIR=/probe --env HOME=/probe --workdir /probe \
  --entrypoint /usr/bin/timeout "$image" --kill-after=2s 30s /bin/sh -eu -c '
    umask 077
    /usr/bin/head -c 65537 > fixed.c
    printf "%s  fixed.c\n" "$1" | /usr/bin/sha256sum --check --status - || exit 66
    uname -srm
    printf "cc="
    /usr/bin/cc -dumpfullversion
    /usr/bin/cc -std=c11 -Wall -Wextra -Werror -O2 fixed.c -o ./fixed

    mkdir original permit
    printf a > original/item
    /usr/bin/cp --reflink=never original/item permit/item
    a=ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb
    A=559aead08264d5795d3909718cdd05abd49572e84fe55590eef31a88a08fdffd
    verify() {
      printf "%s  original/item\n%s  permit/item\n" "$a" "$1" |
        /usr/bin/sha256sum --check --status - || exit 1
      /usr/bin/sha256sum original/item permit/item
    }
    verify "$a"
    ./fixed
    verify "$A"
  ' fixed-probe "$source_sha" < probe.c
