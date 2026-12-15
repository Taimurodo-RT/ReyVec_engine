# Generates the IsoClay stage S.0 measurement set (docs/roadmap/isoclay.md): five test
# models, stress models with 16..4096 edits in two styles, and the test-stand scene
# modeller-bench.rspace. Own work, CC0. Run: python3 modeller-bench.py (writes the scene next
# to it and the models into models/bench/).
#
# Every model fits the box x, z in [-1, 1], y in [0, 2] (origin = middle of the bottom): the
# sandbox bench (apps/sandbox/src/isoclay_bench.rs) frames that box from four points.
# "Edit" = one primitive with its operation, as in the editor's edit stack. The stress
# models use no Mirror/Repeat, so edits = primitives on the GPU. The test models use a few
# Mirror/Repeat; the scene comment lists both numbers.
import math, os

here = os.path.dirname(os.path.abspath(__file__))
bench_dir = os.path.join(here, "models", "bench")


def f(v):
    s = f"{v:.3f}"
    return "0.0" if s in ("0.000", "-0.000") else s


def vec(v):
    return "(" + ", ".join(f(c) for c in v) + ")"


class Rng:
    """Small deterministic generator (LCG), so the files never change between runs."""

    def __init__(self, seed):
        self.s = seed & 0xFFFFFFFF

    def next(self):
        self.s = (self.s * 1664525 + 1013904223) & 0xFFFFFFFF
        return self.s / 4294967296.0

    def range(self, a, b):
        return a + (b - a) * self.next()

    def unit(self):
        while True:
            v = [self.range(-1, 1) for _ in range(3)]
            l = math.sqrt(sum(c * c for c in v))
            if 0.1 < l <= 1.0:
                return [c / l for c in v]


# --- shapes (strings of the .rshape format) -------------------------------------------


def sphere(r):
    return f"Sphere(radius: {f(r)})"


def box(size, round_=0.0):
    r = f", round: {f(round_)}" if round_ else ""
    return f"Box(size: {vec(size)}{r})"


def cyl(h, r, round_=0.0):
    rr = f", round: {f(round_)}" if round_ else ""
    return f"Cylinder(height: {f(h)}, radius: {f(r)}{rr})"


def capsule(h, r):
    return f"Capsule(height: {f(h)}, radius: {f(r)})"


def cone(h, bottom, top, round_=0.0):
    rr = f", round: {f(round_)}" if round_ else ""
    return f"Cone(height: {f(h)}, bottom: {f(bottom)}, top: {f(top)}{rr})"


def torus(r, t):
    return f"Torus(radius: {f(r)}, thickness: {f(t)})"


def move(at, shape, turn=None):
    t = f", turn: {vec(turn)}" if turn and any(abs(c) > 1e-4 for c in turn) else ""
    return f"Move(at: {vec(at)}{t}, shape: {shape})"


def union(parts, smooth=0.0):
    s = f"smooth: {f(smooth)}, " if smooth else ""
    return f"Union({s}shapes: [\n" + ",\n".join(parts) + "])"


def subtract(base, cuts, smooth=0.0):
    s = f"smooth: {f(smooth)}, " if smooth else ""
    return f"Subtract({s}base: {base}, cut: [\n" + ",\n".join(cuts) + "])"


def paint(material, shape):
    return f"Paint(material: {material}, shape: {shape})"


def mirror_x(shape):
    return f"Mirror(axis: X, shape: {shape})"


def repeat(count, step, shape):
    return f"Repeat(count: {count}, step: {vec(step)}, shape: {shape})"


def turn_to(d):
    """Turn (degrees X, then Y) that points the local Y axis along direction d."""
    l = math.sqrt(sum(c * c for c in d))
    x, y, z = (c / l for c in d)
    return [math.degrees(math.acos(max(-1.0, min(1.0, y)))), math.degrees(math.atan2(x, z)), 0.0]


