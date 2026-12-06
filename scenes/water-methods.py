# Generates water-methods.rscene: the water test bench of stage 10 (task 10.5b). Own work,
# CC0. Run: python3 water-methods.py (writes water-methods.rscene next to it).
#
# Left: a grid of water cells 5 x 1.4 units (cell 0.025) with a dam break, a U-tube and
# a basin under a spring. Right: still water (a pond at a set level).
import os

X0, Y0, CELL, W, H = -4.4, -0.78, 0.025, 200, 56

# Walls inside the grid, in cells: (i0, i1, j0, j1), end exclusive.
walls = [
    (112, 116, 0, 40),   # right wall of the dam tank
    (142, 144, 4, 56),   # U-tube partition, open at the bottom
    (168, 172, 0, 44),   # right wall of the U-tube = left wall of the basin
]
grid = [["." for _ in range(W)] for _ in range(H)]
for i0, i1, j0, j1 in walls:
    for j in range(j0, j1):
        for i in range(i0, i1):
            grid[j][i] = "#"
for j in range(0, 36):          # dam: water column 1 m wide, 0.9 high
    for i in range(0, 40):
        grid[j][i] = "~"
for j in range(0, 40):          # U-tube: left leg full
    for i in range(116, 142):
        grid[j][i] = "~"
grid[54][186] = "S"             # spring above the basin
picture = ["".join(grid[j]) for j in reversed(range(H))]


def f(v):
    return f"{v:.3f}"


def rect(i0, i1, j0, j1):
    w, h = (i1 - i0) * CELL, (j1 - j0) * CELL
    return (X0 + i0 * CELL + w / 2, Y0 + j0 * CELL + h / 2, w, h)


wall_rects = [rect(*w) for w in walls]
solids = ",\n".join(f"                (at: ({f(x)}, {f(y)}), size: ({f(w)}, {f(h)}))" for x, y, w, h in wall_rects)
shapes = ",\n".join(f'                Rect(at: ({f(x)}, {f(y)}), size: ({f(w)}, {f(h)}), color: "#3a3f4a")' for x, y, w, h in wall_rects)
rows = ",\n".join(f'                "{r}"' for r in picture)

text = f"""// Стенд воды (10.5б): способы воды рядом. Собран скриптом water-methods.py (CC0).
// Запуск: python3 water-methods.py. В песочнице: N (сцены из файлов), выбрать этот файл.
//
// Слева — клетки 2D (способ 2, клетка 0,025): прорыв плотины (столб воды падает и бежит
// волной), U-трубка (вода через проход внизу поднимается во втором колене до того же
// уровня), бассейн под родником (наполняется и переливается в трубку). Справа —
// спокойная вода (способ 1): пруд с уровнем.
//
// Что смотреть: строка «Вода» на панели (клеток, не спят, шаг мс). Когда вода
// успокоится, куски засыпают: «не спят» падает до нуля, кроме кусков у родника.
// Герой в пруду плывёт (10.8): стрелки — плыть и нырять, прыжок — выпрыгнуть; прыжок в
// пруд пускает по воде рябь и брызги (10.10), рябь бежит и по клеткам слева. В пруду
// (10.11) деревянный ящик и резиновый мяч плавают, камень лежит на дне; ящик можно
// утопить мышью — он всплывёт. F5 / F9 сохраняют и воду.
// Над бассейном под родником дует ветер влево (зона «ветер», 10.9): вода в бассейне
// стоит косо, у левой стенки выше. Зоны другой тяжести тоже тянут воду клеток.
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
            name: "клетки",
            color: "#3a78c8b8",
            method: Cells(
                at: ({f(X0)}, {f(Y0)}),
                cell: {CELL},
                picture: [
{rows},
                ],
            ),
        ),
        (
            name: "пруд",
            color: "#2f6fb0a0",
            method: Still(x: (1.0, 4.4), bottom: -0.78, level: -0.45),
        ),
    ],
    nodes: [
        (
            name: "ветер",
            at: (0.25, -0.1),
            zone: (size: (0.7, 1.4), wind: (-1.5, 0.0)),
        ),
        (
            name: "герой",
            at: (2.5, -0.64),
            depth: 0.5,
            shadow: true,
            player: (size: (0.14, 0.28), speed: 1.6, jump: 0.6, jump_time: 0.36, hp: 5),
            shapes: [
                Rect(at: (0.0, -0.02), size: (0.12, 0.2), corner: 0.04, color: "#3b5f8a"),
                Circle(at: (0.0, 0.09), r: 0.05, color: "#e8c9a0"),
            ],
        ),
        (
            name: "ящик",
            at: (1.6, 0.2),
            shadow: true,
            body: (size: (0.16, 0.16), material: Wood),
            shapes: [Rect(at: (0.0, 0.0), size: (0.16, 0.16), corner: 0.01, color: "#b07a3a")],
        ),
        (
            name: "мяч",
            at: (4.1, 0.3),
            shadow: true,
            body: (size: (0.12, 0.12), round: true, material: Rubber),
            shapes: [Circle(at: (0.0, 0.0), r: 0.06, color: "#d04848")],
        ),
        (
            name: "камень",
            at: (3.7, 0.1),
            shadow: true,
            body: (size: (0.14, 0.1), material: Stone),
            shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.1), corner: 0.02, color: "#7a7f88")],
        ),
        (
            name: "стены",
            solids: [
                (at: (0.0, -0.88), size: (9.2, 0.2)),
                (at: (-4.5, 0.6), size: (0.2, 3.2)),
                (at: (4.5, 0.6), size: (0.2, 3.2)),
{solids},
            ],
            shapes: [
                Rect(at: (0.0, -0.88), size: (9.2, 0.2), color: "#3a3f4a"),
                Rect(at: (-4.5, 0.6), size: (0.2, 3.2), color: "#3a3f4a"),
                Rect(at: (4.5, 0.6), size: (0.2, 3.2), color: "#3a3f4a"),
{shapes},
            ],
        ),
    ],
)
"""
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "water-methods.rscene"), "w", encoding="utf-8") as out:
    out.write(text)
