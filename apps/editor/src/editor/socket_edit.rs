//! Точки крепления (Фб.4, вариант «Тяни и прилипай»): правка поля `sockets` файла
//! модели прямо в тексте и где точки предметов сцены стоят в мире.
//!
//! В модели меняется только запись нужной точки: комментарии над другими точками и
//! отступы остаются. Деталь на точке — обычный предмет сцены с
//! `on: (object: "дом", socket: "дверь")`; её `at` и `turn` — сдвиг и поворот от точки.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use glam::{Mat3, Vec3};
use reyvec_sdf::shape_model::{self, Socket};
use reyvec_space::space_file::ObjectEntry;

use super::ron_edit::{EditError, fields, num, remove_span, skip_ws, value_end};
use super::shape_edit::{quoted, triple};
use super::space_edit;

/// Запись точки в тексте: имя и где что лежит (байты).
struct Entry {
    name: String,
    /// Начало ключа `"имя"`.
    start: usize,
    /// Значение `( … )`.
    value: std::ops::Range<usize>,
    /// Конец записи вместе с запятой за ней (если она есть).
    end: usize,
}

/// Скобка `{` поля `sockets` у самой модели. `None` — поля нет.
fn map_open(s: &[u8]) -> Result<Option<usize>, EditError> {
    let root = skip_ws(s, 0);
    if s.get(root) != Some(&b'(') {
        return Err(EditError(
            "файл модели должен начинаться со скобки «(»".into(),
        ));
    }
    let f = fields(s, root).ok_or_else(|| EditError("не разобрать поля модели".into()))?;
    match f.iter().find(|f| f.name == "sockets") {
        Some(m) if s.get(m.value.start) == Some(&b'{') => Ok(Some(m.value.start)),
        Some(_) => Err(EditError(
            "точки (sockets) пишут в фигурных скобках { }".into(),
        )),
        None => Ok(None),
    }
}

/// Записи точек по порядку.
fn entries(text: &str, open: usize) -> Result<Vec<Entry>, EditError> {
    let s = text.as_bytes();
    let bad = || EditError("не разобрать точки (sockets)".into());
    let mut out = Vec::new();
    let mut i = open + 1;
    loop {
        i = skip_ws(s, i);
        match s.get(i) {
            Some(b'}') => return Ok(out),
            Some(b'"') => {}
            _ => return Err(bad()),
        }
        let key_end = value_end(s, i).ok_or_else(bad)?;
        let name: String = ron::from_str(&text[i..key_end]).map_err(|_| bad())?;
        let colon = skip_ws(s, key_end);
        if s.get(colon) != Some(&b':') {
            return Err(bad());
        }
        let v = skip_ws(s, colon + 1);
        let v_end = value_end(s, v).ok_or_else(bad)?;
        let after = skip_ws(s, v_end);
        let end = if s.get(after) == Some(&b',') {
            after + 1
        } else {
            v_end
        };
        out.push(Entry {
            name,
            start: i,
            value: v..v_end,
            end,
        });
        i = end;
    }
}

/// Точки модели из текста её файла. Остальной файл может быть и с ошибкой: точки
/// читаются отдельно.
pub(crate) fn sockets(text: &str) -> BTreeMap<String, Socket> {
    let s = text.as_bytes();
    let Ok(Some(open)) = map_open(s) else {
        return BTreeMap::new();
    };
    let Some(end) = value_end(s, open) else {
        return BTreeMap::new();
    };
    ron::from_str(&text[open..end]).unwrap_or_default()
}

/// Значение точки для файла: поворот пишется, только если он есть.
fn socket_text(s: &Socket) -> String {
    let f = |v: [f32; 3]| triple(v.map(f64::from));
    if s.turn == [0.0; 3] {
        format!("(at: {})", f(s.at))
    } else {
        format!("(at: {}, turn: {})", f(s.at), f(s.turn))
    }
}

/// Отступ строки, в которой стоит байт `at` (пробелы перед ним).
fn indent_at(s: &[u8], at: usize) -> String {
    let line = s[..at]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1);
    s[line..at]
        .iter()
        .take_while(|c| matches!(c, b' ' | b'\t'))
        .map(|&c| c as char)
        .collect()
}

