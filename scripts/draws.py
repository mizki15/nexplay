"""Controlled S1/S1b/S2 comparison. Run from the repository root."""
import argparse
import csv
from datetime import datetime
import hashlib
import json
import math
import os
from statistics import mean, median
import subprocess

from browser import ROOT, run_browser
from compare import output, save
from quality import check
from draw_report import render

COUNTS = (1000, 4000, 10000)
CASES = {(n,d) for n in COUNTS for d in (1,n)} | {(10000,d) for d in (100,1000,4000)}
EXE = ROOT/"target/release/nexplay.exe"


def measure(dest, mode, chrome, height, frames, warm, index):
    dest.mkdir(parents=True)
    if mode == "A":
        subprocess.run([EXE,"--sweep",dest,str(frames),str(warm),str(index)],
                       env=dict(os.environ,NEXPLAY_HEIGHT=str(height)),check=True,timeout=180)
    else:
        run_browser(chrome,dest,frames,warm,height,sweep=index)


def metrics(t, frames, height):
    n,d = t["objects"],t["draws"]
    expected = dict(height=height,width=height*16//9,frames=frames,submits=frames,
                    triangles=12*n,frames_per_batch=32,timestamp_enabled=False)
    if ((n,d) not in CASES or any(t[k]!=v for k,v in expected.items())
            or len(t["rows"])!=frames or len(t["issue_ms"])!=frames):
        raise ValueError("Unexpected workload")
    encode,submit,wait = zip(*t["rows"])
    gpu = t.get("pass_ms")
    if gpu is not None and (len(gpu)!=min(frames,256)
                            or any(x is None or not math.isfinite(x) or x<0 for x in gpu)):
        raise ValueError("Invalid GPU samples")
    return dict(fps=1000*frames/t["elapsed_ms"],issue_ms=mean(t["issue_ms"]),
                encode_ms=mean(encode),submit_ms=mean(submit),wait_ms=mean(wait),max_wait_ms=max(wait),
                gpu_ms=mean(gpu) if gpu and any(gpu) else None)


def extract(dest, index, frames, height):
    data = json.loads((dest/"run.json").read_text())
    if data["round"] != index or len(data["trials"]) != len(CASES):
        raise ValueError("Unexpected round")
    result = {}
    with (dest/"frames.csv").open("w",newline="") as f, (dest/"gpu.csv").open("w",newline="") as g:
        cpu, gpu = csv.writer(f), csv.writer(g)
        cpu.writerow(["objects","draws","tick","issue_ms","encode_ms","submit_ms","wait_ms"])
        gpu.writerow(["objects","draws","tick","pass_ms"])
        for t in data["trials"]:
            n,d = t["objects"],t["draws"]
            result[f"{n}/{d}"] = metrics(t,frames,height)
            for i,row in enumerate(t["rows"]):
                cpu.writerow([n,d,i,t["issue_ms"][i],*row])
            for i,value in enumerate(t.get("pass_ms",[])):
                gpu.writerow([n,d,i,value])
    if len(result)!=len(CASES):
        raise ValueError("Missing case")
    save(dest/"summary.json",result)
    return result


def aggregate(base, rounds):
    result = {}
    for mode in "AC":
        records = [json.loads((base/str(i+1)/mode/"summary.json").read_text()) for i in range(rounds)]
        result[mode] = {}
        for key,fields in records[0].items():
            stats = {}
            for field in fields:
                values = [r[key][field] for r in records]
                stats[field] = median(values) if None not in values else None
                if field=="max_wait_ms":
                    stats[field]=max(values)
                if field=="fps":
                    stats.update(min_fps=min(values),max_fps=max(values))
            result[mode][key] = stats
    save(base/"summary.json",result)
    return result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--quick",action="store_true")
    p.add_argument("--height",type=int,choices=[720,1080,2160],default=1080)
    p.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args = p.parse_args()
    frames,warm,rounds = (96,300,1) if args.quick else (2000,20000,5)
    base = ROOT/"results"/datetime.now().strftime("draws-%Y%m%d-%H%M%S")
    base.mkdir()
    print(base,flush=True)
    meta = dict(commit=output("git","rev-parse","HEAD"),changes=output("git","status","--short"),
                height=args.height,frames=frames,warmup_ms=warm,rounds=rounds,
                hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in
                        (EXE,ROOT/"web/pkg/nexplay_bg.wasm",ROOT/"src/scene.wgsl")})
    save(base/"environment.json",meta)
    images = base/"quality"
    for mode in "AC":
        measure(images/mode,mode,args.chrome,args.height,0,0,0)
    quality = {n:check(images,args.height,f"{n}-") for n in COUNTS}
    save(base/"quality.json",quality)
    if not all(t["passed"] for group in quality.values() for t in group.values()):
        raise ValueError("Image quality check failed")
    for i in range(rounds):
        for mode in ("AC" if i%2==0 else "CA"):
            print(f"Round {i+1}/{rounds} {mode}",flush=True)
            dest = base/str(i+1)/mode
            measure(dest,mode,args.chrome,args.height,frames,warm,i)
            values = extract(dest,i,frames,args.height)
            print({k:round(v["fps"]) for k,v in values.items()},flush=True)
    aggregate(base,rounds)
    render(base)
    print(base/"report.html")


if __name__ == "__main__":
    main()
