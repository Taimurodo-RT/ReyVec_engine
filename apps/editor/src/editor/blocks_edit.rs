//! Правки уровня из блоков (Кб.3) прямо в тексте сцены 3D: буквы клеток по этажам в
//! списке `blocks`. Меняются только строки нужного этажа: комментарии и остальной файл
//! остаются как были.
//!
//! Клетка — `[x, z]` в сетке блока: x — номер буквы в строке, z — номер строки. Клетка
//! левее или дальше начала сетки сдвигает её начало (`at`) и все этажи, чтобы буквы
//! остались на своих местах в мире.

use std::collections::BTreeMap;
use std::path::Path;

use reyvec_blocks::{BlocksEntry, Kit};
use reyvec_sdf::Shape3;
use reyvec_space::space_file::MaterialEntry;

use super::ron_edit::{fields, insert_item_at, items, num, remove_span, skip_ws, value_end};

/// Набор, как его читает сцена.
pub(crate) type SceneKit = Kit<Shape3, MaterialEntry>;

/// Блоки сцены, как их читает движок (без раскладки). Не читается — пусто.
pub(crate) fn entries(text: &str) -> Vec<BlocksEntry> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str::<reyvec_space::space_file::SpaceFile>(text)
        .map(|f| f.blocks)
        .unwrap_or_default()
}

/// Набор блока: файл от папки уровня `dir`.
pub(crate) fn kit(dir: Option<&Path>, entry: &BlocksEntry) -> Result<SceneKit, String> {
    let path = match dir {
        Some(d) => d.join(&entry.kit),
        None => std::path::PathBuf::from(&entry.kit),
    };
    let text = std::fs::read_to_string(&path).map_err(|e| format!("«{}»: {e}", entry.kit))?;
    parse_kit(&text).map_err(|e| format!("«{}»: {e}", entry.kit))
}

/// Набор из текста файла.
pub(crate) fn parse_kit(text: &str) -> Result<SceneKit, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}

/// Буквы этажей блока: этаж → строки (каждая — буквы по x).
pub(crate) fn floors(entry: &BlocksEntry) -> BTreeMap<i32, Vec<Vec<char>>> {
    let mut out: BTreeMap<i32, Vec<Vec<char>>> = BTreeMap::new();
    for f in &entry.floors {
        let rows = out.entry(f.level).or_default();
        for (z, row) in f.rows.iter().enumerate() {
            if rows.len() <= z {
                rows.resize(z + 1, Vec::new());
            }
            for (x, c) in row.chars().enumerate() {
                if rows[z].len() <= x {
                    rows[z].resize(x + 1, ' ');
                }
                rows[z][x] = c;
            }
        }
    }
    out
}

/// Клетки комнаты от угла `a` до угла `b`: по краю `wall`, внутри `floor`. Узкая (в одну
/// клетку) — одна стена.
pub(crate) fn room(a: [i32; 2], b: [i32; 2], wall: char, floor: char) -> Vec<([i32; 2], char)> {
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (z0, z1) = (a[1].min(b[1]), a[1].max(b[1]));
    let mut out = Vec::new();
    for z in z0..=z1 {
        for x in x0..=x1 {
            let edge = x == x0 || x == x1 || z == z0 || z == z1;
            out.push(([x, z], if edge { wall } else { floor }));
        }
    }
    out
}

/// Прямоугольник клеток одной буквой.
pub(crate) fn fill(a: [i32; 2], b: [i32; 2], c: char) -> Vec<([i32; 2], char)> {
    room(a, b, c, c)
}

/// Прямая по клеткам от `a` до `b` (как в разборе «Line drawing on a grid» у Red Blob
/// Games): шагов столько, сколько клеток по длинной оси, на каждом шаге — ближайшая
/// клетка точки на отрезке. Получается непрерывная линия без двойных клеток на диагонали.
pub(crate) fn line(a: [i32; 2], b: [i32; 2], c: char) -> Vec<([i32; 2], char)> {
    let n = (b[0] - a[0]).abs().max((b[1] - a[1]).abs());
    (0..=n)
        .map(|i| {
            let t = if n == 0 { 0.0 } else { i as f32 / n as f32 };
            let x = a[0] as f32 + (b[0] - a[0]) as f32 * t;
            let z = a[1] as f32 + (b[1] - a[1]) as f32 * t;
            ([x.round() as i32, z.round() as i32], c)
        })
        .collect()
}

