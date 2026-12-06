# Generates sluices.rscene: the water puzzle of stage 10 (task 10.12). Own work, CC0.
# Run: python3 sluices.py (writes sluices.rscene next to it).
#
# Left: a reservoir behind a sluice gate. Middle: an empty pit with a wooden raft.
# Right: a cistern under the floor with a pump. Goal: the flag on the high ledge.
# Open the sluice (pit fills a little), close it, run the pump (pit fills high), the
# level sensor opens the grate, the raft carries the hero up to the flag.
import os

X0, Y0, CELL, W, H = -4.0, -1.0, 0.05, 160, 60


def ci(x):
    return round((x - X0) / CELL)


def cj(y):
    return round((y - Y0) / CELL)


# Static walls in scene units: (x0, x1, y0, y1).
walls = [
    (-2.0, -1.9, -0.5, 1.2),   # reservoir right wall above the sluice
    (-2.3, -1.6, 1.1, 1.2),    # flag ledge on top of it
    (0.5, 0.6, -1.0, 1.0),     # pit right wall
    (0.6, 4.0, 0.2, 1.0),      # right block above the cistern (hero walks on top)
    (0.6, 4.0, -1.0, -0.9),    # cistern bottom
    (3.9, 4.0, -0.9, 0.2),     # cistern right wall
]
# Ladder out of the pit: one-way shelves (water flows through them).
ladder = [(0.35, y) for y in (-0.55, -0.15, 0.25, 0.65)]
grid = [["." for _ in range(W)] for _ in range(H)]
for x0, x1, y0, y1 in walls:
    for j in range(cj(y0), cj(y1)):
        for i in range(ci(x0), ci(x1)):
            grid[j][i] = "#"
for j in range(cj(-1.0), cj(0.6)):      # reservoir: 2 wide, full to y = 0.6
    for i in range(ci(-4.0), ci(-2.0)):
        grid[j][i] = "~"
for j in range(cj(-0.9), cj(0.2)):      # cistern inside the right block
    for i in range(ci(0.6), ci(3.9)):
        grid[j][i] = "~"
picture = ["".join(grid[j]) for j in reversed(range(H))]


def f(v):
    return f"{v:.3f}"


outer = [
    (0.0, -1.1, 8.4, 0.2),
    (0.0, 2.1, 8.4, 0.2),
    (-4.1, 0.5, 0.2, 3.4),
    (4.1, 0.5, 0.2, 3.4),
]
rects = outer + [((x0 + x1) / 2, (y0 + y1) / 2, x1 - x0, y1 - y0) for x0, x1, y0, y1 in walls]
solids = ",\n".join(f"                (at: ({f(x)}, {f(y)}), size: ({f(w)}, {f(h)}))" for x, y, w, h in rects)
shapes = ",\n".join(f'                Rect(at: ({f(x)}, {f(y)}), size: ({f(w)}, {f(h)}), color: "#3a3f4a")' for x, y, w, h in rects)
rows = ",\n".join(f'                "{r}"' for r in picture)
shelves = ",\n".join(f"                (at: ({f(x)}, {f(y)}), size: (0.3, 0.04), oneway: true)" for x, y in ladder)
shelf_shapes = ",\n".join(f'                Rect(at: ({f(x)}, {f(y)}), size: (0.3, 0.04), color: "#6a5a48")' for x, y in ladder)

