#!/usr/bin/env python3
"""Tests of doctests.sh: it picks each package with a doc comment that rustdoc would run.

The two lists are what `rustdoc --test` of Rust 1.100 lists and what it leaves out.
"""

import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().with_name("doctests.sh")

RUN = (
    "", "rust", "rust,foo", "foo,rust", "rust foo", "no_run", "no_run,foo", "should_panic",
    "compile_fail,E0308", "test_harness", "standalone_crate", "rust,standalone_crate",
    "edition2021", "edition2021,rust,foo", "ignore-windows", "rust,ignore-windows",
    "ignore-windows,foo", "{.foo}", "{class=foo}", "rust {.foo}", "(a comment)",
    "rust (a comment)", '"rust"',
)  # fmt: skip
LEFT_OUT = ("text", "sh", "foo", "Rust", "ignore", "rust,ignore", "edition2021,foo", "E0308")

RUN_BLOCKS = {
    "quote": "/// > ```\n/// > let x = 1;\n/// > ```\n",
    "list": "/// - ```\n///   let x = 1;\n///   ```\n",
    "numbers": "/// 1) ```rust\n///    let x = 1;\n///    ```\n",
    "tilde": "//! ~~~\n//! let x = 1;\n//! ~~~\n",
    "indented": "/// Text\n///\n///     let x = 1;\n",
    "block": "/**\n~~~\nlet x = 1;\n~~~\n*/\n",
    "attribute": '#[doc = "```\\nlet x = 1;\\n```"]\n',
    "included": '#![doc = include_str!("../README.md")]\n',
    "second": "/// ```text\n/// a\n/// ```\n/// ```\n/// let x = 1;\n/// ```\n",
}
PLAIN_BLOCKS = {
    "prose": "/// Text\n/// - a list\n///   goes on\n",
    "comment": "// ```\n// let x = 1;\n// ```\n",
}


class Picked(unittest.TestCase):
    def picked(self, sources):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "scripts/ci").mkdir(parents=True)
            shutil.copy(SCRIPT, root / "scripts/ci")
            for name, source in sources.items():
                (root / f"crates/{name}/src").mkdir(parents=True)
                (root / f"crates/{name}/Cargo.toml").write_text(f'[package]\nname = "{name}"\n')
                (root / f"crates/{name}/src/lib.rs").write_text(source + "pub fn f() {}\n")
            done = subprocess.run(
                ["bash", str(root / "scripts/ci/doctests.sh"), "--list"],
                check=True, capture_output=True, text=True,
            )  # fmt: skip
            return set(done.stdout.split())

    def test_every_fence_that_rustdoc_runs(self):
        fences = {f"c{n}": info for n, info in enumerate(RUN + LEFT_OUT)}
        picked = self.picked(
            {name: f"/// ```{info}\n/// let x = 1;\n/// ```\n" for name, info in fences.items()}
        )
        self.assertEqual([fences[name] for name in fences if name in picked], list(RUN))

    def test_every_place_a_doctest_can_stand(self):
        self.assertEqual(self.picked(RUN_BLOCKS | PLAIN_BLOCKS), set(RUN_BLOCKS))


if __name__ == "__main__":
    unittest.main()
