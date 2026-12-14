# Генератор уровней демо (Дм.6б, Дм.8): пишет четыре файла games/demo/scenes/*.rscene.
# Запуск из корня репозитория: python games/demo/gen/levels.py games/demo/scenes
# Правки, сделанные в уровнях руками или в редакторе, генератор перезапишет: меняй их здесь.
import sys

FT = -0.78  # верх пола
ROOT = sys.argv[1]


def f(v):
    s = f"{v:.2f}"
    if s.endswith("0") and not s.endswith(".0"):
        s = s[:-1]
    return s


def p(x, y):
    return f"({f(x)}, {f(y)})"


ENEMY = {
    "patrul": dict(
        size=(0.22, 0.14), hp=2, h=0.14, file="vrag-patrul.luau", extra="",
        shapes=lambda c, d: [
            f'Rect(at: (0.0, 0.0), size: (0.22, 0.12), corner: 0.05, color: "{c}")',
            f'Rect(at: (-0.07, -0.06), size: (0.03, 0.03), color: "{d}")',
            f'Rect(at: (0.07, -0.06), size: (0.03, 0.03), color: "{d}")',
            'Circle(at: (0.09, 0.02), r: 0.015, color: "#ffd84a")',
        ],
    ),
    "pogonya": dict(
        size=(0.16, 0.24), hp=3, h=0.24, file="vrag-pogonya.luau", extra="",
        shapes=lambda c, d: [
            'Rect(at: (0.0, -0.01), size: (0.16, 0.22), corner: 0.04, color: "#7a3a3a")',
            'Rect(at: (0.03, 0.06), size: (0.06, 0.03), color: "#ffcf6a")',
        ],
    ),
    "strelok": dict(
        size=(0.18, 0.22), hp=2, h=0.22, file="vrag-strelok.luau", extra="",
        shapes=lambda c, d: [
            'Rect(at: (0.0, -0.02), size: (0.18, 0.18), corner: 0.03, color: "#5e5a66")',
            'Rect(at: (0.07, 0.05), size: (0.08, 0.05), color: "#3a3640")',
            'Circle(at: (0.0, 0.03), r: 0.025, color: "#ff8a3a")',
        ],
    ),
    "letun": dict(
        size=(0.2, 0.1), hp=1, h=None, file="vrag-letun.luau", extra=", fly: true",
        shapes=lambda c, d: [
            'Polygon(points: [(-0.12, 0.03), (-0.01, 0.02), (-0.01, -0.03)], color: "#3a3046")',
            'Polygon(points: [(0.12, 0.03), (0.01, -0.03), (0.01, 0.02)], color: "#3a3046")',
            'Circle(at: (0.0, 0.0), r: 0.035, color: "#4a3e5a")',
            'Circle(at: (0.015, 0.008), r: 0.008, color: "#ff5040")',
        ],
    ),
}

COMMENT = {
    "patrul": "Патрульный (Дм.3): ходит туда-сюда, у стены и обрыва разворачивается.",
    "pogonya": "Охотник (Дм.3): увидел героя — идёт к нему по платформам, потерял — домой.",
    "strelok": "Стрелок (Дм.3): стоит, поворачивается к герою и стреляет искрами.",
    "letun": "Летун (Дм.3): висит и качается, герой рядом — пикирует.",
}


