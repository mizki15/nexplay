"""Real HTTPS CLI, signed GLB slots and offline cache lifecycle."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
import wave

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from examples.media.demo import certificates
from examples.stream.prepare import generate
from server.nxp import Channel, Handler, Server


class Quiet(Handler):
    def log_message(self,*args):
        pass


class StreamTest(unittest.TestCase):
    def setUp(self):
        temp=tempfile.TemporaryDirectory(dir=ROOT/"target")
        self.addCleanup(temp.cleanup)
        self.work=Path(temp.name)
        self.cache=self.work/"cache"
        self.env=dict(os.environ,LOCALAPPDATA=str(self.work/"account"),NEXPLAY_CACHE=str(self.cache))

    def cli(self,*args,fails=False):
        p=subprocess.run([sys.executable,ROOT/"sdk/nxp.py",*args],cwd=self.work,
                         capture_output=True,encoding="utf8",timeout=25,env=self.env)
        self.assertEqual(p.returncode!=0,fails,(p.stdout,p.stderr))
        return p.stdout

    def test_scaffold(self):
        self.cli("init","project")
        self.cli("build","project","--out","dist")
        self.assertIn("entities=1",self.cli("run","--manifest","dist/manifest.json","--dev","--ticks","3"))

    def test_sound_slots(self):
        self.cli("init","audio")
        folder=self.work/"audio"
        guest=folder/"guest.rs"
        guest.write_text(guest.read_text().replace("if tick==0 {out.cube",
            "if tick==0{out.sound(2);}else if tick==1{out.sound(3);} if tick==0 {out.cube"))
        for asset in ("sound-2.wav","sound-3.wav"):
            with wave.open(str(folder/asset),"wb") as f:
                f.setparams((1,2,8000,0,"NONE","PCM"))
                f.writeframes(bytes(1600))
        project=folder/"project.json"
        settings=json.loads(project.read_bytes())
        settings["assets"]=["sound-2.wav","sound-3.wav"]
        project.write_text(json.dumps(settings))
        self.cli("build","audio","--out","audio-ok")
        self.assertIn("entities=1",self.cli("run","--manifest","audio-ok/manifest.json","--dev","--ticks","2"))
        settings["assets"].pop()
        project.write_text(json.dumps(settings))
        self.cli("build","audio","--out","undeclared")
        self.cli("run","--manifest","undeclared/manifest.json","--dev","--ticks","2",fails=True)

    def test_gpu_budget(self):
        src = self.work / "assets"
        generate(src, 1024)
        self.cli("build", ROOT / "examples/stream", "--assets", src, "--out", "dist")
        self.env.update(NEXPLAY_EAGER="0", NEXPLAY_UPLOAD_KIB="512",
                        NEXPLAY_HEIGHT="720", NEXPLAY_PROFILE_MS="0")
        self.env.pop("NEXPLAY_ADAPTIVE", None)
        for mib, mask, rejected in [(9, (1 << 7) | (1 << 8), 10), (1, 0, 12)]:
            self.env["NEXPLAY_VRAM_MIB"] = str(mib)
            path = self.work / f"gpu-{mib}.json"
            self.cli("run", "--manifest", "dist/manifest.json", "--dev", "--profile", path)
            report = json.loads(path.read_text())
            samples = report["stream"]
            self.assertEqual(report["upload_limits"], [512 << 10] * len(samples))
            self.assertEqual(report["cost_ms"], [])
            self.assertEqual(samples[-1][2:], [mask, rejected, 16380])
            self.assertLessEqual(max(s[0] for s in samples), 512 << 10)
            self.assertLessEqual(max(s[1] for s in samples), mib << 20)
            self.assertEqual(sum(s[0] for s in samples), mask.bit_count() * ((4 << 20) + 12*32))
            self.assertTrue(all(s[2] & ~mask == 0 for s in samples))

    def test_adaptive_defaults(self):
        src = self.work / "assets"
        generate(src, 1024)
        self.cli("build", ROOT / "examples/stream", "--assets", src, "--out", "dist")
        for key in ("NEXPLAY_UPLOAD_KIB", "NEXPLAY_ADAPTIVE", "NEXPLAY_FEEDBACK"):
            self.env.pop(key, None)
        self.env.update(NEXPLAY_EAGER="0", NEXPLAY_HEIGHT="720", NEXPLAY_PROFILE_MS="0",
                        NEXPLAY_VRAM_MIB="128")
        path = self.work / "adaptive.json"
        self.cli("run", "--manifest", "dist/manifest.json", "--dev", "--profile", path)
        report = json.loads(path.read_text())
        samples, limits = report["stream"], report["upload_limits"]
        self.assertEqual(len(samples), len(limits))
        self.assertEqual(len(samples), len(report["presents_ms"]))
        self.assertEqual(limits[0], 2 << 20)
        self.assertEqual(samples[-1][2:], [16380, 0, 16380])
        self.assertEqual(sum(s[0] for s in samples), 12*((4 << 20) + 12*32))
        seen = set()
        for frame, size, cpu_draw, cpu_copy, gpu_draw, gpu_copy, received in report["cost_ms"]:
            self.assertNotIn(frame, seen)
            seen.add(frame)
            self.assertGreater(received, frame)
            self.assertEqual(samples[frame][0], size)
            self.assertGreaterEqual(min(cpu_draw, cpu_copy, gpu_draw, gpu_copy), 0)
            if not size:
                self.assertEqual((cpu_copy, gpu_copy), (0, 0))
        for sample, limit in zip(samples, limits):
            self.assertLessEqual(sample[0], limit)
            self.assertTrue(512 << 10 <= limit <= 5 << 20)

    def test_stream_cache(self):
        certificates(self.work)
        src=self.work/"source"
        generate(src,128)
        self.cli("import","source/probe.gltf","--out","test.glb")
        self.assertEqual((self.work/"test.glb").read_bytes(),(src/"mesh-13.glb").read_bytes())
        model=json.loads((src/"probe.gltf").read_text())
        model["buffers"][0]["uri"]="../geometry.bin"
        (src/"external.gltf").write_text(json.dumps(model))
        self.cli("import","source/external.gltf","--out","bad.glb",fails=True)
        self.cli("build",ROOT/"examples/stream","--assets",src,"--out","dist")
        self.cli("sign","dist","--private-key","sign.key")
        self.cli("publish","dist","--key","pub.der","--root","repo")
        channel=Channel(self.work/"repo",(self.work/"pub.der").read_bytes())
        server=Server(channel,self.work/"tls.pem",self.work/"tls.key",0,Quiet)
        self.addCleanup(server.server_close)
        t=threading.Thread(target=server.serve_forever,daemon=True)
        t.start()
        self.addCleanup(t.join)
        self.addCleanup(server.shutdown)
        url=f"https://127.0.0.1:{server.server_port}/manifest.json"
        key=self.cli("keys","add","pub.der",url,"--ca","ca.pem").strip().split("/")[-1]
        self.assertIn("entities=12",self.cli("run","--registered",key,"--ticks","3"))
        chunks=self.cache/"chunks"
        chunks.mkdir(exist_ok=True)
        temp=chunks/("c"*64)
        temp.write_bytes(b"corrupt")
        self.assertIn(temp.name,json.loads(self.cli("cache","verify",fails=True))["corrupt"])
        self.cli("cache","prune","--max-mib","0","--dry-run")
        self.assertTrue(temp.exists())
        result=json.loads(self.cli("cache","prune","--max-mib","0"))
        self.assertFalse(result["target_met"])
        self.assertFalse(temp.exists())
        self.assertEqual(result["after_bytes"],result["protected_bytes"])
        self.assertIn("entities=12",self.cli("run","--installed",key,"--ticks","3"))
        first=json.loads((self.work/"dist/manifest.json").read_bytes())["files"][2]
        (self.cache/"objects"/first["sha256"]).write_bytes(b"invalid")
        self.cli("run","--installed",key,"--ticks","3",fails=True)
        self.cli("library","update",key)
        self.assertFalse(json.loads(self.cli("cache","verify"))["corrupt"])
        (src/"mesh-2.glb").write_bytes(b"NOT GLB")
        self.cli("build",ROOT/"examples/stream","--assets",src,"--out","invalid",fails=True)


if __name__=="__main__":
    unittest.main()
