"""Compare flight controls from three bookmarks on native and WebGPU."""
from datetime import datetime
import os
import subprocess
from browser import ROOT,run_browser
from compare import save
from quality import check
from schedule import BROWSERS


def main():
    root=ROOT/"results"/datetime.now().strftime("flight-%Y%m%d-%H%M%S")
    print(root,flush=True)
    for mode in ("A","C"):
        (root/mode).mkdir(parents=True)
    subprocess.run([ROOT/"target/release/nexplay.exe","--flight-check",root/"A"],
                   env=dict(os.environ,NEXPLAY_HEIGHT="1080"),check=True)
    run_browser(BROWSERS["chrome"],root/"C",0,0,1080,flight=True)
    results=check(root,1080)
    save(root/"quality.json",results)
    print(results)
    if not all(v["passed"] for v in results.values()):
        raise ValueError("Flight camera mismatch")


if __name__=="__main__":
    main()
