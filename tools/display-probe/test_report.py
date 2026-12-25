"""An unrelated refresh must never be reported as a successful presentation."""
import unittest
from report import check


class FrameCounters(unittest.TestCase):
    def setUp(self):
        self.row = dict(hz=10000000, input=1, drawn=10, before_present=11,
                        after_present=13, sync_qpc=50, observed_qpc=65,
                        sent=7, observed_count=7, refresh=24, sync_refresh=24,
                        frame=4, status=0, error=0)

    def test_exact_refresh(self):
        self.assertEqual(check(self.row, None), "confirmed")
        self.assertEqual(check(dict(self.row, frame=3), None), "warmup")

    def test_mismatch_and_drop(self):
        for changes in (dict(sent=8), dict(sent=6), dict(sync_refresh=25),
                        dict(refresh=0), dict(status=1), dict(error=-1), dict(hz=0),
                        dict(sync_qpc=2), dict(sync_qpc=80), dict(drawn=20)):
            with self.subTest(**changes):
                self.assertNotEqual(check(dict(self.row, **changes), None), "confirmed")

    def test_repeated_observation(self):
        self.assertEqual(check(self.row, self.row), "repeated-frame")


if __name__ == "__main__":
    unittest.main()
