import json
from pathlib import Path
import tempfile
import unittest

from diagnose import summarize as diagnose
from display import summarize as display
from analysis_report import render


class MeasurementTests(unittest.TestCase):
    def test_partial_batch_and_rounded_timestamps(self):
        t = dict(case="gpu32",height=720,width=1280,frames=33,submits=33,frames_per_batch=32,
                 draws=100,triangles=1200,timestamp_enabled=True,elapsed_ms=33,
                 rows=[[0,0,0]]*31 + [[0,0,1],[0,0,2]],gpu_ms=[0]*32+[0.1])
        result = diagnose(t,720,33)
        self.assertEqual(result["waits"],2)
        self.assertEqual(result["ms_per_wait"],1.5)
        self.assertAlmostEqual(result["gpu_ms"],0.1/33)
        t["gpu_ms"] = [0]*33
        self.assertIsNone(diagnose(t,720,33)["gpu_ms"])
        t["rows"][0] = [0,0,1]
        with self.assertRaises(ValueError):
            diagnose(t,720,33)

    def test_display_interval_and_invalid_focus(self):
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            dest = base / "720-A"
            dest.mkdir()
            run = dict(samples=[[0,7],[0,13],[1,19],[4,67]],height=720,width=1280,
                       unfocused=1,duration_ms=60)
            (dest / "run.json").write_text(json.dumps(run))
            data = display(dest,720)
            self.assertFalse(data["valid"])
            self.assertEqual(data["skipped_ticks"],2)
            self.assertEqual(data["fps"],50)
            self.assertEqual(data["p99_ms"],48)
            (base/"summary.json").write_text(json.dumps({"runs":{"720-A": data}}))
            render(base)
            self.assertIn("720-A/frames.csv",(base/"report.html").read_text(encoding="utf8"))
