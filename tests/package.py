"""Run after scripts/build-package.ps1. Only the generated Wave fixture is executed."""
from functools import partial
from hashlib import sha256
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import unittest

ROOT = Path(__file__).resolve().parents[1]
EXE = ROOT / "target/release/nexplay.exe"
WAVE = ROOT / "target/wave"
EXPECTED = (ROOT / "tests/wave.sha256").read_text().strip()


class PackageTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(dir=ROOT / "target")
        self.addCleanup(temp.cleanup)
        self.cache = Path(temp.name) / "cache"
        self.folder = shutil.copytree(WAVE, Path(temp.name) / "package")
        self.path = self.folder / "manifest.json"
        self.raw = self.path.read_bytes()

    def cli(self, *args, fail=False):
        p = subprocess.run([EXE, *args], capture_output=True, encoding="utf-8", timeout=15,
                           env=dict(os.environ, NEXPLAY_CACHE=str(self.cache)))
        self.assertEqual(p.returncode, 2 if fail else 0, (p.stdout, p.stderr))
        if not fail and "--ticks" in args:
            self.assertIn("entities=64 ", p.stdout)
            self.assertIn("output_sha256=" + EXPECTED, p.stdout)
        return p.stderr if fail else p.stdout

    def test_local(self):
        self.cli("validate", self.path)
        self.cli("run", "--manifest", self.path, fail=True)
        self.cli("run", "--manifest", self.path, "--dev", "--ticks", "2000")
        for key, bad in [("abi_version", 2), ("min_runtime", "99.0.0"),
                         ("permissions", ["network"]), ("unexpected", True)]:
            self.path.write_text(json.dumps(dict(json.loads(self.raw), **{key: bad})))
            self.cli("validate", self.path, fail=True)
        self.path.write_bytes(self.raw)
        scene = self.folder / "scene.json"
        scene.write_bytes(scene.read_bytes().replace(b"0.12", b"0.11"))
        self.assertIn("SHA-256", self.cli("validate", self.path, fail=True))

    def test_delivery(self):
        requests = []

        class Handler(SimpleHTTPRequestHandler):
            def log_message(self, *args):
                requests.append(self.path)

        serve = partial(Handler, directory=self.folder)
        key = sha256(self.raw).hexdigest()
        offline = ["run", "--cached", key, "--dev", "--ticks", "2000"]
        with ThreadingHTTPServer(("127.0.0.1", 0), serve) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                url = f"http://127.0.0.1:{server.server_port}/manifest.json"
                online = ["run", "--url", url, "--dev", "--ticks", "2000"]
                self.assertIn("cache_hits=0/2", self.cli(*online))
                self.assertIn("cache_hits=2/2", self.cli(*online))
                self.assertEqual(requests, ["/manifest.json", "/game.wasm",
                                            "/scene.json", "/manifest.json"])
                obj = self.cache / "objects" / sha256((self.folder / "scene.json").read_bytes()).hexdigest()
                obj.write_bytes(b"corrupt")
                self.cli(*offline, fail=True)
                self.assertIn("cache_hits=1/2", self.cli(*online))
                self.assertEqual(requests[4:], ["/manifest.json", "/scene.json"])
            finally:
                server.shutdown()
                thread.join()
        self.cli(*offline)
        (self.cache / "manifests" / key).write_bytes(b"{}")
        self.cli(*offline, fail=True)


if __name__ == "__main__":
    unittest.main()
