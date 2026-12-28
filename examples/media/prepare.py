"""Generate a textured trefoil and a short, low-amplitude noise pulse for SDK QA."""
import argparse
import json
import math
from pathlib import Path
import random
import struct
import wave
import zlib


def point(t):
    return (math.sin(t) + 2*math.sin(2*t), math.cos(t) - 2*math.cos(2*t), -math.sin(3*t))


def unit(v):
    length = math.hypot(*v)
    return [x/length for x in v]


def model(path):
    n, m = 144, 24
    with path.open("w", encoding="ascii", newline="\n") as f:
        for i in range(n + 1):
            t = math.tau*i/n
            p = point(t)
            x, y, z = unit([a-b for a, b in zip(point(t+.001), point(t-.001))])
            a, b, _ = normal = unit([y, -x, 0])
            side = (-z*b, z*a, x*b-y*a)
            for j in range(m+1):
                s = math.tau*j/m
                v = [.73*(q+.5*(r*math.cos(s)+u*math.sin(s))) for q,r,u in zip(p,normal,side)]
                f.write("v %.6f %.6f %.6f\n" % tuple(v))
                f.write("vt %.6f %.6f\n" % (i/n, j/m))
        for i in range(n):
            for j in range(m):
                k = 1+i*(m+1)+j
                for face in [(k,k+m+1,k+1),(k+1,k+m+1,k+m+2)]:
                    f.write("f "+" ".join(f"{v}/{v}" for v in face)+"\n")


def texture(path, revision):
    def chunk(tag, data):
        return struct.pack(">I", len(data))+tag+data+struct.pack(">I", zlib.crc32(tag+data))
    pixels = bytearray()
    palette = [(44,228,216), (255,142,69)]
    for y in range(128):
        pixels.append(0)
        for x in range(512):
            stripe = (x+y//2) % 64
            rgb = (246,239,206) if 4 <= stripe < 9 else (30,56,91) if stripe < 12 else palette[revision-1]
            pixels.extend(rgb)
    path.write_bytes(b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR", struct.pack(">IIBBBBB",512,128,8,2,0,0,0))+
                     chunk(b"IDAT",zlib.compress(pixels))+chunk(b"IEND",b""))


def generate(folder, revision):
    assert revision in (1,2)
    folder.mkdir(parents=True, exist_ok=True)
    project = {"game_id":"org.nexplay.media", "game_version":f"1.{revision-1}.0",
               "title":"NEXPLAY Media Probe", "assets":["model.obj","texture.png","sound.wav"]}
    (folder/"project.json").write_text(json.dumps(project))
    (folder/"scene.json").write_text('{"materials":[[1,1,1]]}')
    model(folder/"model.obj")
    texture(folder/"texture.png",revision)
    rng = random.Random(81)
    with wave.open(str(folder/"sound.wav"), "wb") as w:
        w.setparams((1,2,24000,0,"NONE","PCM"))
        w.writeframes(b"".join(struct.pack("<h",int(rng.uniform(-1250,1250)*math.exp(-i/470)))
                               for i in range(2400)))


if __name__ == "__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("folder",type=Path)
    parser.add_argument("--revision",type=int,choices=[1,2],default=1)
    args=parser.parse_args()
    generate(args.folder,args.revision)
