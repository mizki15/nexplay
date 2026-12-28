"""Real launcher -> HTTPS -> AppContainer -> DX12. Requires an interactive desktop."""
import json
from hashlib import sha256
from pathlib import Path
import ssl
import subprocess
import sys
import time
import unittest
import urllib.error
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from examples.media.demo import serve, Handler, HOST


class MediaTest(unittest.TestCase):
    def test_signed_invalid_media(self):
        class Quiet(Handler):
            def log_message(self, *args):
                pass

        with serve(Quiet) as d:
            d.cli("library", "update", d.id)
            source = d.work / "2"
            for name, reason in [("texture.png", "texture.png"), ("model.obj", "model.obj"),
                                 ("sound.wav", "canonical WAV")]:
                with self.subTest(asset=name):
                    data = (source/name).read_bytes()
                    raw = (source/"manifest.json").read_bytes()
                    bad = b"invalid"
                    (source/name).write_bytes(bad)
                    manifest = json.loads(raw)
                    asset = next(a for a in manifest["files"] if a["path"] == name)
                    asset.update(size_bytes=len(bad), sha256=sha256(bad).hexdigest())
                    asset.pop("chunks", None)
                    (source/"manifest.json").write_text(json.dumps(manifest))
                    subprocess.run(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey",
                                    d.work/"sign.key", "-in", source/"manifest.json",
                                    "-out", source/"manifest.sig"], check=True)
                    d.deploy(2)
                    proc = subprocess.run([HOST, "library", "update", d.id], env=d.env,
                                          capture_output=True, encoding="utf8", timeout=20)
                    self.assertEqual(proc.returncode, 2)
                    self.assertIn(reason, proc.stderr)
                    self.assertEqual(json.loads(d.cli("library","list"))[0]["version"], "1.0.0")
                    (source/name).write_bytes(data)
                    (source/"manifest.json").write_bytes(raw)
            self.assertIn("entities=1", d.cli("run","--installed",d.id,"--ticks","1"))

    def test_distribution(self):
        requests = []

        class Log(Handler):
            def do_GET(self):
                requests.append(self.path)
                super().do_GET()

        with serve(Log) as d:
            def capture(index):
                target = d.work / f"{index}.bgra"
                result = d.cli("run","--installed",d.id,"--ticks","60","--capture",target)
                self.assertIn("entities=1",result)
                data=target.read_bytes()
                self.assertEqual(len(data),1280*720*4)
                self.assertGreater(len(set(data[::4])),40)
                return data

            self.assertIsNone(json.loads(d.cli("library","list"))[0]["version"])
            with subprocess.Popen(["powershell.exe","-NoProfile","-File",ROOT/"tests/media.ps1",
                                   "-Work",d.work],env=d.env) as gui:
                for _ in range(250):
                    if (d.work/"first-done").exists() or gui.poll() is not None:
                        break
                    time.sleep(.1)
                self.assertTrue((d.work/"first-done").exists())
                self.assertEqual(json.loads(d.cli("library","list"))[0]["version"],"1.0.0")
                before=capture(1)
                self.assertEqual(requests[:4],["/manifest.json","/manifest.sig","/game.wasm","/scene.json"])
                self.assertEqual(sum(p.startswith("/chunks/") for p in requests),2)
                self.assertEqual(requests[-2:],["/texture.png","/sound.wav"])
                requests.clear()
                d.deploy(2)
                (d.work/"published").touch()
                self.assertEqual(gui.wait(timeout=45),0)
            item=json.loads(d.cli("library","list"))[0]
            self.assertEqual((item["version"],item["previous"]),("1.1.0","1.0.0"))
            self.assertEqual(requests,["/manifest.json","/manifest.sig","/texture.png",
                                       "/manifest.json","/manifest.sig"])
            after=capture(2)
            self.assertGreater(sum(a!=b for a,b in zip(before,after)),50000)
            d.cli("library","rollback",d.id)
            self.assertEqual(capture(3),before)
            pointer=(d.root/"current").read_bytes()
            (d.work/"1"/"sound.wav").write_bytes(b"bad")
            with self.assertRaisesRegex(ValueError,"Bad digest"):
                d.deploy(1)
            (d.work/"2"/"manifest.sig").write_bytes(bytes(64))
            with self.assertRaises(subprocess.CalledProcessError):
                d.deploy(2)
            self.assertEqual((d.root/"current").read_bytes(),pointer)
            context=ssl.create_default_context(cafile=str(d.work/"ca.pem"))
            for name in ["sign.key","tls.key","current","../manifest.json","unknown"]:
                with self.assertRaises(urllib.error.HTTPError) as error:
                    urllib.request.urlopen(d.url.replace("manifest.json",name),context=context,timeout=3)
                self.assertEqual(error.exception.code,404)


if __name__=="__main__":
    unittest.main()
