"""Compare direct drawing, static indirect drawing and GPU frustum culling."""
import argparse
from datetime import datetime
import hashlib
from itertools import permutations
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
from cull_report import render

RATIOS = [1,10,25,50,75,100]
TOTALS = [10000,100000]
PATHS = ["Direct","Indirect","Culled"]
ORDERS = list(permutations(range(3)))
SEED = 20261227


def schedule(n, index):
    ratios = RATIOS.copy()
    random.Random(SEED+index).shuffle(ratios)
    return [[n,p,k] for p in ratios for k in ORDERS[(index+RATIOS.index(p))%6]]


def measure(dest, mode, chrome, plan, frames, warm):
    dest.mkdir(parents=True)
    save(dest/"plan.json",plan)
    if mode=="A":
        subprocess.run([EXE,"--cull",dest,str(frames),str(warm)],
                       env=dict(os.environ,NEXPLAY_HEIGHT="1080"),check=True,timeout=180)
    else:
        run_browser(chrome,dest,frames,warm,1080,cull=True)


def sample(t, point, frames):
    n,p,k = point
    submitted = n*p//100 if k==2 else n
    expected = dict(scene_objects=n,percent=p,path=PATHS[k],objects=submitted,triangles=12*submitted,
                    width=1920,height=1080,frames=frames,submits=frames,draws=1,
                    frames_per_batch=32,timestamp_enabled=False)
    if any(t[key]!=v for key,v in expected.items()) or len(t["rows"])!=frames:
        raise ValueError(f"Workload mismatch at {point}")
    encode,submit,wait = zip(*t["rows"])
    if any(v for i,v in enumerate(wait,1) if i%32 and i!=frames):
        raise ValueError("Unexpected wait")
    def gpu(key):
        values=t.get(key)
        if not values or len(values)!=min(frames,256) or any(
                x is None or x<0 or not math.isfinite(x) for x in values):
            raise ValueError(f"Missing or invalid GPU timestamps for {point}, {key}")
        return mean(values)
    render=gpu("pass_ms")
    compute=gpu("compute_ms") if k==2 else 0
    span=gpu("span_ms") if k==2 else render
    if span<=0 or span+1e-8<max(compute,render):
        raise ValueError(f"Invalid GPU interval at {point}")
    return dict(fps=1000*frames/t["elapsed_ms"],cpu_ms=mean(encode)+mean(submit),
                encode_ms=mean(encode),submit_ms=mean(submit),wait_ms=mean(wait),max_wait_ms=max(wait),
                render_ms=render,compute_ms=compute,gpu_ms=span,submitted=submitted)


def extract(dest, frames, rounds):
    raw=json.loads((dest/"run.json").read_text())
    plan=json.loads((dest/"plan.json").read_text())
    if len(raw["trials"])!=len(plan) or len(plan)!=rounds*len(RATIOS)*3:
        raise ValueError("Incomplete measurement block")
    rows=[]
    for t,point in zip(raw["trials"],plan):
        n,p,k=point
        rows.append(dict(total=n,visible=p,mode=PATHS[k],**sample(t,point,frames)))
    save(dest/"metrics.json",rows)
    return aggregate(rows,rounds)


def aggregate(rows,rounds):
    results={}
    for p in RATIOS:
        group=[r for r in rows if r["visible"]==p]
        if len(group)!=rounds*3:
            raise ValueError("Missing visibility condition")
        stats={}
        for mode in PATHS:
            runs=[r for r in group if r["mode"]==mode]
            if len(runs)!=rounds:
                raise ValueError("Duplicate or missing path")
            stats[mode]={k:median(r[k] for r in runs) for k in runs[0] if k not in ("mode","total","visible")}
            stats[mode].update(min_fps=min(r["fps"] for r in runs),max_fps=max(r["fps"] for r in runs),
                               max_wait_ms=max(r["max_wait_ms"] for r in runs))
        for baseline in PATHS[:2]:
            ratios=[]
            for i in range(0,len(group),3):
                trio={r["mode"]:r for r in group[i:i+3]}
                ratios.append(trio["Culled"]["fps"]/trio[baseline]["fps"])
            stats["vs_"+baseline]=dict(speedup=median(ratios),wins=sum(r>1 for r in ratios))
        results[p]=stats
    return results


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--quick",action="store_true")
    parser.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args=parser.parse_args()
    frames,warm,rounds=(128,300,1) if args.quick else (2000,20000,6)
    base=ROOT/"results"/datetime.now().strftime("cull-%Y%m%d-%H%M%S")
    base.mkdir()
    print(base,flush=True)
    save(base/"environment.json",dict(commit=output("git","rev-parse","HEAD"),changes=output("git","status","--short"),
        frames=frames,warmup_ms=warm,rounds=rounds,seed=SEED,totals=TOTALS,percent=RATIOS,
        hashes={f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in
                (EXE,ROOT/"web/pkg/nexplay_bg.wasm",ROOT/"src/scene.wgsl",ROOT/"src/cull.wgsl",ROOT/"src/objects.wgsl")}))
    images=base/"quality"
    checks=[[n,p,0] for n in TOTALS for p in RATIOS]
    for mode in "AC":
        print("Quality",mode,flush=True)
        measure(images/mode,mode,args.chrome,checks,0,0)
    quality={f"{n}/{p}":check(images,1080,f"{n}-{p}-") for n,p,_ in checks}
    save(base/"quality.json",quality)
    if not all(q["passed"] for group in quality.values() for q in group.values()):
        raise ValueError("Image comparison failed")
    result={}
    for n in TOTALS:
        result[n]={}
        plan=[entry for i in range(rounds) for entry in schedule(n,i)]
        for mode in ("AC" if n==TOTALS[0] else "CA"):
            print("Measuring",n,mode,flush=True)
            dest=base/str(n)/mode
            measure(dest,mode,args.chrome,plan,frames,warm)
            result[n][mode]=extract(dest,frames,rounds)
            print({p:round(v["vs_Direct"]["speedup"],3) for p,v in result[n][mode].items()},flush=True)
            save(base/"summary.json",result)
    render(base)
    print(base/"report.html")


if __name__=="__main__":
    main()
