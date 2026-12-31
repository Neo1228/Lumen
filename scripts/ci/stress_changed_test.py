#!/usr/bin/env python3
"""Tests of stress_changed.py: which tests a diff touches."""

import unittest

import stress_changed

SOURCE = """\
use x;

/// What it shows.
#[test]
fn first() {
    let a = "}";
}

mod inner {
    #[test]
    #[ignore]
    pub(crate) fn second() {
        if true {
        }
    }

    fn helper() {}

    #[tokio::test(flavor = "current_thread")]
    async fn third() {}
}
"""


class Tests(unittest.TestCase):
    def test_every_test_with_its_lines(self):
        self.assertEqual(
            stress_changed.tests(SOURCE), [("first", 3, 7), ("second", 10, 15), ("third", 19, 20)]
        )

    def test_a_change_picks_the_test_it_lies_in(self):
        self.assertEqual(stress_changed.chosen(SOURCE, [(6, 6)]), ["first"])
        self.assertEqual(stress_changed.chosen(SOURCE, [(11, 11), (20, 20)]), ["second", "third"])
        self.assertEqual(stress_changed.chosen(SOURCE, [(17, 17)]), [])

    def test_the_lines_of_a_diff(self):
        diff = "--- a/f.rs\n+++ b/f.rs\n@@ -1 +1,3 @@ fn x\n@@ -9,2 +10,0 @@\n+++ /dev/null\n@@ -1 +0,0 @@"
        self.assertEqual(stress_changed.changed_lines(diff), {"f.rs": [(1, 3), (10, 11)]})

    def test_the_filter(self):
        self.assertEqual(
            stress_changed.filterset({"b": {"z"}, "a": {"y", "x"}}),
            "(package(a) & test(/(^|::)(x|y)$/)) | (package(b) & test(/(^|::)(z)$/))",
        )
        self.assertEqual(stress_changed.filterset({}), "")


if __name__ == "__main__":
    unittest.main()
