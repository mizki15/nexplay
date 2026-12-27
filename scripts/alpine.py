"""Alpine Run: paired high-detail, frustum and screen-space LOD trials."""
import argparse
from datetime import datetime
import hashlib
from itertools import permutations
import json
import math
import os
from statistics import mean, median
import subprocess

import numpy as np
from PIL import Image

from browser import ROOT, run_browser
from compare import output, save
from draws import EXE
from quality import compare

TICKS=[0,100,300,450,600,750,900,1050,1200,1350,1500,1650,1800,1999]
HOLDOUT=[100,450,750,1050,1350,1650]
MODES=["Full","Cull","LOD"]
ORDERS=list(permutations(range(3)))


def run(dest, runtime, chrome, frames, warm, plan):
    dest.mkdir(parents=True)
    save(dest/"plan.json",plan)
    if runtime=="A":
        cmd=[EXE,"--alpine" if frames else "--alpine-images",dest]
        if frames:
            cmd.extend([str(frames),str(warm)])
        subprocess.run(cmd,env=dict(os.environ,NEXPLAY_HEIGHT="1080"),check=True,timeout=180)
    else:
        run_browser(chrome,dest,frames,warm,1080,alpine=True)


def images(base):
    root=base/"quality"
    web=json.loads((root/"C/run.json").read_text())
    scores={}
    for t in TICKS:
        rgb={}
        q={}
        for m in "AC":
            ids=[]
            for i in range(3):
                name=f"{i}-{t}"
                p=root/m/name
                ids.append(json.loads(p.with_suffix(".json").read_text()) if m=="A" else web[name])
                img=Image.frombytes("RGBA",(1920,1080),p.with_suffix(".bgra").read_bytes(),"raw","BGRA").convert("RGB")
                img.save(p.with_suffix(".png"))
                rgb[m,i]=np.asarray(img)
            if ids[0]!=list(range(1024)) or not ids[1] or ids[1]!=ids[2]:
                raise ValueError(f"Visibility mismatch {m}/{t}")
            q[m+"_visible"]=len(ids[1])
            q[m+"_cull"]=compare(rgb[m,0],rgb[m,1])
            q[m+"_lod"]=compare(rgb[m,1],rgb[m,2])
            diff=np.abs(rgb[m,1].astype(np.int16)-rgb[m,2])
            q[m+"_changed_pct"]=100*float((diff.max(axis=2)>8).mean())
            Image.fromarray(np.minimum(diff*4,255).astype("uint8")).save(root/m/f"diff-{t}.png")
        for i,name in enumerate(MODES):
            q["cross_"+name]=compare(rgb["A",i],rgb["C",i])
        scores[t]=q
    save(base/"quality.json",scores)
    # LOD is an approximation: report failures rather than suppressing results.
    for t,q in scores.items():
        if not all(q[k]["passed"] for k in ["A_cull","C_cull","cross_Full","cross_Cull","cross_LOD"]):
            raise ValueError(f"Baseline or cross-runtime image mismatch at {t}")


def metrics(t,mode,frames,mesh):
    expected=dict(mode=mode,frames=frames,width=1920,height=1080,submits=frames,
                  timestamp_enabled=False,frames_per_batch=32,draws=4 if mode==2 else 2)
    if any(t[k]!=v for k,v in expected.items()) or len(t["rows"])!=frames:
        raise ValueError("Workload mismatch")
    count=min(frames,256)
    bins=t["lod_counts"]
    if len(bins)!=count or any(len(b)!=3 or not 0<sum(b)<=1024 or min(b)<0 or
                              (mode!=2 and sum(b[1:])) or (mode==0 and b[0]!=1024) for b in bins):
        raise ValueError("Invalid LOD counts")
    def timed(field):
        values=t.get(field)
        if not values or len(values)!=count or any(v is None or v<0 or not math.isfinite(v) for v in values):
            raise ValueError(f"Invalid {field}")
        return mean(values)
    encode,submit,wait=zip(*t["rows"])
    render=timed("pass_ms")
    compute=timed("compute_ms") if mode else 0
    span=timed("span_ms") if mode else render
    if not render or span+1e-8<max(render,compute):
        raise ValueError("Invalid GPU timing")
    levels=[mean(v) for v in zip(*bins)]
    return dict(fps=frames*1000/t["elapsed_ms"],cpu_ms=mean(encode)+mean(submit),
                encode_ms=mean(encode),submit_ms=mean(submit),wait_ms=mean(wait),max_wait_ms=max(wait),
                compute_ms=compute,render_ms=render,gpu_ms=span,high=levels[0],medium=levels[1],low=levels[2],
                triangles=mesh[0]+sum(a*b for a,b in zip(mesh[1:],levels)))


