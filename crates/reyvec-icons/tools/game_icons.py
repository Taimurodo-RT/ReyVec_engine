#!/usr/bin/env python3
"""Собирает набор game-icons.net на полку движка (engine-content/icons/game-icons).

Источник — пакет npm `game-icons-transparent` (те же SVG, что в github.com/game-icons/icons,
без чёрного квадрата фона; папка на автора). Как обновить:

    curl -sO https://registry.npmjs.org/game-icons-transparent/-/game-icons-transparent-1.0.2.tgz
    tar xzf game-icons-transparent-1.0.2.tgz
    python3 -I crates/reyvec-icons/tools/game_icons.py package engine-content/icons/game-icons

Пишет icons.txt (`имя|<path d=…/>`, рисунок 512×512 без цвета), authors.txt (`имя|автор`)
people.txt (`папка|имя|сайт|лицензия`), CREDITS.txt (титры) и LICENSE.txt (лицензия набора с авторами, как в архиве game-icons.net).
Одинаковые имена у разных авторов: короткое имя у первого по списку авторов в license.txt,
остальным — `имя-автор` (например `bat` и `bat-skoll`).
"""
import os
import re
import sys

src, out = sys.argv[1], sys.argv[2]
lic = open(os.path.join(src, "license.txt"), encoding="utf-8").read()
# Папки авторов, которые не выводятся из имени в license.txt.
EXTRA = {
    "andymeneely": "Andy Meneely",
    "heavenly-dog": "HeavenlyDog",
    "lucasms": "Lucas",
    "seregacthtuf": "SeregaCthtuf",
    "various-artists": "Various artists",
}
slug = lambda n: re.sub(r"[^a-z0-9]+", "-", n.strip().lower()).strip("-")
order, people = [], {}
for line in lic.splitlines():
    m = re.match(r"- ([^,]+?)(?:, (\S+))?(?: - (CC0))?$", line.strip())
    if m:
        name = m.group(1).strip()
        s = next((k for k, v in EXTRA.items() if v == name), slug(name))
        order.append(s)
        people[s] = (name, m.group(2) or "", "CC0" if m.group(3) else "CC BY 3.0")
for s, name in EXTRA.items():
    people.setdefault(s, (name, "", "CC BY 3.0"))
svgs = os.path.join(src, "svgs")
folders = sorted(os.listdir(svgs), key=lambda a: (order.index(a) if a in order else len(order), a))
seen = {}
rows = []
for a in folders:
    for f in sorted(os.listdir(os.path.join(svgs, a))):
        if not f.endswith(".svg"):
            continue
        n = f[:-4]
        text = open(os.path.join(svgs, a, f), encoding="utf-8").read()
        ds = re.findall(r'<path[^>]*\sd="([^"]+)"', text)
        assert ds and text.count("<path") == len(ds), (a, f)
        name = n if n not in seen else f"{n}-{a}"
        assert re.fullmatch(r"[a-z0-9-]+", name), name
        assert name not in seen, name
        seen[name] = a
        rows.append((name, a, "".join(f'<path d="{d}"/>' for d in ds)))
rows.sort()
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "icons.txt"), "w", encoding="utf-8", newline="\n") as w:
    for name, _, body in rows:
        w.write(f"{name}|{body}\n")
with open(os.path.join(out, "authors.txt"), "w", encoding="utf-8", newline="\n") as w:
    for name, a, _ in rows:
        w.write(f"{name}|{a}\n")
with open(os.path.join(out, "LICENSE.txt"), "w", encoding="utf-8", newline="\n") as w:
    w.write(lic.rstrip() + "\n\nCC BY 3.0: https://creativecommons.org/licenses/by/3.0/\n")
with open(os.path.join(out, "people.txt"), "w", encoding="utf-8", newline="\n") as w:
    for a in folders:
        name, url, kind = people[a]
        w.write(f"{a}|{name}|{url}|{kind}\n")
# Титры на весь набор (он целиком едет с готовой игрой): так же, как
# reyvec_icons::game_icons::credits(shelf, &[]), тест сверяет.
site = "https://game-icons.net"
with open(os.path.join(out, "CREDITS.txt"), "w", encoding="utf-8", newline="\n") as w:
    w.write(f"Игровые значки: {site}, лицензия CC BY 3.0 (https://creativecommons.org/licenses/by/3.0/).\n")
    w.write(f"Icons made by the authors below, from {site}.\n")
    for name, url, kind in sorted({people[a] for a in folders}, key=lambda p: p[0].lower()):
        w.write(f"- {name}{', ' + url if url else ''}{' (CC0)' if kind == 'CC0' else ''}\n")
missing = [a for a in folders if a not in order]
print(len(rows), "значков,", len(folders), "авторов; имена не из license.txt:", missing)