def stick(a, b, r):
    """Capsule from point a to point b."""
    d = [b[i] - a[i] for i in range(3)]
    l = math.sqrt(sum(c * c for c in d))
    mid = [(a[i] + b[i]) / 2 for i in range(3)]
    return move(mid, capsule(max(l, 1e-3), r), turn_to(d))


# --- model files ----------------------------------------------------------------------

written = []  # (name, edits, primitives, level, style, about)


def write_model(name, shape, materials, about, level, style, edits, prims):
    os.makedirs(bench_dir, exist_ok=True)
    mats = "\n".join(f'        (name: "{n}", color: "{c}"),' for n, c in materials)
    text = (
        f"// {about}\n"
        f"// Тестовый набор IsoClay, этап С.0 (docs/roadmap/isoclay.md): {level}, {style}; "
        f"правок {edits}, примитивов {prims}.\n"
        "// Файл собран скриптом scenes/3d/modeller-bench.py — правь скрипт, а не файл.\n"
        "// Своя работа, CC0.\n"
        "(\n"
        '    format: "reyvec-shape",\n'
        "    version: 1,\n"
        "    materials: [\n"
        f"{mats}\n"
        "    ],\n"
        f"    shape: {shape},\n"
        ")\n"
    )
    with open(os.path.join(bench_dir, name + ".rshape"), "w", encoding="utf-8", newline="\n") as out:
        out.write(text)
    written.append((name, edits, prims, level, style, about))


class Count:
    """Counts edits (what the editor stack would show) and GPU primitives."""

    def __init__(self):
        self.edits = 0
        self.prims = 0

    def add(self, shape, copies=1):
        self.edits += 1
        self.prims += copies
        return shape


# --- 1. Barrel: simple, smooth ----------------------------------------------------------


def barrel():
    c = Count()
    h, r_mid, r_end = 0.9, 0.36, 0.30
    # Body: two cones meeting in the middle — the bulge, with a soft seam.
    body = union([
        c.add(move([0, h / 4, 0], cone(h / 2, r_end, r_mid, 0.01))),
        c.add(move([0, 3 * h / 4, 0], cone(h / 2, r_mid, r_end, 0.01))),
    ], 0.04)
    cuts = [
        # Hollow top under the rim, bung hole.
        c.add(move([0, h - 0.01, 0], cyl(0.06, r_end - 0.03))),
        c.add(move([0, h / 2, r_mid], cyl(0.08, 0.025), [90, 0, 0])),
    ]
    # Grooves between staves: 12 thin boxes around the body.
    for k in range(12):
        a = 2 * math.pi * k / 12
        cuts.append(c.add(move([r_mid * math.sin(a), h / 2, r_mid * math.cos(a)],
                               box([0.012, h * 0.96, 0.03]), [0, math.degrees(a), 0])))
    wood = subtract(body, cuts, 0.004)
    # Iron hoops: radius follows the bulge.
    hoops = []
    for y in (0.08, 0.30, 0.60, 0.82):
        t = abs(y - h / 2) / (h / 2)
        r = r_mid + (r_end - r_mid) * t
        hoops.append(c.add(move([0, y, 0], torus(r + 0.004, 0.012))))
    shape = union([paint(0, wood), paint(1, union(hoops))])
    write_model("бочка", shape, [("дерево", "#7a5230"), ("железо", "#3b3e44")],
                "Бочка: тело из двух конусов, клёпки — вырезы по кругу, обручи — торы.",
                "простая", "гладкий", c.edits, c.prims)


# --- 2. Plant: composite, smooth -------------------------------------------------------