/// Точка `name` с местом и поворотом `socket`: есть — меняется её запись, нет —
/// добавляется в конец (поля `sockets` нет — оно появляется перед `shape`).
pub(crate) fn set_socket(text: &str, name: &str, socket: &Socket) -> Result<String, EditError> {
    let s = text.as_bytes();
    let value = socket_text(socket);
    let Some(open) = map_open(s)? else {
        let root = skip_ws(s, 0);
        let f = fields(s, root).ok_or_else(|| EditError("не разобрать поля модели".into()))?;
        let shape = f
            .iter()
            .find(|f| f.name == "shape")
            .ok_or_else(|| EditError("в модели нет поля shape".into()))?;
        let indent = indent_at(s, shape.name_start);
        let entry = format!("{indent}    {}: {value},", quoted(name));
        let block = format!("sockets: {{\n{entry}\n{indent}}},\n{indent}");
        let mut out = String::with_capacity(text.len() + block.len());
        out.push_str(&text[..shape.name_start]);
        out.push_str(&block);
        out.push_str(&text[shape.name_start..]);
        return Ok(out);
    };
    let list = entries(text, open)?;
    if let Some(e) = list.iter().find(|e| e.name == name) {
        return Ok(format!(
            "{}{value}{}",
            &text[..e.value.start],
            &text[e.value.end..]
        ));
    }
    let close = value_end(s, open).ok_or_else(|| EditError("не закрыты скобки точек".into()))? - 1;
    let (indent, comma) = match list.last() {
        Some(last) => (indent_at(s, last.start), last.end == last.value.end),
        None => (format!("{}    ", indent_at(s, open)), false),
    };
    // Новая запись — с новой строки за последней, перед закрывающей скобкой.
    let at = list.last().map_or(open + 1, |l| l.end);
    let mut out = String::with_capacity(text.len() + value.len() + 32);
    out.push_str(&text[..at]);
    if comma {
        out.push(',');
    }
    out.push('\n');
    out.push_str(&indent);
    out.push_str(&format!("{}: {value},", quoted(name)));
    if list.is_empty() {
        out.push('\n');
        out.push_str(&indent_at(s, open));
        out.push_str(&text[close..]);
    } else {
        out.push_str(&text[at..]);
    }
    Ok(out)
}

/// Новое имя точки `from` → `to`. Такое имя уже есть — ошибка с подсказкой.
pub(crate) fn rename_socket(text: &str, from: &str, to: &str) -> Result<String, EditError> {
    let to = to.trim();
    if to.is_empty() {
        return Err(EditError("у точки должно быть имя".into()));
    }
    let open = map_open(text.as_bytes())?.ok_or_else(|| EditError("в модели нет точек".into()))?;
    let list = entries(text, open)?;
    if from != to && list.iter().any(|e| e.name == to) {
        return Err(EditError(format!("точка «{to}» уже есть")));
    }
    let e = list
        .iter()
        .find(|e| e.name == from)
        .ok_or_else(|| EditError(format!("нет точки «{from}»")))?;
    let key_end = value_end(text.as_bytes(), e.start).unwrap_or(e.start);
    Ok(format!(
        "{}{}{}",
        &text[..e.start],
        quoted(to),
        &text[key_end..]
    ))
}

/// Убирает точку `name` вместе с её строкой. Последняя точка — уходит и поле `sockets`.
pub(crate) fn remove_socket(text: &str, name: &str) -> Result<String, EditError> {
    let s = text.as_bytes();
    let open = map_open(s)?.ok_or_else(|| EditError("в модели нет точек".into()))?;
    let list = entries(text, open)?;
    let e = list
        .iter()
        .find(|e| e.name == name)
        .ok_or_else(|| EditError(format!("нет точки «{name}»")))?;
    if list.len() == 1 {
        let root = skip_ws(s, 0);
        let f = fields(s, root).ok_or_else(|| EditError("не разобрать поля модели".into()))?;
        let m = f.iter().find(|f| f.name == "sockets").expect("поле есть");
        let after = skip_ws(s, m.value.end);
        let end = if s.get(after) == Some(&b',') {
            after + 1
        } else {
            m.value.end
        };
        return Ok(cut_line(text, m.name_start, end));
    }
    Ok(cut_line(text, e.start, e.end))
}

/// Вырезает `[start, end)`; если вокруг на строке ничего нет — строку целиком.
fn cut_line(text: &str, start: usize, end: usize) -> String {
    let s = text.as_bytes();
    let line = s[..start]
        .iter()
        .rposition(|&c| c == b'\n')
        .map_or(0, |p| p + 1);
    let only_ws_before = s[line..start].iter().all(|c| matches!(c, b' ' | b'\t'));
    let eol = s[end..].iter().position(|&c| c == b'\n').map(|p| end + p);
    match eol {
        Some(nl) if only_ws_before && s[end..nl].iter().all(|c| c.is_ascii_whitespace()) => {
            remove_span(text, line, nl + 1)
        }
        _ => remove_span(text, start, end),
    }
}

