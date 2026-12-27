"""Visible presentation cadence at a common 1080p output size."""
import argparse
from datetime import datetime
import json
import math
import os
import subprocess
from statistics import median

from browser import ROOT,run_browser
from compare import output,save
from display import summarize


def intervals(data):
    dt=[b[1]-a[1] for a,b in zip(data["samples"],data["samples"][1:])]
    if not dt or not all(math.isfinite(x) and x>=0 for x in dt) or sum(dt)<=0:
        raise ValueError("Bad frame clock")
    return dt


def stats(dt):
    values=sorted(dt)
    return dict(fps=len(dt)*1000/sum(dt),median_ms=median(dt),
                p95_ms=values[math.ceil(len(dt)*.95)-1],p99_ms=values[math.ceil(len(dt)*.99)-1],
                max_ms=max(dt),over_10_pct=100*sum(x>10 for x in dt)/len(dt),
                over_16_67=sum(x>1000/60 for x in dt),frames=len(dt))


def measure(dest,m,h,lod,warm,duration,chrome):
    dest.mkdir(parents=True)
    if m=="A":
        subprocess.run([ROOT/"target/release/nexplay.exe","--display",dest/"run.json",
                        str(warm),str(duration),str(lod)],env=dict(os.environ,NEXPLAY_HEIGHT=str(h)),
                       check=True,timeout=90)
    else:
        run_browser(chrome,dest,0,warm,h,duration,lod=lod)
    data=summarize(dest,h)
    if (data["surface"]!=[1920,1080] or data["lod"]!=lod or data["width"]!=h*16//9
            or data["duration_ms"]!=duration):
        raise ValueError(data)
    if m=="C":
        print(data["viewport"],data["dpr"],flush=True)
        data["valid"] &= all(v*data["dpr"]>=n-1 for v,n in zip(data["viewport"],data["surface"]))
    dt=intervals(json.loads((dest/"run.json").read_text()))
    print(dest.name,stats(dt),data["unfocused"],data["timeouts"],flush=True)
    return dt if data["valid"] and not data["timeouts"] else []


def main():
    p=argparse.ArgumentParser()
    p.add_argument("--quick",action="store_true")
    p.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args=p.parse_args()
    base=ROOT/"results"/datetime.now().strftime("lod-display-%Y%m%d-%H%M%S")
    print(base,flush=True)
    warm,duration=(1200,2000) if args.quick else (2000,8000)
    plan=[(m,h,l) for h in [1080,2160] for l in [2,3,4] for m in ("AC" if h==1080 else "CA")]
    orders=[plan[:2]] if args.quick else [plan,plan[::-1]]
    data=dict(commit=output("git","rev-parse","HEAD"),duration=duration,warm=warm,runs={},summary={})
    groups={}
    for r,order in enumerate(orders):
        for m,h,l in order:
            k=f"{m}-{h}-{l}"
            for i in range(3):
                name=f"{r}-{k}-{i}"
                dt=measure(base/name,m,h,l,warm,duration,args.chrome)
                if dt:
                    break
            else:
                raise RuntimeError("Lost focus, clipped viewport or timeout")
            groups.setdefault(k,[]).extend(dt)
            data["runs"][name]=stats(dt)
            data["summary"][k]=stats(groups[k])
            save(base/"summary.json",data)


if __name__=="__main__":
    main()
