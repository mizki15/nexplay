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
                              timeout=35, cwd=self.work, capture_output=True, encoding="utf-8")
        self.assertEqual(proc.returncode, 2 if error else 0, (proc.stdout, proc.stderr))
        if error:
            self.assertIn(error, proc.stderr)
            self.assertNotIn("output_sha256", proc.stdout)
        else:
            self.assertIn("output_sha256=" + EXPECTED, proc.stdout)

    def management(self, *args, error=None):
        p = subprocess.run([EXE, *args], cwd=self.work, encoding="utf-8", timeout=25,
                           env=dict(os.environ, LOCALAPPDATA=str(self.work / "account"),
                                    NEXPLAY_CACHE=str(self.work / "cache")),
                           capture_output=True)
        self.assertEqual(p.returncode, 2 if error else 0, (p.stdout, p.stderr))
        if error:
            self.assertIn(error, p.stderr)
        return p.stdout

    def test_revocation(self):
        add = ["keys", "add", "pub.der", self.url, "--ca", "ca.pem"]
        result = self.management(*add)
        key = sha256((self.work / "pub.der").read_bytes()).hexdigest()
        self.assertIn(key, result)
        self.assertEqual(self.management("keys", "list"), result)
        link = result.strip().splitlines()[-1]
        launch = ["run", "--registered", link.split("/")[-1], "--ticks", "2000"]
        self.assertIn(EXPECTED, self.management(*launch))
        self.management("keys", "revoke", key.upper())
        self.assertIn("status=revoked", self.management("keys", "list"))
        self.requests.clear()
        self.management("open", link, error="revoked")
        self.management("run", "--cached", sha256(self.manifest.read_bytes()).hexdigest(),
                        "--dev", "--ticks", "1", error="requires --key")
        for args in [add, launch, ["run", *self.online, "--ticks", "1"],
                     ["run", "--cached", sha256(self.manifest.read_bytes()).hexdigest(),
                      "--key", "pub.der", "--ticks", "1"]]:
            self.management(*args, error="revoked")
        self.assertEqual(self.requests, [])

    def test_bad_links(self):
        url = "nexplay://launch/" + "a" * 64
        for value in [url + "?dev", url + "#frag", url + "/../", url + "%20",
                      url + '" --dev', "nexplay://launch/https://example.org", self.url]:
            self.management("open", value, error="invalid")
        self.management("open", url, "--dev", error="exactly one")
        self.management("open", url, error="unregistered")
        self.assertEqual(self.requests, [])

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

    @unittest.skipUnless(os.name == "nt", "Windows token and Job Object")
    def test_worker_isolation(self):
        import ctypes as c
        from ctypes import wintypes as w
        kernel = c.WinDLL("kernel32", use_last_error=True)
        advapi = c.WinDLL("advapi32", use_last_error=True)
        kernel.OpenProcess.restype = w.HANDLE
        for kill_worker in [True, False]:
            with subprocess.Popen([EXE, "run", *self.online, "--ticks", "1000000"],
                                  env=dict(os.environ, NEXPLAY_CACHE=str(self.work / "cache")),
                                  cwd=self.work, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  encoding="utf-8") as host:
                try:
                    self.assertIn("manifest_sha256=", host.stdout.readline())
                    line = host.stdout.readline()
                    self.assertTrue(line.startswith("worker_pid="), line)
                    pid = int(line.split("=")[1])
                    self.assertNotEqual(pid, host.pid)
                    handle = w.HANDLE(kernel.OpenProcess(0x101001, False, pid))
                    self.assertTrue(handle)
                    self.addCleanup(kernel.CloseHandle, handle)
                    token = w.HANDLE()
                    self.assertTrue(advapi.OpenProcessToken(handle, 8, c.byref(token)))
                    self.addCleanup(kernel.CloseHandle, token)
                    label = c.create_string_buffer(256)
                    length = w.DWORD()
                    self.assertTrue(advapi.GetTokenInformation(token, 25, label, 256, c.byref(length)))
                    sid = c.c_void_p.from_buffer(label).value
                    # S-1-16-4096 is Low Mandatory Level.
                    self.assertEqual(c.string_at(sid, 12), bytes.fromhex("010100000000001000100000"))
                    if kill_worker:
                        self.assertTrue(kernel.TerminateProcess(handle, 3))
                        out, err = host.communicate(timeout=6)
                        self.assertEqual(host.returncode, 2, err)
                        self.assertIn("worker stopped", err)
                        self.assertNotIn("output_sha256=", out)
                    else:
                        host.kill()
                        host.wait(timeout=6)
                    self.assertEqual(kernel.WaitForSingleObject(handle, 5000), 0)
                finally:
                    if host.poll() is None:
                        host.kill()

    def test_signed_runaway(self):
        # Fully valid ABI and bounded memory. Only tick fails to return.
        wasm = bytes.fromhex(
            "0061736d01000000 0110036000017f60027f7f017f60017f017f"
            "030706000100000002 050401010101 074c07"
            "066d656d6f72790200 0b6162695f76657273696f6e0000 04696e69740001"
            "09696e7075745f7074720002 0a6f75747075745f7074720003"
            "0a6f75747075745f6c656e0004 047469636b0005"
            "0a2306 040041010b 040041000b 040041000b 040041200b 040041080b"
            "080003400c000b000b"
        )
        (self.dist / "game.wasm").write_bytes(wasm)
        meta = json.loads(self.manifest.read_bytes())
        meta["files"][0].update(size_bytes=len(wasm), sha256=sha256(wasm).hexdigest())
        self.manifest.write_text(json.dumps(meta))
        self.sign()
        self.check(error="fuel")

    def test_signed_invalid_guests(self):
        # Each malformed fixture has its own valid signature and declared digest.
        header = b"\0asm\x01\0\0\0"
        for payload, reason in [
            (b"\x08\x01\0", "start section forbidden"),
            (b"\x05\x03\x01\0\x01", "bounded wasm32"),
            (b"\x02\x07\x01\x01a\x01b\0\0", "imports forbidden"),
            (b"\x05\x05\x01\x01\x01\x81\x08", "bounded wasm32"),
        ]:
            with self.subTest(reason=reason):
                wasm = header + payload
                (self.dist / "game.wasm").write_bytes(wasm)
                meta = json.loads(self.manifest.read_bytes())
                meta["files"][0].update(size_bytes=len(wasm), sha256=sha256(wasm).hexdigest())
                self.manifest.write_text(json.dumps(meta))
                self.sign()
                self.check(error=reason)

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
