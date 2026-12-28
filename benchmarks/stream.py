"""Native Windows HTTPS streaming benchmark. CPU-side present intervals; no GPU timers."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from examples.media.demo import certificates
from examples.stream.prepare import generate
from sdk.build import HOST, build
from server.nxp import publish, Server, Handler, Channel


class Counters(c.Structure):
    _fields_=[("size",w.DWORD),("faults",w.DWORD),("peak",c.c_size_t),("rss",c.c_size_t),
              ("rest",c.c_size_t*6)]


kernel=c.WinDLL("kernel32",use_last_error=True)
kernel.OpenProcess.restype=w.HANDLE
psapi=c.WinDLL("psapi",use_last_error=True)


def working_set(pid):
    handle=w.HANDLE(kernel.OpenProcess(0x410,False,pid))
    if not handle:
        return 0
    try:
        counters=Counters()
        if not psapi.GetProcessMemoryInfo(handle,c.byref(counters),c.sizeof(counters)):
            return 0
        return counters.rss
    finally:
        kernel.CloseHandle(handle)


def percentiles(values):
    if not values:
        return None
    values=sorted(values)
    return dict(n=len(values),p50=round(statistics.median(values),3),
                p95=round(values[math.ceil(.95*len(values))-1],3),maximum=round(values[-1],3))


def measure(cmd, env, report):
    logs=[]
    child=[]
    with subprocess.Popen([HOST,*cmd,"--profile",report],env=env,stdout=subprocess.PIPE,
                          encoding="utf-8") as p:
        def monitor():
            for line in p.stdout:
                logs.append(line)
                if line.startswith("worker_pid="):
                    child.append(int(line.split("=")[1]))
        thread=threading.Thread(target=monitor)
        thread.start()
        combined=worker=host=0
        start=time.perf_counter()
        while p.poll() is None:
            a=working_set(p.pid)
            b=working_set(child[0]) if child else 0
            host=max(host,a)
            worker=max(worker,b)
            combined=max(combined,a+b)
            if time.perf_counter()-start>180:
                p.kill()
                raise TimeoutError("profile timeout")
            time.sleep(.01)
        thread.join()
        if p.returncode or not host or not worker:
            raise RuntimeError((p.returncode,host,worker,logs))
    data=json.loads(report.read_bytes())
    stamps=data["presents_ms"]
    ready=data["ready_ms"]
    loading=[b-a for a,b in zip(stamps,stamps[1:]) if b<=ready]
    steady=[b-a for a,b in zip(stamps,stamps[1:]) if a>=ready]
    return dict(first_ms=round(data["first_ms"],2),ready_ms=round(ready,2),
                peak_mib=round(combined/2**20,2),host_mib=round(host/2**20,2),
                worker_mib=round(worker/2**20,2),loading=percentiles(loading),steady=percentiles(steady))


def run(work, count, edge):
    certificates(work)
    src,dist=work/"source",work/"dist"
    generate(src,edge)
    build(ROOT/"examples/stream",dist,src)
    subprocess.run(["openssl","pkeyutl","-sign","-rawin","-inkey",work/"sign.key",
                    "-in",dist/"manifest.json","-out",dist/"manifest.sig"],check=True)
    public=(work/"pub.der").read_bytes()
    publish(dist,work/"repository",public)
    channel=Channel(work/"repository",public)
    results=[]
    requests=[]

    class Log(Handler):
        def do_GET(self):
            requests.append(self.path[1:])
            super().do_GET()
        def log_message(self,*args):
            pass

    with Server(channel,work/"tls.pem",work/"tls.key",0,Log) as srv:
        thread=threading.Thread(target=srv.serve_forever,daemon=True)
        thread.start()
        try:
            url=f"https://127.0.0.1:{srv.server_port}/manifest.json"
            cmd=["run","--url",url,"--key",work/"pub.der","--ca",work/"ca.pem"]
            for i in range(count):
                for eager in ([0,1] if i%2==0 else [1,0]):
                    cache=work/f"cache-{i}-{eager}"
                    env=dict(os.environ,NEXPLAY_EAGER=str(eager),NEXPLAY_HEIGHT="720",
                             LOCALAPPDATA=str(work/"profile"),NEXPLAY_CACHE=str(cache))
                    for warm in [False,True]:
                        requests.clear()
                        data=measure(cmd,env,work/f"present-{len(results)}.json")
                        data.update(run=i+1,eager=bool(eager),warm=warm,requests=len(requests),
                                    asset_bytes=sum(len(channel.files[k]) for k in requests
                                                    if k not in ("manifest.json","manifest.sig")))
                        if warm and data["asset_bytes"]:
                            raise RuntimeError("unexpected warm download")
                        results.append(data)
                        print(json.dumps(data),flush=True)
        finally:
            srv.shutdown()
            thread.join()
    return dict(edge=edge,assets=12,glb_bytes=sum(p.stat().st_size for p in dist.glob("*.glb")),runs=results)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--out",type=Path,required=True)
    parser.add_argument("--runs",type=int,default=3)
    parser.add_argument("--edge",type=int,choices=[128,1024,1536,2048],default=1536)
    args=parser.parse_args()
    if args.out.exists() or args.runs<1:
        parser.error("Specify a new output file and a positive run count")
    with tempfile.TemporaryDirectory(dir=ROOT/"target") as tmp:
        data=run(Path(tmp),args.runs,args.edge)
        args.out.write_text(json.dumps(data,indent=2)+"\n")