def plant():
    c = Count()
    rng = Rng(7)
    # Pot: cone with a cone cut out, earth on top.
    pot = subtract(c.add(move([0, 0.16, 0], cone(0.32, 0.17, 0.24, 0.01))),
                   [c.add(move([0, 0.21, 0], cone(0.30, 0.15, 0.215)))], 0.01)
    earth = c.add(move([0, 0.29, 0], cyl(0.03, 0.21, 0.01)))
    wood, leaves = [], []

    def grow(a, d, length, r, depth):
        b = [a[i] + d[i] * length for i in range(3)]
        b[0] = max(-0.85, min(0.85, b[0]))
        b[2] = max(-0.85, min(0.85, b[2]))
        b[1] = min(1.75, b[1])
        wood.append(c.add(stick(a, b, r)))
        if depth == 0:
            # Leaf clump: a few blobs blended into one soft crown.
            clump = []
            for _ in range(7):
                o = rng.unit()
                p = [b[i] + o[i] * 0.09 for i in range(3)]
                p[1] = min(1.85, p[1])
                clump.append(c.add(move(p, sphere(rng.range(0.05, 0.085)))))
            leaves.append(union(clump, 0.05))
            return
        for _ in range(2 if depth > 2 else 3):
            o = rng.unit()
            nd = [d[i] * 0.55 + o[i] * 0.45 for i in range(3)]
            nd[1] = abs(nd[1]) + 0.25
            l = math.sqrt(sum(x * x for x in nd))
            nd = [x / l for x in nd]
            grow(b, nd, length * rng.range(0.62, 0.78), r * 0.68, depth - 1)

    grow([0, 0.28, 0], [0, 1, 0], 0.55, 0.045, 4)
    shape = union([
        paint(0, union([pot, earth], 0.0)),
        paint(1, union(wood, 0.035)),
        paint(2, union(leaves)),
    ])
    write_model("растение", shape,
                [("глина", "#a0522d"), ("кора", "#5b4030"), ("листва", "#4f8a3a")],
                "Деревце в горшке: ветви — капсулы с плавным швом, крона — сгустки шаров.",
                "составная", "гладкий", c.edits, c.prims)


# --- 3. Building: composite, faceted ---------------------------------------------------


def building():
    c = Count()
    w, d, hw = 1.5, 1.2, 1.0  # walls: width, depth, height
    walls = c.add(move([0, hw / 2, 0], box([w, hw, d])))
    cuts = [c.add(move([0, hw / 2 + 0.05, 0], box([w - 0.12, hw, d - 0.12])))]
    frames = []
    # Windows: two floors, front and back; sides by mirror.
    for y in (0.3, 0.72):
        for x in (-0.5, -0.17, 0.17, 0.5):
            for z in (d / 2, -d / 2):
                cuts.append(c.add(move([x, y, z], box([0.18, 0.24, 0.2]))))
                frames.append(c.add(move([x, y, z], box([0.2, 0.025, 0.06]))))
                frames.append(c.add(move([x, y - 0.13, z], box([0.24, 0.03, 0.09]))))
        for z in (-0.3, 0.0, 0.3):
            cuts.append(c.add(mirror_x(move([w / 2, y, z], box([0.2, 0.24, 0.16]))), 2))
    # Door.
    cuts.append(c.add(move([0, 0.18, d / 2], box([0.26, 0.38, 0.2]))))
    frames.append(c.add(move([0, 0.38, d / 2 + 0.02], box([0.32, 0.04, 0.06]))))
    house = subtract(walls, cuts)
    # Roof: two slabs and the gable fill; tiles are rows of thin boxes.
    pitch = 35.0
    slab = math.hypot(w / 2 + 0.12, 0)  # half span with the overhang
    rise = slab * math.tan(math.radians(pitch))
    roof = []
    for side in (1, -1):
        roof.append(c.add(move([0, hw + rise / 2, side * (d / 4 + 0.03)],
                               box([w + 0.24, 0.05, d / 2 / math.cos(math.radians(pitch)) + 0.15]),
                               [side * pitch, 0, 0])))
    gable = subtract(c.add(move([0, hw + rise / 2 - 0.02, 0], box([w - 0.12, rise, d - 0.12]))),
                     [c.add(move([0, hw + rise, side * d / 2], box([w, rise * 2, d * 0.62]),
                                 [side * pitch, 0, 0])) for side in (1, -1)])
    tiles = []
    rows = 7
    for side in (1, -1):
        for k in range(rows):
            t = (k + 0.5) / rows
            z = side * (0.04 + t * (d / 2 + 0.05))
            y = hw + rise * (1 - t) + 0.04
            tiles.append(c.add(repeat(9, [0.17, 0, 0],
                                      move([-0.68, y, z], box([0.16, 0.025, 0.11]), [side * pitch, 0, 0])), 9))
    chimney = subtract(c.add(move([0.4, hw + rise * 0.9, -0.2], box([0.16, 0.5, 0.16]))),
                       [c.add(move([0.4, hw + rise * 0.9 + 0.2, -0.2], box([0.1, 0.3, 0.1])))])
    base = c.add(move([0, 0.03, 0], box([w + 0.1, 0.06, d + 0.1])))
    shape = union([
        paint(0, union([house, base, chimney])),
        paint(1, union(frames)),
        paint(2, union([union(roof), gable, union(tiles)])),
    ])
    write_model("здание", shape,
                [("штукатурка", "#d9cdb4"), ("рамы", "#ffffff"), ("черепица", "#9c3b2a")],
                "Дом: окна и дверь вырезаны, рамы — тонкие коробки, черепица — ряды повторов.",
                "составная", "гранёный", c.edits, c.prims)


