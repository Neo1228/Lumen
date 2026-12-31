#!/usr/bin/env python3
"""The disk that local builds and test runs take, and what of it can go (macOS and Linux).

  local_disk.py clean [--apply] [--all]    list, or with --apply remove
  local_disk.py free --min-gb N            fail when less than N GB are free

`clean` offers the incremental caches of every build folder of this repository (also those of
other worktrees and of .local/targets) and scratch files older than a day; with --all the whole
build folders. A folder is left alone while a process names it or holds its build lock. Another
worktree's folder is also left alone until a day has passed without a build in it.
"""

import argparse
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
IDLE = 24 * 3600


def output(*args):
    done = subprocess.run(args, capture_output=True, text=True)
    return done.stdout


def answer(*args, none=0):
    """What a program says about processes. Without its answer nothing may be removed.

    `none` is the exit code with which it says, without a message, that there is nothing."""
    done = subprocess.run(args, capture_output=True, text=True)
    if done.returncode and (done.returncode != none or done.stderr.strip()):
        said = done.stderr.strip() or f"exit code {done.returncode}"
        sys.exit(f"{args[0]} does not say what is in use, so nothing is removed: {said}")
    return done.stdout


def main_checkout(root):
    """The checkout that owns .local: the one the worktrees hang from."""
    common = output("git", "-C", str(root), "rev-parse", "--git-common-dir").strip()
    return (root / common).resolve().parent if common else root


def build_folders(main, root):
    local = main / ".local"
    found = [main / "target", root / "target"]
    found += sorted(local.glob("targets/*")) + sorted(local.glob("worktrees/*/target"))
    return list(dict.fromkeys(p for p in found if p.is_dir() and not p.is_symlink()))


def commands():
    """The command line of every process, as one text."""
    return answer("ps", "-axwwo", "command=")


def locked(folder):
    locks = [str(p) for pattern in ("*/.cargo-lock", "*/*/.cargo-lock") for p in folder.glob(pattern)]
    if not locks:
        return False
    if not shutil.which("lsof"):
        # Without it a build in progress cannot be ruled out.
        return True
    return bool(answer("lsof", "-t", "--", *locks, none=1).strip())


def modified(path):
    """When a path was last written; now, when a running test removed it meanwhile."""
    try:
        return path.lstat().st_mtime
    except FileNotFoundError:
        return time.time()


def built_at(folder):
    """When a build last wrote into the folder."""
    marks = [folder]
    for pattern in ("*", "*/.cargo-lock", "*/deps", "*/build", "*/incremental", "*/*/deps"):
        marks += folder.glob(pattern)
    return max(map(modified, marks))


def kept_because(folder, own, running, now):
    """Why a build folder has to stay, or nothing."""
    if f"{folder}/" in running or f"{folder} " in running:
        return "a process uses it"
    if locked(folder):
        return "a build holds its lock"
    if not own and now - built_at(folder) < IDLE:
        return "another checkout built in it within a day"
    return None


def candidates(main, root, everything, running, now):
    """(path, reason to keep or None) for all that `clean` offers."""
    own = root / "target"
    for folder in build_folders(main, root):
        kept = kept_because(folder, folder == own, running, now)
        if everything:
            yield folder, kept
        else:
            for pattern in ("*/incremental", "*/*/incremental"):
                for cache in sorted(folder.glob(pattern)):
                    yield cache, kept
    scratch = main / ".local/tmp"
    for entry in sorted(scratch.iterdir()) if scratch.is_dir() else []:
        if now - modified(entry) >= IDLE:
            yield entry, "a process uses it" if str(entry) in running else None


def size(path):
    """Kilobytes on disk."""
    out = output("du", "-sk", str(path)).split()
    return int(out[0]) if out else 0


def clean(args):
    main = main_checkout(ROOT)
    found = list(candidates(main, ROOT, args.all, commands(), time.time()))
    gone = [path for path, kept in found if kept is None]
    scratch = [p for p in gone if p.parent == main / ".local/tmp"]
    total = 0
    for path in gone:
        if path in scratch:
            continue
        kilobytes = size(path)
        total += kilobytes
        print(f"{kilobytes / 1048576:7.1f} GB  {path}")
    if scratch:
        kilobytes = sum(map(size, scratch))
        total += kilobytes
        print(f"{kilobytes / 1048576:7.1f} GB  {len(scratch)} old entries of {main / '.local/tmp'}")
    for path, kept in found:
        if kept:
            print(f"   kept     {path}: {kept}")
    if not args.apply:
        print(f"{total / 1048576:.1f} GB can go; pass --apply to remove")
        return
    for path in gone:
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path, ignore_errors=True)
        else:
            path.unlink(missing_ok=True)
    print(f"removed {total / 1048576:.1f} GB")


def free(args):
    main = main_checkout(ROOT)
    left = shutil.disk_usage(main).free / 1024**3
    if left >= args.min_gb:
        return
    print(
        f"only {left:.0f} GB are free, builds need {args.min_gb}. See what can go with "
        "scripts/clean_artifacts.sh --all. A full disk with little to show for it can be files "
        "that are deleted and still open: lsof +L1",
        file=sys.stderr,
    )
    sys.exit(1)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    commands_ = parser.add_subparsers(required=True)
    one = commands_.add_parser("clean")
    one.add_argument("--apply", action="store_true")
    one.add_argument("--all", action="store_true")
    one.set_defaults(run=clean)
    one = commands_.add_parser("free")
    one.add_argument("--min-gb", type=int, required=True)
    one.set_defaults(run=free)
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
