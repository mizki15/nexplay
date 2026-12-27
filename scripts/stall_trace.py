"""Join page timings with Chrome trace events by renderer thread and rAF index."""
import json
from pathlib import Path
from statistics import median
import sys

from compare import save


def bounds(samples):
    return {"median":median(samples),"max":max(samples)}


def analyze(dest):
    data=json.loads((dest/"run.json").read_text())
    probe=data["probe"]
    frames=probe["frames"]
    events=json.loads((dest/"trace.json").read_bytes())["traceEvents"]
    start=next(x for x in events if x["name"]=="nexplay-start")
    thread=[x for x in events if x["tid"]==start["tid"]]
    calls=sorted((x for x in thread if x["name"]=="FireAnimationFrame"),key=lambda x:x["ts"])
    if len(calls)!=len(frames) or not any(x["name"]=="nexplay-end" for x in thread):
        raise ValueError("Incomplete rAF trace")
    first=len(calls)-len(data["samples"])
    measured=frames[first:]
    if first<0 or data["timeouts"] or any("done" not in f or f["gpu"]<=0 for f in measured):
        raise ValueError("Missing timestamps")
    offsets=[c["ts"]/1000-f["start"] for c,f in zip(calls,frames)]
    if max(offsets)-min(offsets)>5:
        raise ValueError("Page clock mismatch")
    gc=[x for x in thread if x["name"] in {"MinorGC","MajorGC"} and
        calls[first]["ts"]<=x["ts"]<=calls[-1]["ts"]]
    tasks=[x for x in thread if x["name"]=="ThreadControllerImpl::RunTask"]
    names={x["tid"]:x["args"]["name"] for x in events if x["name"]=="thread_name"}
    stalls=[]
    for i in range(first,len(frames)-1):
        f,n=frames[i:i+2]
        if n["start"]-f["start"]<30:
            continue
        left=calls[i]["ts"]+calls[i].get("dur",0)
        right=calls[i+1]["ts"]
        def overlap(x):
            return max(0,min(x["ts"]+x.get("dur",0),right)-max(x["ts"],left))/1000
        def interior(x):
            return left+5000<x["ts"]<right-5000
        # Trace events, not unique display updates.
        stalls.append(dict(index=i,at_ms=f["start"],gap_ms=n["start"]-f["start"],
            raf_stamp_delta=n["raf"]-f["raf"],cpu_wall_ms=f["end"]-f["start"],
            submit_ms=f["submit"],acquire_ms=f["acquire"],gpu_ms=f["gpu"],
            gpu_parts=f["parts"],completion_callback_ms=f["done"]-f["sent"],
            gc_overlap_ms=sum(map(overlap,gc)),timer_beats=sum(f["end"]<x<n["start"] for x in probe["beats"]),
            main_task_max_ms=max(map(overlap,tasks),default=None),
            renderer_compositor_events=sum(1 for x in events if interior(x) and
                x["pid"]==start["pid"] and names.get(x["tid"])=="Compositor"),
            gpu_vsync_events=sum(1 for x in events if interior(x) and names.get(x["tid"])=="GpuVSyncThread")))
    cpu=measured[:-1]  # final callback includes JSON serialization
    result=dict(valid=not data["unfocused"] and not probe["visibility"],height=data["height"],
        duration_ms=data["duration_ms"],frames=len(cpu),gc_count=len(gc),
        gc_max_ms=max((x["dur"]/1000 for x in gc),default=0),
        cpu_ms=bounds([x["end"]-x["start"] for x in cpu]),
        gpu_ms=bounds([x["gpu"] for x in measured]),
        acquire_ms=bounds([x["acquire"] for x in cpu]),submit_ms=bounds([x["submit"] for x in cpu]),
        completion_ms=bounds([x["done"]-x["sent"] for x in measured]),stalls=stalls)
    save(dest/"diagnosis.json",result)
    return result


if __name__=="__main__":
    for path in sys.argv[1:]:
        print(analyze(Path(path)))