# --- 4. Mechanism: complex, faceted + smooth ---------------------------------------------


def mechanism():
    c = Count()
    plate = subtract(c.add(move([0, 0.06, 0], box([1.9, 0.12, 1.5]))),
                     [c.add(move([x, 0.1, z], cyl(0.1, 0.03)))
                      for x in (-0.85, 0.85) for z in (-0.65, 0.65)])
    bolts = [c.add(move([x, 0.13, z], cyl(0.04, 0.04)))
             for x in (-0.75, -0.25, 0.25, 0.75) for z in (-0.68, 0.68)]
    parts = [paint(0, union([plate, union(bolts)]))]
    # Gears: (x, z, radius, teeth, height above plate, thickness).
    gears = [
        (-0.5, -0.3, 0.38, 36, 0.35, 0.08),
        (0.13, -0.3, 0.24, 24, 0.35, 0.08),
        (0.13, -0.3, 0.14, 16, 0.5, 0.07),
        (0.5, 0.08, 0.36, 34, 0.5, 0.07),
        (-0.3, 0.42, 0.28, 28, 0.62, 0.06),
        (0.5, 0.08, 0.16, 18, 0.75, 0.06),
        (-0.62, 0.42, 0.12, 14, 0.62, 0.06),
        (0.0, 0.5, 0.2, 20, 0.9, 0.06),
    ]
    shafts = set()
    for x, z, r, n, y, t in gears:
        disc = c.add(move([x, y, z], cyl(t, r * 0.9)))
        teeth = []
        for k in range(n):
            a = 2 * math.pi * k / n
            teeth.append(c.add(move([x + r * math.sin(a), y, z + r * math.cos(a)],
                                    box([2 * math.pi * r / n * 0.5, t, r * 0.22]),
                                    [0, math.degrees(a), 0])))
        holes = [c.add(move([x + r * 0.55 * math.sin(a), y, z + r * 0.55 * math.cos(a)],
                            cyl(t * 2, r * 0.18)))
                 for a in (0.0, 2.094, 4.189)] if r > 0.2 else []
        gear = union([disc] + teeth)
        if holes:
            gear = subtract(gear, holes)
        hub = c.add(move([x, y, z], cyl(t * 1.6, 0.05, 0.01)))
        parts.append(paint(1, union([gear, hub])))
        shafts.add((x, z))
    # Shafts and bearings: smooth style — round, blended into the bearing blocks.
    for x, z in sorted(shafts):
        top = max(g[4] for g in gears if (g[0], g[1]) == (x, z)) + 0.15
        shaft = c.add(move([x, (0.12 + top) / 2, z], cyl(top - 0.12, 0.03, 0.01)))
        bearing = c.add(move([x, 0.18, z], box([0.16, 0.12, 0.16], 0.03)))
        ring = c.add(move([x, 0.25, z], torus(0.045, 0.015)))
        cap = c.add(move([x, top, z], sphere(0.035)))
        parts.append(paint(2, union([shaft, bearing, ring, cap], 0.03)))
    # Crank handle: smooth.
    crank = union([
        c.add(stick([0.0, 0.9, 0.5], [0.0, 1.1, 0.5], 0.025)),
        c.add(stick([0.0, 1.1, 0.5], [0.25, 1.1, 0.5], 0.025)),
        c.add(stick([0.25, 1.1, 0.5], [0.25, 1.28, 0.5], 0.035)),
    ], 0.03)
    parts.append(paint(2, crank))
    # Motor: finned body lying along X, end caps, a ring of bolts on the flange.
    mx, my, mz = 0.35, 0.3, 0.55
    body = c.add(move([mx, my, mz + 0.0], cyl(0.6, 0.16), [0, 0, 90]))
    fins = []
    for k in range(40):
        a = 2 * math.pi * k / 40
        fins.append(c.add(move([mx, my + 0.17 * math.cos(a), mz + 0.17 * math.sin(a)],
                               box([0.56, 0.05, 0.012]), [math.degrees(a), 0, 0])))
    caps = [c.add(move([mx + s * 0.31, my, mz], cyl(0.04, 0.14, 0.02), [0, 0, 90])) for s in (1, -1)]
    flange = c.add(move([mx + 0.36, my, mz], cyl(0.03, 0.2), [0, 0, 90]))
    ring = [c.add(move([mx + 0.38, my + 0.17 * math.cos(2 * math.pi * k / 12),
                        mz + 0.17 * math.sin(2 * math.pi * k / 12)], cyl(0.03, 0.015), [0, 0, 90]))
            for k in range(12)]
    feet = [c.add(move([mx + s * 0.2, (0.12 + my) / 2, mz], box([0.08, my - 0.12, 0.3]))) for s in (1, -1)]
    parts.append(paint(0, union([body] + fins + caps + [flange] + ring + feet)))
    shape = union(parts)
    write_model("механизм", shape,
                [("станина", "#4a5560"), ("латунь", "#c8a040"), ("сталь", "#9aa3ab")],
                "Редуктор: шестерни с зубьями по кругу, валы и подшипники с плавным швом.",
                "сложная", "гранёный + гладкий", c.edits, c.prims)


