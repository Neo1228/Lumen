#!/bin/sh
# Run from macOS against the local Colima context. No host mounts or implicit pull.
set -eu
[ "$#" -eq 0 ] || exit 64
cd -P "$(dirname "$0")" || exit 66
[ -f probe.c ] && [ ! -L probe.c ] || exit 66
endpoint=$(docker context inspect colima --format '{{.Endpoints.docker.Host}}')
[ "$endpoint" = "unix://$HOME/.colima/default/docker.sock" ] || {
  echo "expected a local default Colima socket" >&2
  exit 77
}
image=docker.io/library/rust@sha256:84f97561042dd55e7468b69947699e96dd6bbc2471f7b7912f0623a3a7baf5b8
exec docker --context colima run -i --rm --pull=never --platform linux/arm64 \
  --label hearth.probe=fixed-arm64 --network none --read-only \
  --cap-drop ALL --security-opt no-new-privileges=true --user 65534:65534 \
  --pids-limit 64 --memory 512m --cpus 1 \
  --tmpfs /probe:rw,nosuid,nodev,exec,size=64m,mode=1777 \
  --env TMPDIR=/probe --env HOME=/probe --workdir /probe \
  --entrypoint /bin/sh "$image" -eu -c '
    uname -srm
    printf "cc="
    /usr/bin/cc -dumpfullversion
    /usr/bin/cc -std=c11 -Wall -Wextra -Werror -O2 -x c - -o ./fixed
    exec /usr/bin/timeout 30s ./fixed
  ' < probe.c
