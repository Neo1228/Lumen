#!/usr/bin/env python3
"""Carry the build output of the workspace crates from one CI run to the next.

Cargo decides by modification time whether a crate has to be compiled again, and a checkout
gives every file the time of the checkout. Commit dates are no substitute: a commit can be older
than the output that was built before it arrived. So the times follow the content instead. The
archive holds, beside the output, the content id and time of every tracked file and folder of
the tree it was built from. `restore` gives a file with the same content its recorded time and
every other file the present, which is later than any output in the archive.

  workspace_cache.py restore ARCHIVE   before the build; works without an archive too
  workspace_cache.py save ARCHIVE      after a build that succeeded

`restore` first removes whatever the target folder already holds of the workspace crates, so
output and record always come from the same archive. Test executables are left out: they are the
bulk of the size, and cargo links them again when they are missing. Dependencies are not
carried; rust-cache does that.
"""

import argparse
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import time
from pathlib import Path

PROFILE = "debug"
RECORD = "workspace-manifest.json"
# Suffixes cargo's test and binary executables and their companions have.
EXECUTABLE = {"", ".exe", ".pdb", ".dSYM", ".ilk", ".exp"}


def run(root, *args):
    return subprocess.run(args, cwd=root, check=True, capture_output=True).stdout


def packages(root):
    meta = run(root, "cargo", "metadata", "--locked", "--no-deps", "--format-version", "1")
    return sorted(package["name"] for package in json.loads(meta)["packages"])


def blob(path):
    data = os.readlink(path).encode() if path.is_symlink() else path.read_bytes()
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def scan(root):
    """Content id of every tracked file, and of the list of names in every folder."""
    found, folders = {}, {}
    for name in run(root, "git", "ls-files", "-z").decode().split("\0"):
        path = root / name
        # A submodule shows as a folder, a file deleted since the checkout not at all.
        if not name or not (path.is_symlink() or path.is_file()):
            continue
        found[name] = blob(path)
        parts = name.split("/")
        for depth in range(len(parts)):
            folders.setdefault("/".join(parts[:depth]) or ".", set()).add(parts[depth])
    for folder, names in folders.items():
        listing = "\0".join(sorted(names)).encode()
        found[folder] = "dir:" + hashlib.sha1(listing).hexdigest()
    return found


def stamp(path, seconds):
    if path.is_symlink() and os.utime not in os.supports_follow_symlinks:
        return
    os.utime(path, (seconds, seconds), follow_symlinks=not path.is_symlink())


def restore(root, target, archive):
    for name in packages(root):
        shutil.rmtree(target / PROFILE / "build" / name, ignore_errors=True)
    old = {}
    if archive.is_file():
        try:
            with tarfile.open(archive) as tar:
                old = json.load(tar.extractfile(RECORD))
                units = [member for member in tar if member.name != RECORD]
                safe = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
                tar.extractall(target, members=units, **safe)
        except (tarfile.TarError, OSError, KeyError, ValueError) as error:
            # Files keep the time of the checkout, so cargo compiles everything.
            print(f"workspace cache: unreadable archive, building from nothing: {error}")
            old = {}

    before = old.get("files", {})
    present = max(int(time.time()), old.get("saved", 0) + 1)
    files, changed = {}, []
    for name, content in scan(root).items():
        path = root / name
        if not old:
            seconds = int(path.lstat().st_mtime)
        elif before.get(name, [None])[0] == content:
            seconds = before[name][1]
        else:
            seconds = present
            changed.append(name)
        stamp(path, seconds)
        files[name] = [content, seconds]
    target.mkdir(parents=True, exist_ok=True)
    (target / RECORD).write_text(json.dumps({"files": files}))

    if not old:
        print(f"workspace cache: nothing restored, {len(files)} files recorded")
        return
    print(f"workspace cache: restored; {len(changed)} of {len(files)} files and folders changed")
    for name in changed[:20]:
        print(f"  {name}")


def outputs(unit):
    """The files of one compile unit that are worth carrying."""
    # A build script's run keeps everything: its OUT_DIR is what it generated.
    run_unit = (unit / "run").is_dir()
    for folder, subfolders, names in os.walk(unit):
        in_out = not run_unit and Path(folder) == unit / "out"
        if in_out:
            subfolders[:] = [s for s in subfolders if not s.endswith(".dSYM")]
        for name in names:
            path = Path(folder) / name
            if in_out and path.suffix in EXECUTABLE and not name.startswith("build"):
                continue
            yield path


def save(root, target, archive):
    record = json.loads((target / RECORD).read_text())
    count, size = 0, 0
    partial = archive.with_name(archive.name + ".partial")
    with tarfile.open(partial, "w", format=tarfile.PAX_FORMAT) as tar:
        for name in packages(root):
            for unit in sorted((target / PROFILE / "build" / name).glob("*")):
                for path in outputs(unit):
                    tar.add(path, path.relative_to(target).as_posix(), recursive=False)
                    size += path.stat().st_size
                count += 1
        record["saved"] = int(time.time())
        data = json.dumps(record).encode()
        entry = tarfile.TarInfo(RECORD)
        entry.size = len(data)
        tar.addfile(entry, io.BytesIO(data))
    if not count:
        partial.unlink()
        print(f"workspace cache: no build output of the workspace under {target / PROFILE}")
        sys.exit(1)
    partial.replace(archive)
    print(f"workspace cache: saved {count} units, {size // 1048576} MB")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("action", choices=["restore", "save"])
    parser.add_argument("archive", type=Path)
    parser.add_argument("--root", type=Path, default=Path(__file__).parent.parent.parent)
    args = parser.parse_args()
    root = args.root.resolve()
    target = Path(os.environ.get("CARGO_TARGET_DIR") or root / "target").resolve()
    {"restore": restore, "save": save}[args.action](root, target, args.archive)


if __name__ == "__main__":
    main()