/// Круг по клеткам: середина — `center`, край проходит через клетку `edge`. Клетка
/// внутри, если её середина ближе радиуса + ½ (так у маленьких кругов нет «шипов»);
/// `filled: false` оставляет только кольцо — клетки, у которых хоть один сосед по
/// стороне снаружи.
pub(crate) fn circle(
    center: [i32; 2],
    edge: [i32; 2],
    c: char,
    filled: bool,
) -> Vec<([i32; 2], char)> {
    let (dx, dz) = ((edge[0] - center[0]) as f32, (edge[1] - center[1]) as f32);
    let r = (dx * dx + dz * dz).sqrt() + 0.5;
    let inside = |x: i32, z: i32| {
        let (fx, fz) = ((x - center[0]) as f32, (z - center[1]) as f32);
        fx * fx + fz * fz <= r * r
    };
    let k = r.ceil() as i32;
    let mut out = Vec::new();
    for z in center[1] - k..=center[1] + k {
        for x in center[0] - k..=center[0] + k {
            if !inside(x, z) {
                continue;
            }
            let rim =
                !(inside(x - 1, z) && inside(x + 1, z) && inside(x, z - 1) && inside(x, z + 1));
            if filled || rim {
                out.push(([x, z], c));
            }
        }
    }
    out
}

/// Отступ строки, в которой стоит байт `at`.
fn indent(s: &[u8], at: usize) -> String {
    let start = s[..at]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1);
    s[start..at]
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .map(|&c| c as char)
        .collect()
}

/// Поле `name` структуры в скобках `open`: где значение.
fn field(s: &[u8], open: usize, name: &str) -> Option<std::ops::Range<usize>> {
    fields(s, open)?
        .into_iter()
        .find(|f| f.name == name)
        .map(|f| f.value)
}

/// Скобка `(` блока `block` в списке `blocks` сцены.
fn block_open(text: &str, block: usize) -> Result<usize, String> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let list = field(s, root, "blocks").ok_or("в сцене нет блоков (blocks)")?;
    let it = items(s, list.start).ok_or("не разобрать список blocks")?;
    it.get(block)
        .copied()
        .filter(|&i| s.get(i) == Some(&b'('))
        .ok_or_else(|| format!("нет блока {}", block + 1))
}

/// Строки этажа текстом списка RON с отступом `base` для скобки.
fn rows_text(rows: &[Vec<char>], base: &str) -> String {
    let mut lines: Vec<String> = rows
        .iter()
        .map(|r| r.iter().collect::<String>().trim_end().to_owned())
        .collect();
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.is_empty() {
        return "[]".into();
    }
    let mut out = String::from("[\n");
    for l in lines {
        out.push_str(base);
        out.push_str("    ");
        out.push_str(&super::ron_edit::string(&l));
        out.push_str(",\n");
    }
    out.push_str(base);
    out.push(']');
    out
}

/// Ставит буквы клеток этажа `level` блока `block`. Клетка левее или дальше начала
/// сетки сдвигает начало блока и буквы всех этажей; этажа нет — он появляется.
pub(crate) fn set_cells(
    text: &str,
    block: usize,
    level: i32,
    cells: &[([i32; 2], char)],
    cell_size: [f32; 3],
) -> Result<String, String> {
    if cells.is_empty() {
        return Ok(text.to_owned());
    }
    let entry = entries(text)
        .into_iter()
        .nth(block)
        .ok_or_else(|| format!("нет блока {}", block + 1))?;
    let mut all = floors(&entry);
    let dx = (-cells.iter().map(|(c, _)| c[0]).min().unwrap_or(0)).max(0);
    let dz = (-cells.iter().map(|(c, _)| c[1]).min().unwrap_or(0)).max(0);
    let mut text = text.to_owned();
    if dx > 0 || dz > 0 {
        // Сетка растёт влево или вперёд: сдвигаем начало и буквы всех этажей.
        for rows in all.values_mut() {
            for r in rows.iter_mut() {
                if !r.is_empty() {
                    r.splice(0..0, std::iter::repeat_n(' ', dx as usize));
                }
            }
            rows.splice(0..0, std::iter::repeat_n(Vec::new(), dz as usize));
        }
        let at = [
            entry.at[0] - dx as f32 * cell_size[0],
            entry.at[1],
            entry.at[2] - dz as f32 * cell_size[2],
        ];
        let open = block_open(&text, block)?;
        let value = format!(
            "({}, {}, {})",
            num(f64::from(at[0])),
            num(f64::from(at[1])),
            num(f64::from(at[2]))
        );
        text = super::ron_edit::set_field_at(&text, open, "at", &value).map_err(|e| e.0)?;
        for (lv, rows) in &all {
            if *lv != level {
                text = write_floor(&text, block, *lv, rows)?;
            }
        }
    }
    let rows = all.entry(level).or_default();
    for (c, ch) in cells {
        let (x, z) = ((c[0] + dx) as usize, (c[1] + dz) as usize);
        if rows.len() <= z {
            rows.resize(z + 1, Vec::new());
        }
        if rows[z].len() <= x {
            rows[z].resize(x + 1, ' ');
        }
        rows[z][x] = *ch;
    }
    let rows = rows.clone();
    write_floor(&text, block, level, &rows)
}