/// Свободное имя новой точки: «точка», «точка 2», …
pub(crate) fn new_name(taken: &BTreeMap<String, Socket>) -> String {
    let base = "точка";
    if !taken.contains_key(base) {
        return base.to_owned();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken.contains_key(n))
        .unwrap_or_default()
}

/// Поворот точки или предмета (градусы X, Y, Z, как в движке).
pub(crate) fn rotation(turn: [f32; 3]) -> Mat3 {
    reyvec_sdf::shape3d::rotation(turn)
}

/// Точки моделей с диска: файл → (время правки, точки).
type SocketCache = HashMap<PathBuf, (Option<SystemTime>, BTreeMap<String, Socket>)>;

thread_local! {
    static MODEL_SOCKETS: RefCell<SocketCache> = RefCell::new(HashMap::new());
}

/// Точки модели `model` сцены из папки `dir` (файл с диска, пока не поменялся — из памяти).
pub(crate) fn model_sockets(dir: &Path, model: &str) -> BTreeMap<String, Socket> {
    let Ok(path) = shape_model::model_path(dir, model) else {
        return BTreeMap::new();
    };
    let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    MODEL_SOCKETS.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((t, s)) = c.get(&path)
            && *t == time
        {
            return s.clone();
        }
        let s = std::fs::read_to_string(&path)
            .map(|t| sockets(&t))
            .unwrap_or_default();
        c.insert(path, (time, s.clone()));
        s
    })
}

/// Точка предмета сцены в мире.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    /// Имя предмета с моделью.
    pub object: String,
    /// Имя точки.
    pub socket: String,
    pub at: Vec3,
    /// Поворот точки в мире: её ось +Z — куда смотрит деталь.
    pub rot: Mat3,
}

/// Все точки предметов сцены (первого уровня, с `Use` модели), уже в мире: предмет на
/// чужой точке стоит там, куда она его ставит.
pub(crate) fn scene_sockets(text: &str, dir: &Path) -> Vec<Placed> {
    let objects: Vec<ObjectEntry> = space_edit::objects(text).into_iter().flatten().collect();
    let by_name: HashMap<&str, &ObjectEntry> =
        objects.iter().map(|o| (o.name.as_str(), o)).collect();
    let model = |o: &ObjectEntry| match &o.shape {
        reyvec_sdf::Shape3::Use { model, .. } => Some(model.clone()),
        _ => None,
    };
    // Место и поворот предмета в мире: по цепочке точек, не глубже 8 шагов.
    let place = |o: &ObjectEntry| -> (Vec3, Mat3) {
        let mut chain = vec![o];
        while let Some(on) = &chain.last().expect("есть").on {
            match by_name.get(on.object.as_str()) {
                Some(p) if chain.len() <= 8 && !chain.iter().any(|c| c.name == p.name) => {
                    chain.push(p)
                }
                _ => break,
            }
        }
        let root = chain.last().expect("есть");
        let (mut at, mut turn) = (root.at, root.turn);
        for w in chain.windows(2).rev() {
            let (child, parent) = (w[0], w[1]);
            let Some(on) = &child.on else { continue };
            let Some(s) = model(parent).and_then(|m| model_sockets(dir, &m).remove(&on.socket))
            else {
                break;
            };
            (at, turn) = s.place(at, turn, child.at, child.turn);
        }
        (Vec3::from(at), rotation(turn))
    };
    let mut out = Vec::new();
    for o in &objects {
        let Some(m) = model(o) else { continue };
        let list = model_sockets(dir, &m);
        if list.is_empty() {
            continue;
        }
        let (at, rot) = place(o);
        for (name, s) in list {
            out.push(Placed {
                object: o.name.clone(),
                socket: name,
                at: at + rot * Vec3::from(s.at),
                rot: rot * rotation(s.turn),
            });
        }
    }
    out
}

/// Новый предмет-копия модели `model`, стоящий на точке `socket` предмета `object`.
pub(crate) fn add_on_socket(
    text: &str,
    model: &str,
    object: &str,
    socket: &str,
) -> Result<(String, usize), EditError> {
    let (t, i) = space_edit::add_model(text, model, [0.0; 3])?;
    let on = format!("(object: {}, socket: {})", quoted(object), quoted(socket));
    let t = super::ron_edit::set_item_field(&t, &[], "objects", i, "on", &on)?;
    Ok((t, i))
}

