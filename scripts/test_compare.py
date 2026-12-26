import json
import tempfile
import unittest
from pathlib import Path

import numpy as np

from compare import record
from quality import compare
from report import report


class MeasurementTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name)
        self.scene = np.arange(16*16*3, dtype=np.uint8).reshape(16, 16, 3)

    def test_image_equivalence(self):
        match = compare(self.scene, self.scene)
        self.assertTrue(match["passed"])
        self.assertAlmostEqual(match["ssim"], 1)
        self.assertEqual(match["rmse"], 0)
        self.assertFalse(compare(self.scene, 255-self.scene)["passed"])
        empty = np.zeros_like(self.scene)
        self.assertFalse(compare(empty, empty)["passed"])

    def test_csv_averages_and_workload_guard(self):
        run = dict(frames=2, warmup_ms=10, submits=2, width=1280, height=720,
                   draws=100, triangles=1200, frames_per_batch=2,
                   fps=400, rows=[[1, .1, 0], [1, .1, 2]])
        (self.path / "run.json").write_text(json.dumps(run))
        self.assertEqual(record(self.path, "A", 2, 10), 400)
        self.assertEqual(json.loads((self.path / "summary.json").read_text())["wait_ms_per_frame"], 1)
        self.assertEqual(len((self.path / "frames.csv").read_text().splitlines()), 3)
        with self.assertRaises(ValueError):
            record(self.path, "C", 3, 10)

    def test_incomplete_rounds(self):
        (self.path / "environment.json").write_text('{"rounds": 5}')
        (self.path / "summary.json").write_text('{"runs": []}')
        with self.assertRaises(ValueError):
            report(self.path)


if __name__ == "__main__":
    unittest.main()