def summarize(base,mode,frames,plan):
    raw=json.loads((base/mode/"run.json").read_text())
    trials=raw["trials"]
    mesh=raw["mesh_triangles"]
    if len(trials)!=len(plan) or len(mesh)!=4 or not mesh[1]>mesh[2]>mesh[3]>0:
        raise ValueError("Incomplete mesh or trial data")
    rounds=[]
    for i in range(0,len(plan),3):
        group=trials[i:i+3]
        row={MODES[k]:metrics(t,k,frames,mesh) for t,k in zip(group,plan[i:i+3])}
        c,l=sorted((t for t in group if t["mode"]),key=lambda t:t["mode"])
        if any(sum(a)!=sum(b) for a,b in zip(c["lod_counts"],l["lod_counts"])):
            raise ValueError("Cull and LOD selected different numbers of trees")
        rounds.append(row)
    save(base/mode/"metrics.json",rounds)
    stats={"mesh":mesh}
    for key in MODES:
        values=[r[key] for r in rounds]
        v={k:median(row[k] for row in values) for k in values[0]}
        v.update(min_fps=min(r["fps"] for r in values),max_fps=max(r["fps"] for r in values),
                 max_wait_ms=max(r["max_wait_ms"] for r in values))
        stats[key]=v
    for before,after in [("Full","Cull"),("Cull","LOD"),("Full","LOD")]:
        ratios=[r[after]["fps"]/r[before]["fps"] for r in rounds]
        stats[after+"_vs_"+before]=dict(speedup=median(ratios),wins=sum(v>1 for v in ratios))
    return stats


def main():
    from alpine_report import render
    parser=argparse.ArgumentParser()
    parser.add_argument("--quick",action="store_true")
    parser.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args=parser.parse_args()
    frames,warm,rounds=(128,300,1) if args.quick else (2000,20000,6)
    base=ROOT/"results"/datetime.now().strftime("alpine-%Y%m%d-%H%M%S")
    base.mkdir()
    print(base,flush=True)
    save(base/"environment.json",dict(commit=output("git","rev-parse","HEAD"),changes=output("git","status","--short"),
        frames=frames,warmup_ms=warm,rounds=rounds,ticks=TICKS,holdout=HOLDOUT,
        hashes={f.name:hashlib.sha256(f.read_bytes()).hexdigest() for f in
                (EXE,ROOT/"web/pkg/nexplay_bg.wasm",*sorted((ROOT/"src").glob("alpine*")))}))
    for m in "AC":
        print("Quality",m,flush=True)
        run(base/"quality"/m,m,args.chrome,0,0,TICKS)
    images(base)
    result={}
    plan=[k for order in ORDERS[:rounds] for k in order]
    for m in "AC":
        print("Performance",m,flush=True)
        run(base/m,m,args.chrome,frames,warm,plan)
        result[m]=summarize(base,m,frames,plan)
        save(base/"summary.json",result)
        print({key:round(result[m][key]["fps"]) for key in MODES},flush=True)
    if result["A"]["mesh"]!=result["C"]["mesh"]:
        raise ValueError("Mismatched geometry")
    render(base)
    print(base/"report.html")


if __name__=="__main__":
    main()
