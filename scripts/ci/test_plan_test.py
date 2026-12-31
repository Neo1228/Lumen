#!/usr/bin/env python3
"""Tests of test_plan.py: what may be left out of a run, and what may not."""

import re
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
            # Features are those of the whole workspace.
            "crates/top/Cargo.toml",
            ".github/workflows/ci.yml",
        ):
            self.assertEqual(self.affected(path), EVERYTHING, path)

    def test_prose_reaches_none_and_hides_nothing(self):
        for path in (
            "docs/guide/g.md", "README.md", "changelog.d/core-x.md", "website/a.html",
            "scripts/ci/red_issue.py", ".github/workflows/red-main.yml",
        ):
            self.assertEqual(self.affected(path), set(), path)
        self.assertEqual(self.affected("README.md", "crates/top/b.rs"), {"top", "lumen-i18n"})

    def test_no_change_selects_nothing(self):
        self.assertEqual(self.affected(), set())

    def test_what_steers_the_tests_reaches_every_crate(self):
        text = (test_plan.ROOT / ".github/workflows/tests.yml").read_text(encoding="utf-8")
        waiting, found = set(re.findall(r"scripts/[\w/]+\.(?:json|py|sh)", text)), set()
        while waiting:
            path = waiting.pop()
            found.add(path)
            script = test_plan.ROOT / path
            for module in re.findall(r"^import (\w+)$", script.read_text(encoding="utf-8"), re.M):
                beside = script.with_name(f"{module}.py")
                if beside.exists():
                    waiting.add(beside.relative_to(test_plan.ROOT).as_posix())
            waiting -= found
        self.assertIn("scripts/ci/junit_reports.py", found)
        for path in found:
            self.assertEqual(self.affected(path), EVERYTHING, path)


class Documents(unittest.TestCase):
    """Three files say which documents the tests read. One that a list lacks is not tested."""

    def listed(self, path, pattern):
        text = (test_plan.ROOT / path).read_text(encoding="utf-8")
        found = " ".join(re.findall(pattern, text, re.M)).replace("|", " ").split()
        return sorted(entry.rstrip("*") for entry in found if entry.startswith("docs/"))

    def test_the_path_filter_of_pull_requests(self):
        listed = self.listed("scripts/ci/changed-paths.sh", r"^\s*(\S+)\) code=true")
        self.assertEqual(listed, sorted(test_plan.DOCUMENTS))

    def test_the_path_filter_of_pushes(self):
        listed = self.listed(".github/workflows/extended.yml", r"^\s*- (docs/\S+)$")
        self.assertEqual(listed, sorted(test_plan.DOCUMENTS))


class Check(unittest.TestCase):
    FILES = ("crates/base/a.rs", "docs/a.md", "docs/schemas/s.json", "scripts/a.sh")

    def unknown(self, name, code):
        covered = {p for p in self.FILES if name in test_plan.affected([p], FOLDERS, NEEDS)}
        text = f'Path::new(env!("CARGO_MANIFEST_DIR")){code}'
        folder = FOLDERS[name]
        return list(
            test_plan.unknown_reads(name, folder, folder + "x.rs", text, covered, self.FILES)
        )

    def test_a_crate_that_reads_every_crate_does_not_read_every_document(self):
        for allowed in ("../base", "../..", "../../docs/schemas", "../../target"):
            self.assertEqual(self.unknown("lumen-i18n", f'.join("{allowed}")'), [], allowed)
        for unknown in ("../../docs/a.md", "../../docs", "../../scripts", "../../gone"):
            self.assertEqual(self.unknown("lumen-i18n", f'.join("{unknown}")'), [unknown])
        chained = '.join("../..")\n    .join("docs/a.md")'
        self.assertEqual(self.unknown("lumen-i18n", chained), ["../../docs/a.md"])

    def test_any_other_crate_reads_only_what_it_depends_on(self):
        self.assertEqual(self.unknown("top", '.join("../base/a.rs")'), [])
        self.assertEqual(self.unknown("base", '.join("../..")'), ["../.."])


if __name__ == "__main__":
    unittest.main()
