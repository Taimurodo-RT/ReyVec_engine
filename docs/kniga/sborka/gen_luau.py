"""Справочник Luau для книги: читает каталог возможностей скриптов
crates/reyvec-script/src/catalog.rs и печатает главу Markdown.

Каталог — единственный источник правды (его сверяют тесты движка), поэтому глава
всегда совпадает с тем, что скрипту на самом деле доступно.

Запуск: python3 gen_luau.py путь/к/catalog.rs > luau.md (зовёт sobrat.mjs).
"""

import re
import sys

src = open(sys.argv[1], encoding="utf-8").read()


def strings(text):
    """Все строковые литералы Rust по порядку (с учётом \\" внутри)."""
    out = []
    for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', text):
        out.append(m.group(1).replace('\\"', '"').replace("\\\\", "\\"))
    return out


def entries(body):
    """Делит тело массива на верхние элементы по запятым вне скобок."""
    items, depth, cur, in_str, esc = [], 0, [], False, False
    for ch in body:
        if in_str:
            cur.append(ch)
            if esc:
                esc = False
            elif ch == "\\":
                esc = True
            elif ch == '"':
                in_str = False
            continue
        if ch == '"':
            in_str = True
        elif ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
        if ch == "," and depth == 0:
            items.append("".join(cur).strip())
            cur = []
        else:
            cur.append(ch)
    if "".join(cur).strip():
        items.append("".join(cur).strip())
    return [i for i in items if i and not i.startswith("//")]


def strip_comments(text):
    return "\n".join(re.sub(r"^\s*//.*$", "", l) for l in text.splitlines())


def array(name):
    m = re.search(r"pub const " + name + r": &\[Cap\] = &\[(.*?)\n\];", src, re.S)
    return entries(strip_comments(m.group(1))) if m else []


WORLD = {"Both": "2D и 3D", "Sheet": "2D", "Volume": "3D"}


def parse(item):
    worlds = None
    while True:
        m = re.match(r"(both|sheet)\((.*)\)$", item, re.S)
        if not m:
            break
        worlds = worlds or {"both": "Both", "sheet": "Sheet"}[m.group(1)]
        item = m.group(2).strip()
    kind = re.match(r"(\w+)\(", item).group(1)
    s = strings(item)
    default = {"signal": "Sheet", "action": "Sheet"}.get(kind, "Both")
    cap = {"kind": kind, "name": s[0], "title": s[1], "about": s[-1], "args": "",
           "worlds": WORLD[worlds or default]}
    if kind in ("func", "handler"):
        cap["args"] = s[2]
    if kind == "written":
        cap["write"] = True
    return cap


sys.path.insert(0, __import__("os").path.dirname(__file__))
from chistka import clean  # noqa: E402


def esc(t):
    return clean(t).replace("|", "\\|")


SECTIONS = re.findall(
    r'Section \{\s*table: "([^"]*)",\s*title: "([^"]*)",\s*caps: (\w+),', src)

print("# Справочник: функции скриптов Luau {#luau-spravochnik}\n")
print("Эта глава собрана автоматически из каталога возможностей движка "
      "(`crates/reyvec-script/src/catalog.rs`). Тесты движка сверяют каталог с тем, что "
      "скрипт получает на самом деле, поэтому список точный на день сборки книги. "
      "Столбец «Где» говорит, работает ли возможность на листе (2D), в объёме (3D) или "
      "в обоих.\n")
for table, title, const in SECTIONS:
    caps = array(const)
    if not caps:
        continue
    print(f"## {title}\n")
    print("| Имя | Что это | Где | Подробно |")
    print("|---|---|---|---|")
    if table.startswith("wire."):
        table = ""
    for c in map(parse, caps):
        if c["kind"] in ("func",):
            full = (f"{table}." if table else "") + c["name"] + c["args"]
        elif c["kind"] == "handler":
            full = c["name"] + c["args"]
        else:
            full = (f"{table}." if table else "") + c["name"]
        note = " *(пишет скрипт)*" if c.get("write") else ""
        print(f"| `{esc(full)}` | {esc(c['title'])}{note} | {c['worlds']} | {esc(c['about'])} |")
    print()

