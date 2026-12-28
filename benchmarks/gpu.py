"""Compare real presents of two Windows NEXPLAY binaries using identical local GLBs."""
import argparse
import json
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MIB = 1 << 20


def measure(host, manifest, profile, rotate, mode):
    budget = 48 if rotate else 128
    kib = 65536 if mode == "burst" else 2048
    env = dict(os.environ, NEXPLAY_HEIGHT="720", NEXPLAY_PROFILE_MS="4800" if rotate else "0",
               NEXPLAY_VRAM_MIB=str(budget), NEXPLAY_UPLOAD_KIB=str(kib),
               NEXPLAY_IDLE_FRAMES="30", NEXPLAY_EAGER="0")
    run = subprocess.run([host, "run", "--manifest", manifest, "--dev", "--profile", profile],
                         env=env, timeout=30, stdout=subprocess.PIPE, text=True, check=True)
    device = json.loads(run.stdout.strip().splitlines()[-1])
    data = json.loads(profile.read_text())
    stamps = data["presents_ms"]
    local = data["local_usage_budget"]
    assert len(stamps) == len(local) and max(local)[0] > 0
    ready = data["ready_ms"] - stamps[0]
    # Same wall-clock windows, including the frame crossing each change.
    starts = [0, 1000, 2000, 3000] if rotate else [0]
    times = [b-a for a, b in zip(stamps, stamps[1:])
             if any(-20 <= b-stamps[0]-t <= 500 for t in starts)]
    row = dict(mode=mode, scene="rotate" if rotate else "all",
               first=stamps[0], load=ready, frames=len(times), p50=median(times),
               p95=sorted(times)[math.ceil(len(times)*.95)-1], worst=max(times),
               over10=sum(t > 10 for t in times), peak=max(local)[0]/MIB,
               end=local[-1][0]/MIB)
    if mode != "before":
        samples = data["stream"]
        assert len(samples) == len(stamps)
        assert max(s[0] for s in samples) <= kib*1024
        assert max(s[1] for s in samples) <= budget*MIB
        assert not any(s[3] for s in samples)
        targets = [60, 960, 15360, 60] if rotate else [16380]
        assert samples[-1][2] == targets[-1]
        changes = [i for i,s in enumerate(samples) if not i or samples[i-1][4] != s[4]]
        assert [samples[i][4] for i in changes] == targets
        delays = []
        for i,j in zip(changes, changes[1:]+[len(samples)]):
            mask = samples[i][4]
            done = next(k for k in range(i,j) if samples[k][2] & mask == mask)
            delays.append(round(stamps[done]-stamps[i], 2))
            assert samples[j-1][2] == mask
        row.update(asset_peak=max(s[1] for s in samples)/MIB,
                   uploaded=sum(s[0] for s in samples)/MIB, delays=delays)
    return device, {k: round(v, 3) if isinstance(v,float) else v for k,v in row.items()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    rows = []
    device = None
    with tempfile.TemporaryDirectory(dir=ROOT/"target") as tmp:
        for i in range(args.runs):
            for rotate in (False, True):
                modes = ["before", "after"] if rotate else ["before", "burst", "after"]
                manifest = ROOT/"target"/("rotate-dist" if rotate else "load-dist")/"manifest.json"
                for mode in (modes if i%2 == 0 else reversed(modes)):
                    host = ROOT/"target"/("nxp-before.exe" if mode == "before" else "release/nexplay.exe")
                    gpu, row = measure(host, manifest, Path(tmp)/f"{len(rows)}.json", rotate, mode)
                    assert device is None or gpu == device
                    device = gpu
                    rows.append(dict(run=i+1, **row))
                    print(rows[-1], flush=True)
                    args.output.write_text(json.dumps(dict(device=device, runs=rows), indent=2)+"\n")


if __name__ == "__main__":
    main()
