import unittest
from etl_waits import durations


class Scheduling(unittest.TestCase):
    def test_wait_ready_run(self):
        events=[(10,5),(2010,1),(1002010,2),(1005010,5)]
        self.assertEqual(durations(events,1010,1003010),
                         dict(running=1,ready=1000,waiting=1,other=0))

    def test_missing_or_inverted(self):
        for events in [[],[(1,5)],[(0,1),(20,2),(10,5),(100,2)]]:
            with self.assertRaises(ValueError):
                durations(events,1,90)
