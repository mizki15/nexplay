import json
import tempfile
import unittest
from pathlib import Path
from draws import CASES, aggregate, extract, metrics


def trial(n,d):
    return dict(objects=n,draws=d,triangles=n*12,frames=32,width=1920,height=1080,
                frames_per_batch=32,submits=32,timestamp_enabled=False,elapsed_ms=16,
                issue_ms=[0.1]*32,rows=[[0.2,0.03,0]]*32,pass_ms=[0.0,0.2]*16)


class DrawTests(unittest.TestCase):
    def test_separate_timers(self):
        t = trial(10000,4000)
        result = metrics(t,32,1080)
        self.assertEqual(result["fps"],2000)
        self.assertEqual(result["max_wait_ms"],0)
        self.assertEqual(result["issue_ms"],0.1)
        self.assertEqual(result["encode_ms"],0.2)
        self.assertEqual(result["gpu_ms"],0.1)
        t.pop("pass_ms")
        self.assertIsNone(metrics(t,32,1080)["gpu_ms"])

    def test_incompatible_samples(self):
        for change in [dict(triangles=12000),dict(frames_per_batch=2),dict(issue_ms=[]),
                       dict(pass_ms=[None]*32),dict(draws=7000),dict(timestamp_enabled=True)]:
            with self.subTest(change=change),self.assertRaises(ValueError):
                metrics(trial(10000,4000)|change,32,1080)

    def test_all_workloads_and_rounds(self):
        self.assertEqual({d for n,d in CASES if n==10000},{1,100,1000,4000,10000})
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder)
            for i,elapsed in enumerate([8,32,16]):
                for m in "AC":
                    dest=root/str(i+1)/m
                    dest.mkdir(parents=True)
                    trials=[trial(n,d)|dict(elapsed_ms=elapsed) for n,d in CASES]
                    (dest/"run.json").write_text(json.dumps(dict(round=i,trials=trials)))
                    extract(dest,i,32,1080)
            stats=aggregate(root,3)["A"]["10000/4000"]
            self.assertEqual((stats["min_fps"],stats["fps"],stats["max_fps"]),(1000,2000,4000))
            trials[-1]=trials[0]
            (dest/"run.json").write_text(json.dumps(dict(round=2,trials=trials)))
            with self.assertRaises(ValueError):
                extract(dest,2,32,1080)
