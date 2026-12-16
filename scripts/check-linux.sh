#!/bin/bash
# No mounts or network. Ship tracked Rust inputs and a lock-checked project cache via stdin.
set -euo pipefail
[ "$#" -eq 0 ] || exit 64
cd -P "$(dirname "$0")/.."
endpoint=$(docker context inspect colima --format '{{.Endpoints.docker.Host}}')
[ "$endpoint" = "unix://$HOME/.colima/default/docker.sock" ] || {
    echo "Only a local default Colima socket is supported" >&2
    exit 77
}
image=docker.io/library/rust@sha256:84f97561042dd55e7468b69947699e96dd6bbc2471f7b7912f0623a3a7baf5b8

inputs() {
    python3 - <<'PY'
import hashlib, io, pathlib, subprocess, sys, tarfile, tomllib
P = pathlib.Path
home = P(".local/cargo/registry")
registry = "index.crates.io-1949cf8c6b5b557f"
index = home / "index" / registry
cache = home / "cache" / registry
lock = tomllib.loads(P("Cargo.lock").read_text())
tracked = subprocess.check_output(["git", "ls-files", "-z", "--", "Cargo.lock", "Cargo.toml", "crates"])
sources = [P(name.decode()) for name in tracked.split(b"\0") if name]
if P("Cargo.lock") not in sources:
    sys.exit("Run from a checked out HEARTH repository")
wanted = {f"{p['name']}-{p['version']}.crate": p["checksum"]
          for p in lock["package"] if "source" in p}
archives = [cache / name for name in wanted if (cache / name).exists()]
if not archives:
    sys.exit("Fetch the Linux target's locked dependencies into .local/cargo first")
names = {p["name"] for p in lock["package"] if "source" in p}
sparse = [p for p in (index / ".cache").glob("**/*") if p.name in names and p.is_file()]
with tarfile.open(fileobj=sys.stdout.buffer, mode="w|") as tar:
    for path in sorted(sources + sparse + [index/"config.json"] + archives):
        if path.resolve() != P.cwd() / path or not path.is_file():
            sys.exit("Expected a regular file in this repository")
        if path in sources and path.suffix not in (".rs", ".toml", ".sql", ".lock"):
            sys.exit("Unexpected source type")
        data = path.read_bytes()
        if path in archives and hashlib.sha256(data).hexdigest() != wanted[path.name]:
            sys.exit("A cached package does not match Cargo.lock")
        entry = tarfile.TarInfo(str(path))
        entry.size = len(data)
        entry.mode = 0o600
        tar.addfile(entry, io.BytesIO(data))
print(f"streamed {len(sources)} sources, {len(archives)} locked archives", file=sys.stderr)
PY
}

inputs | docker --context colima run -i --rm --pull=never --platform linux/arm64 \
    --network none --read-only --cap-drop ALL --security-opt no-new-privileges=true \
    --user 65534:65534 --pids-limit 96 --memory 1536m --cpus 2 --label hearth.core=arm64 \
    --tmpfs /work:rw,nosuid,nodev,exec,size=896m,mode=1777 --workdir /work \
    --env HOME=/work --env TMPDIR=/work/tmp --env CARGO_HOME=/work/.local/cargo \
    --env CARGO_NET_OFFLINE=true --env CARGO_BUILD_JOBS=2 --env CARGO_INCREMENTAL=0 \
    --env CARGO_PROFILE_DEV_DEBUG=0 --entrypoint /usr/bin/timeout "$image" 180s /bin/sh -eu -c '
        umask 077
        mkdir tmp
        tar -xf -
        rustc --version
        cargo --version
        cargo build --workspace --locked --offline
        cargo test --workspace --locked --offline -- --nocapture
    '
