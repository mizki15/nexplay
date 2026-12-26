import argparse
import csv
from datetime import datetime
import json
from math import ceil
import os
import subprocess
from analysis_report import render
from browser import ROOT, run_browser
from compare import save, output


def summarize(dest, height):
    data = json.loads((dest / "run.json").read_text())
    samples = data.pop("samples")
    if data["height"] != height or len(samples) < 2:
        raise ValueError("Missing display samples or incorrect resolution")
    times = []
    skipped = 0
    with (dest / "frames.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["tick", "present_return_ms", "interval_ms", "skipped_ticks"])
        for (last, t0), (tick, t1) in zip(samples, samples[1:]):
            gap = max(0, tick-last-1)
            skipped += gap
            times.append(t1-t0)
            writer.writerow([tick, t1, t1-t0, gap])
    times.sort()
    data.update(fps=len(times)*1000/sum(times), intervals=len(times),
                skipped_ticks=skipped, max_ms=times[-1], valid=data["unfocused"] == 0,
                p95_ms=times[ceil(len(times)*.95)-1], p99_ms=times[ceil(len(times)*.99)-1])
    save(dest / "summary.json", data)
    return data


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--quick", action="store_true")
    p.add_argument("--mode",choices=["A","C"],help="repeat a single runtime")
    p.add_argument("--height", nargs="+", type=int, choices=[720,1080,2160], default=[720,1080,2160])
    p.add_argument("--chrome", default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    args = p.parse_args()
    warm, duration = (1000,3000) if args.quick else (20000,60000)
    base = ROOT / "results" / datetime.now().strftime("display-%Y%m%d-%H%M%S")
    print(base, flush=True)
    results = {"commit": output("git","rev-parse","HEAD"), "runs":{}}
    for i,height in enumerate(args.height):
        for mode in (args.mode or ("AC" if i%2 == 0 else "CA")):
            key = f"{height}-{mode}"
            dest = base / key
            dest.mkdir(parents=True)
            print(key, flush=True)
            if mode == "A":
                subprocess.run([ROOT / "target/release/nexplay.exe", "--display",
                                dest / "run.json", str(warm), str(duration)],
                               env=dict(os.environ,NEXPLAY_HEIGHT=str(height)),check=True,timeout=180)
            else:
                run_browser(args.chrome,dest,0,warm,height,duration)
            result = summarize(dest,height)
            results["runs"][key] = result
            save(base/"summary.json",results)
            print(result,flush=True)

    render(base)
    print(base/"report.html")


if __name__ == "__main__":
    main()
