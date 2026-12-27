import unittest
from alpine import metrics, ORDERS, HOLDOUT, TICKS


class AlpineTests(unittest.TestCase):
    def test_plan(self):
        self.assertEqual(len(set(ORDERS)),6)
        self.assertTrue(set(HOLDOUT)<set(TICKS))
        self.assertTrue(all(order.count(2)==1 for order in ORDERS))

    def test_mixed_lod_workload(self):
        t=dict(mode=2,frames=32,width=1920,height=1080,submits=32,
               timestamp_enabled=False,frames_per_batch=32,draws=4,
               rows=[[0.05,0.03,0]]*32,elapsed_ms=32,
               lod_counts=[[10,20,30]]*32,pass_ms=[0.6]*32,
               compute_ms=[0.02]*32,span_ms=[0.71]*32)
        mesh=[200,100,50,10]
        row=metrics(t,2,32,mesh)
        self.assertEqual(row["triangles"],2500)
        self.assertEqual(row["gpu_ms"],0.71)
        self.assertAlmostEqual(row["cpu_ms"],0.08)
        for change in (dict(lod_counts=[[1000,20,30]]*32),dict(lod_counts=[]),
                       dict(submits=31),dict(span_ms=[0.1]*32),dict(compute_ms=None)):
            with self.assertRaises(ValueError):
                metrics(t|change,2,32,mesh)
        with self.assertRaises(ValueError):
            metrics(t|dict(mode=1,draws=2),1,32,mesh)
