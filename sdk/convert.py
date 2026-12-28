"""Pack a local glTF 2.0 geometry buffer and PNGs into a self-contained GLB."""
import base64
import json
from pathlib import Path
import struct
import re


def glb(doc, data):
    meta = json.dumps(doc, separators=(",", ":")).encode()
    meta += b" " * (-len(meta) % 4)
    data = bytes(data) + bytes(-len(data) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(meta) + len(data), len(meta), b"JSON")
            + meta + struct.pack("<I4s", len(data), b"BIN\0") + data)


def convert(src, out):
    src, out = Path(src).resolve(), Path(out)

    def local(uri):
        if uri.startswith(("data:application/octet-stream;base64,", "data:image/png;base64,",
                           "data:application/gltf-buffer;base64,")):
            return base64.b64decode(uri.split(",", 1)[1], validate=True)
        if not re.fullmatch(r"[a-zA-Z0-9._/-]+", uri) or ".." in uri.split("/") or uri.startswith("/"):
            raise ValueError("Only local relative buffers and images supported")
        path = (src.parent / uri).resolve()
        if not path.is_relative_to(src.parent) or path.stat().st_size > 16 << 20:
            raise ValueError("External or oversized resource")
        return path.read_bytes()

    doc = json.loads(src.read_text(encoding="utf8"))
    buf, = doc["buffers"]
    data = bytearray(local(buf.pop("uri")))
    if len(data) != buf["byteLength"]:
        raise ValueError("Incorrect buffer size")
    for image in doc.get("images", []):
        if "uri" not in image:
            continue
        png = local(image.pop("uri"))
        if not png.startswith(b"\x89PNG\r\n\x1a\n"):
            raise ValueError("PNG required")
        data.extend(bytes(-len(data) % 4))
        image.update(mimeType="image/png", bufferView=len(doc["bufferViews"]))
        doc["bufferViews"].append(dict(buffer=0, byteOffset=len(data), byteLength=len(png)))
        data.extend(png)
        if len(data) > 16 << 20:
            raise ValueError("GLB too large")
    buf["byteLength"] = len(data)
    result = glb(doc, data)
    if len(result) > 16 << 20:
        raise ValueError("GLB too large")
    with out.open("xb") as f:
        f.write(result)
