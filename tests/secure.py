"""End-to-end tests using disposable offline keys and a loopback TLS server."""
from functools import partial
from hashlib import sha256
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import ssl
import subprocess
import tempfile
import threading
import unittest

from package import ROOT, EXE, WAVE, EXPECTED


class SecureTest(unittest.TestCase):
    def openssl(self, *args):
        subprocess.run(["openssl", *args], cwd=self.work, check=True,
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15)

    def sign(self):
        self.openssl("pkeyutl", "-sign", "-rawin", "-inkey", "sign.key",
                     "-in", "dist/manifest.json", "-out", "dist/manifest.sig")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory(dir=ROOT / "target")
        self.addCleanup(tmp.cleanup)
        self.work = Path(tmp.name)
        self.dist = shutil.copytree(WAVE, self.work / "dist")
        self.manifest = self.dist / "manifest.json"
        self.openssl("genpkey", "-algorithm", "ED25519", "-out", "sign.key")
        self.openssl("pkey", "-in", "sign.key", "-pubout", "-outform", "DER", "-out", "pub.der")
        self.sign()
        self.openssl("req", "-new", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
                     "-nodes", "-days", "1", "-subj", "/CN=TestCA", "-addext",
                     "basicConstraints=critical,CA:TRUE", "-keyout", "ca.key", "-out", "ca.pem")
        self.openssl("req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
                     "-nodes", "-subj", "/CN=localhost", "-keyout", "tls.key", "-out", "tls.csr")
        (self.work / "ext").write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n")
        self.openssl("x509", "-req", "-in", "tls.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
                     "-CAcreateserial", "-days", "1", "-extfile", "ext", "-out", "tls.pem")
        self.requests = []
        self.redirect = False
        case = self

        class Handler(SimpleHTTPRequestHandler):
            def do_GET(self):
                case.requests.append(self.path)
                if case.redirect:
                    self.send_response(302)
                    self.send_header("Location", "/redirected")
                    self.end_headers()
                    return
                super().do_GET()

            def log_message(self, *args):
                pass

        server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=self.dist))
        self.addCleanup(server.server_close)
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(self.work / "tls.pem", self.work / "tls.key")
        server.socket = ctx.wrap_socket(server.socket, server_side=True)
        thread = threading.Thread(target=server.serve_forever, args=(0.05,), daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(server.shutdown)
        self.url = f"https://127.0.0.1:{server.server_port}/manifest.json"
        self.online = ["--url", self.url, "--key", "pub.der", "--ca", "ca.pem"]

    def check(self, args=None, error=None):
        proc = subprocess.run([EXE, "run", *(args or self.online), "--ticks", "2000"],
                              env=dict(os.environ, NEXPLAY_CACHE=str(self.work / "cache")),
                              timeout=35, cwd=self.work, capture_output=True, text=True)
        self.assertEqual(proc.returncode, 2 if error else 0, (proc.stdout, proc.stderr))
        if error:
            self.assertIn(error, proc.stderr)
            self.assertNotIn("output_sha256", proc.stdout)
        else:
            self.assertIn("output_sha256=" + EXPECTED, proc.stdout)

    def test_tls(self):
        self.check(self.online[:-2], "HTTPS GET")
        self.check(["--url", self.url.replace("127.0.0.1", "localhost"), *self.online[2:]], "HTTPS GET")
        self.check(["--url", self.url.replace("https:", "http:"), *self.online[2:]], "expected HTTPS")
        self.assertEqual(self.requests, [])
        self.redirect = True
        self.check(error="302")
        self.assertEqual(self.requests, ["/manifest.json"])

    def test_signature(self):
        self.manifest.write_bytes(self.manifest.read_bytes() + b" ")
        self.check(error="invalid manifest signature")
        self.assertEqual(self.requests, ["/manifest.json", "/manifest.sig"])
        self.sign()
        self.openssl("genpkey", "-algorithm", "ED25519", "-out", "other.key")
        self.openssl("pkey", "-in", "other.key", "-pubout", "-outform", "DER", "-out", "pub.der")
        self.check(error="invalid manifest signature")
        (self.dist / "manifest.sig").unlink()
        self.check(error="404")

    def test_signed_cache(self):
        self.check()
        self.assertEqual(self.requests, ["/manifest.json", "/manifest.sig", "/game.wasm", "/scene.json"])
        key = sha256(self.manifest.read_bytes()).hexdigest()
        offline = ["--cached", key, "--key", "pub.der"]
        self.check(offline)
        (self.work / "cache/signatures" / key).write_bytes(bytes(64))
        self.check(offline, "invalid manifest signature")
        self.check()
        self.assertEqual(self.requests[4:], ["/manifest.json", "/manifest.sig"])

    def test_wasm_integrity(self):
        file = self.dist / "game.wasm"
        file.write_bytes(b"!" + file.read_bytes()[1:])
        self.check(error="SHA-256 mismatch")
        self.assertFalse((self.work / "cache/manifests").exists())
        meta = json.loads(self.manifest.read_bytes())
        meta["files"][0]["sha256"] = sha256(file.read_bytes()).hexdigest()
        self.manifest.write_text(json.dumps(meta))
        self.sign()
        self.check(error="magic")


if __name__ == "__main__":
    unittest.main()
