# Generates foliage.glb for task Mk.1 (alpha cutout, normal map, metal, glow):
# - "листья": a bush of three crossed cards, leaf picture with transparent holes
#   (alphaMode MASK, doubleSided);
# - "кладка": a low brick wall with a color picture and a normal map (relief);
# - "лампа": a small glowing cube on the wall (emissiveFactor);
# - "сталь": a metal block with a metallicRoughness picture: polished stripes between
#   rough brushed ones, and a painted (non-metal) band (task Mk.2);
# - "табло": a dark panel with an emissive picture: glowing amber dots (task Mk.2).
# Own work, CC0. Run: python3 foliage.py (writes foliage.glb next to this file).
import json, math, os, random, struct, zlib

SIZE = 128


def png(width, height, pixel):
    raw = b"".join(b"\0" + b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height))

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    head = struct.pack(">2I5B", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


# Leaves: ellipses with a vein, alpha 0 between them. A stem from the bottom middle.
rng = random.Random(7)
leaves = []
for _ in range(26):
    cx, cy = rng.uniform(14, 114), rng.uniform(10, 100)
    a = rng.uniform(0, math.pi)
    shade = rng.uniform(0.75, 1.15)
    leaves.append((cx, cy, a, rng.uniform(9, 14), rng.uniform(4, 6), shade))


def leaf_pixel(x, y):
    px, py = x + 0.5, y + 0.5
    best = None
    for cx, cy, a, rx, ry, shade in leaves:
        dx, dy = px - cx, py - cy
        u = dx * math.cos(a) + dy * math.sin(a)
        v = -dx * math.sin(a) + dy * math.cos(a)
        d = (u / rx) ** 2 + (v / ry) ** 2
        if d < 1.0 and (best is None or d < best[0]):
            best = (d, v, shade)
    stem = abs(px - 64) < 1.6 and py > 70
    if best is None and not stem:
        return (40, 70, 30, 0)
    if best is None:
        return (70, 52, 30, 255)
    d, v, shade = best
    g = (0.30 + 0.25 * (1 - d)) * shade
    c = [0.35 * g, g, 0.18 * g]
    if abs(v) < 0.6:  # vein
        c = [c[0] * 1.5, c[1] * 1.25, c[2] * 1.2]
    alpha = 255 if d < 0.9 else int(255 * (1 - d) / 0.1)
    return tuple(max(0, min(255, int(k * 255))) for k in c) + (alpha,)


# Bricks 32x16 with 3 px mortar; height 1 on brick, bevel 3 px, 0 in mortar.
def brick_height(x, y):
    row = y // 16
    shift = 16 if row % 2 else 0
    bx, by = (x + shift) % 32, y % 16
    m = 3
    if bx < m or by < m:
        return 0.0
    edge = min(bx - m, 31 - bx, by - m, 15 - by)
    return min(1.0, (edge + 1) / 3.0)


def brick_color(x, y):
    h = brick_height(x, y)
    row = y // 16
    shift = 16 if row % 2 else 0
    seed = ((x + shift) // 32) * 7 + row * 13
    k = ((seed * 37) % 23) / 23.0
    brick = (150 + 40 * k, 70 + 20 * k, 50 + 10 * k)
    mortar = (150, 146, 138)
    t = 0 if h == 0 else 1
    c = [mortar[i] * (1 - t) + brick[i] * t for i in range(3)]
    grain = ((x * 7 + y * 13) % 9) - 4
    return tuple(max(0, min(255, int(v + grain))) for v in c) + (255,)


def brick_normal(x, y):
    # Height gradient; image rows grow down, the map's green is "up the picture".
    hx = brick_height((x + 1) % SIZE, y) - brick_height((x - 1) % SIZE, y)
    hy = brick_height(x, (y + 1) % SIZE) - brick_height(x, (y - 1) % SIZE)
    s = 1.6
    n = (-hx * s, hy * s, 1.0)
    l = math.sqrt(sum(v * v for v in n))
    return tuple(int(round((v / l * 0.5 + 0.5) * 255)) for v in n) + (255,)


def steel_mr(x, y):
    # Green = roughness, blue = metalness (glTF). Stripes of 16 px: polished / brushed;
    # the bottom quarter is painted (not metal, rough).
    if y >= 96:
        return (0, 230, 0, 255)
    rough = 25 if (x // 16) % 2 == 0 else 170
    return (0, rough, 255, 255)


def panel_emit(x, y):
    # Amber dots on a 16 px grid, black between them.
    dx, dy = (x % 16) - 7.5, (y % 16) - 7.5
    if dx * dx + dy * dy < 16:
        return (255, 170, 40, 255)
    return (0, 0, 0, 255)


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
    # quads: (normal, 4 corners counter-clockwise from bottom-left, uv scale (su, sv)).
    p, n, uv, idx = [], [], [], []
    for normal, corners, (su, sv) in quads:
        base = len(p)
        p += corners
        n += [normal] * 4
        uv += [(0.0, sv), (su, sv), (su, 0.0), (0.0, 0.0)]
        idx += [base, base + 1, base + 2, base, base + 2, base + 3]
    lo = [min(v[i] for v in p) for i in range(3)]
    hi = [max(v[i] for v in p) for i in range(3)]
    a_pos = accessor(add(b"".join(struct.pack("<3f", *v) for v in p), 34962), 5126, len(p), "VEC3", min=lo, max=hi)
    a_nrm = accessor(add(b"".join(struct.pack("<3f", *v) for v in n), 34962), 5126, len(n), "VEC3")
    a_uv = accessor(add(b"".join(struct.pack("<2f", *v) for v in uv), 34962), 5126, len(uv), "VEC2")
    a_idx = accessor(add(struct.pack("<%dH" % len(idx), *idx), 34963), 5123, len(idx), "SCALAR")
    return {"attributes": {"POSITION": a_pos, "NORMAL": a_nrm, "TEXCOORD_0": a_uv}, "indices": a_idx, "material": material}


def box(c, h, uv=(1.0, 1.0)):
    x, y, z = c
    a, b, d = h
    v = lambda i, j, k: (x + i * a, y + j * b, z + k * d)
    return [
        ((1, 0, 0), [v(1, -1, 1), v(1, -1, -1), v(1, 1, -1), v(1, 1, 1)], uv),
        ((-1, 0, 0), [v(-1, -1, -1), v(-1, -1, 1), v(-1, 1, 1), v(-1, 1, -1)], uv),
        ((0, 1, 0), [v(-1, 1, 1), v(1, 1, 1), v(1, 1, -1), v(-1, 1, -1)], uv),
        ((0, -1, 0), [v(-1, -1, -1), v(1, -1, -1), v(1, -1, 1), v(-1, -1, 1)], uv),
        ((0, 0, 1), [v(-1, -1, 1), v(1, -1, 1), v(1, 1, 1), v(-1, 1, 1)], uv),
        ((0, 0, -1), [v(1, -1, -1), v(-1, -1, -1), v(-1, 1, -1), v(1, 1, -1)], uv),
    ]


# Bush: three cards 1.2 x 1.0 m crossed at 60 degrees, standing on the floor at x = -1.
cards = []
for k in range(3):
    a = math.radians(60 * k)
    dx, dz = math.cos(a) * 0.6, math.sin(a) * 0.6
    nx, nz = -math.sin(a), math.cos(a)
    cx = -1.0
    corners = [(cx - dx, 0.0, -dz), (cx + dx, 0.0, dz), (cx + dx, 1.0, dz), (cx - dx, 1.0, -dz)]
    cards.append(((nx, 0, nz), corners, (1.0, 1.0)))

# Wall 1.6 x 0.8 x 0.25 m at x = 0.6; bricks repeat twice along the long faces.
wall = box((0.6, 0.4, 0.0), (0.8, 0.4, 0.125), (2.0, 1.0))
lamp = box((0.6, 0.88, 0.0), (0.08, 0.08, 0.08))
steel = box((2.0, 0.25, 0.3), (0.25, 0.25, 0.25))
panel = [((0, 0, 1), [(1.7, 0.6, -0.6), (2.3, 0.6, -0.6), (2.3, 1.0, -0.6), (1.7, 1.0, -0.6)], (1.5, 1.0))]

images = [
    add(png(SIZE, SIZE, leaf_pixel)),
    add(png(SIZE, SIZE, brick_color)),
    add(png(SIZE, SIZE, brick_normal)),
    add(png(SIZE, SIZE, steel_mr)),
    add(png(SIZE, SIZE, panel_emit)),
]
doc = {
    "asset": {"version": "2.0", "generator": "ReyVec foliage.py", "copyright": "CC0"},
    "scene": 0,
    "scenes": [{"nodes": [0, 1, 2, 3, 4]}],
    "nodes": [
        {"name": "куст", "mesh": 0},
        {"name": "кладка", "mesh": 1},
        {"name": "лампа", "mesh": 2},
        {"name": "сталь", "mesh": 3},
        {"name": "табло", "mesh": 4},
    ],
    "meshes": [
        {"name": "куст", "primitives": [primitive(cards, 0)]},
        {"name": "кладка", "primitives": [primitive(wall, 1)]},
        {"name": "лампа", "primitives": [primitive(lamp, 2)]},
        {"name": "сталь", "primitives": [primitive(steel, 3)]},
        {"name": "табло", "primitives": [primitive(panel, 4)]},
    ],
    "materials": [
        {"name": "листья", "alphaMode": "MASK", "alphaCutoff": 0.5, "doubleSided": True,
         "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 0.8}},
        {"name": "кладка", "normalTexture": {"index": 2},
         "pbrMetallicRoughness": {"baseColorTexture": {"index": 1}, "metallicFactor": 0.0, "roughnessFactor": 0.9}},
        {"name": "лампа", "emissiveFactor": [1.0, 0.8, 0.45],
         "pbrMetallicRoughness": {"baseColorFactor": [1.0, 0.85, 0.55, 1.0], "metallicFactor": 0.0}},
        {"name": "сталь",
         "pbrMetallicRoughness": {"baseColorFactor": [0.75, 0.76, 0.78, 1.0], "metallicFactor": 1.0, "roughnessFactor": 1.0,
                                  "metallicRoughnessTexture": {"index": 3}}},
        {"name": "табло", "emissiveTexture": {"index": 4}, "emissiveFactor": [2.0, 2.0, 2.0],
         "pbrMetallicRoughness": {"baseColorFactor": [0.05, 0.05, 0.06, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.6}},
    ],
    "textures": [{"source": k, "sampler": 0} for k in range(5)],
    "samplers": [{"magFilter": 9729, "minFilter": 9987}],
    "images": [
        {"name": "листья", "bufferView": images[0], "mimeType": "image/png"},
        {"name": "кладка", "bufferView": images[1], "mimeType": "image/png"},
        {"name": "кладка-рельеф", "bufferView": images[2], "mimeType": "image/png"},
        {"name": "сталь-шероховатость", "bufferView": images[3], "mimeType": "image/png"},
        {"name": "табло-свечение", "bufferView": images[4], "mimeType": "image/png"},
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
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "foliage.glb"), "wb") as f:
    f.write(out)
