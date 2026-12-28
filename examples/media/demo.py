"""Disposable two-release SDK demonstration. No OS trust or user library changes."""
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from examples.media.prepare import generate
from sdk.build import build, HOST
from server.nxp import Channel, Handler, Server, publish


def certificates(work):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=work, check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=20)
    openssl("genpkey", "-algorithm", "ED25519", "-out", "sign.key")
    openssl("pkey", "-in", "sign.key", "-pubout", "-outform", "DER", "-out", "pub.der")
    for name in ("ca", "tls"):
        openssl("genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256",
                "-out", name + ".key")
    openssl("req", "-new", "-x509", "-key", "ca.key", "-days", "1", "-subj", "/CN=NEXPLAY Demo CA",
            "-addext", "basicConstraints=critical,CA:TRUE", "-out", "ca.pem")
    openssl("req", "-new", "-key", "tls.key", "-subj", "/CN=localhost", "-out", "tls.csr")
    (work/"ext").write_text("subjectAltName=IP:127.0.0.1\nbasicConstraints=CA:FALSE\n")
    openssl("x509", "-req", "-in", "tls.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-CAcreateserial", "-days", "1", "-extfile", "ext", "-out", "tls.pem")


class Demo:
    def __init__(self, work):
        self.work = work
        self.env = dict(os.environ, LOCALAPPDATA=str(work/"account"), NEXPLAY_CACHE=str(work/"cache"))
        self.root = work/"channel"
        certificates(work)
        self.public = (work/"pub.der").read_bytes()
        for revision in (1,2):
            assets = work / f"assets{revision}"
            generate(assets, revision)
            out = work / str(revision)
            build(ROOT/"examples/media", out, assets)
            subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", work/"sign.key",
                            "-in", out/"manifest.json", "-out", out/"manifest.sig"], check=True)
        self.deploy(1)

    def deploy(self, revision):
        return publish(self.work / str(revision), self.root, self.public)

    def cli(self, *args):
        return subprocess.check_output([HOST, *args], cwd=self.work, env=self.env,
                                       encoding="utf-8", timeout=40)


@contextmanager
def serve(handler=Handler):
    with tempfile.TemporaryDirectory(dir=ROOT/"target") as tmp:
        work = Path(tmp)
        demo = Demo(work)
        with Server(Channel(demo.root, demo.public), work/"tls.pem", work/"tls.key", 0, handler) as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            try:
                demo.url = f"https://127.0.0.1:{server.server_port}/manifest.json"
                added = demo.cli("keys", "add", "pub.der", demo.url, "--ca", "ca.pem")
                demo.id = added.strip().split("/")[-1]
                yield demo
            finally:
                server.shutdown()
                thread.join()


if __name__ == "__main__":
    with serve() as demo:
        with subprocess.Popen([HOST.with_name("Nexplay.Launcher.exe")], env=demo.env) as gui:
            print(demo.url)
            input("Launch the 127.0.0.1 item, close its window, then press Enter to publish 1.1.0. ")
            demo.deploy(2)
            print("Check for updates, launch again, then close the launcher to stop the service.")
            gui.wait()