class Level:
    def __init__(self, head, title, ambient, music, lights, ground, wall, xmax, colors):
        self.head = head
        self.title = title
        self.ambient = ambient
        self.music = music
        self.lights = lights
        self.ground = ground  # цвет земли
        self.wall = wall
        self.xmax = xmax
        self.colors = colors  # (patrul body, patrul dark)
        self.floor = []  # (x0, x1)
        self.plats = []  # (x, top, w)
        self.nodes = []  # (comment, text)
        self.coins = 0
        self.spikes = 0

    def plat(self, x, top, w):
        self.plats.append((x, top, w))

    def node(self, text, comment=None):
        self.nodes.append((comment, text))

    def coin(self, x, y, secret=False):
        self.coins += 1
        mark = 'props: {"secret": true}, ' if secret else ""
        self.node(
            f'(name: "монета {self.coins}", at: {p(x, y)}, depth: 2, coin: true, touch: (0.1, 0.1), {mark}'
            f'bob: (by: (0.0, 0.02), period: 2.0), shapes: [Circle(at: (0.0, 0.0), r: 0.035, '
            f'color: "#e0a830"), Circle(at: (0.0, 0.0), r: 0.022, color: "#ffd860")]),'
        )

    def coins_over(self, x0, x1, y, n):
        for i in range(n):
            x = x0 + (x1 - x0) * (i / (n - 1) if n > 1 else 0.5)
            self.coin(x, y)

    def enemy(self, kind, name, x, y=None, params=None, comment=True):
        e = ENEMY[kind]
        if y is None:
            y = FT + e["h"] * 0.5 + 0.01
        par = ""
        if params:
            par = ", params: {" + ", ".join(f'"{k}": {f(v)}' for k, v in params.items()) + "}"
        shapes = ",\n                ".join(e["shapes"](*self.colors))
        self.node(
            f"""(
            name: "{name}",
            at: {p(x, y)},
            depth: 2,
            shadow: true,
            dummy: (size: ({f(e['size'][0])}, {f(e['size'][1])}), hp: {e['hp']}, respawn: 60.0, contact: 1{e['extra']}),
            behaviours: [(file: "../scripts/{e['file']}"{par})],
            shapes: [
                {shapes},
            ],
        ),""",
            COMMENT[kind] if comment else None,
        )

    def heart(self, x, heal=1):
        """Сердце (Дм.8у): лечит раненого героя на `heal`; здоровому не даётся."""
        self.hearts = getattr(self, "hearts", 0) + 1
        self.node(
            f"""(name: "сердце {self.hearts}", at: {p(x, FT + 0.16)}, depth: 2, heal: {heal}, touch: (0.14, 0.14), bob: (by: (0.0, 0.025), period: 1.6), shapes: [Circle(at: (-0.025, 0.012), r: 0.032, color: "#e0473f"), Circle(at: (0.025, 0.012), r: 0.032, color: "#e0473f"), Polygon(points: [(-0.056, 0.0), (0.056, 0.0), (0.0, -0.06)], color: "#e0473f"), Circle(at: (-0.03, 0.022), r: 0.01, color: "#ffb0a8")], lights: [Point(at: (0.0, 0.0), color: "#ff5a4a", power: 0.25, reach: 0.4, size: 0.02)]),""",
            "Сердце (Дм.8у): лечит раненого героя, здоровому не даётся." if self.hearts == 1 else None,
        )

    def secret(self, x):
        """Тайник (Дм.8р): высокая полка над полом, на неё — только двойным прыжком
        сбоку; на полке три монеты. Монеты помечены `secret`, чтобы тест мерил их
        двойным прыжком."""
        top = FT + 0.85
        self.plat(x, top, 0.6)
        for dx in (-0.18, 0.0, 0.18):
            self.coin(x + dx, top + 0.18, secret=True)

    def flag(self, name, x, top=FT):
        at = p(x, top + 0.3)
        self.node(
            f"""(
            name: "{name}",
            at: {at},
            checkpoint: (size: (0.3, 0.6)),
            wires: [(on: Reached, to: "{name}: опущен", do: Hide), (on: Reached, to: "{name}: поднят", do: Show)],
            shapes: [Rect(at: (-0.06, 0.0), size: (0.02, 0.6), color: "#c0c8d0")],
        ),""",
            "Флажок (Пр.5): коснулся — игра сохранилась, «Продолжить» и гибель вернут сюда. Взятый флажок поднят (Дм.8г): провода прячут серое полотнище внизу и показывают красное наверху.",
        )
        self.node(
            f"""(name: "{name}: опущен", at: {at}, shapes: [Rect(at: (0.03, -0.18), size: (0.14, 0.1), corner: 0.01, color: "#7a7f88")]),"""
        )
        self.node(
            f"""(name: "{name}: поднят", at: {at}, props: {{"hidden": true}}, shapes: [Rect(at: (0.03, 0.22), size: (0.16, 0.12), corner: 0.01, color: "#e05a3a"), Circle(at: (0.03, 0.22), r: 0.025, color: "#ffd860")]),"""
        )

    def pits(self):
        """Ямы между кусками пола: дно на 0,3 ниже пола, на дне колючки."""
        out = []
        fl = sorted(self.floor)
        for (a0, a1), (b0, b1) in zip(fl, fl[1:]):
            out.append((a1, b0))
        return out

    def write(self, path, extra_top):
        L = []
        L += self.head
        L += ["(", '    format: "reyvec-scene",', "    version: 1,",
              "    // Название для экрана «Уровень пройден» (Дм.5).",
              f'    title: "{self.title}",', "    background: Plain,",
              f'    ambient: "{self.ambient}",', f'    music: "{self.music}",', "    lights: ["]
        L += [f"        {l}," for l in self.lights]
        L += ["    ],", "    nodes: ["]
        L += extra_top
        # Земля: пол кусками, ямы, стены, полки.
        solids = []
        shapes = []
        for x0, x1 in sorted(self.floor):
            r = f"at: {p((x0 + x1) / 2, FT - 0.3)}, size: {p(x1 - x0, 0.6)}"
            solids.append(r)
            shapes.append(r)
        for x0, x1 in self.pits():
            r = f"at: {p((x0 + x1) / 2, FT - 0.45)}, size: {p(x1 - x0, 0.3)}"
            solids.append(r)
            shapes.append(r)
        for x in (-5.0, self.xmax):
            r = f"at: {p(x, 0.6)}, size: (0.2, 4.0)"
            solids.append(r)
            shapes.append(r)
        for x, top, w in self.plats:
            over_floor = any(a <= x - w / 2 and x + w / 2 <= b for a, b in self.floor)
            if over_floor and top - FT < 0.5:
                # Низкая полка над полом — сплошной пенёк или ящик до пола: под ней
                # герою не пройти (щель ниже его роста), он запрыгивает наверх.
                r = f"at: {p(x, (top + FT) / 2)}, size: {p(w, top - FT)}"
            else:
                r = f"at: {p(x, top - 0.05)}, size: {p(w, 0.1)}"
            solids.append(r)
            shapes.append(r)
        L += ["        (", '            name: "земля",', "            solids: ["]
        L += [f"                ({s})," for s in solids]
        L += ["            ],", "            shapes: ["]
        L += [f'                Rect({s}, color: "{self.ground}"),' for s in shapes]
        L += ["            ],", "        ),"]
        # Колючки на дне ям.
        for i, (x0, x1) in enumerate(self.pits()):
            n = max(1, int(round((x1 - x0) / 0.1)))
            step = (x1 - x0) / n
            tris = []
            for k in range(n):
                a = -(x1 - x0) / 2 + k * step
                tris.append(
                    f'Polygon(points: [{p(a, -0.04)}, {p(a + step / 2, 0.05)}, {p(a + step, -0.04)}], color: "#b8b8c4")'
                )
            body = ",\n                ".join(tris)
            self.spikes += 1
            L += [
                "        // Колючки на дне ямы: ранят и отбрасывают, из ямы можно выпрыгнуть." if i == 0 else None,
                "        (",
                f'            name: "колючки {i + 1}",',
                f"            at: {p((x0 + x1) / 2, FT - 0.26)},",
                "            depth: -1,",
                '            props: { "damage": 1 },',
                "            shapes: [",
                f"                {body},",
                "            ],",
                "        ),",
            ]
        L = [l for l in L if l is not None]
        for comment, text in self.nodes:
            if comment:
                L.append(f"        // {comment}")
            for i, line in enumerate(text.split("\n")):
                L.append(("        " + line) if i == 0 else line)
        L += ["    ],", ")", ""]
        with open(path, "w", encoding="utf-8") as fh:
            fh.write("\n".join(L))


