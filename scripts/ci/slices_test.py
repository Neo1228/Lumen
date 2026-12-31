#!/usr/bin/env python3
"""Tests of slices.py: every test runs in exactly one slice, and a gap is found."""

import re
import unittest

import slices

SECONDS = {("a", f"t{n}"): n for n in range(5, 25)}


class Deal(unittest.TestCase):
    def test_every_listed_test_is_in_exactly_one_slice(self):
        for count in (1, 3, 8, 30):
            dealt = slices.deal(SECONDS, count)
            self.assertEqual(len(dealt), count)
            self.assertEqual(sorted(sum(dealt, [])), sorted(SECONDS))

    def test_the_slices_take_about_the_same_time(self):
        loads = [sum(SECONDS[test] for test in one) for one in slices.deal(SECONDS, 4)]
        self.assertLessEqual(max(loads) - min(loads), min(SECONDS.values()))

    def test_the_checked_in_table_is_read_for_every_system(self):
        for system in ("linux", "windows", "macos"):
            self.assertTrue(slices.table(system), system)
        self.assertEqual(slices.table("other"), {})


class Filter(unittest.TestCase):
    def test_a_filter_names_whole_tests_of_one_binary(self):
        text = slices.filterset([("a::bin/a", "m::one"), ("a::bin/a", "m::two"), ("b", "x")])
        self.assertEqual(
            text, "(binary_id(=a::bin/a) & test(/^(m::one|m::two)$/)) | (binary_id(=b) & test(/^(x)$/))"
        )
        pattern = re.search(r"test\(/(.*?)/\)", text)[1]
        self.assertIsNone(re.search(pattern, "m::one_more"))

    def test_an_empty_slice_matches_nothing(self):
        self.assertEqual(slices.filterset([]), "none()")


class Verify(unittest.TestCase):
    WANTED = {("a", "one"), ("a", "two")}

    def test_each_once_is_right(self):
        self.assertEqual(slices.problems(self.WANTED, [("a", "two"), ("a", "one")]), [])

    def test_a_gap_a_repetition_and_a_stranger_are_named(self):
        self.assertEqual(
            slices.problems(self.WANTED, [("a", "one"), ("a", "one"), ("b", "x")]),
            ["1 tests in no slice: a two", "1 tests not in the list: b x",
             "1 tests in more than one slice: a one"],
        )  # fmt: skip

    def test_a_filter_that_selects_nothing_is_wrong(self):
        self.assertEqual(slices.problems(set(), []), ["no test was selected"])

    def test_the_list_leaves_out_what_the_filter_does(self):
        case = lambda status: {"filter-match": {"status": status}}  # noqa: E731
        found = {"rust-suites": {"a": {"testcases": {"t": case("matches"), "u": case("mismatch")}}}}
        self.assertEqual(slices.expected(found), {("a", "t")})


if __name__ == "__main__":
    unittest.main()
