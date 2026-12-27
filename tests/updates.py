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
