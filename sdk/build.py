"""Compile a standalone Rust guest and package its declared local assets."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
HOST = ROOT / "target/release/nexplay.exe"


def build(source, output, assets=None, chunks=True):
    source, output = Path(source).resolve(), Path(output).resolve()
    assets = Path(assets or source).resolve()
    env = dict(os.environ)
    if (ROOT / ".tools/cargo/bin/rustc.exe").is_file():
        env.update(CARGO_HOME=str(ROOT / ".tools/cargo"), RUSTUP_HOME=str(ROOT / ".tools/rustup"))
        env["PATH"] = str(ROOT / ".tools/cargo/bin") + os.pathsep + env["PATH"]
    if not HOST.exists():
        raise RuntimeError("Build the native runtime first")
    streams = {f"mesh-{slot}.glb" for slot in range(2,18)} | {f"sound-{slot}.wav" for slot in range(2,18)}
    project = json.loads((assets / "project.json").read_text(encoding="utf-8"))
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as tmp:
        stage = Path(tmp)
        for name in ["project.json", "scene.json", *project.get("assets", [])]:
            if name not in streams and name not in ("project.json", "scene.json", "model.obj", "texture.png", "sound.wav"):
                raise ValueError("Unsupported asset name")
            shutil.copyfile(assets / name, stage / name)
        subprocess.run([shutil.which("rustc",path=env["PATH"]) or "rustc", "--edition=2021", "--crate-type=cdylib",
                        "--target", "wasm32-unknown-unknown", "-C", "panic=abort",
                        "-C", "opt-level=s", "-C", "strip=symbols",
                        "-C", "link-arg=--max-memory=67108864", source / "guest.rs",
                        "-o", stage / "game.wasm"], check=True, env=env)
        subprocess.run([HOST, "pack", stage, "--out", output, *(["--chunks"] if chunks else [])],
                       check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--assets", type=Path)
    parser.add_argument("--whole-files", action="store_true")
    args = parser.parse_args()
    build(args.source, args.out, args.assets, not args.whole_files)
