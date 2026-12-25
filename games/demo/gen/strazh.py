# Генератор модели «Страж» демо (Жн.25): человечек из коробок на скелете (бёдра, спина,
# голова, руки, ноги) с анимациями Idle, Walk, Wave, Jump, Climb и Strike — пример модели glTF со скелетом.
# Запуск из корня репозитория: python games/demo/gen/strazh.py games/demo/modeli/strazh.glb
import json, math, struct, sys

def quat_axis(axis, a):
    s = math.sin(a / 2)
    return [axis[0] * s, axis[1] * s, axis[2] * s, math.cos(a / 2)]

# Joints: name, parent, rest translation relative to parent.
JOINTS = [
    ("hips", None, (0.0, 0.95, 0.0)),
    ("spine", 0, (0.0, 0.15, 0.0)),
    ("head", 1, (0.0, 0.45, 0.0)),
    ("arm.L", 1, (0.25, 0.35, 0.0)),
    ("arm.R", 1, (-0.25, 0.35, 0.0)),
    ("leg.L", 0, (0.1, 0.0, 0.0)),
    ("leg.R", 0, (-0.1, 0.0, 0.0)),
]

def global_of(j):
    x, y, z = 0.0, 0.0, 0.0
    while j is not None:
        t = JOINTS[j][2]
        x, y, z = x + t[0], y + t[1], z + t[2]
        j = JOINTS[j][1]
    return (x, y, z)

# Boxes: center, size, joint, material.
BOXES = [
    ((0.0, 0.98, 0.0), (0.34, 0.14, 0.2), 0, 2),
    ((0.0, 1.25, 0.0), (0.4, 0.6, 0.22), 1, 0),
    ((0.0, 1.68, 0.0), (0.24, 0.24, 0.24), 2, 1),
    ((0.3, 1.18, 0.0), (0.1, 0.55, 0.1), 3, 0),
    ((-0.3, 1.18, 0.0), (0.1, 0.55, 0.1), 4, 0),
    ((0.1, 0.475, 0.0), (0.13, 0.95, 0.14), 5, 2),
    ((-0.1, 0.475, 0.0), (0.13, 0.95, 0.14), 6, 2),
]
MATERIALS = [("odezhda", [0.25, 0.42, 0.62, 1.0]), ("kozha", [0.92, 0.72, 0.55, 1.0]), ("shtany", [0.3, 0.24, 0.18, 1.0])]

FACES = [  # normal, two tangent axes
    ((1, 0, 0), (0, 1, 0), (0, 0, 1)), ((-1, 0, 0), (0, 0, 1), (0, 1, 0)),
    ((0, 1, 0), (0, 0, 1), (1, 0, 0)), ((0, -1, 0), (1, 0, 0), (0, 0, 1)),
    ((0, 0, 1), (1, 0, 0), (0, 1, 0)), ((0, 0, -1), (0, 1, 0), (1, 0, 0)),
]

bin_ = bytearray()
views, accessors = [], []

