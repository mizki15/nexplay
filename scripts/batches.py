"""Explore fixed-geometry partitions, then confirm candidates in fresh paired runs."""
import argparse
from datetime import datetime
import hashlib
import json
import math
import os
import random
from statistics import mean, median
import subprocess

from browser import ROOT, run_browser
from compare import output, save
from draws import EXE
from quality import check
from batch_report import render

GRID = [*range(1,13),16,20,24,28,32,36,40,45,50,55,60,64,70,75,80,85,90,95,
        100,105,110,115,120,125,128,140,150,160,180,200,225,250,300,350,400,
        500,600,750,875,1000]
SEED = 20261227


def explore(index):
    draws = GRID.copy()
    random.Random(SEED+index).shuffle(draws)
    return [[d,32] for d in draws]


def confirm(index, candidates):
    # Reverse each neighbouring pair to balance which condition runs first.
    pair = [1,100] if index%2 == 0 else [100,1]
    groups = [[[d,s] for d in pair] for s in (2,32,128)]
    groups.extend([[[d,32]] for d in candidates if d not in pair])
    random.Random(SEED+100+index).shuffle(groups)
    return [point for group in groups for point in group]


def measure(dest, mode, chrome, plan, frames, warm):
    dest.mkdir(parents=True)
    save(dest/"plan.json",plan)
    if mode == "A":
        subprocess.run([EXE,"--batches",dest,str(frames),str(warm)],
                       env=dict(os.environ,NEXPLAY_HEIGHT="1080"),check=True,timeout=180)
    else:
        run_browser(chrome,dest,frames,warm,1080,batches=True)


def sample(t, point, frames):
    d,s = point
    expected = dict(objects=10000,triangles=120000,draws=d,frames_per_batch=s,
                    width=1920,height=1080,frames=frames,submits=frames,timestamp_enabled=False)
    if any(t[k]!=v for k,v in expected.items()) or len(t["rows"])!=frames or len(t["issue_ms"])!=frames:
        raise ValueError("Unexpected draw workload")
    encode,submit,wait = zip(*t["rows"])
    if any(w for i,w in enumerate(wait,1) if i%s and i!=frames):
        raise ValueError("Unexpected synchronization point")
    gpu = t["pass_ms"]
    if len(gpu)!=min(frames,256) or not any(gpu) or any(v is None or v<0 or not math.isfinite(v) for v in gpu):
        raise ValueError("Missing or invalid timestamp data")
    return dict(fps=frames*1000/t["elapsed_ms"],wall_ms=t["elapsed_ms"]/frames,
                issue_ms=mean(t["issue_ms"]),encode_ms=mean(encode),submit_ms=mean(submit),
                cpu_ms=mean(encode)+mean(submit),wait_ms=mean(wait),max_wait_ms=max(wait),
                gpu_ms=mean(gpu),zero_gpu=gpu.count(0))


def block(base,label,mode,chrome,schedules,frames,warm):
    dest=base/label/mode
    plan=[point for schedule in schedules for point in schedule]
    print(label,mode,len(plan),"trials",flush=True)
    measure(dest,mode,chrome,plan,frames,warm)
    raw=json.loads((dest/"run.json").read_text())
    if raw["warmup_ms"]!=warm or len(raw["trials"])!=len(plan):
        raise ValueError("Incomplete block")
    out=[]
    pos=0
    for schedule in schedules:
        row={}
        for d,s in schedule:
            key=f"{d}/{s}"
            if key in row:
                raise ValueError("Duplicate condition")
            row[key]=sample(raw["trials"][pos],[d,s],frames)
            pos+=1
        out.append(row)
    save(dest/"metrics.json",out)
    return out


def aggregate(records):
    if not records or any(set(row)!=set(records[0]) for row in records):
        raise ValueError("Unequal rounds")
    result={}
    for key,fields in records[0].items():
        stats={k:median(r[key][k] for r in records) for k in fields}
        stats.update(min_fps=min(r[key]["fps"] for r in records),
                     max_fps=max(r[key]["fps"] for r in records),
                     max_wait_ms=max(r[key]["max_wait_ms"] for r in records))
        result[key]=stats
    return result


def shortlist(summary):
    candidates={1,100}
    for mode in "AC":
        candidates.update(sorted(GRID,key=lambda n:-summary[mode][f"{n}/32"]["fps"])[:3])
    return sorted(candidates)


def main():
    p=argparse.ArgumentParser()
    p.add_argument("--quick",action="store_true")
    p.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args=p.parse_args()
    frames,warm,groups,repeats=(128,300,[1],2) if args.quick else (2000,20000,[3,2],6)
    base=ROOT/"results"/datetime.now().strftime("batches-%Y%m%d-%H%M%S")
    base.mkdir()
    print(base,flush=True)
    meta=dict(commit=output("git","rev-parse","HEAD"),changes=output("git","status","--short"),
              frames=frames,warmup_ms=warm,groups=groups,repeats=repeats,seed=SEED,grid=GRID,
              hashes={f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in
                      (EXE,ROOT/"web/pkg/nexplay_bg.wasm",ROOT/"src/scene.wgsl")})
    save(base/"environment.json",meta)
    for mode in "AC":
        measure(base/"quality"/mode,mode,args.chrome,explore(0),0,0)
    quality=check(base/"quality",1080)
    save(base/"quality.json",quality)
    if not all(q["passed"] for q in quality.values()):
        raise ValueError("Image comparison failed")
    records={"A":[],"C":[]}
    for i,count in enumerate(groups):
        start=sum(groups[:i])
        schedules=[explore(j) for j in range(start,start+count)]
        for mode in ("AC" if i%2==0 else "CA"):
            records[mode]+=block(base,f"scan{i+1}",mode,args.chrome,schedules,frames,warm)
    summary={m:aggregate(records[m]) for m in "AC"}
    save(base/"scan.json",summary)
    candidates=shortlist(summary)
    print("Confirming",candidates,flush=True)
    schedules=[confirm(i,candidates) for i in range(repeats)]
    follow={}
    for mode in "AC":
        follow[mode]=aggregate(block(base,"confirm",mode,args.chrome,schedules,frames,warm))
    save(base/"confirm.json",follow)
    render(base)
    print(base/"report.html")


if __name__=="__main__":
    main()
