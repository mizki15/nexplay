"""Intersect CSwitch/ReadyThread events with observed animation callback gaps."""
import csv
import json
from pathlib import Path
import subprocess
import sys

from browser import ROOT
from compare import save


def durations(events,left,right):
    if right<=left or not events or events[0][0]>left or events[-1][0]<right:
        raise ValueError("Trace does not bracket the gap")
    result=dict(running=0,ready=0,waiting=0,other=0)
    for (t,state),(u,_) in zip(events,events[1:]):
        if u<t:
            raise ValueError("Out of order events")
        n=max(0,min(right,u)-max(left,t))
        kind={1:"ready",2:"running",3:"ready",5:"waiting",7:"ready"}.get(state,"other")
        result[kind]+=n
    return {k:v/1000 for k,v in result.items()}


def join(etl,dest):
    d=json.loads((dest/"schedule.json").read_text())
    threads={"renderer":d["tid"],"gpu":d["gpu_tid"]}
    table=dest/"transitions.csv"
    with table.open("wb") as out:
        subprocess.run([ROOT/"target/etl_threads.exe",etl,*map(str,threads.values())],
                       stdout=out,check=True)
    traces={tid:[] for tid in threads.values()}
    with table.open() as file:
        for r in csv.DictReader(file):
            traces[int(r["tid"])].append((int(r["qpc_us"]),int(r["state"])))
    rows=[dict(gap=s["ms"],**{key:durations(traces[tid],s["left"],s["right"])
              for key,tid in threads.items()}) for s in d["spans"] if s["ms"]>=500]
    save(dest/"etw.json",rows)
    return rows


if __name__=="__main__":
    print(join(Path(sys.argv[1]),Path(sys.argv[2])))
