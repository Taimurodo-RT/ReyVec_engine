#!/usr/bin/env python3
"""Список шрифтов Google Fonts для окна «Шрифты Google Fonts» редактора.

Берёт файлы METADATA.pb из репозитория github.com/google/fonts (там лежат все шрифты
сайта fonts.google.com с лицензиями) и пишет google-fonts.tsv рядом с этим файлом.
Список встроен в редактор, поэтому поиск работает и без интернета; в сеть редактор
идёт только за образцом и за самим шрифтом.

Обновить список (из любой папки):

    git clone --depth 1 --filter=blob:none --no-checkout https://github.com/google/fonts.git gf
    cd gf && git sparse-checkout set --no-cone '/ofl/*/METADATA.pb' '/apache/*/METADATA.pb' '/ufl/*/METADATA.pb'
    git checkout main && git ls-tree -r --name-only HEAD > files.txt
    python3 -I <путь>/make-catalogue.py gf

Столбцы: семейство, папка в репозитории, лицензия, файл лицензии, вид, авторы,
наборы букв (через запятую), толщины обычного начертания (через запятую).
"""

import os
import re
import sys

LICENSES = {"OFL": "OFL-1.1", "APACHE2": "Apache-2.0", "UFL": "UFL-1.0"}
LICENSE_FILES = ["OFL.txt", "LICENSE.txt", "UFL.txt", "LICENCE.txt"]


def field(text, name):
    m = re.search(r'^%s: "(.*)"' % name, text, re.M)
    return m.group(1).replace("\\'", "'").replace('\\"', '"') if m else ""


def main(root):
    files = set(open(os.path.join(root, "files.txt"), encoding="utf-8").read().split("\n"))
    rows = []
    for top in ("ofl", "apache", "ufl"):
        base = os.path.join(root, top)
        if not os.path.isdir(base):
            continue
        for d in sorted(os.listdir(base)):
            path = os.path.join(base, d, "METADATA.pb")
            if not os.path.isfile(path):
                continue
            t = open(path, encoding="utf-8").read()
            family = field(t, "name")
            lic = LICENSES.get(field(t, "license"), "")
            lic_file = next((f for f in LICENSE_FILES if f"{top}/{d}/{f}" in files), "")
            if not family or not lic or not lic_file:
                continue
            weights = set()
            for block in re.findall(r"^fonts \{(.*?)^\}", t, re.M | re.S):
                if 'style: "normal"' in block:
                    m = re.search(r"weight: (\d+)", block)
                    if m:
                        weights.add(int(m.group(1)))
            for lo, hi in re.findall(
                r'axes \{\s*tag: "wght"\s*min_value: ([\d.]+)\s*max_value: ([\d.]+)', t
            ):
                weights |= {w for w in range(100, 1000, 100) if float(lo) <= w <= float(hi)}
            if not weights:
                continue
            subsets = [s for s in re.findall(r'^subsets: "(.*)"', t, re.M) if s != "menu"]
            category = field(t, "category")
            designer = field(t, "designer")
            row = [family, f"{top}/{d}", lic, lic_file, category, designer,
                   ",".join(subsets), ",".join(str(w) for w in sorted(weights))]
            rows.append("\t".join(c.replace("\t", " ") for c in row))
    rows.sort(key=lambda r: r.split("\t")[0].lower())
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "google-fonts.tsv")
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(rows) + "\n")
    print(f"{len(rows)} шрифтов → {out}")


if __name__ == "__main__":
    main(sys.argv[1])