text = f"""// Шлюзы (10.12): головоломка с водой. Собрана скриптом sluices.py (CC0).
// Запуск: python3 sluices.py. В песочнице: N (сцены из файлов), выбрать этот файл.
//
// Слева — водохранилище за шлюзом, посередине пустая яма с плотом, справа под полом
// цистерна с насосом. Цель — флажок на высоком уступе за решёткой. Из сухой ямы
// выбраться можно по полкам у правой стены.
//
// Как пройти: ударь (X) левый рычаг — шлюз откроется, вода из хранилища зальёт яму
// немного. Закрой шлюз (ещё удар). Ударь правый рычаг — насос перекачает цистерну в
// яму, вода поднимется высоко. Датчик уровня в яме зальёт водой (сигнал Flooded) —
// решётка у флажка откроется. Плот всплывёт; доплыви до него, с него — на уступ.
// Если сначала включить насос, а потом открыть шлюз, вода уйдёт в хранилище и
// поднимется только до половины: решётка не откроется (F9 — загрузить сохранение).
//
// Новое в файле сцены (10.12):
//   pump: (from: (x, y), to: (x, y), rate: м²/с, run: да/нет) — насос, переносит воду
//     из точки from в точку to (сдвиги от предмета). Провода Start и Stop.
//     Без from — источник (вода ниоткуда), без to — сток (вода уходит).
//   sensor: (size: (ш, в), full: доля) — датчик уровня: залит на долю full и больше —
//     сигнал Flooded, меньше — Drained.
//   Шлюз — обычная дверь (door) с твёрдым прямоугольником: подвижное твёрдое держит
//     воду клеток, въехав в воду, выдавливает её вверх.
(
    format: "reyvec-scene",
    version: 1,
    background: Lab,
    ambient: "#4a505c",
    lights: [
        Sun(from: (0.3, 1.0), color: "#fff0d8", power: 0.7, reach: 0.5, size: 0.04),
    ],
    water: [
        (
            name: "вода",
            color: "#3a78c8b8",
            method: Cells(
                at: ({f(X0)}, {f(Y0)}),
                cell: {CELL},
                picture: [
{rows},
                ],
            ),
        ),
    ],
    nodes: [
        (
            name: "герой",
            at: (3.2, 1.14),
            depth: 0.5,
            shadow: true,
            player: (size: (0.14, 0.28), speed: 1.6, jump: 0.6, jump_time: 0.36, hp: 5),
            shapes: [
                Rect(at: (0.0, -0.02), size: (0.12, 0.2), corner: 0.04, color: "#3b5f8a"),
                Circle(at: (0.0, 0.09), r: 0.05, color: "#e8c9a0"),
            ],
        ),
        (
            name: "шлюз",
            at: (-1.95, -0.75),
            depth: 0.2,
            door: (by: (0.0, 0.6), time: 1.2),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.1, 0.5), color: "#6a7080", solid: true),
                Rect(at: (0.0, 0.0), size: (0.03, 0.42), color: "#8a90a0"),
            ],
        ),
        (
            name: "рычаг шлюза",
            at: (1.2, 1.12),
            depth: 2.2,
            button: (size: (0.12, 0.24), mode: Switch),
            wires: [
                (on: Pressed, to: "шлюз", do: Open),
                (on: Released, to: "шлюз", do: Close),
            ],
            shapes: [
                Rect(at: (0.03, 0.02), size: (0.02, 0.2), angle: -25.0, corner: 0.01, color: "#9aa0ac"),
                Circle(at: (0.07, 0.1), r: 0.025, color: "#4a90d9"),
                Rect(at: (0.0, -0.1), size: (0.12, 0.04), corner: 0.01, color: "#4a505c"),
            ],
        ),
        (
            name: "рычаг насоса",
            at: (2.0, 1.12),
            depth: 2.2,
            button: (size: (0.12, 0.24), mode: Switch),
            wires: [
                (on: Pressed, to: "насос", do: Start),
                (on: Released, to: "насос", do: Stop),
            ],
            shapes: [
                Rect(at: (0.03, 0.02), size: (0.02, 0.2), angle: -25.0, corner: 0.01, color: "#9aa0ac"),
                Circle(at: (0.07, 0.1), r: 0.025, color: "#d9534f"),
                Rect(at: (0.0, -0.1), size: (0.12, 0.04), corner: 0.01, color: "#4a505c"),
            ],
        ),
        (
            name: "насос",
            at: (2.6, 1.08),
            depth: 0.3,
            pump: (from: (-0.3, -1.93), to: (-2.3, -0.13), rate: 0.2),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.2, 0.16), corner: 0.02, color: "#5a6a7a"),
                Line(points: [(-0.1, 0.0), (-0.3, 0.0), (-0.3, -1.93)], width: 0.03, color: "#4a5560"),
                Line(points: [(0.0, 0.08), (0.0, 0.3), (-2.3, 0.3), (-2.3, -0.08)], width: 0.03, color: "#4a5560"),
            ],
        ),
        (
            name: "датчик",
            at: (-0.7, 0.6),
            depth: 0.3,
            sensor: (size: (0.3, 0.1), full: 0.5),
            wires: [(on: Flooded, to: "решётка", do: Open)],
            shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.1), corner: 0.02, color: "#e0c04040")],
        ),
        (
            name: "плот",
            at: (-1.3, -0.95),
            shadow: true,
            body: (size: (0.5, 0.08), material: Wood),
            shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.08), corner: 0.01, color: "#b07a3a")],
        ),
        (
            name: "решётка",
            at: (-1.75, 1.6),
            depth: 0.2,
            door: (by: (0.0, 0.85), time: 1.0),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.06, 0.8), color: "#7a8090", solid: true),
            ],
        ),
        (
            name: "флажок",
            at: (-2.1, 1.35),
            depth: 0.3,
            checkpoint: (size: (0.2, 0.3)),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.02, 0.3), color: "#c8c8c8"),
                Polygon(points: [(0.01, 0.14), (0.14, 0.09), (0.01, 0.04)], color: "#40c060"),
            ],
        ),
        (
            name: "стены",
            solids: [
{solids},
{shelves},
            ],
            shapes: [
{shapes},
{shelf_shapes},
            ],
        ),
    ],
)
"""
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "sluices.rscene"), "w", encoding="utf-8") as out:
    out.write(text)