# --- 5. Rock with sculpting: simple, smooth ---------------------------------------------


def rock():
    c = Count()
    rng = Rng(11)
    core = [c.add(move([0, 0.42, 0], sphere(0.42))),
            c.add(move([0.28, 0.32, 0.1], sphere(0.3))),
            c.add(move([-0.25, 0.3, -0.12], sphere(0.32))),
            c.add(move([0.05, 0.62, -0.1], box([0.4, 0.3, 0.36], 0.12), [10, 25, 5])),
            c.add(move([-0.1, 0.24, 0.25], box([0.5, 0.3, 0.3], 0.12), [0, -30, 0]))]
    bumps, dents = [], []
    # Sculpt imitation until the Sculpt layer (S.7a): small bumps and dents on the surface.
    for k in range(40):
        o = rng.unit()
        o[1] = abs(o[1]) * 0.8 + 0.1
        p = [o[0] * 0.5, 0.38 + o[1] * 0.42, o[2] * 0.45]
        if k % 2:
            bumps.append(c.add(move(p, sphere(rng.range(0.04, 0.08)))))
        else:
            dents.append(c.add(move([p[i] * 1.06 for i in range(3)], sphere(rng.range(0.04, 0.09)))))
    # Flat bottom: the rock rests on the stand (the intersection also narrows the bounds).
    body = subtract(union(core + bumps, 0.08), dents, 0.04)
    ground = c.add(move([0, 1.0, 0], box([2.0, 2.0, 2.0])))
    shape = paint(0, f"Intersect(shapes: [{body}, {ground}])")
    write_model("камень", shape, [("камень", "#7d7a74")],
                "Камень: шары и коробки с плавным швом, лепка пока изображена бугорками и вмятинами.",
                "простая", "гладкий", c.edits, c.prims)


