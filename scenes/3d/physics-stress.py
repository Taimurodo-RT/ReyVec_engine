# Generates physics-stress.rspace: the 3D physics load scene of stage 10 (task 10.3), 300
# bodies that keep moving. Own work, CC0. Run: python3 physics-stress.py (writes
# physics-stress.rspace next to it).
#
# A walled pit 8 x 8 m. Two motor sweepers (crosses of paddles turning around Y) churn
# the pile, so the bodies never fall asleep: 150 crates and 150 balls start in a grid
# above the pit and rain down into it.
import os

objects = []


def f(v):
    return f"{v:.2f}"


def vec(v):
    return "(" + ", ".join(f(c) for c in v) + ")"


def obj(name, material, at, shape, extra=""):
    objects.append(f'        (name: "{name}", material: "{material}", at: {vec(at)}, shape: {shape}{extra}),')


def box(size, round_=0.0):
    r = f", round: {f(round_)}" if round_ else ""
    return f"Box(size: {vec(size)}{r})"


HALF, WALL_H = 4.0, 1.2
obj("пол", "пол", (0, 0, 0), "Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)")
for k, (at, size) in enumerate([
    ((HALF + 0.1, WALL_H / 2, 0), (0.2, WALL_H, 2 * HALF + 0.4)),
    ((-HALF - 0.1, WALL_H / 2, 0), (0.2, WALL_H, 2 * HALF + 0.4)),
    ((0, WALL_H / 2, HALF + 0.1), (2 * HALF, WALL_H, 0.2)),
    ((0, WALL_H / 2, -HALF - 0.1), (2 * HALF, WALL_H, 0.2)),
]):
    obj(f"стенка {k + 1}", "стенка", at, box(size))

# Sweepers: a cross of two paddles, 3.4 m across, on a post; opposite directions.
for k, (x, spin) in enumerate([(-2.0, 60.0), (2.0, -60.0)]):
    shape = ("Union(shapes: ["
             "Move(at: (0.0, 0.5, 0.0), shape: Cylinder(height: 1.0, radius: 0.1)), "
             f"Move(at: (0.0, 0.2, 0.0), shape: {box((3.4, 0.3, 0.1), 0.02)}), "
             f"Move(at: (0.0, 0.2, 0.0), shape: {box((0.1, 0.3, 3.4), 0.02)})"
             "])")
    obj(f"мешалка {k + 1}", "мешалка", (x, 0.0, 0.0), shape, f", motor: (spin: (0.0, {f(spin)}, 0.0))")

# 300 bodies: 6 x 5 columns, 10 layers; crates and balls alternate.
n = 0
for layer in range(10):
    for i in range(6):
        for j in range(5):
            x = -3.0 + i * 1.2 + (0.3 if layer % 2 else 0.0)
            z = -2.6 + j * 1.3
            y = 2.0 + layer * 0.6
            n += 1
            if (i + j + layer) % 2 == 0:
                obj(f"ящик {n}", "ящик", (x, y, z), box((0.3, 0.3, 0.3), 0.01), ", body: (density: 300.0)")
            else:
                obj(f"мяч {n}", "мяч", (x, y, z), "Sphere(radius: 0.15)", ", body: (density: 150.0, bounce: 0.3)")
assert n == 300

text = f"""// Нагрузка физики 3D (10.3): 300 тел, которые не засыпают. Собрана скриптом
// physics-stress.py (CC0). Запуск: python3 physics-stress.py.
// В песочнице: клавиша I (сцена «3D»), на панели выбрать файл physics-stress.rspace.
//
// Яма 8 × 8 м с бортами. Две мешалки (крест лопастей, мотор) крутятся навстречу и
// всё время ворошат кучу: тела не засыпают. 150 ящиков и 150 мячей падают сверху
// сеткой 6 × 5 × 10. Y — взрыв, U — встать человечком.
//
// Что смотреть: строка «Физика 3D» на панели (тел 300, не спят, шаг мс). Цель
// этапа 10: шаг физики до 3 мс на RTX 5080-ПК, кадр — как без тел + до 1 мс.
(
    format: "reyvec-space",
    version: 1,
    camera: Some((eye: (0.0, 7.5, 9.5), look_at: (0.0, 0.5, 0.0))),

    materials: [
        (name: "пол", color: (0.30, 0.30, 0.31), grid: true),
        (name: "стенка", color: "#6f7378"),
        (name: "мешалка", color: "#d2862f"),
        (name: "ящик", color: "#c8a26a"),
        (name: "мяч", color: "#3f7fd2"),
    ],

    lamps: [
        (at: (-3.0, 4.0, 3.0), color: (1.0, 0.95, 0.88), power: 9.0, range: 12.0),
        (at: (3.0, 4.0, -3.0), color: (1.0, 0.95, 0.88), power: 9.0, range: 12.0),
    ],

    objects: [
{chr(10).join(objects)}
    ],
)
"""
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "physics-stress.rspace"), "w", encoding="utf-8") as out:
    out.write(text)
