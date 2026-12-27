"""Interactive Windows GUI smoke test. Uses only a temporary library."""
import os
import subprocess
import unittest
import updates
from package import ROOT


class Launcher(unittest.TestCase):
    def test_library(self):
        fixture = updates.Updates()
        self.addCleanup(fixture.doCleanups)
        fixture.setUp()
        fixture.install()
        fixture.publish("0.2.0")
        subprocess.run(["powershell.exe", "-NoProfile", "-File", ROOT / "tests/launcher.ps1"],
                       check=True, timeout=70,
                       env=dict(os.environ, LOCALAPPDATA=str(fixture.work / "account"),
                                NEXPLAY_CACHE=str(fixture.work / "cache")))
        self.assertEqual(fixture.item()["version"], "0.2.0")
        self.assertEqual(fixture.requests, ["/manifest.json", "/manifest.sig"])


if __name__ == "__main__":
    unittest.main()