/// Пишет строки этажа `level` блока `block`: меняет `rows` у этажа или добавляет этаж
/// (по порядку этажей).
fn write_floor(text: &str, block: usize, level: i32, rows: &[Vec<char>]) -> Result<String, String> {
    let s = text.as_bytes();
    let open = block_open(text, block)?;
    let Some(list) = field(s, open, "floors") else {
        let t = super::ron_edit::set_field_at(text, open, "floors", "[]").map_err(|e| e.0)?;
        return write_floor(&t, block, level, rows);
    };
    let it = items(s, list.start).ok_or("не разобрать этажи (floors)")?;
    let mut insert_at = it.len();
    for (k, &f) in it.iter().enumerate() {
        let lv = field(s, f, "level")
            .and_then(|r| text[r].trim().parse::<i32>().ok())
            .unwrap_or(0);
        if lv == level {
            let base = indent(s, f);
            let new_rows = rows_text(rows, &format!("{base}    "));
            return super::ron_edit::set_field_at(text, f, "rows", &new_rows).map_err(|e| e.0);
        }
        if lv > level && insert_at == it.len() {
            insert_at = k;
        }
    }
    let item = format!("(level: {level}, rows: {})", rows_text(rows, "    "));
    insert_item_at(text, list.start, insert_at, &item).map_err(|e| e.0)
}

/// Текст сцены без этажей выше `level` у всех блоков: срез для окна уровня. В файл не
/// пишется.
pub(crate) fn slice(text: &str, level: i32) -> String {
    let mut out = text.to_owned();
    loop {
        let s = out.as_bytes();
        let root = skip_ws(s, 0);
        let Some(list) = field(s, root, "blocks") else {
            return out;
        };
        let Some(blocks) = items(s, list.start) else {
            return out;
        };
        let mut cut = None;
        'find: for b in blocks {
            let Some(floors) = field(s, b, "floors") else {
                continue;
            };
            for f in items(s, floors.start).unwrap_or_default() {
                let lv = field(s, f, "level")
                    .and_then(|r| out[r].trim().parse::<i32>().ok())
                    .unwrap_or(0);
                if lv > level {
                    cut = value_end(s, f).map(|e| (f, e));
                    break 'find;
                }
            }
        }
        match cut {
            Some((a, b)) => out = remove_span(&out, a, b),
            None => return out,
        }
    }
}

/// Текст сцены с новым блоком: набор `kit` (путь от папки уровня), начало `at`, один
/// пустой первый этаж. Ответ — текст и номер блока.
pub(crate) fn add_block(text: &str, kit: &str, at: [f32; 3]) -> Result<(String, usize), String> {
    let index = entries(text).len();
    let item = format!(
        "(\n    kit: {},\n    at: ({}, {}, {}),\n    floors: [],\n)",
        super::ron_edit::string(kit),
        num(f64::from(at[0])),
        num(f64::from(at[1])),
        num(f64::from(at[2]))
    );
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let t = match field(s, root, "blocks") {
        Some(list) => insert_item_at(text, list.start, usize::MAX, &item),
        None => {
            let t = super::ron_edit::set_field_at(text, root, "blocks", "[]").map_err(|e| e.0)?;
            let s = t.as_bytes();
            let list = field(s, skip_ws(s, 0), "blocks").ok_or("не вышло добавить blocks")?;
            insert_item_at(&t, list.start, 0, &item)
        }
    }
    .map_err(|e| e.0)?;
    Ok((t, index))
}

