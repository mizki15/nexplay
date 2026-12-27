"""Local HTTPS release publishing and upgrade tests using ephemeral keys."""
import json
import shutil
from hashlib import sha256
import unittest
import secure
from package import EXPECTED, WAVE


class Updates(unittest.TestCase):
    openssl = secure.SecureTest.openssl
    setUp = secure.SecureTest.setUp
    sign = secure.SecureTest.sign
    management = secure.SecureTest.management

    def install(self):
        result = self.management("keys", "add", "pub.der", self.url, "--ca", "ca.pem")
        self.id = result.strip().split("/")[-1]
        self.auto = ["run", "--registered", self.id, "--ticks", "2000"]
        self.local = ["run", "--installed", self.id, "--ticks", "2000"]
        self.update = ["library", "update", self.id]
        self.assertIn(EXPECTED, self.management(*self.auto))
        self.requests.clear()

    def item(self):
        return json.loads(self.management("library", "list"))[0]

    def publish(self, version, change=None):
        m = json.loads(self.manifest.read_bytes())
        m["game_version"] = version
        if change:
            change(m)
        for f in m["files"]:
            data = (self.dist / f["path"]).read_bytes()
            f.update(size_bytes=len(data), sha256=sha256(data).hexdigest())
        self.manifest.write_text(json.dumps(m))
        self.sign()

    def test_upgrade_rollback(self):
        self.install()
        scene = self.dist / "scene.json"
        scene.write_bytes(scene.read_bytes() + b" ")
        self.publish("0.2.0")
        result = self.management(*self.auto)
        self.assertIn("activated=0.2.0", result)
        self.assertEqual(self.requests[2:], ["/scene.json"])
        self.assertEqual(self.item()["previous"], "0.1.0")
        self.management("library", "rollback", self.id)
        self.assertEqual(self.item()["version"], "0.1.0")
        self.management(*self.update, error="conflicting")
        self.assertIn("fallback=true", self.management(*self.auto))
        self.publish("0.3.0")
        self.management(*self.update)
        self.assertEqual(self.item()["version"], "0.3.0")
        obj = self.work / "cache/objects" / sha256(scene.read_bytes()).hexdigest()
        obj.write_bytes(b"damaged")
        self.assertIn("rollback=0.1.0", self.management(*self.local))
        self.assertEqual(self.item()["version"], "0.1.0")

    def test_reject_update(self):
        self.install()
        self.publish("0.2.0")
        (self.dist / "manifest.sig").write_bytes(bytes(64))
        self.management(*self.update, error="invalid manifest signature")
        self.assertEqual(self.requests, ["/manifest.json", "/manifest.sig"])
        self.assertIn("fallback=true", self.management(*self.auto))
        self.publish("0.3.0", lambda m: m.update(game_id="other.game"))
        self.management(*self.update, error="unexpected game")
        self.publish("0.4.0", lambda m: m.update(game_id="org.nexplay.benchmark"))
        scene = self.dist / "scene.json"
        scene.write_bytes(b'{"materials":[[1,0,0]]}')
        self.publish("0.5.0")
        self.management(*self.update, error="trial tick 0")
        scene.unlink()
        self.assertIn("fallback=true", self.management(*self.auto))
        self.assertEqual(self.item()["version"], "0.1.0")
        self.assertIn(EXPECTED, self.management(*self.local))
        self.management("keys", "revoke", self.item()["key"])
        self.management(*self.local, error="revoked")
        self.management(*self.auto, error="revoked")

    def test_chunk_delivery(self):
        src = self.work / "src"
        src.mkdir()
        shutil.copy(WAVE / "scene.json", src)
        # A valid custom section with 512 KiB of inert data.
        wasm = (WAVE / "game.wasm").read_bytes() + bytes.fromhex("0081802000") + bytes(524288)
        for index in range(2):
            wasm = wasm[:-1] + bytes([index])
            (src / "game.wasm").write_bytes(wasm)
            (src / "project.json").write_text(json.dumps({
                "game_id": "test.wave", "game_version": f"1.0.{index}", "title": "Wave"}))
            out = self.work / str(index)
            self.management("pack", str(src), "--out", str(out), "--chunks")
            shutil.copytree(out, self.dist, dirs_exist_ok=True)
            self.sign()
            self.requests.clear()
            tail = sha256(wasm[524288:]).hexdigest()
            if index:
                part = self.dist / "chunks" / tail
                good = part.read_bytes()
                part.write_bytes(bytes(len(good)))
                self.management("run", *self.online, "--ticks", "1", error="corrupt chunk")
                part.write_bytes(good)
                self.requests.clear()
            output = self.management("run", *self.online, "--ticks", "2000")
            self.assertIn(EXPECTED, output)
            if index:
                self.assertEqual(self.requests[2:], ["/chunks/" + tail])
                self.assertIn(f"asset_bytes={len(wasm)-524288}", output)


if __name__ == "__main__":
    unittest.main()