def add(data, fmt, count, kind, ctype, target=None, minmax=None):
    while len(bin_) % 4:
        bin_.append(0)
    off = len(bin_)
    bin_.extend(struct.pack("<" + fmt * count, *data))
    v = {"buffer": 0, "byteOffset": off, "byteLength": len(bin_) - off}
    if target:
        v["target"] = target
    views.append(v)
    a = {"bufferView": len(views) - 1, "componentType": ctype, "count": count // {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4, "MAT4": 16}[kind], "type": kind}
    if minmax:
        a["min"], a["max"] = minmax
    accessors.append(a)
    return len(accessors) - 1

primitives = []
for m in range(len(MATERIALS)):
    pos, nor, jnt, wgt, idx = [], [], [], [], []
    for c, s, j, mat in BOXES:
        if mat != m:
            continue
        for n, u, v in FACES:
            base = len(pos) // 3
            for su, sv in ((-1, -1), (1, -1), (1, 1), (-1, 1)):
                p = [c[k] + 0.5 * s[k] * (n[k] + su * u[k] + sv * v[k]) for k in range(3)]
                pos += p
                nor += list(n)
                jnt += [j, 0, 0, 0]
                wgt += [1.0, 0.0, 0.0, 0.0]
            idx += [base, base + 1, base + 2, base, base + 2, base + 3]
    count = len(pos) // 3
    xs = [pos[i::3] for i in range(3)]
    pa = add(pos, "f", len(pos), "VEC3", 5126, 34962, ([min(x) for x in xs], [max(x) for x in xs]))
    accessors[pa]["count"] = count
    na = add(nor, "f", len(nor), "VEC3", 5126, 34962); accessors[na]["count"] = count
    ja = add(jnt, "H", len(jnt), "VEC4", 5123, 34962); accessors[ja]["count"] = count
    wa = add(wgt, "f", len(wgt), "VEC4", 5126, 34962); accessors[wa]["count"] = count
    ia = add(idx, "H", len(idx), "SCALAR", 5123, 34963); accessors[ia]["count"] = len(idx)
    primitives.append({"attributes": {"POSITION": pa, "NORMAL": na, "JOINTS_0": ja, "WEIGHTS_0": wa}, "indices": ia, "material": m})

ibm = []
for j in range(len(JOINTS)):
    g = global_of(j)
    ibm += [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -g[0], -g[1], -g[2], 1]
ibm_a = add(ibm, "f", len(ibm), "MAT4", 5126); accessors[ibm_a]["count"] = len(JOINTS)

nodes = [{"name": "strazh", "mesh": 0, "skin": 0}]
for k, (name, parent, t) in enumerate(JOINTS):
    nodes.append({"name": name, "translation": list(t)})
for k, (name, parent, t) in enumerate(JOINTS):
    kids = [i + 1 for i, jj in enumerate(JOINTS) if jj[1] == k]
    if kids:
        nodes[k + 1]["children"] = kids

def clip(name, length, frames, curves):
    """curves: joint -> (path, fn(t)->value)"""
    samplers, channels = [], []
    times = [length * i / frames for i in range(frames + 1)]
    ta = add(times, "f", len(times), "SCALAR", 5126, None, ([0.0], [length])); accessors[ta]["count"] = len(times)
    for j, (path, fn) in curves.items():
        vals = []
        for t in times:
            vals += fn(t)
        kind = "VEC4" if path == "rotation" else "VEC3"
        va = add(vals, "f", len(vals), kind, 5126); accessors[va]["count"] = len(times)
        samplers.append({"input": ta, "output": va, "interpolation": "LINEAR"})
        channels.append({"sampler": len(samplers) - 1, "target": {"node": j + 1, "path": path}})
    return {"name": name, "samplers": samplers, "channels": channels}

X, Z, Math_Y = (1, 0, 0), (0, 0, 1), (0, 1, 0)
TAU = 2 * math.pi
anims = [
    clip("Idle", 2.0, 16, {
        1: ("rotation", lambda t: quat_axis(X, 0.04 * math.sin(TAU * t / 2))),
        3: ("rotation", lambda t: quat_axis(Z, 0.06 + 0.03 * math.sin(TAU * t / 2))),
        4: ("rotation", lambda t: quat_axis(Z, -0.06 - 0.03 * math.sin(TAU * t / 2))),
    }),
    clip("Walk", 1.0, 16, {
        0: ("translation", lambda t: [0.0, 0.95 + 0.03 * abs(math.sin(TAU * t)), 0.0]),
        5: ("rotation", lambda t: quat_axis(X, 0.5 * math.sin(TAU * t))),
        6: ("rotation", lambda t: quat_axis(X, -0.5 * math.sin(TAU * t))),
        3: ("rotation", lambda t: quat_axis(X, -0.4 * math.sin(TAU * t))),
        4: ("rotation", lambda t: quat_axis(X, 0.4 * math.sin(TAU * t))),
    }),
    clip("Wave", 1.2, 16, {
        4: ("rotation", lambda t: quat_axis(Z, -2.6 + 0.35 * math.sin(TAU * t / 1.2))),
        2: ("rotation", lambda t: quat_axis(Z, 0.12 * math.sin(TAU * t / 1.2))),
    }),
    # Прыжок: руки вверх, одна нога вперёд, другая назад.
    clip("Jump", 0.6, 8, {
        3: ("rotation", lambda t: quat_axis(X, -2.4 - 0.1 * math.sin(TAU * t / 0.6))),
        4: ("rotation", lambda t: quat_axis(X, -2.4 - 0.1 * math.sin(TAU * t / 0.6))),
        5: ("rotation", lambda t: quat_axis(X, -0.6)),
        6: ("rotation", lambda t: quat_axis(X, 0.3)),
    }),
    # Лезет: руки над головой по очереди, ноги поджимаются.
    clip("Climb", 1.0, 16, {
        3: ("rotation", lambda t: quat_axis(X, -2.8 + 0.4 * math.sin(TAU * t))),
        4: ("rotation", lambda t: quat_axis(X, -2.8 - 0.4 * math.sin(TAU * t))),
        5: ("rotation", lambda t: quat_axis(X, -0.5 - 0.4 * math.sin(TAU * t))),
        6: ("rotation", lambda t: quat_axis(X, -0.5 + 0.4 * math.sin(TAU * t))),
    }),
    # Удар: правая рука взлетает вперёд и опускается.
    clip("Strike", 0.4, 8, {
        4: ("rotation", lambda t: quat_axis(X, -2.0 * math.sin(math.pi * t / 0.4))),
        1: ("rotation", lambda t: quat_axis(Math_Y, 0.3 * math.sin(math.pi * t / 0.4))),
    }),
]

doc = {
    "asset": {"version": "2.0", "generator": "ReyVec games/demo/gen/strazh.py"},
    "scene": 0,
    "scenes": [{"nodes": [0, 1]}],
    "nodes": nodes,
    "meshes": [{"name": "strazh", "primitives": primitives}],
    "materials": [{"name": n, "pbrMetallicRoughness": {"baseColorFactor": c, "metallicFactor": 0.0, "roughnessFactor": 0.8}} for n, c in MATERIALS],
    "skins": [{"name": "skelet", "joints": list(range(1, len(JOINTS) + 1)), "inverseBindMatrices": ibm_a, "skeleton": 1}],
    "animations": anims,
    "accessors": accessors,
    "bufferViews": views,
    "buffers": [{"byteLength": 0}],
}
while len(bin_) % 4:
    bin_.append(0)
doc["buffers"][0]["byteLength"] = len(bin_)
js = json.dumps(doc, separators=(",", ":")).encode()
while len(js) % 4:
    js += b" "
out = struct.pack("<III", 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(bin_))
out += struct.pack("<II", len(js), 0x4E4F534A) + js
out += struct.pack("<II", len(bin_), 0x004E4942) + bytes(bin_)
open(sys.argv[1], "wb").write(out)
print(len(out), "bytes")