def backdrop(theme, xmax):
    """Дальние фоны с параллаксом (Дм.8ж): небо стоит на экране, дальний и ближний слои
    отстают от камеры. Только картинка: твёрдого и касаний у них нет."""
    import random
    rnd = random.Random(7 if theme == "les" else 11)
    out = ["        // Фоны с параллаксом (Дм.8ж): `parallax` — какую долю движения камеры повторяет слой."]

    def node(name, depth, par, shapes):
        body = ",\n                ".join(shapes)
        out.extend([
            "        (",
            f'            name: "{name}",',
            f"            depth: {f(depth)},",
            f"            parallax: {p(*par)},",
            "            shadow: false,",
            "            shapes: [",
            f"                {body},",
            "            ],",
            "        ),",
        ])

    def span(fx):
        # Камера ходит от −3 до xmax−2: слою с дальностью fx нужен кусок шире экрана.
        return -3.0 * fx - 3.5, (xmax - 2.0) * fx + 3.5

    if theme == "les":
        node("фон: небо", -6.0, (0.0, 0.0), [
            'Rect(at: (0.0, 0.4), size: (14.0, 6.0), color: "#1c2a3a")',
            'Rect(at: (0.0, -0.6), size: (14.0, 1.6), color: "#24384a")',
            'Circle(at: (1.6, 0.75), r: 0.22, color: "#e8e0c0")',
        ])
        for name, depth, fx, fy, color, h0, h1, step in (
            ("фон: дальний лес", -5.0, 0.25, 0.85, "#1a2c26", 0.7, 1.2, 0.35),
            ("фон: ближний лес", -4.0, 0.5, 0.92, "#20382c", 0.9, 1.5, 0.5),
        ):
            a, b = span(fx)
            shapes = [f'Rect(at: {p((a + b) / 2, FT - 0.2)}, size: {p(b - a, 0.8)}, color: "{color}")']
            x = a
            while x < b:
                h = rnd.uniform(h0, h1)
                w = rnd.uniform(0.25, 0.4)
                base = FT + 0.15
                shapes.append(
                    f'Polygon(points: [{p(x - w, base)}, {p(x, base + h)}, {p(x + w, base)}], color: "{color}")'
                )
                x += step * rnd.uniform(0.7, 1.3)
            node(name, depth, (fx, fy), shapes)
    else:
        node("фон: стена", -6.0, (0.0, 0.0), [
            'Rect(at: (0.0, 0.2), size: (14.0, 6.0), color: "#1a1820")',
            'Rect(at: (0.0, 1.2), size: (14.0, 0.4), color: "#221e28")',
        ])
        a, b = span(0.3)
        shapes = []
        x = a
        while x < b:
            shapes.append(f'Rect(at: {p(x, 0.4)}, size: (0.12, 3.0), color: "#262230")')
            shapes.append(f'Circle(at: {p(x + 0.5, rnd.uniform(-0.1, 0.6))}, r: {f(rnd.uniform(0.18, 0.3))}, color: "#2a2632")')
            x += rnd.uniform(1.1, 1.6)
        node("фон: трубы", -5.0, (0.3, 0.85), shapes)
        a, b = span(0.6)
        shapes = []
        x = a
        while x < b:
            shapes.append(f'Rect(at: {p(x, 0.95)}, size: (1.4, 0.1), color: "#2e2a34")')
            shapes.append(f'Rect(at: {p(x - 0.5, 0.45)}, size: (0.08, 1.0), color: "#2e2a34")')
            shapes.append(f'Circle(at: {p(x + 0.2, 0.55)}, r: 0.04, color: "#ff9a4a")')
            x += rnd.uniform(1.8, 2.4)
        node("фон: балки", -4.0, (0.6, 0.92), shapes)
    return out


HEAD = [
    "// Демо «Лес и мастерская»: games/demo/project.ron. Запуск: run.bat --project games\\demo",
    "// Двери ведут на соседние уровни; пути в exit — от папки проекта (games/demo).",
    "// Герой из прошлого уровня встаёт у двери, через которую вошёл; этот герой — для запуска уровня отдельно.",
    "// Уровень длинный (Дм.6б): камера идёт за героем. Монеты (`coin: true`) не возвращаются, и после гибели тоже; флажки сохраняют игру.",
]

HERO = """        (
            name: "герой",
            at: (-4.3, -0.64),
            depth: 3,
            shadow: true,
            player: (size: (0.14, 0.28), speed: 1.6, jump: 0.6, jump_time: 0.36, air_jumps: 1, hp: 5,
                sprite: "../geroy/geroy.rsprite"),
        ),"""


def door(name, x, to, point, colors, light, finish=False, comment=None):
    if to:
        ex = f'exit: (to: "{to}", point: "{point}", size: (0.3, 0.6){", finish: true" if finish else ""}),'
    else:
        ex = "exit: (finish: true, size: (0.3, 0.6)),"
    out = []
    if comment:
        out.append(f"        // {comment}")
    out.append(f"""        (
            name: "{name}",
            at: {p(x, FT + 0.3)},
            {ex}
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.34, 0.6), corner: 0.04, color: "{colors[0]}"),
                Rect(at: (0.0, -0.02), size: (0.26, 0.52), corner: 0.03, color: "{colors[1]}"),
            ],
            lights: [Point(at: (0.0, 0.1), color: "{light[0]}", power: {light[1]}, reach: {light[2]}, size: 0.03)],
        ),""")
    return out


