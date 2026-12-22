//! «Свернуть в деталь» и «Разобрать на части» (Ил.9, Ил.10): предмет со своими
//! вложенными и проводами становится файлом детали `parts/<имя>.rpart`, а в сцене
//! остаётся одна строка `(part: …, name: …, at: …)`. Это обычная деталь движка (9.11б):
//! её можно поставить ещё раз, а игра собирает её сама. «Разобрать» делает обратное:
//! в сцене снова весь предмет, и правки экземпляра остаются поверх детали.
//!
//! Всё — правки текста: поля и порядок файла сохраняются, комментарии внутри предмета
//! уезжают вместе с ним.

use crate::editor::ron_edit::{self, EditError, Field};

/// Папка деталей рядом со сценой.
pub(crate) const PARTS: &str = "parts";

fn err(s: impl Into<String>) -> EditError {
    EditError(s.into())
}

fn field_text<'a>(text: &'a str, fields: &[Field], name: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| &text[f.value.clone()])
}

/// Скобка `(` предмета в его тексте (перед ней могут быть комментарии).
fn open_of(text: &str) -> Result<usize, EditError> {
    let i = ron_edit::skip_ws(text.as_bytes(), 0);
    (text.as_bytes().get(i) == Some(&b'('))
        .then_some(i)
        .ok_or_else(|| err("в файле детали нет предмета в скобках"))
}

/// Деталь, из которой собран предмет `path`, как записано в сцене (`part: "…"`).
pub(crate) fn part_of(text: &str, path: &[usize]) -> Option<String> {
    let node = ron_edit::node_text(text, path).ok()?;
    let fields = ron_edit::fields(node.as_bytes(), 0)?;
    let v = field_text(&node, &fields, "part")?;
    ron::from_str::<String>(v).ok()
}

/// Копия детали в сцене, как записана (Ил.9б): из какого файла и свои ручки.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartCopy {
    pub(crate) file: String,
    /// Ручки, заданные у самой копии (`knobs` в её строке), без ручек детали.
    pub(crate) knobs: std::collections::BTreeMap<String, reyvec_scene::Prop>,
    /// Файл детали поменялся на диске, пока сцена открыта (Ил.10б).
    pub(crate) moved: bool,
}

/// Копия детали `path` в тексте сцены; не деталь — `None`.
pub(crate) fn copy_of(text: &str, path: &[usize]) -> Option<PartCopy> {
    let file = part_of(text, path)?;
    let node = ron_edit::node_text(text, path).ok()?;
    let fields = ron_edit::fields(node.as_bytes(), 0)?;
    let knobs = field_text(&node, &fields, "knobs")
        .and_then(|v| ron::from_str(v).ok())
        .unwrap_or_default();
    Some(PartCopy {
        file,
        knobs,
        moved: false,
    })
}