# --- Stress models ------------------------------------------------------------------------


def tangent(rng, nrm):
    """Random unit direction along the surface with normal nrm."""
    while True:
        o = rng.unit()
        d = sum(o[i] * nrm[i] for i in range(3))
        t = [o[i] - d * nrm[i] for i in range(3)]
        l = math.sqrt(sum(c * c for c in t))
        if l > 0.2:
            return [c / l for c in t]


def stress(n, faceted):
    """n edits: n/16 clusters of 16 edits on an egg-shaped shell. Clusters are joined
    without a seam, so the engine can split them into parts (like a model made of parts);
    inside a cluster: 12 adds and 4 cuts."""
    rng = Rng(n * 31 + (1 if faceted else 0))
    clusters = n // 16
    c = Count()
    # Clusters cover the shell with overlap, so the surface is closed (no holes to look
    # through); the whole model rests on the stand.
    if clusters == 1:
        shell, rc = 0.0, 0.5
    else:
        shell = 0.85 / (1 + 2.31 / math.sqrt(clusters))
        rc = 2.2 * shell / math.sqrt(clusters)
    radii = [shell, shell * 0.9, shell]
    center = [0.0, radii[1] + rc, 0.0]
    parts = []
    golden = math.pi * (3 - math.sqrt(5))
    for k in range(clusters):
        if clusters == 1:
            nrm, p = [0.0, 1.0, 0.0], center[:]
            p[1] = rc * 0.75
        else:
            yy = 1 - 2 * (k + 0.5) / clusters
            rr = math.sqrt(1 - yy * yy)
            th = golden * k
            nrm = [rr * math.cos(th), yy, rr * math.sin(th)]
            p = [center[i] + radii[i] * nrm[i] for i in range(3)]
        adds, cuts = [], []
        if faceted:
            adds.append(c.add(move(p, box([rc * 1.3, rc * 1.1, rc * 1.3]), [0, rng.range(0, 90), 0])))
            for _ in range(7):
                o = tangent(rng, nrm)
                q = [p[i] + o[i] * rc * rng.range(0.4, 0.6) for i in range(3)]
                s = [rc * rng.range(0.25, 0.5) for _ in range(3)]
                adds.append(c.add(move(q, box(s), [0, rng.range(0, 90), 0])))
            for _ in range(4):
                o = rng.unit()
                q = [p[i] + o[i] * rc * 0.45 for i in range(3)]
                adds.append(c.add(move(q, cyl(rc * 0.8, rc * 0.12), turn_to(o))))
            for _ in range(4):
                o = rng.unit()
                q = [p[i] + nrm[i] * rc * 0.45 + o[i] * rc * 0.3 for i in range(3)]
                cuts.append(c.add(move(q, box([rc * 0.12, rc * 0.5, rc * 0.5]), [0, rng.range(0, 90), 0])))
            part = subtract(union(adds), cuts)
        else:
            adds.append(c.add(move(p, sphere(rc * 0.7))))
            for _ in range(7):
                o = tangent(rng, nrm)
                q = [p[i] + o[i] * rc * rng.range(0.4, 0.6) for i in range(3)]
                adds.append(c.add(move(q, sphere(rc * rng.range(0.3, 0.42)))))
            for _ in range(4):
                o = rng.unit()
                q = [p[i] + o[i] * rc * 0.35 for i in range(3)]
                adds.append(c.add(move(q, capsule(rc * 0.6, rc * 0.14), turn_to(rng.unit()))))
            for _ in range(4):
                o = rng.unit()
                q = [p[i] + nrm[i] * rc * 0.5 + o[i] * rc * 0.25 for i in range(3)]
                cuts.append(c.add(move(q, sphere(rc * 0.18))))
            part = subtract(union(adds, rc * 0.25), cuts, rc * 0.1)
        parts.append(paint(k % 3, part))
    assert c.edits == n, (n, c.edits)
    style = "гранёный" if faceted else "гладкий"
    name = f"нагрузка-{n}-{'гранёная' if faceted else 'гладкая'}"
    shape = parts[0] if len(parts) == 1 else union(parts)
    mats = [("охра", "#c08a3e"), ("сизый", "#5d7891"), ("мох", "#6f8f4e")]
    write_model(name, shape, mats,
                f"Нагрузочная модель: {n} правок, {clusters} сгустков по 16 правок на оболочке-яйце.",
                "нагрузка", style, c.edits, c.prims)


