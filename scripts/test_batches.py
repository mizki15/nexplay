import unittest

from batches import GRID, aggregate, confirm, explore, sample, shortlist
from batch_report import batch_size, compromise, paired


class BatchTests(unittest.TestCase):
    def test_grid_and_counterbalance(self):
        self.assertEqual(len(set(GRID)),52)
        self.assertEqual((min(GRID),max(GRID)),(1,1000))
        for i in range(6):
            self.assertEqual(sorted(explore(i)),[[n,32] for n in GRID])
            plan=confirm(i,[1,7,100,120])
            self.assertEqual(len(plan),8)
            for s in (2,32,128):
                self.assertEqual(plan.index([100,s])-plan.index([1,s]),1 if i%2==0 else -1)
            self.assertEqual(plan,confirm(i,[1,7,100,120]))

    def test_metric_guards(self):
        trial=dict(objects=10000,triangles=120000,draws=7,frames_per_batch=32,width=1920,
                   height=1080,frames=33,submits=33,timestamp_enabled=False,
                   issue_ms=[0.01]*33,pass_ms=[.05]*33,elapsed_ms=16.5,
                   rows=[[.1,.2,0]]*31+[[.1,.2,1],[.1,.2,2]])
        row=sample(trial,[7,32],33)
        self.assertEqual(row["fps"],2000)
        self.assertAlmostEqual(row["cpu_ms"],.3)
        self.assertEqual(row["max_wait_ms"],2)
        for change in [dict(objects=9999),dict(triangles=240000),dict(pass_ms=[0]*33),
                       dict(draws=6),dict(frames_per_batch=2),dict(rows=[[0,0,1]]*33)]:
            with self.assertRaises(ValueError):
                sample(trial|change,[7,32],33)
        with self.assertRaises(ValueError):
            aggregate([{"a":row},{"b":row}])

    def test_independent_selection_and_joint_score(self):
        scan={m:{f"{d}/32":{"fps":d if m=="A" else 1001-d} for d in GRID} for m in "AC"}
        self.assertEqual(shortlist(scan),[1,2,3,100,750,875,1000])
        data={m:{f"{d}/32":{"fps":v} for d,v in zip([1,7,100],values)}
              for m,values in [("A",[100,90,40]),("C",[90,190,200])]}
        self.assertEqual(compromise(data),(7,.9))
        self.assertEqual(batch_size(100),"100")
        self.assertEqual(batch_size(7),"1,428–1,429")

    def test_pair_statistics_keep_same_round(self):
        x=dict(fps=100,wall_ms=10,issue_ms=.1,cpu_ms=1,gpu_ms=3,wait_ms=9)
        y=x|dict(fps=125,wall_ms=8,wait_ms=7)
        rows=[{"1/32":a,"100/32":b} for a,b in [(x,y),(y,x)]]
        result=paired(rows,32)
        self.assertEqual(result["wins"],1)
        self.assertAlmostEqual(result["first_1"],25)
        self.assertAlmostEqual(result["first_100"],-20)
        self.assertEqual(result["wait_us"],0)
