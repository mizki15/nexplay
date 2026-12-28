"""NEXPLAY developer entry point. For the native commands pass their arguments unchanged."""
import argparse
from pathlib import Path
import shutil
import subprocess
import sys

from build import build, HOST, ROOT
from convert import convert


NATIVE = ("pack", "validate", "run", "library", "cache", "keys", "launcher", "sandbox-check", "open")


def init(path):
    path.mkdir(parents=True)
    shutil.copyfile(ROOT/"sdk/abi.rs",path/"abi.rs")
    (path/"guest.rs").write_text("""mod abi;
fn frame(tick:u32,_:abi::Input,out:&mut abi::Commands){
    if tick==0 {out.cube(1,Some(1),[0.,0.,0.],[1.;3]);}
}
export_nxp!(frame);
""")
    (path/"project.json").write_text('{"game_id":"local.probe","game_version":"0.1.0","title":"SDK Probe","assets":[]}\n')
    (path/"scene.json").write_text('{"materials":[[0.2,0.8,1.0]]}\n')


def sign(folder, private):
    manifest = folder/"manifest.json"
    subprocess.run([HOST, "validate", manifest], check=True)
    data = subprocess.check_output(["openssl","pkeyutl","-sign","-rawin","-inkey",private,"-in",manifest])
    if len(data)!=64:
        raise ValueError("Expected an Ed25519 signature")
    with (folder/"manifest.sig").open("xb") as file:
        file.write(data)


def main(argv):
    if argv and argv[0] in NATIVE:
        return subprocess.call([HOST,*argv])
    if argv and argv[0]=="benchmark":
        return subprocess.call([sys.executable,ROOT/"benchmarks/stream.py",*argv[1:]])
    p=argparse.ArgumentParser(description=__doc__,epilog="Other commands: benchmark, "+", ".join(NATIVE))
    subs=p.add_subparsers(dest="action",required=True)
    subs.add_parser("init").add_argument("folder",type=Path)
    pack=subs.add_parser("build")
    pack.add_argument("folder",type=Path)
    pack.add_argument("--assets",type=Path)
    pack.add_argument("--out",type=Path,required=True)
    pack.add_argument("--whole-files",action="store_true")
    imp=subs.add_parser("import")
    imp.add_argument("source",type=Path)
    imp.add_argument("--out",type=Path,required=True)
    signer=subs.add_parser("sign")
    signer.add_argument("folder",type=Path)
    signer.add_argument("--private-key",type=Path,required=True)
    for cmd in ("publish","serve"):
        endpoint=subs.add_parser(cmd)
        endpoint.add_argument("--root",required=True)
        endpoint.add_argument("--key",required=True,help="Ed25519 public key (DER)")
        if cmd=="publish":
            endpoint.add_argument("folder")
        else:
            endpoint.add_argument("--cert",required=True)
            endpoint.add_argument("--tls-key",required=True)
            endpoint.add_argument("--port",default="8443")
    a=p.parse_args(argv)
    if a.action=="init":
        init(a.folder)
    elif a.action=="import":
        convert(a.source,a.out)
    elif a.action=="build":
        build(a.folder,a.out,a.assets,not a.whole_files)
    elif a.action=="sign":
        sign(a.folder,a.private_key)
    else:
        args=[a.folder] if a.action=="publish" else ["--cert",a.cert,"--tls-key",a.tls_key,"--port",a.port]
        return subprocess.call([sys.executable,ROOT/"server/nxp.py","--root",a.root,"--key",a.key,a.action,*args])
    return 0


if __name__=="__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (ValueError,OSError,subprocess.CalledProcessError) as exc:
        sys.exit(f"nxp: {exc}")
