"""Read-only HTTPS distribution for one NEXPLAY channel per repository."""
import argparse
from hashlib import sha256
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import ssl
import subprocess
import tempfile
import threading

LIMITS = {"game.wasm": 16 << 20, "scene.json": 256 << 10, "model.obj": 8 << 20,
          "texture.png": 8 << 20, "sound.wav": 2 << 20}
for slot in range(2,18):
    LIMITS[f"mesh-{slot}.glb"] = 16 << 20
    LIMITS[f"sound-{slot}.wav"] = 2 << 20
CHUNK = 256 << 10


def read(path, limit):
    if path.is_symlink() or not path.is_file() or path.stat().st_size > limit:
        raise ValueError(f"Invalid or oversized file: {path.name}")
    with path.open("rb") as f:
        data = f.read(limit + 1)
    if len(data) > limit:
        raise ValueError("File changed during read")
    return data


def digest(data):
    return sha256(data).hexdigest()


def verify(key, manifest, signature):
    if len(signature) != 64 or len(key) != 44 or not key.startswith(bytes.fromhex("302a300506032b6570032100")):
        raise ValueError("Expected Ed25519 key and signature")
    # Verify the exact immutable bytes that will be served.
    with tempfile.TemporaryDirectory() as tmp:
        for name, data in [("pub.der", key), ("manifest.json", manifest), ("manifest.sig", signature)]:
            (Path(tmp) / name).write_bytes(data)
        subprocess.run(["openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER",
                        "-inkey", "pub.der", "-in", "manifest.json", "-sigfile", "manifest.sig"],
                       cwd=tmp, check=True, stdout=subprocess.DEVNULL, timeout=10)


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate JSON keys")
    return result


def snapshot(folder, key):
    raw = read(folder / "manifest.json", 256 << 10)
    sig = read(folder / "manifest.sig", 64)
    verify(key, raw, sig)
    manifest = json.loads(raw, object_pairs_hook=unique)
    files = {"manifest.json": raw, "manifest.sig": sig}
    if sum(item["size_bytes"] for item in manifest["files"] if not item["startup"]) > 192 << 20:
        raise ValueError("Stream budget exceeded")
    for asset in manifest["files"]:
        name = asset["path"]
        if name not in LIMITS or name in files:
            raise ValueError("Unexpected or repeated filename")
        data = read(folder / name, LIMITS[name])
        if not data or len(data) != asset["size_bytes"] or digest(data) != asset["sha256"]:
            raise ValueError(f"Bad digest or size: {name}")
        files[name] = data
        if asset.get("chunks"):
            parts = [data[i:i+CHUNK] for i in range(0, len(data), CHUNK)]
            if list(map(digest, parts)) != asset["chunks"]:
                raise ValueError("Invalid chunk index")
            for part in parts:
                files["chunks/" + digest(part)] = part
    if not {"game.wasm", "scene.json"} <= files.keys():
        raise ValueError("Incomplete package")
    return files


def publish(source, root, key):
    files = snapshot(source, key)
    release = digest(files["manifest.json"])
    versions = root / "releases"
    versions.mkdir(parents=True, exist_ok=True)
    dest = versions / release
    if dest.exists():
        if snapshot(dest, key) != files:
            raise ValueError("Conflicting release")
    else:
        with tempfile.TemporaryDirectory(dir=versions) as temp:
            stage = Path(temp) / "release"
            stage.mkdir()
            for name, data in files.items():
                if not name.startswith("chunks/"):
                    (stage / name).write_bytes(data)
            stage.rename(dest)
    with tempfile.NamedTemporaryFile(dir=root, delete=False) as f:
        f.write(release.encode("ascii"))
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, root / "current")
    return release


class Channel:
    def __init__(self, root, key):
        self.root, self.key = root, key
        self.lock = threading.Lock()
        self.release = None
        self.files = {}
        self.refresh()

    def refresh(self):
        with self.lock:
            tag = read(self.root / "current", 64).decode("ascii")
            if not re.fullmatch("[0-9a-f]{64}", tag):
                raise ValueError("Invalid channel pointer")
            if tag != self.release:
                data = snapshot(self.root / "releases" / tag, self.key)
                if digest(data["manifest.json"]) != tag:
                    raise ValueError("Invalid release")
                self.files, self.release = data, tag
            return self.files


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        try:
            data = self.server.channel.refresh().get(self.path.removeprefix("/"))
        except (ValueError, OSError, KeyError, subprocess.SubprocessError):
            self.send_error(503)
            return
        if data is None:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        self.wfile.write(data)


class Server(ThreadingHTTPServer):
    def __init__(self, channel, cert, tls_key, port, handler=Handler):
        self.channel = channel
        self.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        self.tls.minimum_version = ssl.TLSVersion.TLSv1_2
        self.tls.load_cert_chain(cert, tls_key)
        self.slots = threading.BoundedSemaphore(12)
        super().__init__(("127.0.0.1", port), handler)

    def process_request(self, request, address):
        if not self.slots.acquire(blocking=False):
            request.close()
            return
        try:
            super().process_request(request, address)
        except Exception:
            self.slots.release()
            raise

    def process_request_thread(self, request, address):
        try:
            request.settimeout(10)
            with self.tls.wrap_socket(request, server_side=True) as tls:
                self.finish_request(tls, address)
        except OSError:
            pass
        finally:
            request.close()
            self.slots.release()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", required=True, type=Path)
    parser.add_argument("--key", required=True, type=Path, help="Publisher public key (DER)")
    subs = parser.add_subparsers(dest="action", required=True)
    subs.add_parser("publish").add_argument("source", type=Path)
    serve = subs.add_parser("serve")
    serve.add_argument("--cert", type=Path, required=True)
    serve.add_argument("--tls-key", type=Path, required=True)
    serve.add_argument("--port", type=int, default=8443)
    args = parser.parse_args()
    key = read(args.key, 44)
    if args.action == "publish":
        print(publish(args.source, args.root, key))
    else:
        with Server(Channel(args.root, key), args.cert, args.tls_key, args.port) as server:
            print(f"https://127.0.0.1:{server.server_port}/manifest.json", flush=True)
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass
