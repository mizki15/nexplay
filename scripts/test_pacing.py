import unittest
from pacing import summary


class PacingTests(unittest.TestCase):
    def setUp(self):
        self.data=dict(height=2160,width=3840,lod=4,surface=[1920,1080],duration_ms=1100,
                       dpr=1,viewport=[1920,1080],adapter_probe={"isFallbackAdapter":False},
                       unfocused=0,timeouts=0,samples=[[0,1],[1,7],[61,1010],[66,1101]])

    def test_spikes_kept(self):
        s=summary(self.data,2160,1100,"main")
        self.assertEqual(s["over50"],2)
        self.assertEqual(s["over1000"],1)
        self.assertEqual(s["max_ms"],1003)
        self.assertAlmostEqual(s["fps"],3/1.1)

    def test_worker_interruptions(self):
        self.data.update(pacing="worker",interruptions=1)
        self.assertFalse(summary(self.data,2160,1100,"worker")["valid"])
        with self.assertRaises(ValueError):
            summary(self.data,2160,1100,"main")

    def test_profile_and_resolution(self):
        self.data.update(probe={})
        self.assertTrue(summary(self.data,2160,1100,"profile")["valid"])
        self.data["viewport"]=[1280,720]
        with self.assertRaises(ValueError):
            summary(self.data,2160,1100,"profile")
