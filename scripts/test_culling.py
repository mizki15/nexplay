import unittest

from culling import ORDERS, PATHS, RATIOS, schedule, sample, aggregate


class VisibilityTests(unittest.TestCase):
    def test_every_order_once_per_ratio(self):
        for p in RATIOS:
            orders = [tuple(mode for _,ratio,mode in schedule(10000,i) if ratio==p)
                      for i in range(6)]
            self.assertCountEqual(orders,ORDERS)

    def test_timing_and_count_validation(self):
        t = dict(scene_objects=10000,percent=25,path="Culled",objects=2500,triangles=30000,
                 frames=32,submits=32,draws=1,frames_per_batch=32,timestamp_enabled=False,
                 width=1920,height=1080,rows=[[.02,.01,0]]*31+[[.02,.01,1]],
                 elapsed_ms=4,pass_ms=[.05]*32,compute_ms=[.01]*32,span_ms=[.08]*32)
        data=sample(t,[10000,25,2],32)
        self.assertAlmostEqual(data["cpu_ms"],.03)
        self.assertAlmostEqual(data["gpu_ms"],.08)
        self.assertEqual(data["fps"],8000)
        for change in (dict(objects=10000),dict(span_ms=None),dict(compute_ms=[None]*32),
                       dict(triangles=120000),dict(span_ms=[.04]*32)):
            with self.assertRaises(ValueError):
                sample(t|change,[10000,25,2],32)

    def test_speedup_pairs_same_round(self):
        rows=[]
        for i in range(3):
            for n,p,k in schedule(10000,i):
                fps=([100,300,500],[100,200,300],[300,600,400])[k][i]
                rows.append(dict(total=n,visible=p,mode=PATHS[k],fps=fps,max_wait_ms=1))
        stats=aggregate(rows,3)
        for s in stats.values():
            self.assertEqual(s["vs_Direct"]["speedup"],2)
            self.assertEqual(s["vs_Direct"]["wins"],2)
        with self.assertRaises(ValueError):
            aggregate(rows[:-1],3)
