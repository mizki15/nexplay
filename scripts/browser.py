import json
import secrets
import subprocess
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def run_browser(chrome, dest, frames, warmup, height=720, duration=0, diagnostic=False, sweep=None, batches=False, cull=False, alpine=False, lod=None, probe=False):
    token = secrets.token_hex(20)
    done = threading.Event()
    allowed = {"0.bgra","600.bgra","1800.bgra","run.json","error.txt"}
    if sweep is not None and frames == 0:
        allowed.update(f"{n}-{t}.bgra" for n in [1000,4000,10000] for t in [0,600,1800])

    if probe:
        allowed.update(f"{i}.bgra" for i,_ in enumerate(json.loads((dest/"plan.json").read_text())))
    if alpine and frames == 0:
        ticks=json.loads((dest/"plan.json").read_text())
        allowed.update(f"{m}-{int(t)}.bgra" for m in range(3) for t in ticks)
    if cull and frames == 0:
        plan=json.loads((dest/"plan.json").read_text())
        allowed.update(f"{int(n)}-{int(p)}-{t}.bgra" for n,p,_ in plan for t in (0,600,1800))

    class Handler(SimpleHTTPRequestHandler):
        def __init__(self, *args):
            super().__init__(*args, directory=str(ROOT / "web"))

        def log_message(self, *args):
            pass

        def do_GET(self):
            if (batches or cull or alpine or probe) and self.path == f"/plan/{token}":
                payload = (dest / "plan.json").read_bytes()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)
                return
            super().do_GET()

        def do_POST(self):
            name = self.path.split("/")[-1]
            length = int(self.headers.get("Content-Length", "0"))
            if (self.path != f"/result/{token}/{name}"
                    or name not in allowed
                    or not 0 < length <= 34_000_000):
                self.send_error(400)
                return
            (dest / name).write_bytes(self.rfile.read(length))
            self.send_response(204)
            self.end_headers()
            if not name.endswith(".bgra"):
                done.set()

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        url = f"http://127.0.0.1:{server.server_port}/?run={token}&frames={frames}&warmup={warmup}&height={height}&duration={duration}&diagnostic={int(diagnostic)}"
        if sweep is not None:
            url += f"&sweep={sweep}"
        if probe:
            url += "&lodProbe=1"
        if lod is not None:
            url += f"&lodDisplay={lod}"
        if alpine:
            url += "&alpine=1"
        if cull:
            url += "&cull=1"
        if batches:
            url += "&batches=1"
        cmd = [chrome, "--enable-gpu", "--no-first-run",
               "--no-default-browser-check", f"--user-data-dir={ROOT / '.tools/chrome-test'}", url]
        if lod is not None:
            cmd[-2:] = [f"--user-data-dir={ROOT / '.tools/lod-display'}","--enable-logging=stderr",
                        "--start-fullscreen",url]
        elif duration:
            cmd[-1:] = ["--start-maximized", "--app=" + url]
        else:
            cmd.insert(1,"--headless=new")
        with (dest / "chrome.log").open("wb") as log:
            proc = subprocess.Popen(cmd, stderr=log)
            try:
                for _ in range(180):
                    if done.wait(1):
                        break
                    if proc.poll() is not None:
                        raise RuntimeError(f"Chrome exited. See {dest}/chrome.log")
                else:
                    raise TimeoutError("Chrome exceeded 180 seconds")
                if (dest / "error.txt").exists():
                    raise RuntimeError((dest / "error.txt").read_text(encoding="utf8"))
            finally:
                if proc.poll() is None:
                    proc.terminate()
                proc.wait(timeout=10)
                server.shutdown()
