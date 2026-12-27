"""Separate LOD-induced temporal changes from camera motion and water."""
import argparse
from datetime import datetime
import json
import os
from pathlib import Path
import subprocess

import numpy as np
from PIL import Image

from browser import ROOT, run_browser
from compare import save, output
from quality import compare

POSES=(300,1500)
# Start at the nominal threshold, oscillate, then hold a step for the entire fade.
SCALES=[1.,1.02,.98,1.02,.98,1.]+[1.12]*8
MOVING=range(292,309)


def plan():
    for pose in POSES:
        yield 1,0,pose,1.
        for mode in (2,3,4):
            for tick,scale in enumerate(SCALES):
                yield mode,tick,pose,scale
    for mode in (1,2,3,4):
        for tick in MOVING:
            yield mode,tick,tick,1.


def read(dest,i,h):
    size=(h*16//9,h)
    return np.asarray(Image.frombytes("RGBA",size,(dest/f"{i}.bgra").read_bytes(),"raw","BGRA").convert("RGB"))


def changed(a,b):
    # Avoid uint8 wrap and count each pixel only once.
    diff=np.abs(np.subtract(a,b,dtype=np.int16))
    return int(((diff[:,:,0]>8)|(diff[:,:,1]>8)|(diff[:,:,2]>8)).sum())


def score(dest,h):
    frames={(mode,tick,pose):i for i,(mode,tick,pose,_) in enumerate(plan())}
    def get(m,t,p):
        return read(dest,frames[m,t,p],h)
    result={}
    for pose in POSES:
        ref=get(1,0,pose)
        for mode in (2,3,4):
            first=prev=get(mode,0,pose)
            values=[]
            for t in range(1,len(SCALES)):
                img=get(mode,t,pose)
                values.append(changed(prev,img))
                if t==9 and mode==4:
                    result[f"mid-{pose}"]=compare(ref,img)
                prev=img
            result[f"{mode}-{pose}"]=dict(jitter=values[:5],step=values[5:],
                peak=max(values[5:]),endpoint=changed(first,prev))
        # Compare filtered results against an instantaneous switch with the same endpoints.
        for tick in (0,13):
            result[f"match-{pose}-{tick}"]=changed(get(3,tick,pose),get(4,tick,pose))
    for tick in (300,308):
        ref=get(1,tick,tick)
        for mode in (2,3,4):
            rgb=get(mode,tick,tick)
            result[f"route-{mode}-{tick}"]=compare(ref,rgb)
            if tick==300 and mode==4:
                Image.fromarray(rgb).save(dest/"route.png")
    save(dest/"quality.json",result)
    return result


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    parser.add_argument("--rescore",type=Path)
    args=parser.parse_args()
    base=args.rescore or ROOT/"results"/datetime.now().strftime("lod-quality-%Y%m%d-%H%M%S")
    print(base,flush=True)
    base.mkdir(exist_ok=True)
    if not args.rescore:
        save(base/"environment.json",dict(commit=output("git","rev-parse","HEAD"),scales=SCALES))
    scores={}
    for h in (1080,2160):
        for m in "AC":
            key=f"{m}-{h}"
            dest=base/key
            print(key,flush=True)
            if not args.rescore:
                dest.mkdir()
                save(dest/"plan.json",list(plan()))
                if m=="A":
                    subprocess.run([ROOT/"target/release/nexplay.exe","--lod-probe",dest],
                        env=dict(os.environ,NEXPLAY_HEIGHT=str(h)),check=True,timeout=180)
                else:
                    run_browser(args.chrome,dest,0,0,h,probe=True)
            scores[key]=score(dest,h)
            save(base/"quality.json",scores)
        frames=list(plan())
        for tick in (300,308):
            i=frames.index((4,tick,tick,1.))
            scores[f"cross-{h}-{tick}"]=compare(*[read(base/f"{m}-{h}",i,h) for m in "AC"])
        save(base/"quality.json",scores)


if __name__=="__main__":
    main()
