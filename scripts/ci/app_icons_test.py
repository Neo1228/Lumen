"""The committed icons are what scripts/app_icons.py writes."""

import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent.parent))

import app_icons  # noqa: E402


class AppIcons(unittest.TestCase):
    def test_committed_files_match_the_script(self):
        self.assertEqual(
            app_icons.stale(app_icons.build()), [], "run scripts/app_icons.py"
        )


if __name__ == "__main__":
    unittest.main()
