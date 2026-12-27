"""Chrome Alpine Run. Separate trace capture from low-overhead long trials."""
import argparse
import json
from datetime import datetime
from browser import ROOT,run_browser
from compare import save,output
from lod_display import stats,intervals


def summary(data,h,duration,mode):
    if (data["height"]!=h or data["width"]!=h*16//9 or data["lod"]!=4 or
            data["surface"]!=[1920,1080] or data["duration_ms"]!=duration or
            data.get("pacing","profile" if "probe" in data else "main")!=mode or data["adapter_probe"]["isFallbackAdapter"] or
            any(v*data["dpr"]<n-1 for v,n in zip(data["viewport"],data["surface"]))):
        raise ValueError("Display or mode mismatch")
    dt=intervals(data)
    if sum(dt)<duration-.01:
        raise ValueError("Incomplete trial")
    return dict(**stats(dt),seconds=sum(dt)/1000,over50=sum(t>50 for t in dt),
                over500=sum(t>500 for t in dt),over1000=sum(t>1000 for t in dt),
                gaps=[[round(row[1],1),round(t,2)] for row,t in zip(data["samples"],dt) if t>50],
                valid=not (data["unfocused"] or data["timeouts"] or data.get("interruptions")))


def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--chrome",default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    parser.add_argument("--seconds",type=int,default=90)
    parser.add_argument("--height",nargs="+",type=int,choices=(1080,2160),default=[1080,2160])
    parser.add_argument("--mode",choices=["main","worker","profile"],nargs="+",default=["main","worker"])
    parser.add_argument("--control",action="store_true",help="Inject a single 1s UI task in a separate short test")
    args=parser.parse_args()
    if args.control and ("profile" in args.mode or not 5<=args.seconds<=15):
        parser.error("Use --control with 5-15 seconds and main or worker")
    if not 1<=args.seconds<=120:
        parser.error("Use 1 to 120 seconds")
    base=ROOT/"results"/datetime.now().strftime("pacing-%Y%m%d-%H%M%S")
    print(base,flush=True)
    for j,h in enumerate(args.height):
        for mode in (args.mode[::-1] if j%2 else args.mode):
            for attempt in range(3):
                dest=base/f"{h}-{mode}-{attempt}"
                dest.mkdir(parents=True)
                print(dest.name,flush=True)
                save(dest/"version.json",dict(commit=output("git","rev-parse","HEAD")))
                run_browser(args.chrome,dest,0,2000,h,args.seconds*1000,lod=4,pacing=mode,trace=mode=="profile",control=args.control)
                data=json.loads((dest/"run.json").read_text())
                s=summary(data,h,args.seconds*1000,mode)
                if args.control:
                    if not 1000<=data["controlMs"]<5000:
                        raise ValueError("UI control missing")
                    s["control_ms"]=data["controlMs"]
                save(dest/"summary.json",s)
                if mode=="profile":
                    from stall_trace import analyze
                    print(analyze(dest),flush=True)
                print(s,flush=True)
                if s["valid"]:
                    break
            else:
                raise RuntimeError("Invalid focus or presentation")


if __name__=="__main__":
    main()
