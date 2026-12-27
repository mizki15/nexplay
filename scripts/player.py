"""Run a 720-tick deterministic walk, then time visible replays independently."""
import argparse
from datetime import datetime
import json
import os
import subprocess
from PIL import Image
import numpy as np

from browser import ROOT, run_browser
from compare import save, output
from quality import compare
from schedule import BROWSERS
from lod_display import intervals,stats

EXE=ROOT/"target/release/nexplay.exe"
POSES=(0,105,144,210,298,333,600)


def check_motion(a):
    if a.shape!=(720,6) or not np.isfinite(a).all():
        raise ValueError("Invalid player history")
    if not (a[105,5]==2 and a[105,4]==1 and a[144,4]==0 and
            1.5<a[144,1]-a[105,1]<1.8 and a[210,4]==1 and a[210,2]<a[105,2]-2):
        raise ValueError("Rock, jump or landing failed")
    if not (a[298,5]==1 and a[333,4]==0 and a[379,4]==1 and
            np.max(np.abs(a[298:380,2]-a[298,2]))<.001):
        raise ValueError("Tree collision failed")


def verify(base):
    result={}
    for name in ("native",*BROWSERS):
        print("Motion",name,flush=True)
        dest=base/name
        dest.mkdir()
        if name=="native":
            subprocess.run([EXE,"--player-check",dest],check=True,
                           env=dict(os.environ,NEXPLAY_HEIGHT="1080"))
        else:
            run_browser(BROWSERS[name],dest,0,0,1080,player=True)
        states=np.array(json.loads((dest/"run.json").read_text()))
        check_motion(states)
        if name=="native":
            reference=states
        error=np.abs(states-reference)
        images={}
        for tick in POSES:
            img=Image.frombytes("RGBA",(1920,1080),(dest/f"{tick}.bgra").read_bytes(),"raw","BGRA").convert("RGB")
            img.save(dest/f"{tick}.png")
            if name!="native":
                with Image.open(base/"native"/f"{tick}.png") as ref:
                    images[tick]=compare(np.asarray(ref),np.asarray(img))
        result[name]=dict(max_position_error=float(error[:,:3].max()),max_velocity_error=float(error[:,3].max()),
                          mismatched_flags=int(np.count_nonzero(error[:,4:])),images=images)
        save(base/"motion.json",result)
        if error[:,:4].max()>.001 or error[:,4:].any() or not all(v["passed"] for v in images.values()):
            raise ValueError(f"Motion or image mismatch in {name}")
    return result


def display(dest,name,h,seconds):
    dest.mkdir()
    duration=seconds*1000
    if name=="native":
        subprocess.run([EXE,"--display",dest/"run.json","2000",str(duration),"4","play"],
                       env=dict(os.environ,NEXPLAY_HEIGHT=str(h)),check=True,timeout=seconds+40)
    else:
        run_browser(BROWSERS[name],dest,0,2000,h,duration,lod=4,pacing="main",player=True)
    d=json.loads((dest/"run.json").read_text())
    if (d["player_ticks"]!=d["samples"][-1][0]+1 or d["player_ticks"]<seconds*60
            or d["height"]!=h or d["width"]!=h*16//9 or d["lod"]!=4 or d["surface"]!=[1920,1080]
            or d["duration_ms"]!=duration or d["physics_ms"]<=0):
        raise ValueError("Wrong player replay")
    if name!="native" and (d["adapter_probe"]["isFallbackAdapter"] or
            any(v*d["dpr"]<s-1 for v,s in zip(d["viewport"],d["surface"]))):
        raise ValueError("Invalid adapter or viewport")
    dt=intervals(d)
    if sum(dt)<duration-.01:
        raise ValueError("Short trial")
    r=dict(**stats(dt),player_us=1000*d["physics_ms"]/d["player_ticks"],
           valid=not(d["unfocused"] or d["timeouts"]))
    save(dest/"summary.json",r)
    return r


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--seconds",type=int,default=24,choices=(12,24,60))
    parser.add_argument("--check-only",action="store_true")
    args=parser.parse_args()
    root=ROOT/"results"/datetime.now().strftime("player-%Y%m%d-%H%M%S")
    print(root,flush=True)
    root.mkdir()
    save(root/"version.json",dict(commit=output("git","rev-parse","HEAD"),seconds=args.seconds))
    verify(root)
    if args.check_only:
        return
    results={}
    names=("native","chrome","edge")
    for h in (1080,2160):
        for name in (names if h==1080 else names[::-1]):
            key=f"{name}-{h}"
            for attempt in range(3):
                print(key,attempt,flush=True)
                try:
                    s=display(root/f"{key}-{attempt}",name,h,args.seconds)
                except (TimeoutError,RuntimeError) as e:
                    if (not isinstance(e,TimeoutError) and "animation did not start" not in str(e)) or attempt==2:
                        raise
                    print("No browser response; relaunching",flush=True)
                    continue
                print(s,flush=True)
                if s["valid"]:
                    results[key]=s
                    save(root/"summary.json",results)
                    break
            else:
                raise RuntimeError("Focus lost or presentation timeout")


if __name__=="__main__":
    main()
