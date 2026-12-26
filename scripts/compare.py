import argparse
import csv
import hashlib
import json
import os
import random
import statistics
import subprocess
import time
from datetime import datetime
from pathlib import Path
from browser import ROOT, run_browser
from quality import check
from report import report


def save(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False), encoding="utf8")


def output(*cmd):
    return subprocess.check_output(cmd, cwd=ROOT, encoding="utf8").strip()


def record(dest, mode, frames, warmup, height=720):
    data = json.loads((dest / "run.json").read_text())
    rows = data.pop("rows")
    expected = dict(frames=frames, warmup_ms=warmup, width=height*16//9, height=height,
                    draws=100, triangles=1200, submits=frames, frames_per_batch=2)
    if len(rows) != frames or any(data[k] != v for k, v in expected.items()):
        raise ValueError("Workload mismatch")
    with (dest / "frames.csv").open("w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["mode", "tick", "cpu_encode_ms", "cpu_submit_ms", "cpu_wait_ms"])
        for i, row in enumerate(rows):
            writer.writerow([mode, i, *row])
    for name, values in zip(("encode", "submit", "wait"), zip(*rows)):
        data[name + "_ms_per_frame"] = sum(values)/frames
    save(dest / "summary.json", data)
    return data["fps"]


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--quick", action="store_true")
    p.add_argument("--chrome", default=r"C:\Program Files\Google\Chrome\Application\chrome.exe")
    p.add_argument("--height",type=int,choices=[720,1080,2160],default=720)
    args = p.parse_args()
    os.environ["NEXPLAY_HEIGHT"] = str(args.height)
    frames, warmup, rounds = (100, 250, 1) if args.quick else (2000, 20000, 5)
    seed = 20261227
    rng = random.Random(seed)
    exe = ROOT / "target/release/nexplay.exe"
    base = ROOT / "results" / datetime.now().strftime("%Y%m%d-%H%M%S")
    base.mkdir(parents=True)
    print(base, flush=True)
    os.environ["NEXPLAY_BROWSER"] = str(Path(args.chrome).resolve(strict=True))
    env = json.loads(output("powershell.exe", "-NoProfile", "-Command",
        """[Console]::OutputEncoding=[Text.Encoding]::UTF8
        @{chrome_version=(Get-Item -LiteralPath $env:NEXPLAY_BROWSER).VersionInfo.ProductVersion
          cpu=Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores
          gpu=Get-CimInstance Win32_VideoController | Select-Object Name,DriverVersion,CurrentRefreshRate
          os=Get-CimInstance Win32_OperatingSystem | Select-Object BuildNumber,TotalVisibleMemorySize
          power=powercfg /getactivescheme} | ConvertTo-Json"""))
    env.update(height=args.height,commit=output("git", "rev-parse", "HEAD"), changes=output("git", "status", "--short"),
               frames=frames, warmup_ms=warmup, seed=seed, rounds=rounds,
               chrome=Path(args.chrome).name,
               hashes={f.name: hashlib.sha256(f.read_bytes()).hexdigest() for f in
                       (exe, ROOT/"web/pkg/nexplay_bg.wasm", ROOT/"src/scene.wgsl", ROOT/"Cargo.lock")})
    save(base / "environment.json", env)
    runs = []
    for n in range(1, rounds+1):
        root = base / str(n)
        order = rng.sample("AC", 2)
        trial = {"order": order}
        for mode in order:
            dest = root / mode
            dest.mkdir(parents=True)
            print(n, mode, flush=True)
            if mode == "A":
                subprocess.run([exe, "--bench", dest, str(frames), str(warmup)], check=True, timeout=180)
            else:
                run_browser(args.chrome, dest, frames, warmup, args.height)
            trial[mode] = record(dest, mode, frames, warmup, args.height)
            if not args.quick:
                time.sleep(3)
        quality = check(root,args.height)
        save(root / "quality.json", quality)
        if not all(m["passed"] for m in quality.values()):
            raise ValueError(f"Image mismatch in {root}")
        runs.append(trial)
        medians = {m: statistics.median(run[m] for run in runs) for m in "AC"}
        summary = dict(runs=runs, median_fps=medians, A_over_C=medians["A"]/medians["C"])
        save(base / "summary.json", summary)
        print(summary, flush=True)
    report(base)
    print(base / "report.html")


if __name__ == "__main__":
    main()
