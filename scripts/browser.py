import json
import secrets
import subprocess
import threading
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def activate(pid):
    # Limit activation to the dedicated benchmark window at launch.
    import ctypes as c
    from ctypes import wintypes as w
    import time
    user=c.WinDLL("user32")
    user.GetWindowThreadProcessId.argtypes=[w.HWND,c.POINTER(w.DWORD)]
    user.IsWindowVisible.argtypes=[w.HWND]
    user.GetWindowTextW.argtypes=[w.HWND,w.LPWSTR,c.c_int]
    user.SetForegroundWindow.argtypes=[w.HWND]
    callback=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    found=[]
    @callback
    def visit(hwnd,_):
        owner=w.DWORD()
        user.GetWindowThreadProcessId(hwnd,c.byref(owner))
        if owner.value==pid and user.IsWindowVisible(hwnd):
            title=c.create_unicode_buffer(200)
            user.GetWindowTextW(hwnd,title,len(title))
            if title.value.startswith("NEXPLAY"):
                found.append(hwnd)
        return True
    for _ in range(30):
        user.EnumWindows(visit,0)
        if found:
            user.SetForegroundWindow(found[0])
            return
        time.sleep(.1)


def run_browser(chrome, dest, frames, warmup, height=720, duration=0, diagnostic=False, sweep=None, batches=False, cull=False, alpine=False, lod=None, probe=False, pacing=None, trace=False, control=False, paced=False, flight=False, player=False):
    token = secrets.token_hex(20)
    done = threading.Event()
    allowed = {"0.bgra","600.bgra","1800.bgra","run.json","error.txt"}
    if player and not duration:
        allowed.update(f"{t}.bgra" for t in (0,105,144,210,298,333,600))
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
        if player:
            url += "&playerRun=1" if duration else "&playerCheck=1"
        if flight:
            url += "&flightCheck=1"
        if paced:
            url += "&paced=1"
        if control:
            url += "&control=1"
        if pacing:
            url += f"&pacing={pacing}"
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
            edge=Path(chrome).name.lower()=="msedge.exe"
            profile=ROOT/".tools"/("edge-display" if edge else "lod-display")
            if player:
                profile=ROOT/".tools"/("player-edge" if edge else "player-chrome")
            cmd[-2:] = [f"--user-data-dir={profile}","--enable-logging=stderr",
                        "--start-fullscreen",url]
        elif duration:
            cmd[-1:] = ["--start-maximized", "--app=" + url]
        else:
            cmd.insert(1,"--headless=new")
        if player and duration:
            cmd.insert(1,"--disable-features=CalculateNativeWinOcclusion")
        if Path(chrome).name.lower()=="msedge.exe":
            if lod is None:
                cmd=[f"--user-data-dir={ROOT / '.tools/edge-check'}" if x.startswith("--user-data-dir=") else x for x in cmd]
            cmd[1:1]=["--disable-first-run-ui","--edge-skip-compat-layer-relaunch","--disable-background-mode"]
        if trace:
            categories="blink.user_timing" if pacing=="schedule" else "devtools.timeline,blink.user_timing,v8,toplevel"
            seconds=(warmup+duration)//1000+5
            cmd[1:1]=[f"--trace-startup={categories}",
                      "--trace-startup-format=json",f"--trace-startup-duration={seconds}",
                      f"--trace-startup-file={dest.resolve() / 'trace.json'}"]
        with (dest / "chrome.log").open("wb") as log:
            proc = subprocess.Popen(cmd, stderr=log)
            try:
                if pacing=="schedule":
                    from thread_samples import sample
                    sampler=threading.Thread(target=sample,args=(proc.pid,done,dest),daemon=True)
                    sampler.start()
                if pacing:
                    activate(proc.pid)
                for _ in range((duration+warmup)//1000+25 if pacing else 180):
                    if done.wait(1):
                        break
                    if proc.poll() is not None:
                        raise RuntimeError(f"Chrome exited. See {dest}/chrome.log")
                else:
                    raise TimeoutError(f"Chrome benchmark timed out. See {dest}/chrome.log")
                if trace and not (dest/"error.txt").exists():
                    import time
                    for _ in range(60):
                        file=dest/"trace.json"
                        if file.exists() and file.stat().st_size>10:
                            with file.open("rb") as f:
                                f.seek(-10,2)
                                if f.read().rstrip().endswith(b"}"):
                                    break
                        time.sleep(.5)
                if (dest / "error.txt").exists():
                    raise RuntimeError((dest / "error.txt").read_text(encoding="utf8"))
            finally:
                done.set()
                if pacing=="schedule":
                    sampler.join(timeout=2)
                if proc.poll() is None:
                    proc.terminate()
                proc.wait(timeout=10)
                server.shutdown()
