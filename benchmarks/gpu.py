"""Compare present intervals using identical local GLBs on Windows."""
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
    feedback = mode in ("present", "observe", "cost")
    kib = 5120 if feedback else {"burst": 65536, "fixed5": 5120, "adaptive": 5120}.get(mode, 2048)
    env = dict(os.environ, NEXPLAY_HEIGHT="720", NEXPLAY_PROFILE_MS="4800" if rotate else "0",
               NEXPLAY_VRAM_MIB=str(budget), NEXPLAY_UPLOAD_KIB=str(kib),
               NEXPLAY_IDLE_FRAMES="30", NEXPLAY_EAGER="0",
               NEXPLAY_FEEDBACK=mode if feedback else "present",
               NEXPLAY_ADAPTIVE="1" if feedback or mode == "adaptive" else "0")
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
        loading = []
        for i,j in zip(changes, changes[1:]+[len(samples)]):
            mask = samples[i][4]
            done = next(k for k in range(i,j) if samples[k][2] & mask == mask)
            loading.extend(stamps[k]-stamps[k-1] for k in range(max(1,i),done+1))
            delays.append(round(stamps[done]-stamps[i], 2))
            assert samples[j-1][2] == mask
        if feedback and mode != "present":
            costs = data["cost_ms"]
            by_frame = {c[0]: c for c in costs}
            transfers = [by_frame[i] for i,s in enumerate(samples) if s[0] and i in by_frame]
            assert transfers and len(costs) == len(by_frame)
            assert all(c[1] == samples[c[0]][0] and c[6] > c[0] for c in costs)
            assert all(c[5] == 0 for c in costs if not c[1])
            assert any(c[5] > 0 and c[4] > 0 for c in transfers)
            row.update(timed=len(transfers), writes=sum(bool(s[0]) for s in samples),
                       max_lag=max(c[6]-c[0] for c in transfers))
            for col, name in enumerate(["cpu_draw", "cpu_copy", "gpu_draw", "gpu_copy"], 2):
                values = sorted(c[col] for c in transfers)
                row[name] = median(values)
                row[name+"_p95"] = values[math.ceil(len(values)*.95)-1]
        if feedback or mode in ("fixed2", "fixed5", "adaptive"):
            limits = data["upload_limits"]
            assert len(limits) == len(stamps)
            assert all(s[0] <= cap <= kib*1024 for s,cap in zip(samples,limits))
            assert sum(s[0] for s in samples) == (16 if rotate else 12)*(9*MIB + 12*32)
            if not feedback and mode != "adaptive":
                assert set(limits) == {kib*1024}
            changes = [[i,cap//1024] for i,cap in enumerate(limits) if not i or limits[i-1]!=cap]
            row.update(limits_kib=changes, active_frames=len(loading),
                       active_p95=sorted(loading)[math.ceil(len(loading)*.95)-1],
                       active_max=max(loading), active_over10=sum(t>10 for t in loading),
                       max_sent=max(s[0] for s in samples)/MIB,
                       ready=stamps[0]+ready)
        row.update(asset_peak=max(s[1] for s in samples)/MIB,
                   uploaded=sum(s[0] for s in samples)/MIB, delays=delays)
    return device, {k: round(v, 3) if isinstance(v,float) else v for k,v in row.items()}


def summarize(rows):
    """Keep each trial equally weighted even if it loaded in fewer presents."""
    result = {}
    for scene, mode in sorted({(r["scene"], r["mode"]) for r in rows}):
        trials = [r for r in rows if (r["scene"], r["mode"]) == (scene, mode)]
        keys = ["first", "ready", "load", "p50", "p95", "worst", "active_p95",
                "active_max", "peak", "asset_peak", "end"]
        if "timed" in trials[0]:
            keys.extend(k for k in trials[0] if k.startswith(("cpu_", "gpu_")))
        stats = {k: round(median(r[k] for r in trials), 4) for k in keys}
        if scene == "rotate":
            stats["switch"] = median(median(r["delays"][1:]) for r in trials)
        for k in ("frames", "over10", "active_frames", "active_over10"):
            stats[k] = sum(r[k] for r in trials)
        result[f"{scene}-{mode}"] = stats
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--output", type=Path, required=True)
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--feedback", action="store_true", help="compare present-only, instrumented and cost-based pacing")
    comparison.add_argument("--adaptive", action="store_true", help="compare fixed and adaptive on one build")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    rows = []
    device = None
    with tempfile.TemporaryDirectory(dir=ROOT/"target") as tmp:
        for i in range(args.runs):
            for rotate in (False, True):
                modes = ["before", "after"] if rotate else ["before", "burst", "after"]
                manifest = ROOT/"target"/("rotate-dist" if rotate else "load-dist")/"manifest.json"
                if args.adaptive or args.feedback:
                    modes = ["present", "observe", "cost"] if args.feedback else ["fixed2", "adaptive", "fixed5"]
                    shift = (i//2)%3
                    modes = modes[shift:] + modes[:shift]
                for mode in (modes if i%2 == 0 else reversed(modes)):
                    host = ROOT/"target"/("nxp-before.exe" if mode == "before" else "release/nexplay.exe")
                    gpu, row = measure(host, manifest, Path(tmp)/f"{len(rows)}.json", rotate, mode)
                    assert device is None or gpu == device
                    device = gpu
                    rows.append(dict(run=i+1, **row))
                    print(rows[-1], flush=True)
                    args.output.write_text(json.dumps(dict(device=device, runs=rows), indent=2)+"\n")
    if args.adaptive or args.feedback:
        print(json.dumps(summarize(rows), indent=2))


if __name__ == "__main__":
    main()