/// Текст сцены, где у блока `block` вместо этажей — один этаж `rows` (стенд всех
/// случаев, Кб.5): без ручных исключений и своих букв. В файл не пишется.
pub(crate) fn stand_text(text: &str, block: usize, rows: &[String]) -> Result<String, String> {
    let open = block_open(text, block)?;
    let base = indent(text.as_bytes(), open);
    let chars: Vec<Vec<char>> = rows.iter().map(|r| r.chars().collect()).collect();
    let value = format!(
        "[(level: 0, rows: {})]",
        rows_text(&chars, &format!("{base}    "))
    );
    let mut t = super::ron_edit::set_field_at(text, open, "floors", &value).map_err(|e| e.0)?;
    for (name, empty) in [("pinned", "[]"), ("legend", "{}")] {
        let open = block_open(&t, block)?;
        if field(t.as_bytes(), open, name).is_some() {
            t = super::ron_edit::set_field_at(&t, open, name, empty).map_err(|e| e.0)?;
        }
    }
    Ok(t)
}

/// Сменить набор блока `block` (Кб.9): тот же уровень другим стилем.
pub(crate) fn set_kit(text: &str, block: usize, kit: &str) -> Result<String, String> {
    let open = block_open(text, block)?;
    super::ron_edit::set_field_at(text, open, "kit", &super::ron_edit::string(kit)).map_err(|e| e.0)
}

