import unittest

import numpy as np

from lod_quality import changed, plan, SCALES
from lod_display import intervals, stats


class LodTests(unittest.TestCase):
    def test_samples(self):
        dt=intervals({"samples":[[0,0],[0,6],[1,12],[4,53]]})
        self.assertEqual(dt,[6,6,41])
        s=stats(dt)
        self.assertAlmostEqual(s["fps"],3000/53)
        self.assertEqual(s["p99_ms"],41)
        self.assertEqual(s["over_16_67"],1)
        self.assertEqual(s["median_ms"],6)
        with self.assertRaises(ValueError):
            intervals({"samples":[[0,15],[1,10]]})

    def test_probe(self):
        seq=list(plan())
        self.assertEqual(len(seq),len(set(x[:3] for x in seq)))
        for mode in (2,3,4):
            for pose in (300,1500):
                self.assertEqual([(t,s) for m,t,p,s in seq if m==mode and p==pose and t<20],
                                 list(enumerate(SCALES)))

    def test_changed(self):
        a=np.zeros((1,3,3),dtype=np.uint8)
        b=np.array([[[8,8,8],[255,255,255],[0,0,9]]],dtype=np.uint8)
        self.assertEqual(changed(a,b),2)
        self.assertEqual(changed(b,a),2)
        self.assertEqual(changed(a,a),0)