/// Число для подписи: как в файле.
pub(crate) fn label(v: f32) -> String {
    num(f64::from(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r#"(
    format: "reyvec-shape",
    version: 1,
    sockets: {
        // Дверь.
        "дверь": (at: (0.0, 0.0, 1.5)),
        "окно": (at: (1.0, 1.5, 1.5), turn: (0.0, 90.0, 0.0)),
    },
    shape: Box(size: (1.0, 1.0, 1.0)),
)
"#;

    #[test]
    fn sockets_are_read_moved_added_renamed_and_removed_in_place() {
        let s = sockets(MODEL);
        assert_eq!(s.len(), 2);
        assert_eq!(s["окно"].turn, [0.0, 90.0, 0.0]);
        // Сдвиг меняет только запись точки: комментарий над дверью остаётся.
        let moved = Socket {
            at: [0.0, 0.25, 1.5],
            turn: [0.0; 3],
        };
        let t = set_socket(MODEL, "дверь", &moved).unwrap();
        assert!(t.contains("// Дверь."));
        assert_eq!(sockets(&t)["дверь"], moved);
        assert!(shape_model::ModelFile::parse(&t).is_ok());
        let t = set_socket(&t, "фонарь", &Socket::default()).unwrap();
        assert_eq!(sockets(&t).len(), 3);
        assert!(shape_model::ModelFile::parse(&t).is_ok(), "{t}");
        let t = rename_socket(&t, "фонарь", "лампа").unwrap();
        assert!(sockets(&t).contains_key("лампа"));
        assert!(rename_socket(&t, "лампа", "дверь").is_err());
        let t = remove_socket(&t, "лампа").unwrap();
        let t = remove_socket(&t, "окно").unwrap();
        let t = remove_socket(&t, "дверь").unwrap();
        assert!(!t.contains("sockets"), "{t}");
        let file = shape_model::ModelFile::parse(&t).unwrap();
        assert!(file.sockets.is_empty());
    }

    #[test]
    fn first_socket_makes_the_field_before_shape() {
        let plain = "(\n    format: \"reyvec-shape\",\n    version: 1,\n    shape: Sphere(radius: 1.0),\n)\n";
        let t = set_socket(
            plain,
            &new_name(&BTreeMap::new()),
            &Socket {
                at: [0.0, 1.0, 0.0],
                turn: [0.0; 3],
            },
        )
        .unwrap();
        assert!(
            t.contains(
                "    sockets: {\n        \"точка\": (at: (0.0, 1.0, 0.0)),\n    },\n    shape:"
            ),
            "{t}"
        );
        let file = shape_model::ModelFile::parse(&t).unwrap();
        assert_eq!(file.sockets["точка"].at, [0.0, 1.0, 0.0]);
        let mut taken = file.sockets.clone();
        assert_eq!(new_name(&taken), "точка 2");
        taken.insert("точка 2".into(), Socket::default());
        assert_eq!(new_name(&taken), "точка 3");
    }

    #[test]
    fn scene_sockets_follow_turned_houses_and_details_on_sockets() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = std::fs::read_to_string(dir.join("sockets.rspace")).unwrap();
        let all = scene_sockets(&text, &dir);
        assert!(!all.is_empty());
        // Каждая точка из файла модели домика есть у каждого домика сцены.
        let house = model_sockets(&dir, "детали/домик");
        assert_eq!(house.len(), 5);
        let objects: Vec<ObjectEntry> = space_edit::objects(&text).into_iter().flatten().collect();
        for o in objects.iter().filter(|o| {
            matches!(&o.shape, reyvec_sdf::Shape3::Use { model, .. } if model == "детали/домик")
        }) {
            for (name, s) in &house {
                let p = all
                    .iter()
                    .find(|p| p.object == o.name && &p.socket == name)
                    .expect("точка домика");
                let want = Vec3::from(o.at) + rotation(o.turn) * Vec3::from(s.at);
                assert!(p.at.distance(want) < 1e-4, "{} {name}", o.name);
            }
        }
        // Новый предмет на точке читается движком и стоит там же, где точка.
        let door = all.iter().find(|p| p.socket == "дверь").unwrap().clone();
        let (t, i) = add_on_socket(&text, "детали/дверь", &door.object, "дверь").unwrap();
        let objects: Vec<ObjectEntry> = space_edit::objects(&t).into_iter().flatten().collect();
        let on = objects[i].on.as_ref().expect("на точке");
        assert_eq!(
            (on.object.as_str(), on.socket.as_str()),
            (door.object.as_str(), "дверь")
        );
    }
}
