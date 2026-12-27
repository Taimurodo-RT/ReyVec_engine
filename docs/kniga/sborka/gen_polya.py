"""Справочник полей файла для книги: читает описания структур Rust (с комментариями `///`)
и печатает таблицы «поле — что пишется — что значит», начиная с корневой структуры и
обходя всё, на что она ссылается.

Поля файлов движка — это поля структур с `#[derive(Deserialize)]`, а комментарии над
ними — их описание. Поэтому справочник не расходится с тем, что движок читает.

Запуск: python3 gen_polya.py "Заголовок" Корень файл1.rs [файл2.rs …] > глава.md
"""

import re
import sys

title, root, files = sys.argv[1], sys.argv[2], sys.argv[3:]
src = "\n".join(open(f, encoding="utf-8").read() for f in files)
lines = src.splitlines()

sys.path.insert(0, __import__("os").path.dirname(__file__))
from chistka import clean  # noqa: E402


def doc_above(i):
    """Строки `///` над строкой i (через атрибуты #[...])."""
    out, j = [], i - 1
    while j >= 0:
        s = lines[j].strip()
        if s.startswith("///"):
            out.append(s[3:].strip())
        elif s.startswith("#[") or s == "" and False:
            pass
        else:
            break
        j -= 1
    return " ".join(reversed(out))


def attrs_above(i):
    out, j = [], i - 1
    while j >= 0:
        s = lines[j].strip()
        if s.startswith("#[") or s.startswith("///"):
            if s.startswith("#["):
                out.append(s)
            j -= 1
        else:
            break
    return " ".join(out)


structs, enums = {}, {}
i = 0
while i < len(lines):
    m = re.match(r"\s*pub (struct|enum) (\w+)\b", lines[i])
    if m and lines[i].rstrip().endswith("{"):
        kind, name = m.groups()
        doc, attrs = doc_above(i), attrs_above(i)
        body, depth, j = [], 1, i + 1
        while j < len(lines) and depth > 0:
            code = re.sub(r'"(?:[^"\\]|\\.)*"', '""', lines[j].split("//")[0])
            depth += code.count("{") - code.count("}")
            if depth > 0:
                body.append(j)
            j += 1
        if kind == "struct":
            fields = []
            for k in body:
                fm = re.match(r"    pub (\w+): (.+),\s*$", lines[k])
                if fm:
                    a = attrs_above(k)
                    if "serde(skip" in a:
                        continue
                    rn = re.search(r'rename = "([^"]+)"', a)
                    fields.append({
                        "name": rn.group(1) if rn else fm.group(1),
                        "ty": fm.group(2).strip(),
                        "doc": doc_above(k),
                        "optional": "default" in a or fm.group(2).startswith("Option<"),
                    })
            structs[name] = {"doc": doc, "fields": fields, "deny": "deny_unknown_fields" in attrs}
        else:
            variants = []
            for idx, k in enumerate(body):
                vm = re.match(r"    (\w+)\b(.*)$", lines[k])
                if vm and not lines[k].strip().startswith(("//", "#")):
                    rest = vm.group(2).strip().rstrip(",")
                    inner = []
                    if rest.endswith("{"):
                        for k2 in body[idx + 1:]:
                            if re.match(r"    \}", lines[k2]):
                                break
                            fm = re.match(r"        (\w+): (.+),\s*$", lines[k2])
                            if fm:
                                a = attrs_above(k2)
                                inner.append((fm.group(1), fm.group(2), "default" in a))
                                rest += " " + fm.group(2)
                    variants.append({"name": vm.group(1), "rest": rest, "doc": doc_above(k),
                                     "inner": inner})
            enums[name] = {"doc": doc, "variants": variants}
        i = j
    else:
        i += 1

ALIASES = {"P": "(x, y)", "P3": "(x, y, z)", "Hex": '"#rrggbb"', "f64": "число", "f32": "число",
           "u32": "целое", "u64": "целое", "usize": "целое", "i32": "целое", "u8": "целое",
           "u16": "целое", "bool": "да/нет", "String": '"текст"', "Prop": "значение",
           "(f64, f64)": "(x, y)", "[f64; 2]": "(x, y)", "[f32; 2]": "(x, y)",
           "[f64; 3]": "(x, y, z)", "[f32; 3]": "(x, y, z)", "PathBuf": '"путь"'}


def inner_types(ty):
    return [t for t in re.findall(r"[A-Z]\w+", ty) if t in structs or t in enums]


def show_ty(ty):
    t = ty
    for _ in range(4):
        t = re.sub(r"Option<(.+)>$", r"\1", t)
        t = re.sub(r"Box<(.+)>$", r"\1", t)
    vm = re.match(r"Vec<(.+)>$", t)
    if vm:
        return "[" + show_ty(vm.group(1)) + ", …]"
    mm = re.match(r"BTreeMap<String, (.+)>$", t) or re.match(r"HashMap<String, (.+)>$", t)
    if mm:
        return '{"имя": ' + show_ty(mm.group(1)) + "}"
    t = t.split("::")[-1]
    if t in ALIASES:
        return ALIASES[t]
    if t in structs:
        return "( … )"
    if t in enums:
        return "вариант"
    return t


def esc(s):
    return clean(s).replace("|", "\\|")


print(f"# {title}\n")
print("Глава собрана автоматически из описаний в коде движка. Поля, отмеченные «можно не "
      "писать», берут значение по умолчанию. Опечатка в имени поля — ошибка со строкой и "
      "столбцом: движок не пропускает незнакомые поля молча.\n")

seen, queue, label = set(), [root], {root: "Корень файла"}
while queue:
    name = queue.pop(0)
    if name in seen:
        continue
    seen.add(name)
    if name in structs:
        s = structs[name]
        if not s["fields"]:
            continue
        print(f"## {label.get(name, name)}\n")
        if s["doc"]:
            print(esc(s["doc"]) + "\n")
        print("| Поле | Пишется | Что значит |")
        print("|---|---|---|")
        for f in s["fields"]:
            opt = " *можно не писать*" if f["optional"] else ""
            print(f"| `{f['name']}` | `{esc(show_ty(f['ty']))}` | {esc(f['doc'])}{opt} |")
            for t in inner_types(f["ty"]):
                if t not in label:
                    parent = label.get(name, "")
                    label[t] = f"`{f['name']}`" + (f" в {parent.split(' в ')[0]}" if name != root else "")
                queue.append(t)
        print()
    elif name in enums:
        e = enums[name]
        print(f"## {label.get(name, name)}: варианты\n")
        if e["doc"]:
            print(esc(e["doc"]) + "\n")
        print("| Вариант | Что значит |")
        print("|---|---|")
        for v in e["variants"]:
            rest = v["rest"]
            shown = v["name"] + ("(…)" if rest.startswith("(") or rest.startswith("{") else "")
            fields = ""
            if v.get("inner"):
                fields = " Поля: " + ", ".join(
                    f"`{n}`" + (" *(можно не писать)*" if d else "") for n, _, d in v["inner"]) + "."
            print(f"| `{shown}` | {esc(v['doc'])}{fields} |")
            for t in inner_types(rest):
                if t not in label:
                    label[t] = f"`{v['name']}`"
                queue.append(t)
        print()