/// Все детали, на которые сцена ссылается прямо (`part: "…"`), без повторов.
pub(crate) fn part_refs(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let s = text.as_bytes();
    let mut at = 0;
    while let Some(i) = text[at..].find("part") {
        let start = at + i;
        at = start + 4;
        // Слово целиком: `part`, не `parts` и не `depart`.
        let before = start.checked_sub(1).map(|j| s[j]);
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let mut j = ron_edit::skip_ws(s, at);
        if s.get(j) != Some(&b':') {
            continue;
        }
        j = ron_edit::skip_ws(s, j + 1);
        if s.get(j) != Some(&b'"') {
            continue;
        }
        let Some(end) = ron_edit::value_end(s, j) else {
            continue;
        };
        if let Ok(p) = ron::from_str::<String>(&text[j..end])
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// Сцена, где копии детали `from` смотрят на `to` (Ил.10б: оставить старую деталь).
pub(crate) fn repoint(text: &str, from: &str, to: &str) -> String {
    let mut out = String::new();
    let s = text.as_bytes();
    let mut at = 0;
    let mut copied = 0;
    while let Some(i) = text[at..].find("part") {
        let start = at + i;
        at = start + 4;
        let before = start.checked_sub(1).map(|j| s[j]);
        if before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_') {
            continue;
        }
        let mut j = ron_edit::skip_ws(s, at);
        if s.get(j) != Some(&b':') {
            continue;
        }
        j = ron_edit::skip_ws(s, j + 1);
        let Some(end) = (s.get(j) == Some(&b'"'))
            .then(|| ron_edit::value_end(s, j))
            .flatten()
        else {
            continue;
        };
        if ron::from_str::<String>(&text[j..end]).is_ok_and(|p| p == from) {
            out.push_str(&text[copied..j]);
            out.push_str(&ron_edit::string(to));
            copied = end;
            at = end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Имя файла детали по имени предмета: буквы и цифры, остальное — «-».
pub(crate) fn stem_of(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_owned();
    if s.is_empty() {
        "деталь".into()
    } else {
        s
    }
}

/// Провод ведёт к своему вложенному (`to: "./…"`)?
fn inner_wire(item: &str) -> bool {
    let Some(fields) = ron_edit::fields(item.as_bytes(), 0) else {
        return false;
    };
    field_text(item, &fields, "to")
        .and_then(|v| ron::from_str::<String>(v).ok())
        .is_some_and(|to| to.starts_with("./"))
}

/// Элементы списка в тексте `list` (`[…]`).
fn list_items(list: &str) -> Vec<String> {
    let s = list.as_bytes();
    let Some(starts) = ron_edit::items(s, 0) else {
        return Vec::new();
    };
    starts
        .iter()
        .filter_map(|&a| ron_edit::value_end(s, a).map(|b| list[a..b].to_owned()))
        .collect()
}

/// Свернуть предмет `path` сцены `text` в деталь `parts/<stem>.rpart`. Возвращает новый
/// текст сцены и текст файла детали. В деталь уходит всё, кроме места и проводов к
/// чужим предметам: они остаются у экземпляра (у другой копии детали соседи другие), а
/// раз провода экземпляра заменяют провода детали, у него и свои провода повторены.
pub(crate) fn fold(text: &str, path: &[usize], stem: &str) -> Result<(String, String), EditError> {
    let node = ron_edit::node_text(text, path)?;
    let fields = ron_edit::fields(node.as_bytes(), 0).ok_or_else(|| err("предмет не читается"))?;
    if fields.iter().any(|f| f.name == "part") {
        return Err(err("предмет уже собран из детали"));
    }
    let name = field_text(&node, &fields, "name")
        .unwrap_or("\"\"")
        .to_owned();
    let at = field_text(&node, &fields, "at").map(str::to_owned);
    let wires = field_text(&node, &fields, "wires")
        .map(list_items)
        .unwrap_or_default();
    let (inner, outer): (Vec<String>, Vec<String>) = wires.into_iter().partition(|w| inner_wire(w));
    // Деталь: предмет без места, с проводами только внутри себя.
    let mut part = node.clone();
    let open = 0;
    let mut cut: Vec<&Field> = fields
        .iter()
        .filter(|f| f.name == "at" || (f.name == "wires" && inner.is_empty()))
        .collect();
    cut.sort_by_key(|f| std::cmp::Reverse(f.name_start));
    for f in cut {
        part = ron_edit::remove_span(&part, f.name_start, f.value.end);
    }
    if !inner.is_empty() && !outer.is_empty() {
        part = ron_edit::set_field_at(&part, open, "wires", &format!("[{}]", inner.join(", ")))?;
    }
    let part = format!(
        "// Деталь, свёрнутая из сцены («Свернуть в деталь», Ил.9). В сцене:\n\
         // (part: \"{PARTS}/{stem}.rpart\", name: …, at: …). Провода к своим вложенным —\n\
         // \"./имя\": у каждой копии свои.\n{part}\n"
    );
    let mut inst = format!("(part: \"{PARTS}/{stem}.rpart\", name: {name}");
    if let Some(at) = at {
        inst.push_str(&format!(", at: {at}"));
    }
    if !outer.is_empty() {
        // Провода экземпляра заменяют провода детали целиком: свои тоже повторить.
        let all: Vec<&String> = inner.iter().chain(&outer).collect();
        let all: Vec<&str> = all.iter().map(|s| s.as_str()).collect();
        inst.push_str(&format!(", wires: [{}]", all.join(", ")));
    }
    inst.push(')');
    let (last, parent) = path.split_last().ok_or_else(|| err("нет предмета"))?;
    let t = ron_edit::remove_node(text, path)?;
    let t = ron_edit::insert_node(&t, parent, *last, &inst)?;
    Ok((t, part))
}

/// Разобрать экземпляр детали `path` обратно: в сцене — текст детали `part`, поверх него
/// поля экземпляра, как их собирает движок (`prefab::overlay`): поля заменяются,
/// свойства, метки и вложенные дописываются.
pub(crate) fn unfold(text: &str, path: &[usize], part: &str) -> Result<String, EditError> {
    let inst = ron_edit::node_text(text, path)?;
    let fields = ron_edit::fields(inst.as_bytes(), 0).ok_or_else(|| err("предмет не читается"))?;
    let open = open_of(part)?;
    let end =
        ron_edit::value_end(part.as_bytes(), open).ok_or_else(|| err("деталь не читается"))?;
    let template = &part[open..end];
    let tfields =
        ron_edit::fields(template.as_bytes(), 0).ok_or_else(|| err("деталь не читается"))?;
    let (last, parent) = path.split_last().ok_or_else(|| err("нет предмета"))?;
    let mut t = ron_edit::remove_node(text, path)?;
    t = ron_edit::insert_node(&t, parent, *last, template)?;
    let has = |name: &str| tfields.iter().any(|f| f.name == name);
    // Поведения экземпляра заменяют поведения детали целиком.
    if fields
        .iter()
        .any(|f| f.name == "behaviours" || f.name == "script")
    {
        for gone in ["behaviours", "script"] {
            if has(gone) {
                t = ron_edit::remove_field(&t, path, gone)?;
            }
        }
    }
    for f in &fields {
        let v = &inst[f.value.clone()];
        match f.name.as_str() {
            "part" => {}
            "children" | "tags" if has(&f.name) => {
                for item in list_items(v) {
                    if f.name == "tags"
                        && list_items(field_text(template, &tfields, "tags").unwrap_or("[]"))
                            .contains(&item)
                    {
                        continue;
                    }
                    t = ron_edit::insert_item(&t, path, &f.name, usize::MAX, &item)?;
                }
            }
            "props" if has("props") => {
                let a = field_text(template, &tfields, "props").unwrap_or("{}");
                let inner = |m: &str| {
                    m.trim()
                        .trim_start_matches('{')
                        .trim_end_matches('}')
                        .trim()
                        .trim_end_matches(',')
                        .to_owned()
                };
                let (a, b) = (inner(a), inner(v));
                let both = [a, b]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>();
                t = ron_edit::set_field(&t, path, "props", &format!("{{ {} }}", both.join(", ")))?;
            }
            name => t = ron_edit::set_field(&t, path, name, v)?,
        }
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_scene::SceneFile;

    const SCENE: &str = r##"(
    format: "reyvec-scene",
    version: 1,
    nodes: [
        (name: "пол", solids: [(at: (0.0, -0.88), size: (8.0, 0.2))]),
        (
            name: "рычаг и дверь",
            at: (1.0, -0.5),
            // рычаг открывает свою дверь и зовёт лампу
            button: (size: (0.12, 0.24), mode: Switch),
            wires: [(on: Pressed, to: "./дверь", do: Open), (on: Pressed, to: "лампа", do: Show)],
            props: { "сила": 2 },
            children: [(name: "дверь", at: (0.5, 0.2), door: (by: (0.0, 0.6)), shapes: [Rect(at: (0.0, 0.0), size: (0.1, 0.6), color: "#6a7080", solid: true)])],
        ),
        (name: "лампа", at: (2.0, 0.0), props: { "hidden": true }),
    ],
)"##;

    fn world(text: &str, dir: &std::path::Path) -> SceneFile {
        SceneFile::parse_in(text, Some(dir)).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    /// Свернули — в сцене одна строка детали, а мир тот же; разобрали — снова весь
    /// предмет, мир тот же.
    #[test]
    fn folding_into_a_part_and_back_keeps_the_world() {
        let dir = std::env::temp_dir().join(format!("reyvec-fold-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(PARTS)).unwrap();
        let was = world(SCENE, &dir);
        let stem = stem_of("рычаг и дверь");
        assert_eq!(stem, "рычаг-и-дверь");
        let (scene, part) = fold(SCENE, &[1], &stem).unwrap();
        assert!(
            scene.contains("part: \"parts/рычаг-и-дверь.rpart\""),
            "{scene}"
        );
        assert!(
            !part.contains("at: (1.0, -0.5)") && part.contains("./дверь"),
            "{part}"
        );
        assert!(
            !part.contains("\"лампа\""),
            "провод к соседу ушёл в деталь: {part}"
        );
        assert!(scene.contains("to: \"лампа\""), "{scene}");
        assert_eq!(
            part_of(&scene, &[1]).as_deref(),
            Some("parts/рычаг-и-дверь.rpart")
        );
        assert_eq!(part_of(&scene, &[2]), None);
        std::fs::write(dir.join(PARTS).join(format!("{stem}.rpart")), &part).unwrap();
        let folded = world(&scene, &dir);
        assert_eq!(format!("{:?}", folded.nodes), format!("{:?}", was.nodes));
        // Второй раз не сворачивается.
        assert!(fold(&scene, &[1], &stem).is_err());
        let back = unfold(&scene, &[1], &part).unwrap();
        assert_eq!(part_of(&back, &[1]), None);
        let unfolded = world(&back, &dir);
        assert_eq!(format!("{:?}", unfolded.nodes), format!("{:?}", was.nodes));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Экземпляр со своими полями поверх детали разбирается так же, как его собирает
    /// движок: имя и место — свои, свойства и вложенные дописаны.
    #[test]
    fn a_copy_knows_its_part_and_own_knobs() {
        let text = r#"(format: "reyvec-scene", version: 1, nodes: [
            (name: "простой"),
            (part: "parts/лифт.rpart", name: "лифт", knobs: {"speed": 0.8}),
        ])"#;
        assert_eq!(copy_of(text, &[0]), None);
        let c = copy_of(text, &[1]).unwrap();
        assert_eq!(c.file, "parts/лифт.rpart");
        assert_eq!(c.knobs.get("speed"), Some(&reyvec_scene::Prop::Number(0.8)));
    }

    #[test]
    fn copies_can_look_at_an_old_part() {
        let text = r#"(format: "reyvec-scene", version: 1, nodes: [
            (part: "parts/лифт.rpart", name: "а"),
            // part: "parts/лифт.rpart" в комментарии тоже найдётся — не страшно
            (part :"parts/дверь.rpart", name: "б", children: [(part: "parts/лифт.rpart")]),
            (name: "parts", props: {"depart": "x"}),
        ])"#;
        assert_eq!(part_refs(text), ["parts/лифт.rpart", "parts/дверь.rpart"]);
        let moved = repoint(text, "parts/лифт.rpart", "parts/лифт.v2.rpart");
        assert_eq!(moved.matches("parts/лифт.v2.rpart").count(), 3);
        assert!(moved.contains(r#"(part :"parts/дверь.rpart""#));
        assert_eq!(
            part_refs(&moved),
            ["parts/лифт.v2.rpart", "parts/дверь.rpart"]
        );
    }

    #[test]
    fn unfolding_keeps_what_the_copy_changed() {
        let dir = std::env::temp_dir().join(format!("reyvec-unfold-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(PARTS)).unwrap();
        let part = "// лампа\n(name: \"лампа\", depth: 2.0, props: { \"a\": 1 }, tags: [\"свет\"], children: [(name: \"нить\")])\n";
        std::fs::write(dir.join(PARTS).join("lamp.rpart"), part).unwrap();
        let scene = r#"(format: "reyvec-scene", version: 1, nodes: [(part: "parts/lamp.rpart", name: "своя", at: (1.0, 2.0), props: { "b": 2 }, tags: ["свет", "моя"], children: [(name: "абажур")])])"#;
        let was = world(scene, &dir);
        let back = unfold(scene, &[0], part).unwrap();
        let now = world(&back, &dir);
        assert_eq!(
            format!("{:?}", now.nodes),
            format!("{:?}", was.nodes),
            "{back}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
