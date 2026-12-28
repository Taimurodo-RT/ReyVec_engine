# Generates glass.glb: see-through parts for the glass pass (task Mk.3). Run:
#     python3 scenes/3d/models/glass.py
# - "стекло": a green glass pane (KHR_materials_transmission, ior 1.5) in front of the brick
#   wall of foliage.glb: the wall shows through tinted green, the sky glints at grazing angles;
# - "плёнка": a red half-transparent film (alphaMode BLEND, alpha 0.45, no texture) in front
#   of the steel cube;
# - "бокал": a closed clear glass box (transmission 0.95) on the floor.
import json
import os
import struct

blob = bytearray()
views, accessors = [], []


def add(data, target=None):
    while len(blob) % 4:
        blob.append(0)
    view = {"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)}
    if target:
        view["target"] = target
    views.append(view)
    blob.extend(data)
    return len(views) - 1


def accessor(view, ctype, count, kind, **extra):
    accessors.append({"bufferView": view, "componentType": ctype, "count": count, "type": kind, **extra})
    return len(accessors) - 1


def primitive(quads, material):
    # quads: (normal, 4 corners counter-clockwise from bottom-left).
    p, n, idx = [], [], []
    for normal, corners in quads:
        base = len(p)
        p += corners
        n += [normal] * 4
        idx += [base, base + 1, base + 2, base, base + 2, base + 3]
    lo = [min(v[i] for v in p) for i in range(3)]
    hi = [max(v[i] for v in p) for i in range(3)]
    a_pos = accessor(add(b"".join(struct.pack("<3f", *v) for v in p), 34962), 5126, len(p), "VEC3", min=lo, max=hi)
    a_nrm = accessor(add(b"".join(struct.pack("<3f", *v) for v in n), 34962), 5126, len(n), "VEC3")
    a_idx = accessor(add(struct.pack("<%dH" % len(idx), *idx), 34963), 5123, len(idx), "SCALAR")
    return {"attributes": {"POSITION": a_pos, "NORMAL": a_nrm}, "indices": a_idx, "material": material}


def box(c, h):
    x, y, z = c
    a, b, d = h
    v = lambda i, j, k: (x + i * a, y + j * b, z + k * d)
    return [
        ((1, 0, 0), [v(1, -1, 1), v(1, -1, -1), v(1, 1, -1), v(1, 1, 1)]),
        ((-1, 0, 0), [v(-1, -1, -1), v(-1, -1, 1), v(-1, 1, 1), v(-1, 1, -1)]),
        ((0, 1, 0), [v(-1, 1, 1), v(1, 1, 1), v(1, 1, -1), v(-1, 1, -1)]),
        ((0, -1, 0), [v(-1, -1, -1), v(1, -1, -1), v(1, -1, 1), v(-1, -1, 1)]),
        ((0, 0, 1), [v(-1, -1, 1), v(1, -1, 1), v(1, 1, 1), v(-1, 1, 1)]),
        ((0, 0, -1), [v(1, -1, -1), v(-1, -1, -1), v(-1, 1, -1), v(1, 1, -1)]),
    ]


pane = [((0, 0, 1), [(0.15, 0.05, 0.9), (1.05, 0.05, 0.9), (1.05, 0.8, 0.9), (0.15, 0.8, 0.9)])]
film = [((0, 0, 1), [(1.6, 0.05, 0.8), (2.4, 0.05, 0.8), (2.4, 0.65, 0.8), (1.6, 0.65, 0.8)])]
cup = box((-0.2, 0.2, 1.2), (0.15, 0.2, 0.15))

doc = {
    "asset": {"version": "2.0", "generator": "ReyVec glass.py", "copyright": "CC0"},
    "extensionsUsed": ["KHR_materials_transmission", "KHR_materials_ior"],
    "scene": 0,
    "scenes": [{"nodes": [0, 1, 2]}],
    "nodes": [
        {"name": "стекло", "mesh": 0},
        {"name": "плёнка", "mesh": 1},
        {"name": "бокал", "mesh": 2},
    ],
    "meshes": [
        {"name": "стекло", "primitives": [primitive(pane, 0)]},
        {"name": "плёнка", "primitives": [primitive(film, 1)]},
        {"name": "бокал", "primitives": [primitive(cup, 2)]},
    ],
    "materials": [
        {"name": "стекло", "doubleSided": True,
         "extensions": {"KHR_materials_transmission": {"transmissionFactor": 1.0}, "KHR_materials_ior": {"ior": 1.5}},
         "pbrMetallicRoughness": {"baseColorFactor": [0.45, 0.95, 0.55, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.05}},
        {"name": "плёнка", "alphaMode": "BLEND", "doubleSided": True,
         "pbrMetallicRoughness": {"baseColorFactor": [0.9, 0.15, 0.1, 0.45], "metallicFactor": 0.0, "roughnessFactor": 0.7}},
        {"name": "бокал",
         "extensions": {"KHR_materials_transmission": {"transmissionFactor": 0.95}},
         "pbrMetallicRoughness": {"baseColorFactor": [0.95, 0.97, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.0}},
    ],
    "accessors": accessors,
    "bufferViews": views,
    "buffers": [{"byteLength": len(blob)}],
}
js = json.dumps(doc, ensure_ascii=False).encode()
js += b" " * (-len(js) % 4)
while len(blob) % 4:
    blob.append(0)
out = struct.pack("<3I", 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(blob))
out += struct.pack("<2I", len(js), 0x4E4F534A) + js + struct.pack("<2I", len(blob), 0x004E4942) + bytes(blob)
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "glass.glb"), "wb") as f:
    f.write(out)
