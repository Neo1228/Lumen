#!/usr/bin/env python3
"""Tests of test_plan.py: what may be left out of a run, and what may not."""

import unittest

import test_plan

FOLDERS = {"base": "crates/base/", "top": "crates/top/", "lumen-i18n": "crates/i18n/"}
NEEDS = {"base": set(), "top": {"base"}, "lumen-i18n": set()}
EVERYTHING = set(FOLDERS)


class Affected(unittest.TestCase):
    def affected(self, *changed):
        return test_plan.affected(changed, FOLDERS, NEEDS)

    def test_a_change_reaches_the_crates_that_depend_on_it(self):
        self.assertEqual(self.affected("crates/base/a.rs"), {"base", "top", "lumen-i18n"})
        self.assertEqual(self.affected("crates/top/b.rs"), {"top", "lumen-i18n"})

    def test_shared_and_unknown_files_reach_every_crate(self):
        for path in (
            "Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".cargo/config.toml",
            ".config/nextest.toml", ".github/workflows/tests.yml", ".github/actions/a/action.yml",
            "assets/x.svg",
            "docs/schemas/s.json", "scripts/ci/host_guard.sh", "crates/removed/a.rs", "new/file",
        ):
            self.assertEqual(self.affected(path), EVERYTHING, path)

    def test_prose_reaches_none_and_hides_nothing(self):
        for path in ("docs/guide/g.md", "README.md", "changelog.d/core-x.md", "website/a.html"):
            self.assertEqual(self.affected(path), set(), path)
        self.assertEqual(self.affected("README.md", "crates/top/b.rs"), {"top", "lumen-i18n"})

    def test_no_change_selects_nothing(self):
        self.assertEqual(self.affected(), set())


if __name__ == "__main__":
    unittest.main()