barrel()
plant()
building()
mechanism()
rock()
STRESS = [16, 64, 256, 1024, 4096]
for n in STRESS:
    for faceted in (False, True):
        stress(n, faceted)

# --- Scene: one stand per model in a row along X -------------------------------------------

STEP = 10.0  # metres between stands; must match STATION_STEP in isoclay_bench.rs
STAND_H = 0.2

objects = ['        (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),']
lamps = []
listing = []
for k, (name, edits, prims, level, style, about) in enumerate(written):
    x = k * STEP
    objects.append(f'        (name: "подставка {k + 1}", material: "подставка", at: {vec([x, STAND_H / 2, 0])}, '
                   f'shape: Cylinder(height: {f(STAND_H)}, radius: 1.3, round: 0.02)),')
    objects.append(f'        (name: "{name}", material: "подставка", at: {vec([x, STAND_H, 0])}, shape: Use(model: "bench/{name}")),')
    lamps.append(f"        (at: {vec([x + 1.6, 2.6, 1.8])}, color: (1.0, 0.9, 0.78), power: 7.0, range: 6.0),")
    lamps.append(f"        (at: {vec([x - 2.0, 1.8, -1.2])}, color: (0.55, 0.7, 1.0), power: 3.5, range: 5.0),")
    listing.append(f"//  {k + 1:2}. {name:24} {level:9} {style:18} правок {edits:5}, примитивов {prims:5}")

header = f"""// Стенд замеров IsoClay, этап С.0 (docs/roadmap/isoclay.md). Запуск:
//     .\\run.bat --space-file scenes\\3d\\modeller-bench.rspace
// потом клавиша I. Замер всех моделей сам: tools\zamer-isoclay.bat (или в песочнице
// --isoclay-bench <файл.txt>): камера по очереди встаёт у каждой подставки с четырёх
// точек, переключает режимы и пишет времена в файл.
//
// Подставки стоят в ряд вдоль X через {STEP:.0f} м, у каждой своя пара ламп. Каждая модель
// помещается в коробку x и z от -1 до 1 м, y от 0 до 2 м над подставкой. Модели — в
// models/bench/, «Правка» — один примитив со своей операцией, как в стопке редактора;
// зеркало и повтор — одна правка, но несколько примитивов для видеокарты.
//
// Файл собран скриптом modeller-bench.py — правь скрипт, а не файл.
//
{chr(10).join(listing)}
"""

scene = (
    header
    + "(\n"
    + '    format: "reyvec-space",\n'
    + "    version: 1,\n"
    + "    camera: Some((eye: (2.4, 1.9, 2.6), look_at: (0.0, 1.0, 0.0))),\n\n"
    + "    materials: [\n"
    + '        (name: "пол", color: (0.18, 0.19, 0.21), grid: true),\n'
    + '        (name: "подставка", color: (0.32, 0.33, 0.35)),\n'
    + "    ],\n\n"
    + "    lamps: [\n" + "\n".join(lamps) + "\n    ],\n\n"
    + "    objects: [\n" + "\n".join(objects) + "\n    ],\n"
    + ")\n"
)
with open(os.path.join(here, "modeller-bench.rspace"), "w", encoding="utf-8", newline="\n") as out:
    out.write(scene)
for line in listing:
    print(line[3:])
