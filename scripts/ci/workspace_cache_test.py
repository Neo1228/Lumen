#!/usr/bin/env python3
"""Prove on a scratch workspace what workspace_cache.py promises.

Every case is a new "runner": a fresh clone at the same path, an empty target folder, every file
dated year 2000 (so no date can help), the archive of the first build restored, one cargo run.
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent / "workspace_cache.py"
LONG_AGO = 946684800
CRATES = ["app", "base", "other"]

MANIFEST = '[package]\nname = "{}"\nversion = "0.1.0"\nedition = "2024"\n{}'
TREE = {
    ".gitignore": "target/\n",
    "Cargo.toml": '[workspace]\nmembers = ["base", "app", "other"]\nresolver = "3"\n',
    "assets/text.txt": "first\n",
    "base/Cargo.toml": MANIFEST.format("base", ""),
    "base/src/lib.rs": 'mod extra;\npub const TEXT: &str = include_str!("../../assets/text.txt");\n',
    "base/src/extra.rs": "pub fn unused() {}\n",
    "app/Cargo.toml": MANIFEST.format("app", '[dependencies]\nbase = { path = "../base" }\n'),
    "app/src/lib.rs": "pub fn text() -> &'static str {\n    base::TEXT\n}\n",
    "app/build.rs": (
        "fn main() {\n"
        '    println!("cargo::rerun-if-changed=data");\n'
        '    println!("cargo::rerun-if-env-changed=PROBE");\n'
        "}\n"
    ),
    "app/data/one": "1\n",
    "app/data/two": "2\n",
    "other/Cargo.toml": MANIFEST.format("other", ""),
    "other/src/lib.rs": "pub fn other() {}\n",
}

failures = []


class Scratch:
    def __init__(self, folder):
        self.origin = folder / "origin"
        self.work = folder / "work"
        self.archive = folder / "workspace-cache.tar"
        self.env = {
            **os.environ,
            "CARGO_TARGET_DIR": str(self.work / "target"),
            "CARGO_INCREMENTAL": "0",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_CONFIG_NOSYSTEM": "1",
            **{f"GIT_{who}_{what}": "ci@localhost" for who in ("AUTHOR", "COMMITTER")
               for what in ("NAME", "EMAIL")},
        }
        self.env.pop("RUSTFLAGS", None)
        for name, text in TREE.items():
            self.write(name, text)
        self.call(self.origin, "git", "init", "-q", "-b", "main")
        self.call(self.origin, "cargo", "generate-lockfile", "--offline")
        self.commit()

    def call(self, folder, *args, check=True, **env):
        done = subprocess.run(
            args, cwd=folder, env={**self.env, **env}, capture_output=True, text=True
        )
        if check and done.returncode:
            sys.exit(f"{' '.join(args)} failed:\n{done.stdout}{done.stderr}")
        return done

    def write(self, name, text):
        path = self.origin / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(text.encode())

    def commit(self):
        self.call(self.origin, "git", "add", "-A")
        self.call(self.origin, "git", "commit", "-q", "--allow-empty", "-m", "state")

    def checkout(self, edit=None):
        """A new runner: the base commit, or the base with `edit` committed on top."""
        self.call(self.origin, "git", "reset", "-q", "--hard", self.base)
        if edit:
            edit()
            self.commit()
        shutil.rmtree(self.work, ignore_errors=True)
        self.call(self.origin.parent, "git", "clone", "-q", str(self.origin), str(self.work))
        for path in [self.work, *self.work.rglob("*")]:
            if ".git" not in path.parts:
                os.utime(path, (LONG_AGO, LONG_AGO))

    def cache(self, action):
        self.call(
            self.work, sys.executable, str(SCRIPT), action, str(self.archive),
            "--root", str(self.work),
        )

    def build(self, packages=(), **env):
        """Which libraries cargo compiled; None when the build failed."""
        picked = [arg for name in packages for arg in ("-p", name)] or ["--workspace"]
        done = self.call(
            self.work, "cargo", "test", "--no-run", "--offline", "--message-format", "json",
            *picked, check=False, **env,
        )
        if done.returncode:
            return None
        rebuilt = set()
        for line in done.stdout.splitlines():
            message = json.loads(line)
            if (
                message["reason"] == "compiler-artifact"
                and message["target"]["kind"] == ["lib"]
                and not message["profile"]["test"]
                and not message["fresh"]
            ):
                rebuilt.add(message["target"]["name"])
        return sorted(rebuilt)


def expect(label, got, want):
    print(f"{'ok  ' if got == want else 'FAIL'} {label}: compiled {got}, expected {want}")
    if got != want:
        failures.append(label)


def main():
    with tempfile.TemporaryDirectory() as temporary:
        scratch = Scratch(Path(temporary).resolve())
        scratch.base = scratch.call(scratch.origin, "git", "rev-parse", "HEAD").stdout.strip()
        write = scratch.write
        remove = lambda name: (scratch.origin / name).unlink()  # noqa: E731

        scratch.checkout()
        scratch.cache("restore")
        expect("cold build", scratch.build(), CRATES)
        scratch.cache("save")
        first = scratch.archive.read_bytes()
        time.sleep(1.1)  # A changed file must be later than the archive by a whole second.

        def case(label, want, edit=None, **env):
            scratch.archive.write_bytes(first)
            scratch.checkout(edit)
            scratch.cache("restore")
            expect(label, scratch.build(**env), want)

        def module_and_declaration():
            remove("base/src/extra.rs")
            write("base/src/lib.rs", TREE["base/src/lib.rs"].replace("mod extra;\n", ""))

        case("nothing changed", [])
        case("changed source", ["app", "base"], lambda: write(
            "base/src/extra.rs", "pub fn unused() {}\npub fn more() {}\n"))
        case("changed included file", ["app", "base"], lambda: write("assets/text.txt", "new\n"))
        case("deleted module", ["app", "base"], module_and_declaration)
        case("deleted module still declared", None, lambda: remove("base/src/extra.rs"))
        case("build.rs input changed", ["app"], lambda: write("app/data/one", "changed\n"))
        case("build.rs input added", ["app"], lambda: write("app/data/three", "3\n"))
        case("build.rs input deleted", ["app"], lambda: remove("app/data/two"))
        case("build.rs variable set", ["app"], PROBE="1")
        case("RUSTFLAGS changed", CRATES, RUSTFLAGS="-C debug-assertions=off")

        def new_version():
            write("other/Cargo.toml", TREE["other/Cargo.toml"].replace("0.1.0", "0.2.0"))
            scratch.call(scratch.origin, "cargo", "update", "--offline", "--workspace")

        case("Cargo.lock changed", ["other"], new_version)

        # The next run saves output it did not rebuild; that output must stay stale.
        def change_other():
            write("other/src/lib.rs", "pub fn other() {}\npub fn changed() {}\n")

        scratch.archive.write_bytes(first)
        scratch.checkout(change_other)
        scratch.cache("restore")
        expect("change outside the built packages", scratch.build(["app"]), [])
        scratch.cache("save")
        second = scratch.archive.read_bytes()
        time.sleep(1.1)
        scratch.checkout(change_other)
        scratch.cache("restore")
        expect("output carried over unbuilt is still stale", scratch.build(), ["other"])
        scratch.archive.write_bytes(second)
        scratch.checkout()
        scratch.cache("restore")
        expect("content changed back", scratch.build(), ["other"])

        # Output that another cache left in the target folder is not trusted.
        scratch.archive.write_bytes(first)
        scratch.checkout()
        scratch.cache("restore")
        scratch.build()
        stray = scratch.work / "target/debug/build/base/0000000000000000"
        stray.mkdir(parents=True)
        scratch.cache("restore")
        expect("foreign output removed", stray.exists(), False)

        # Why the record is needed: with the dates of a checkout alone, a change that carries
        # an old date passes as built. This is the fault the cases above would otherwise hide.
        scratch.archive.write_bytes(first)
        scratch.checkout()
        scratch.cache("restore")
        scratch.build()
        changed = scratch.work / "base/src/extra.rs"
        changed.write_text("pub fn unused() {}\npub fn late() {}\n")
        os.utime(changed, (LONG_AGO, LONG_AGO))
        expect("control: an old date alone fools cargo", scratch.build(), [])
        scratch.cache("restore")
        expect("the record does not", scratch.build(), ["app", "base"])

    if failures:
        sys.exit(f"workspace cache: {len(failures)} cases failed")
    print("workspace cache: ok")


if __name__ == "__main__":
    main()
