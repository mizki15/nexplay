"""Measure S1 with controlled completion frequency and optional pass timestamps."""
import argparse
import csv
from datetime import datetime
import json
from math import ceil, isfinite
import os
from statistics import mean, median
import subprocess

from analysis_report import render
from browser import ROOT, run_browser
from compare import output, save


def summarize(trial, height, frames):
    name = trial["case"]
    batch = 32 if name.endswith("32") else 2
    timed = name.startswith("gpu")
    expected = dict(height=height, width=height*16//9, frames=frames,
                    frames_per_batch=batch, submits=frames, timestamp_enabled=timed,
                    draws=0 if name == "empty2" else 100,
                    triangles=0 if name == "empty2" else 1200)
    if any(trial[k] != v for k,v in expected.items()) or len(trial["rows"]) != frames:
        raise ValueError(f"Unexpected workload for {name}")
    encode, submit, wait = zip(*trial["rows"])
    if any(t != 0 for i,t in enumerate(wait,1) if i % batch and i != frames):
        raise ValueError("Unexpected readback")
    elapsed = trial["elapsed_ms"]
    item = dict(fps=frames*1000/elapsed, wall_ms=elapsed/frames, encode_ms=mean(encode),
                submit_ms=mean(submit), wait_ms=mean(wait), waits=ceil(frames/batch),
                ms_per_wait=sum(wait)/ceil(frames/batch))
    if timed:
        gpu = trial["gpu_ms"]
        if len(gpu) != frames or any(v is None or v < 0 or not isfinite(v) for v in gpu):
            raise ValueError("Invalid GPU timestamps")
        item.update(gpu_ms=mean(gpu) if any(gpu) else None, gpu_zero_count=gpu.count(0))
    return item


def aggregate(dest, height, frames, rounds):
    data = json.loads((dest/"run.json").read_text())
    names = {"sync2", "sync32", "empty2"}
    if data["timestamp_supported"]:
        names.update(["gpu2", "gpu32"])
    by_case = {name: {} for name in sorted(names)}
    with (dest/"frames.csv").open("w",newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["case","round","frame","encode_ms","submit_ms","wait_ms","gpu_pass_ms"])
        for t in data["trials"]:
            name, n = t["case"], t["round"]
            if n in by_case[name]:
                raise ValueError("Duplicate trial")
            by_case[name][n] = summarize(t,height,frames)
            gpu = t["gpu_ms"] or [None]*frames
            for i,row in enumerate(t["rows"]):
                writer.writerow([name,n,i,*row,gpu[i]])
    save(dest/"trials.json",by_case)
    result = {}
    for name,records in by_case.items():
        if set(records) != set(range(1,rounds+1)):
            raise ValueError("Incomplete diagnostic suite")
        result[name] = {}
        for field in records[1]:
            values = [r[field] for r in records.values()]
            result[name][field] = median(values) if None not in values else None
    save(dest/"summary.json", result)
    return result


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--quick",action="store_true")
    p.add_argument("--height",type=int,choices=[720,1080,2160],default=720)
    p.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args = p.parse_args()
    frames,warm,rounds = (128,250,1) if args.quick else (2000,20000,5)
    base = ROOT / "results" / datetime.now().strftime("diagnose-%Y%m%d-%H%M%S")
    result = dict(commit=output("git","rev-parse","HEAD"),height=args.height,frames=frames,
                  warmup_ms=warm,rounds=rounds)
    print(base,flush=True)
    for mode in "AC":
        dest = base/mode
        dest.mkdir(parents=True)
        if mode == "A":
            subprocess.run([ROOT/"target/release/nexplay.exe","--diagnose",dest/"run.json",
                            str(frames),str(warm),str(rounds)],
                           env=dict(os.environ,NEXPLAY_HEIGHT=str(args.height)),
                           timeout=180,check=True)
        else:
            run_browser(args.chrome,dest,frames,warm,args.height,diagnostic=rounds)
        result[mode] = aggregate(dest,args.height,frames,rounds)
        print(mode,result[mode],flush=True)
    result["ratios"] = {k: result["A"][k]["fps"]/result["C"][k]["fps"]
                         for k in result["A"] if k in result["C"]}
    save(base/"summary.json",result)
    print(result["ratios"])

    render(base)
    print(base/"report.html")


if __name__ == "__main__":
    main()