/// Наборы (`.rkit`) в папке уровня и вложенных папках (до трёх уровней): пути от папки
/// с `/`, по алфавиту.
pub(crate) fn kit_files(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, depth: u32, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                if depth < 3 {
                    walk(&path, root, depth + 1, out);
                }
            } else if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(reyvec_blocks::is_kit_file)
                && let Ok(rel) = path.strip_prefix(root)
            {
                let parts: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(parts.join("/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out);
    out.sort();
    out
}

/// Ручное исключение клетки `cell` блока `block` (Кб.6): `Some((деталь, поворот))` —
/// закрепить (пустое имя — ничего не ставить), `None` — снять.
pub(crate) fn set_pin(
    text: &str,
    block: usize,
    cell: [i32; 3],
    pin: Option<(&str, f32)>,
) -> Result<String, String> {
    let entry = entries(text)
        .into_iter()
        .nth(block)
        .ok_or_else(|| format!("нет блока {}", block + 1))?;
    let mut t = text.to_owned();
    // Старое закрепление этой клетки уходит.
    if let Some(i) = entry.pinned.iter().position(|p| p.cell == cell) {
        let open = block_open(&t, block)?;
        let s = t.as_bytes();
        let list = field(s, open, "pinned").ok_or("нет pinned")?;
        let it = items(s, list.start).ok_or("не разобрать pinned")?;
        let a = *it.get(i).ok_or("не найти закрепление")?;
        let b = value_end(s, a).ok_or("не закрыто закрепление")?;
        t = remove_span(&t, a, b);
    }
    let Some((piece, turn)) = pin else {
        return Ok(t);
    };
    let mut item = format!(
        "(cell: ({}, {}, {}), piece: {}",
        cell[0],
        cell[1],
        cell[2],
        super::ron_edit::string(piece)
    );
    if turn != 0.0 {
        item.push_str(&format!(", turn: {}", num(f64::from(turn))));
    }
    item.push(')');
    let open = block_open(&t, block)?;
    if field(t.as_bytes(), open, "pinned").is_none() {
        t = super::ron_edit::set_field_at(&t, open, "pinned", "[]").map_err(|e| e.0)?;
    }
    let open = block_open(&t, block)?;
    let list = field(t.as_bytes(), open, "pinned").ok_or("нет pinned")?;
    insert_item_at(&t, list.start, usize::MAX, &item).map_err(|e| e.0)
}

/// Клетка сетки под точкой мира `p` (на этаже уже выбранной высоты).
pub(crate) fn cell_at(entry_at: [f32; 3], cell: [f32; 3], p: [f32; 3]) -> [i32; 2] {
    [
        ((p[0] - entry_at[0]) / cell[0]).floor() as i32,
        ((p[2] - entry_at[2]) / cell[2]).floor() as i32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Кб.9: смена набора меняет одну строку `kit`, остальное на месте; наборы склада
    /// и шахты находятся в папке сцен 3D.
    #[test]
    fn kit_switch_changes_one_line() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("blocks.rspace")).unwrap();
        let t = set_kit(&text, 0, "наборы/деревянная-шахта.rkit").unwrap();
        assert_eq!(entries(&t)[0].kit, "наборы/деревянная-шахта.rkit");
        assert_eq!(entries(&t)[0].floors, entries(&text)[0].floors);
        let changed = text.lines().zip(t.lines()).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 1);
        assert_eq!(text.lines().count(), t.lines().count());
        let kits = kit_files(&dir);
        assert!(
            kits.contains(&"наборы/бетонный-склад.rkit".to_owned()),
            "{kits:?}"
        );
        assert!(
            kits.contains(&"наборы/деревянная-шахта.rkit".to_owned()),
            "{kits:?}"
        );
    }

    #[test]
    fn pins_are_set_replaced_and_removed() {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/blocks.rspace"),
        )
        .unwrap();
        let t = set_pin(&text, 0, [1, 0, 1], Some(("опора", 90.0))).unwrap();
        let t = set_pin(&t, 0, [2, 0, 1], Some(("", 0.0))).unwrap();
        let p = &entries(&t)[0].pinned;
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].cell, p[0].piece.as_str(), p[0].turn),
            ([1, 0, 1], "опора", 90.0)
        );
        assert!(p[1].piece.is_empty());
        let t = set_pin(&t, 0, [1, 0, 1], Some(("плита", 0.0))).unwrap();
        let p = &entries(&t)[0].pinned;
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].piece, "плита");
        let t = set_pin(&t, 0, [1, 0, 1], None).unwrap();
        let t = set_pin(&t, 0, [2, 0, 1], None).unwrap();
        assert!(entries(&t)[0].pinned.is_empty());
    }

    #[test]
    fn stand_text_replaces_the_floors_of_one_block() {
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d/blocks.rspace"),
        )
        .unwrap();
        let t = stand_text(&text, 0, &[" #".into(), "##".into()]).unwrap();
        let e = entries(&t).remove(0);
        assert_eq!(e.floors.len(), 1);
        assert_eq!(e.floors[0].rows, vec![" #", "##"]);
        assert!(e.pinned.is_empty());
        assert_eq!(e.kit, entries(&text)[0].kit);
    }

    const SCENE: &str = "(\n    format: \"reyvec-space\",\n    version: 1,\n    // свет\n    materials: [(name: \"земля\", color: (0.3, 0.3, 0.3))],\n    objects: [],\n    blocks: [\n        (\n            kit: \"наборы/бетонный-склад.rkit\",\n            at: (0.0, 0.0, 0.0),\n            floors: [\n                (level: 0, rows: [\n                    \"###\",\n                    \"#.#\",\n                ]),\n            ],\n        ),\n    ],\n)\n";

    #[test]
    fn cells_change_only_their_rows_and_new_floors_appear() {
        let t = set_cells(
            SCENE,
            0,
            0,
            &[([1, 1], 'S'), ([4, 2], '.')],
            [1.0, 3.0, 1.0],
        )
        .unwrap();
        let e = &entries(&t)[0];
        assert_eq!(e.floors[0].rows, vec!["###", "#S#", "    ."]);
        assert!(t.contains("// свет"), "комментарий на месте");
        // Новый этаж — по порядку, после первого.
        let t = set_cells(&t, 0, 1, &[([0, 0], '.')], [1.0, 3.0, 1.0]).unwrap();
        let e = &entries(&t)[0];
        assert_eq!(e.floors.len(), 2);
        assert_eq!(
            (e.floors[1].level, e.floors[1].rows.clone()),
            (1, vec![".".to_owned()])
        );
        // Ластик до пустой строки: хвостовые пробелы и пустые строки уходят.
        let t = set_cells(&t, 0, 0, &[([4, 2], ' ')], [1.0, 3.0, 1.0]).unwrap();
        assert_eq!(entries(&t)[0].floors[0].rows, vec!["###", "#S#"]);
        reyvec_space::SpaceScene::parse(&t.replace("blocks: [", "blocks_off: [")).ok();
    }

    #[test]
    fn cells_left_of_the_grid_move_its_start() {
        let t = set_cells(SCENE, 0, 0, &[([-1, -2], 'P')], [1.0, 3.0, 1.0]).unwrap();
        let e = &entries(&t)[0];
        assert_eq!(e.at, [-1.0, 0.0, -2.0]);
        assert_eq!(e.floors[0].rows, vec!["P", "", " ###", " #.#"]);
    }

    #[test]
    fn rooms_slices_and_new_blocks() {
        let cells = room([0, 0], [3, 2], '#', '.');
        assert_eq!(cells.len(), 12);
        assert_eq!(cells.iter().filter(|(_, c)| *c == '.').count(), 2);
        let t = set_cells(SCENE, 0, 1, &fill([0, 0], [1, 0], '.'), [1.0, 3.0, 1.0]).unwrap();
        let cut = slice(&t, 0);
        let e = &entries(&cut)[0];
        assert_eq!(e.floors.len(), 1, "этаж 1 срезан");
        assert_eq!(entries(&t)[0].floors.len(), 2, "в самом тексте остался");
        let (t, i) = add_block(SCENE, "наборы/другой.rkit", [5.0, 0.0, 5.0]).unwrap();
        assert_eq!(i, 1);
        assert_eq!(entries(&t)[1].kit, "наборы/другой.rkit");
        let t = set_cells(&t, 1, 0, &[([0, 0], '#')], [1.0, 3.0, 1.0]).unwrap();
        assert_eq!(entries(&t)[1].floors[0].rows, vec!["#"]);
        let none = "(\n    format: \"reyvec-space\",\n    version: 1,\n    objects: [],\n)\n";
        let (t, i) = add_block(none, "к.rkit", [0.0; 3]).unwrap();
        assert_eq!((i, entries(&t).len()), (0, 1));
        assert_eq!(
            cell_at([1.0, 0.0, 1.0], [1.0, 3.0, 1.0], [0.5, 0.0, 3.2]),
            [-1, 2]
        );
    }

    /// Сцена-стенд склада: набор читается, у каждой буквы есть метка набора.
    #[test]
    fn warehouse_kit_has_labels_for_all_letters() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenes/3d"));
        let text = std::fs::read_to_string(dir.join("blocks.rspace")).unwrap();
        let e = &entries(&text)[0];
        let k = kit(Some(dir), e).unwrap();
        for rows in floors(e).values() {
            for c in rows.iter().flatten() {
                assert!(
                    *c == ' ' || k.labels.iter().any(|l| l.char.starts_with(*c)),
                    "{c}"
                );
            }
        }
    }

    /// Линия и круг для стройки: линия непрерывна и без лишних клеток, круг ровный,
    /// кольцо замкнуто.
    #[test]
    fn lines_and_circles_cover_cells_like_on_paper() {
        let l: Vec<[i32; 2]> = line([0, 0], [5, 2], '#').iter().map(|c| c.0).collect();
        assert_eq!(l.len(), 6);
        assert_eq!((l[0], l[5]), ([0, 0], [5, 2]));
        for w in l.windows(2) {
            assert!((w[1][0] - w[0][0]).abs() <= 1 && (w[1][1] - w[0][1]).abs() <= 1);
        }
        assert_eq!(line([3, 3], [3, 3], '#').len(), 1);
        // Круг радиусом 3: симметричен, середина и край внутри.
        let disc: Vec<[i32; 2]> = circle([0, 0], [3, 0], '.', true)
            .iter()
            .map(|c| c.0)
            .collect();
        for &[x, z] in &disc {
            for p in [[-x, z], [x, -z], [z, x]] {
                assert!(disc.contains(&p), "{p:?}");
            }
        }
        assert!(disc.contains(&[0, 0]) && disc.contains(&[3, 0]) && !disc.contains(&[4, 0]));
        let ring: Vec<[i32; 2]> = circle([0, 0], [3, 0], '#', false)
            .iter()
            .map(|c| c.0)
            .collect();
        assert!(!ring.contains(&[0, 0]) && ring.contains(&[3, 0]) && ring.contains(&[0, -3]));
        assert!(ring.len() < disc.len());
        // Кольцо замкнуто: от каждой клетки кольца дойти до соседней по кольцу.
        for &[x, z] in &ring {
            let n = ring
                .iter()
                .filter(|&&[a, b]| (a - x).abs() <= 1 && (b - z).abs() <= 1 && [a, b] != [x, z])
                .count();
            assert!(n >= 2, "{x} {z}");
        }
    }
}