def crumble(lv, name, x, top, w=0.5):
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, top - 0.04)},
            crumble: (after: 0.5, back: 3.0),
            solids: [(at: (0.0, 0.0), size: ({f(w)}, 0.08))],
            shapes: [Rect(at: (0.0, 0.0), size: ({f(w)}, 0.08), corner: 0.01, color: "#6a5232")],
        ),"""
    )


def sign(lv, name, x, text, comment=None):
    """Табличка с подсказкой (Дм.8с): пока герой рядом, внизу экрана текст `hint`;
    `{прыжок}`, `{удар}` и другие действия игра заменяет нынешними клавишами."""
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, FT + 0.22)},
            depth: -1,
            touch: (0.7, 0.6),
            hint: "{text}",
            shapes: [
                Rect(at: (0.0, -0.12), size: (0.04, 0.22), color: "#5a4028"),
                Rect(at: (0.0, 0.02), size: (0.3, 0.16), corner: 0.02, color: "#8a6a40"),
                Rect(at: (-0.02, 0.05), size: (0.2, 0.02), color: "#5a4028"),
                Rect(at: (0.02, -0.01), size: (0.18, 0.02), color: "#5a4028"),
            ],
        ),""",
        comment,
    )


def spring(lv, name, x, height, comment=None):
    """Батут (Дм.8ц): встал сверху — взлетаешь на `height`, кнопка не нужна."""
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, FT + 0.04)},
            depth: 1,
            spring: {f(height)},
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.36, 0.08), corner: 0.02, color: "#c0503a", solid: true),
                Rect(at: (0.0, 0.03), size: (0.3, 0.02), color: "#ffb070"),
                Rect(at: (-0.14, -0.035), size: (0.04, 0.03), color: "#5a4028"),
                Rect(at: (0.14, -0.035), size: (0.04, 0.03), color: "#5a4028"),
            ],
        ),""",
        comment,
    )


def press(lv, name, x, every, comment=None):
    """Пресс (Дм.8ч): тяжёлая колодка под потолком падает и поднимается по часам
    (дверь, ездящая вниз, со свойством `damage`). Ранит только колодка внизу."""
    lv.node(
        f"""(
            name: "часы: {name}",
            at: {p(x, 1.0)},
            timer: (every: {f(every)}),
            wires: [(on: Timer, to: "{name}", do: Toggle)],
        ),""",
        comment,
    )
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, FT + 0.72)},
            depth: 1,
            door: (by: (0.0, -0.56), time: 0.12),
            props: {{ "damage": 1 }},
            touch: (0.34, 0.12),
            sound: (file: "sounds/shipy.wav", power: 0.3),
            wires: [(on: Opened, to: "{name}", do: Play)],
            shapes: [
                Rect(at: (0.0, 0.6), size: (0.06, 1.1), color: "#4a4650"),
                Rect(at: (0.0, 0.0), size: (0.36, 0.14), corner: 0.02, color: "#6a6470"),
                Rect(at: (0.0, -0.06), size: (0.32, 0.03), color: "#2a2830"),
            ],
        ),"""
    )


