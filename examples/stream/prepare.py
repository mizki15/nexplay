"""Generate deterministic glTF geometry and high-entropy RGB upload test data."""
import argparse
import json
from pathlib import Path
import random
import struct
import sys
import zlib

sys.path.insert(0,str(Path(__file__).resolve().parents[2]))
from sdk.convert import convert


def png(seed, edge):
    def chunk(kind, payload):
        return struct.pack(">I",len(payload))+kind+payload+struct.pack(">I",zlib.crc32(kind+payload))
    rng = random.Random(seed)
    pixels = bytearray()
    for y in range(edge):
        row = bytearray(rng.randbytes(edge*3))
        # Distinguishable color channels with independently randomized lower bits.
        for c in range(3):
            bias = (seed*47 + c*67)%160
            row[c::3] = row[c::3].translate(bytes(bias + (v%96) for v in range(256)))
        pixels.append(0)
        pixels.extend(row)
    return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",edge,edge,8,2,0,0,0))
            +chunk(b"IDAT",zlib.compress(pixels,0))+chunk(b"IEND",b""))


def generate(folder, edge=1536):
    folder.mkdir(parents=True,exist_ok=True)
    names = []
    for slot in range(2,14):
        points = [-1,-1,0, 1,-1,0, 1,1,0, -1,1,0, 0,0,slot*.05]
        data = struct.pack("<25f12H",*points,0,0,1,0,1,1,0,1,.5,.5,0,1,4,1,2,4,2,3,4,3,0,4)
        doc = dict(asset={"version":"2.0"}, scene=0, scenes=[{"nodes":[0]}], nodes=[{"mesh":0}],
                   buffers=[dict(uri="geometry.bin",byteLength=len(data))],
                   bufferViews=[dict(buffer=0,byteOffset=o,byteLength=n) for o,n in [(0,60),(60,40),(100,24)]],
                   accessors=[dict(bufferView=0,componentType=5126,count=5,type="VEC3",min=[-1,-1,0],max=[1,1,slot*.05]),
                              dict(bufferView=1,componentType=5126,count=5,type="VEC2"),
                              dict(bufferView=2,componentType=5123,count=12,type="SCALAR")],
                   images=[dict(uri="albedo.png")],textures=[dict(source=0)],
                   materials=[{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],
                   meshes=[{"primitives":[dict(attributes={"POSITION":0,"TEXCOORD_0":1},indices=2,material=0)]}])
        (folder/"geometry.bin").write_bytes(data)
        (folder/"albedo.png").write_bytes(png(slot,edge))
        (folder/"probe.gltf").write_text(json.dumps(doc))
        names.append(f"mesh-{slot}.glb")
        convert(folder/"probe.gltf",folder/names[-1])
    (folder/"project.json").write_text(json.dumps(dict(title="NEXPLAY Stream Probe", game_id="org.nexplay.stream",
                                                     game_version="1.0.0",assets=names)))
    (folder/"scene.json").write_text('{"materials":[[1,1,1]]}')


if __name__=="__main__":
    p=argparse.ArgumentParser()
    p.add_argument("out",type=Path)
    p.add_argument("--edge",type=int,choices=[128,1024,1536,2048],default=1536)
    args=p.parse_args()
    generate(args.out,args.edge)
