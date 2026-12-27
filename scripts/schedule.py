"""Run comparable Chromium display trials and join renderer marks to QPC samples."""
import argparse
from collections import Counter
import csv
from datetime import datetime
import json
from pathlib import Path
from browser import ROOT,run_browser
from compare import save,output
from pacing import summary

BROWSERS={"chrome":r"C:\Program Files\Google\Chrome\Application\chrome.exe",
          "edge":r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"}


def analyze(dest):
    data=json.loads((dest/"run.json").read_text())
    events=json.loads((dest/"trace.json").read_bytes())["traceEvents"]
    marks=[e for e in events if e["name"].startswith("nex-")]
    start=next(e for e in marks if e["name"]=="nex-clock")
    end=next(e for e in marks if e["name"]=="nex-finish")
    pid,tid=start["pid"],start["tid"]
    with (dest/"threads.csv").open() as f:
        samples=[list(map(int,row)) for row in list_iter(f) if int(row[2])==tid and int(row[1])==pid]
    if len(samples)<5 or not samples[0][0]-500000<start["ts"]<samples[-1][0]:
        raise ValueError("No matching renderer samples")
    result=summary(data,data["height"],data["duration_ms"],"main")
    spans=[]
    result["paced"]=data.get("paced",False)
    first=end["ts"]-result["seconds"]*1_000_000
    for e in marks:
        if not e["name"].startswith("nex-gap-") or e["ts"]<first+10000:
            continue
        ms=float(e["name"].split("-")[-1])
        right=e["ts"]
        left=right-round(ms*1000)
        rows=[r for r in samples if left+10000<r[0]<right-10000]
        spans.append(dict(left=left,right=right,ms=ms,
            states=dict(Counter(f"{r[3]}/{r[4]}" for r in rows)),
            switches=rows[-1][5]-rows[0][5] if rows else None,
            cpu_ms=(rows[-1][6]-rows[0][6])/10000 if rows else None))
    names=dest/"names.json"
    if names.exists():
        ids={int(t) for t,(_,name,_) in json.loads(names.read_text()).items() if name=="CrGpuMain"}
        if len(ids)==1:
            gpu=ids.pop()
            result["gpu_tid"]=gpu
            with (dest/"threads.csv").open() as f:
                gpu_rows=[list(map(int,row)) for row in list_iter(f) if int(row[2])==gpu]
            for span in spans:
                rows=[r for r in gpu_rows if span["left"]+10000<r[0]<span["right"]-10000]
                span["gpu_states"]=dict(Counter(r[3] for r in rows))
                if rows:
                    span["gpu_switches"]=rows[-1][5]-rows[0][5]
                    span["gpu_cpu_ms"]=(rows[-1][6]-rows[0][6])/10000
    result.update(pid=pid,tid=tid,count=len(samples),spans=spans,ua=data["browser"])
    save(dest/"schedule.json",result)
    return result


def list_iter(f):
    rows=csv.reader(f)
    next(rows)
    return rows


def main():
    p=argparse.ArgumentParser()
    p.add_argument("--paced",action="store_true")
    p.add_argument("--seconds",type=int,default=60)
    p.add_argument("--browsers",nargs="+",default=list(BROWSERS),choices=BROWSERS)
    p.add_argument("--heights",type=int,nargs="+",default=[1080,2160],choices=[1080,2160])
    args=p.parse_args()
    if not 1<=args.seconds<=120:
        p.error("1 to 120 seconds")
    base=ROOT/"results"/datetime.now().strftime("schedule-%Y%m%d-%H%M%S")
    print(base,flush=True)
    for i,h in enumerate(args.heights):
        for browser in args.browsers[::(-1 if i%2 else 1)]:
            for attempt in range(3):
                dest=base/f"{browser}-{h}-{attempt}"
                dest.mkdir(parents=True)
                print(dest.name,flush=True)
                save(dest/"version.json",dict(commit=output("git","rev-parse","HEAD")))
                run_browser(BROWSERS[browser],dest,0,2000,h,args.seconds*1000,lod=4,pacing="schedule",trace=True,paced=args.paced)
                r=analyze(dest)
                if r["paced"]!=args.paced: raise ValueError("Cadence mismatch")
                print(r["fps"],r["max_ms"],r["valid"],flush=True)
                if r["valid"]: break
            else:
                raise RuntimeError("Focus lost or timeout")


if __name__=="__main__":
    main()