def mover(lv, name, x, top, points, speed, wait, color, w=0.6, comment=None):
    pts = ", ".join(p(a, b) for a, b in points)
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, top - 0.03)},
            path: (points: [{pts}], speed: {f(speed)}, wait: {f(wait)}),
            shapes: [Rect(at: (0.0, 0.0), size: ({f(w)}, 0.06), corner: 0.01, color: "{color}", solid: true)],
        ),""",
        comment,
    )


def talker(lv, name, x, talk, coat, hat, comment):
    lv.node(
        f"""(
            name: "{name}",
            at: {p(x, FT + 0.16)},
            depth: 2,
            talk: "{talk}",
            touch: (0.3, 0.36),
            shapes: [
                Rect(at: (-0.03, -0.1), size: (0.04, 0.08), color: "#3a3a4a"),
                Rect(at: (0.03, -0.1), size: (0.04, 0.08), color: "#3a3a4a"),
                Rect(at: (0.0, 0.0), size: (0.15, 0.16), corner: 0.03, color: "{coat}"),
                Circle(at: (0.0, 0.13), r: 0.05, color: "#e0b088"),
                Rect(at: (0.0, 0.17), size: (0.12, 0.03), corner: 0.015, color: "{hat}"),
            ],
        ),""",
        comment,
    )
    lv.node(
        f"""(
            name: "у: {name}",
            at: {p(x - 0.3, FT + 0.28)},
            zone: (size: (0.4, 0.6)),
            wires: [(on: Entered, to: "{name}", do: Talk)],
        ),"""
    )


# ---------------------------------------------------------------- Лес 1: опушка
def les1():
    lv = Level(
        ["// Лес 1: опушка (Дм.6б). Обучение: бег, прыжок, двойной прыжок, удар, первые жуки и ямы."] + HEAD,
        "Опушка", "#4a5a44", "sounds/les.ogg",
        ['Sun(from: (0.4, 1.0), color: "#fff2d0", power: 0.9, reach: 0.5, size: 0.04)'],
        "#3d5a32", None, 38.0, ("#5a7a3a", "#2a3a1c"),
    )
    lv.floor = [(-5.0, 4.8), (5.4, 13.8), (16.6, 21.6), (22.2, 28.4), (29.0, 33.0), (34.0, 38.0)]
    # 1. Ступеньки: прыжок.
    lv.plat(-1.5, -0.45, 1.0)
    lv.plat(0.9, -0.40, 0.9)
    lv.plat(2.2, -0.10, 0.9)
    lv.plat(3.5, 0.20, 0.9)
    lv.coin(-1.5, -0.25)
    lv.coin(0.9, -0.20)
    lv.coin(2.2, 0.10)
    lv.coin(3.5, 0.40)
    # 2. Первая яма.
    lv.coin(5.1, -0.35)
    # 3. Жуки на полу и на полке.
    lv.enemy("patrul", "жук-патрульный", 7.4)
    lv.plat(9.6, -0.42, 1.4)
    lv.enemy("patrul", "жук на пеньке", 9.6, -0.42 + 0.08, comment=False)
    lv.coins_over(9.1, 10.1, -0.2, 3)
    # 4. Высокая полка — двойной прыжок (не обязательно: монета наверху).
    lv.plat(11.6, -0.05, 0.6)
    lv.coin(11.6, 0.15)
    lv.flag("флажок", 12.9)
    # 5. Широкая яма с кочками.
    lv.plat(14.4, -0.62, 0.5)
    lv.plat(15.3, -0.52, 0.5)
    lv.plat(16.1, -0.62, 0.4)
    lv.coin(14.4, -0.35)
    lv.coin(15.3, -0.25)
    lv.coin(16.1, -0.35)
    # 6. Охотники до выхода.
    lv.enemy("patrul", "жук у ямы", 18.8)
    lv.plat(20.0, -0.40, 1.0)
    lv.coin(20.0, -0.2)
    lv.coin(21.9, -0.45)
    lv.plat(24.0, -0.40, 0.8)
    lv.plat(24.9, -0.05, 0.6)
    lv.coin(24.9, 0.15)
    # 7. Поляна (Дм.8к): второй флажок, узкая яма, ветки вверх и жук.
    lv.flag("флажок 2", 27.4)
    lv.coin(28.7, -0.35)
    lv.plat(30.2, -0.45, 0.8)
    lv.plat(31.3, -0.15, 0.8)
    lv.plat(32.4, 0.15, 0.6)
    lv.coin(31.3, 0.05)
    lv.coin(32.4, 0.35)
    lv.enemy("patrul", "жук на поляне", 31.4, comment=False)
    # 8. Последняя яма с кочкой и выход.
    lv.plat(33.5, -0.60, 0.4)
    lv.coin(33.5, -0.35)
    lv.coin(35.0, -0.45)
    lv.coin(35.5, -0.45)
    lv.enemy("patrul", "жук у выхода", 36.0, comment=False)
    lv.secret(7.0)
    sign(lv, "табличка: идти", -4.4, "{влево} {вправо} — идти, {прыжок} — прыжок", "Таблички с подсказками (Дм.8с): текст внизу экрана, пока герой рядом.")
    sign(lv, "табличка: двойной прыжок", 4.3, "{прыжок} ещё раз в воздухе — двойной прыжок")
    sign(lv, "табличка: удар", 6.0, "{удар} — удар. Жука можно и перепрыгнуть")
    sign(lv, "табличка: флажок", 12.2, "Флажок сохраняет игру: после поражения начнёшь отсюда")
    sign(lv, "табличка: рывок", 17.4, "{рывок} — рывок вперёд, так легче через широкие ямы")
    lv.heart(26.6, 1)
    top = [HERO]
    top += door("выход в лес", 37.2, "scenes/les-2.rscene", "вход с опушки", ("#6a5232", "#15171c"),
                ("#ffe0a0", "1.0", "1.2"), finish=True)
    talker(lv, "лесник", -3.2, "lesnik.vstrecha", "#5a7a4a", "#4a3a2a",
           "Разговор (Дм.6): лесник заговаривает сам, когда герой подходит (зона и провод Talk),\n"
           "        // и снова — по E рядом. Диалог — story/dialogs/lesnik.vstrecha.rdlg.")
    # Лесник — первым после героя, как было.
    lv.nodes = lv.nodes[-2:] + lv.nodes[:-2]
    lv.write(f"{ROOT}/les-1.rscene", backdrop("les", lv.xmax) + top)
    return lv


# ---------------------------------------------------------------- Лес 2: чаща
def les2():
    lv = Level(
        ["// Лес 2: чаща и спуск под землю (Дм.6б). Гнилые доски, плот над ямой, охотники."] + HEAD,
        "Чаща", "#3a4838", "sounds/les.ogg",
        ['Sun(from: (-0.3, 1.0), color: "#e8f0d0", power: 0.6, reach: 0.5, size: 0.04)'],
        "#2f4a28", None, 40.0, ("#5a7a3a", "#2a3a1c"),
    )
    lv.floor = [(-5.0, -0.6), (3.0, 9.0), (9.6, 14.0), (17.4, 23.0), (23.6, 30.0), (33.2, 40.0)]
    # 1. Гнилые доски над широкой ямой.
    crumble(lv, "гнилая доска 1", 0.0, -0.62)
    crumble(lv, "гнилая доска 2", 1.0, -0.52)
    crumble(lv, "гнилая доска 3", 2.1, -0.62)
    lv.nodes.insert(0, (
        "Падающие доски (Дм.4): встал — через полсекунды дрожит и падает, через 3 с снова на месте.",
        lv.nodes.pop(0)[1]))
    lv.coin(0.0, -0.35)
    lv.coin(1.0, -0.25)
    lv.coin(2.1, -0.35)
    # 2. Ветки с жуком.
    lv.plat(5.0, -0.35, 0.8)
    lv.plat(6.4, -0.05, 1.0)
    lv.enemy("patrul", "жук на ветке", 6.4, -0.05 + 0.08)
    lv.coins_over(6.0, 6.8, 0.15, 3)
    lv.plat(7.8, -0.35, 0.8)
    lv.enemy("pogonya", "лесной охотник", 8.2, params={"see": 1.6})
    lv.coin(9.3, -0.4)
    lv.flag("флажок", 11.0)
    # 3. Плот над ямой.
    mover(lv, "плот", 14.6, -0.70, [(0.0, 0.0), (2.2, 0.0)], 0.6, 0.8, "#7a6048",
          comment="Плот (9.11): ездит над ямой туда-обратно, на концах ждёт.")
    lv.coins_over(14.8, 17.0, -0.35, 4)
    # 4. Лестница из веток и гнилая доска наверху.
    lv.plat(19.0, -0.42, 0.8)
    lv.plat(20.2, -0.10, 0.8)
    crumble(lv, "гнилая доска 4", 21.3, 0.15)
    lv.plat(22.4, 0.20, 0.6)
    lv.coin(21.3, 0.38)
    lv.coin(22.4, 0.40)
    lv.enemy("pogonya", "охотник у люка", 25.5, params={"see": 1.6}, comment=False)
    lv.coin(27.2, -0.45)
    # 5. Второй флажок и гнилые доски над ямой (Дм.8к).
    lv.flag("флажок 2", 29.2)
    crumble(lv, "гнилая доска 5", 30.6, -0.62)
    crumble(lv, "гнилая доска 6", 31.6, -0.50)
    crumble(lv, "гнилая доска 7", 32.6, -0.62)
    lv.coin(30.6, -0.35)
    lv.coin(31.6, -0.23)
    lv.coin(32.6, -0.35)
    # 6. Ветки перед люком.
    lv.plat(34.5, -0.42, 0.8)
    lv.plat(35.6, -0.10, 0.8)
    lv.coin(35.6, 0.10)
    lv.enemy("pogonya", "охотник у ветки", 36.6, params={"see": 1.6}, comment=False)
    lv.enemy("patrul", "жук у люка", 37.6, comment=False)
    lv.coin(38.4, -0.45)
    lv.secret(12.0)
    sign(lv, "табличка: доски", -1.6, "Гнилые доски падают, если на них стоять. Не задерживайся!", "Табличка с подсказкой (Дм.8с).")
    lv.heart(28.4, 1)
    spring(lv, "батут под дубом", 27.0, 1.6, "Батут (Дм.8ц): подбрасывает на высокую ветку с монетами.")
    lv.plat(27.95, FT + 1.4, 0.8)
    lv.coins_over(27.7, 28.2, FT + 1.58, 3)
    top = [HERO]
    top += door("вход с опушки", -4.5, "scenes/les-1.rscene", "выход в лес", ("#6a5232", "#15171c"),
                ("#ffe0a0", "1.0", "1.2"))
    top += door("люк в мастерскую", 39.5, "scenes/masterskaya-1.rscene", "лестница из леса",
                ("#5a5a60", "#15171c"), ("#ffb060", "1.0", "1.2"), finish=True)
    lv.write(f"{ROOT}/les-2.rscene", backdrop("les", lv.xmax) + top)
    return lv


# ---------------------------------------------------------------- Мастерская 1
def mas1():
    lv = Level(
        ["// Мастерская 1: механизмы (Дм.6б). Лифт, стрелки на полках, ключ наверху, решётка перед выходом."] + HEAD,
        "Мастерская", "#2a2c36", "sounds/masterskaya.ogg",
        ['Point(at: (-2.0, 0.6), color: "#ffb060", power: 1.4, reach: 3.0, size: 0.05)',
         'Point(at: (6.0, 0.6), color: "#ffb060", power: 1.2, reach: 3.0, size: 0.05)',
         'Point(at: (14.0, 0.8), color: "#ffb060", power: 1.3, reach: 3.0, size: 0.05)',
         'Point(at: (22.0, 0.6), color: "#ffb060", power: 1.2, reach: 3.0, size: 0.05)',
         'Point(at: (30.0, 0.6), color: "#ffb060", power: 1.2, reach: 3.0, size: 0.05)',
         'Point(at: (36.0, 0.6), color: "#ffb060", power: 1.2, reach: 3.0, size: 0.05)'],
        "#4a4650", None, 39.0, ("#6a5a48", "#2e2620"),
    )
    lv.floor = [(-5.0, 2.6), (3.2, 10.0), (12.6, 30.0), (32.6, 39.0)]
    # 1. Верстаки и первый стрелок.
    lv.plat(-1.0, -0.40, 1.2)
    lv.plat(1.5, -0.10, 1.0)
    lv.enemy("strelok", "стрелок на полке", 1.6, -0.10 + 0.12)
    lv.coins_over(-1.4, -0.6, -0.2, 2)
    lv.coin(2.9, -0.4)
    lv.enemy("pogonya", "охотник мастерской", 5.0, params={"see": 1.8})
    lv.plat(6.4, -0.40, 0.8)
    lv.coin(6.4, -0.2)
    lv.flag("флажок", 8.0)
    # 2. Конвейерная яма: лифт-тележка.
    mover(lv, "тележка", 10.4, -0.70, [(0.0, 0.0), (1.8, 0.0)], 0.55, 0.8, "#7a6a58",
          comment="Тележка (9.11): ездит над ямой туда-обратно, на концах ждёт.")
    lv.coins_over(10.5, 12.2, -0.4, 3)
    # 3. Башня с ключом: лифт вверх.
    mover(lv, "лифт", 14.0, FT, [(0.0, 0.0), (0.0, 1.1)], 0.5, 1.2, "#7a6048",
          comment="Лифт (9.11): ездит вверх и вниз сам. Наверху полка с ключом.")
    lv.plat(15.1, 0.32, 1.2)
    lv.plat(13.0, -0.40, 0.6)
    lv.coin(14.0, 0.0)
    lv.coin(15.4, 0.52)
    lv.node(
        """(
            name: "ключ",
            at: (15.4, 0.40),
            depth: 2,
            key: true,
            shapes: [
                Circle(at: (-0.03, 0.0), r: 0.03, color: "#ffd84a"),
                Rect(at: (0.03, 0.0), size: (0.08, 0.016), color: "#ffd84a"),
                Rect(at: (0.06, -0.015), size: (0.015, 0.025), color: "#ffd84a"),
            ],
            lights: [Point(at: (0.0, 0.0), color: "#ffe08a", power: 0.5, reach: 0.5, size: 0.02)],
        ),""",
        "Ключ (Дм.4) на высокой полке: без него решётку перед выходом не открыть.",
    )
    lv.enemy("strelok", "стрелок у башни", 17.6, params={"see": 2.0}, comment=False)
    # 4. Полки к решётке.
    lv.plat(19.4, -0.40, 0.8)
    lv.plat(20.7, -0.10, 0.8)
    lv.coin(20.7, 0.1)
    lv.enemy("patrul", "жук у решётки", 23.0)
    lv.flag("флажок 2", 24.4)
    lv.coin(25.6, -0.45)
    lv.node(
        """(
            name: "решётка",
            at: (26.6, 0.22),
            depth: 1,
            door: (by: (0.0, 1.9), time: 0.8, needs_key: true),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.12, 2.0), color: "#3a3640", solid: true),
                Rect(at: (0.0, 0.0), size: (0.03, 2.0), color: "#6a6470"),
            ],
        ),""",
        "Запертая решётка (Дм.4): открывается, когда герой с ключом её коснётся.",
    )
    # 5. За решёткой (Дм.8к): флажок, вторая тележка над ямой, стрелок на полке.
    lv.flag("флажок 3", 28.6)
    mover(lv, "тележка 2", 30.4, -0.70, [(0.0, 0.0), (1.8, 0.0)], 0.6, 0.6, "#7a6a58")
    lv.coins_over(30.6, 32.0, -0.40, 3)
    lv.plat(34.0, -0.40, 0.8)
    lv.plat(35.2, -0.10, 0.8)
    lv.enemy("strelok", "стрелок за решёткой", 35.3, -0.10 + 0.12, params={"see": 2.0}, comment=False)
    lv.coin(34.0, -0.2)
    lv.coin(36.6, -0.45)
    lv.secret(23.0)
    sign(lv, "табличка: ключ", 21.8, "Решётку впереди открывает ключ с башни у лифта", "Табличка с подсказкой (Дм.8с).")
    lv.heart(27.8, 1)
    press(lv, "пресс 1", 36.2, 0.9, "Прессы перед дверью в кузню (Дм.8ч): падают по своим часам, проходить между ударами.")
    press(lv, "пресс 2", 37.0, 1.3)
    top = [HERO]
    top += door("лестница из леса", -4.5, "scenes/les-2.rscene", "люк в мастерскую", ("#5a5a60", "#15171c"),
                ("#ffb060", "1.0", "1.2"))
    top += door("дверь в кузню", 38.0, "scenes/masterskaya-2.rscene", "вход в кузню", ("#8a6a40", "#15171c"),
                ("#ffb060", "1.0", "1.2"), finish=True)
    lv.write(f"{ROOT}/masterskaya-1.rscene", backdrop("mas", lv.xmax) + top)
    return lv


# ---------------------------------------------------------------- Мастерская 2: кузня
def mas2():
    lv = Level(
        ["// Мастерская 2: кузня (Дм.6б). Шипы по часам, летуны, стрелки; хозяин горна за последним флажком; у выхода на волю — старый мастер."] + HEAD,
        "Кузня", "#24202a", "sounds/masterskaya.ogg",
        ['Point(at: (0.0, 0.8), color: "#ff9040", power: 1.6, reach: 3.5, size: 0.06)',
         'Point(at: (9.0, 0.8), color: "#ff9040", power: 1.5, reach: 3.5, size: 0.06)',
         'Point(at: (18.0, 0.8), color: "#ff9040", power: 1.5, reach: 3.5, size: 0.06)',
         'Point(at: (25.0, 0.8), color: "#ff9040", power: 1.4, reach: 3.5, size: 0.06)',
         'Point(at: (35.0, 0.6), color: "#ff6a2a", power: 1.8, reach: 3.0, size: 0.06)'],
        "#3e3a44", None, 39.0, ("#6a5a48", "#2e2620"),
    )
    lv.floor = [(-5.0, 7.0), (7.6, 15.0), (17.6, 22.4), (25.2, 39.0)]
    lv.flag("флажок", -3.6)
    # 1. Шипы по часам на полу.
    lv.node(
        """(
            name: "часы шипов",
            at: (-1.8, 0.6),
            timer: (every: 1.5),
            wires: [(on: Timer, to: "шипы", do: Toggle)],
        ),""",
        "Шипы по таймеру (Дм.4): часы каждые 1,5 с выдвигают и прячут шипы (дверь в пол).",
    )
    spikes = lambda name, x: lv.node(
        f"""(
            name: "{name}",
            at: {p(x, FT + 0.06)},
            depth: -1,
            door: (by: (0.0, -0.16), time: 0.15),
            props: {{ "damage": 1 }},
            sound: (file: "sounds/shipy.wav", power: 0.35),
            wires: [(on: Closed, to: "{name}", do: Play)],
            shapes: [
                Polygon(points: [(-0.25, -0.06), (-0.15, 0.06), (-0.05, -0.06)], color: "#b8b8c4"),
                Polygon(points: [(-0.05, -0.06), (0.05, 0.06), (0.15, -0.06)], color: "#b8b8c4"),
                Polygon(points: [(0.15, -0.06), (0.25, 0.06), (0.35, -0.06)], color: "#b8b8c4"),
            ],
        ),"""
    )
    spikes("шипы", -1.8)
    lv.coin(-1.75, -0.3)
    lv.plat(-3.0, -0.35, 0.8)
    lv.enemy("strelok", "стрелок на левой полке", -3.0, -0.35 + 0.16)
    lv.enemy("patrul", "жук мастерской", 1.0)
    # 2. Наковальни и летун.
    lv.plat(3.0, -0.40, 0.9)
    lv.plat(4.4, -0.10, 0.9)
    lv.enemy("letun", "летун", 4.4, 0.45)
    lv.coins_over(4.1, 4.7, 0.1, 2)
    lv.coin(7.3, -0.45)
    lv.flag("флажок 2", 9.0)
    # 3. Двое шипов в ряд по своим часам.
    lv.node(
        """(
            name: "часы шипов 2",
            at: (11.4, 0.6),
            timer: (every: 1.2),
            wires: [(on: Timer, to: "шипы 2", do: Toggle), (on: Timer, to: "шипы 3", do: Toggle)],
        ),"""
    )
    spikes("шипы 2", 10.8)
    spikes("шипы 3", 12.2)
    lv.coin(10.85, -0.3)
    lv.coin(12.25, -0.3)
    # 4. Яма с плавильней: полки над колючками.
    lv.plat(15.5, -0.55, 0.5)
    lv.plat(16.3, -0.42, 0.5)
    lv.plat(17.05, -0.55, 0.5)
    lv.coin(15.5, -0.3)
    lv.coin(16.3, -0.17)
    lv.coin(17.05, -0.3)
    lv.enemy("letun", "летун над ямой", 16.2, 0.4, comment=False)
    lv.flag("флажок 3", 19.0)
    # 5. Плавильная яма (Дм.8о): тележка над широкой ямой, гнилая доска к полке,
    # охотник на том берегу.
    lv.plat(21.4, -0.40, 0.7)
    lv.coin(21.4, -0.2)
    mover(lv, "тележка над плавильней", 22.8, -0.70, [(0.0, 0.0), (1.8, 0.0)], 0.6, 0.6, "#7a6a58",
          comment="Тележка (9.11): возит героя над плавильной ямой.")
    lv.coins_over(22.9, 24.5, -0.40, 3)
    crumble(lv, "гнилая доска кузни", 24.0, -0.15, 0.6)
    lv.coin(24.0, 0.1)
    lv.enemy("pogonya", "охотник у плавильни", 26.6, params={"see": 1.8})
    # 6. Последний зал: стрелок наверху.
    lv.plat(29.0, -0.40, 0.8)
    lv.plat(30.3, -0.10, 0.8)
    lv.plat(31.6, 0.20, 1.0)
    lv.enemy("strelok", "стрелок под потолком", 31.8, 0.20 + 0.12, params={"see": 2.0}, comment=False)
    lv.coins_over(30.0, 30.6, 0.1, 2)
    lv.coin(31.4, 0.4)
    lv.flag("флажок 4", 32.8)
    # 7. Зал Хозяина горна (Дм.8е, арена Дм.8о): две низкие наковальни — от залпа можно
    # уйти наверх или поднырнуть; решётка к мастеру откроется, когда он разбит.
    lv.plat(34.2, -0.46, 0.5)
    lv.plat(36.2, -0.46, 0.5)
    lv.node(
        f"""(
            name: "Хозяин горна",
            at: {p(35.2, FT + 0.23)},
            depth: 2,
            shadow: true,
            dummy: (size: (0.36, 0.44), hp: 8, respawn: 0.0, contact: 1, fall: Ragdoll, boss: true),
            behaviours: [(file: "../scripts/vrag-hozyain.luau", params: {{"see": 2.0}})],
            wires: [(on: Broken, to: "решётка к мастеру", do: Open), (on: Broken, to: "решётка к мастеру", do: Play)],
            shapes: [
                Rect(at: (0.0, -0.02), size: (0.36, 0.4), corner: 0.06, color: "#4a3a34"),
                Rect(at: (0.0, 0.06), size: (0.26, 0.12), corner: 0.03, color: "#2a2020"),
                Circle(at: (-0.06, 0.07), r: 0.03, color: "#ff7a2a"),
                Circle(at: (0.06, 0.07), r: 0.03, color: "#ff7a2a"),
                Rect(at: (0.0, -0.12), size: (0.2, 0.05), corner: 0.02, color: "#ffb060"),
            ],
            lights: [Point(at: (0.0, 0.07), color: "#ff8a3a", power: 0.6, reach: 0.8, size: 0.03)],
        ),""",
        "Хозяин горна (Дм.8е): спит, пока герой не войдёт в зал; бег, прыжок, залп искр веером; на половине здоровья злее. Разбит — провод Broken открывает решётку.",
    )
    lv.node(
        f"""(
            name: "решётка к мастеру",
            at: {p(36.9, FT + 1.0)},
            depth: 1,
            door: (by: (0.0, 1.9), time: 0.8),
            sound: (file: "sounds/reshetka.wav", power: 0.9),
            shapes: [
                Rect(at: (0.0, 0.0), size: (0.12, 2.0), color: "#3a3640", solid: true),
                Rect(at: (0.0, 0.0), size: (0.03, 2.0), color: "#6a6470"),
            ],
        ),""",
        "Решётка к мастеру: открывает её только провод от хозяина горна.",
    )
    talker(lv, "старый мастер", 38.0, "master.proshchanie", "#7a4a2a", "#e8e8e8",
           "Разговор (Дм.6): старый мастер заговаривает сам, когда герой подходит (зона и провод Talk),\n"
           "        // и снова — по E рядом. Диалог — story/dialogs/master.proshchanie.rdlg.")
    lv.secret(27.4)
    sign(lv, "табличка: шипы", -2.5, "Шипы выходят по часам: проходи, когда спрятались", "Табличка с подсказкой (Дм.8с).")
    lv.heart(32.2, 2)
    top = [HERO]
    top += door("вход в кузню", -4.5, "scenes/masterskaya-1.rscene", "дверь в кузню", ("#8a6a40", "#15171c"),
                ("#ffb060", "1.0", "1.2"))
    top += door("выход на волю", 38.5, None, None, ("#8a7a50", "#f0e0a0"), ("#fff0c0", "1.4", "1.6"),
                finish=True,
                comment="Конец игры: финиш без `to`. «Уровень пройден» → «Дальше» → титры (game.finished).")
    lv.write(f"{ROOT}/masterskaya-2.rscene", backdrop("mas", lv.xmax) + top)
    return lv


for make in (les1, les2, mas1, mas2):
    lv = make()
    print(lv.title, "монет", lv.coins, "ям", len(lv.pits()))
