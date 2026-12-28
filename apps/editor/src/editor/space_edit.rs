//! Правки файла сцены 3D (М.8б) прямо в тексте: новый предмет, лампы, материалы.
//! Как и правки моделей (`shape_edit`), меняется только нужное место: комментарии и
//! отступы остаются.
//!
//! Цвета редактор пишет как `"#rrggbb"` (так их видит человек в палитре); числа 0…1 в
//! файле тоже читаются, но после правки цвета становятся записью `"#rrggbb"`.

use std::path::Path;

use reyvec_space::space_file::{
    Arena3Entry, Camera3Entry, Color3, LampEntry, MaterialEntry, MeshEntry,
};

use super::ron_edit::{
    EditError, fields, insert_item, insert_item_at, items, num, remove_item, remove_span,
    set_field_at, set_item_field, skip_ws, value_end,
};
use super::shape_edit::{self, quoted, triple};

/// Материал, которого нет в сцене: для первого предмета пустой сцены.
const FALLBACK: &str = "серый";

/// Элементы списка `field` у самой сцены: текст каждого.
fn list<'a>(text: &'a str, field: &str) -> Vec<&'a str> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let Some(f) = fields(s, root).and_then(|f| f.into_iter().find(|f| f.name == field)) else {
        return Vec::new();
    };
    if s.get(f.value.start) != Some(&b'[') {
        return Vec::new();
    }
    items(s, f.value.start)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|it| Some(&text[it..value_end(s, it)?]))
        .collect()
}

/// Запись сцены, как её читает движок: поле-«может быть» пишут и без `Some(…)`
/// (`solid: (matter: "pine")`).
fn read<T: serde::de::DeserializeOwned>(t: &str) -> Option<T> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(t)
        .ok()
}

/// Материалы сцены по порядку (`None` — запись не читается).
pub(crate) fn materials(text: &str) -> Vec<Option<MaterialEntry>> {
    list(text, "materials").into_iter().map(read).collect()
}

/// Предметы сцены первого уровня по порядку (`None` — запись не читается).
pub(crate) fn objects(text: &str) -> Vec<Option<reyvec_space::space_file::ObjectEntry>> {
    list(text, "objects").into_iter().map(read).collect()
}

/// Лампы сцены по порядку (`None` — запись не читается).
pub(crate) fn lamps(text: &str) -> Vec<Option<LampEntry>> {
    list(text, "lamps").into_iter().map(read).collect()
}

/// Сплошной материал (Matsynth, решение 0028) у материала `i`: `matter` — имя из
/// `reyvec_sdf::solid_material::matter_names`, пусто — убрать (останется простой цвет).
/// Остальные поля записи (кусок, огонь, вода) остаются, меняется только имя.
pub(crate) fn set_solid_matter(text: &str, i: usize, matter: &str) -> Result<String, EditError> {
    if matter.is_empty() {
        return set_material(text, i, "solid", "None");
    }
    match solid_open(text, i) {
        Some(open) => set_field_at(text, open, "matter", &quoted(matter)),
        None => set_material(text, i, "solid", &format!("(matter: {})", quoted(matter))),
    }
}

/// Поля сплошного материала, которых у почвы нет (Мт.5): она всегда в мире.
const NOT_EARTH: [&str; 8] = [
    "face", "cut", "along", "on", "center", "size", "tint", "burn",
];

/// Почва (Мт.5) или строительный материал Matsynth у материала `i`: `earth` — имя из
/// `reyvec_sdf::solid_material::earth_names`. У почвы пишется `source: Earth`, поля
/// куска и огня убираются; обратно к строительному — убираются `source` и `cover`.
pub(crate) fn set_solid_kind(
    text: &str,
    i: usize,
    matter: &str,
    earth: bool,
) -> Result<String, EditError> {
    let mut t = set_solid_matter(text, i, matter)?;
    if earth {
        t = set_solid(&t, i, "source", "Earth")?;
    }
    let drop: &[&str] = if earth {
        &NOT_EARTH
    } else {
        &["source", "cover"]
    };
    for f in drop {
        let Some(open) = solid_open(&t, i) else { break };
        let s = t.as_bytes();
        let found = fields(s, open)
            .unwrap_or_default()
            .into_iter()
            .find(|x| x.name == *f);
        if let Some(x) = found {
            t = crate::editor::ron_edit::remove_span(&t, x.name_start, x.value.end);
        }
    }
    Ok(t)
}

/// Поле `field` записи `solid` материала `i` (у материала уже есть сплошной материал).
pub(crate) fn set_solid(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    let open = solid_open(text, i).ok_or_else(|| EditError("у материала нет сплошного".into()))?;
    set_field_at(text, open, field, value)
}

/// Скобка записи `solid` материала `i` (`solid: (…)` или `solid: Some((…))`).
fn solid_open(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let f = fields(s, root)?
        .into_iter()
        .find(|f| f.name == "materials")?;
    let it = *items(s, f.value.start)?.get(i)?;
    let solid = fields(s, it)?.into_iter().find(|f| f.name == "solid")?;
    let mut at = solid.value.start;
    if text[at..].starts_with("Some") {
        at = skip_ws(s, at + 4);
        at = skip_ws(s, at + 1);
    }
    (s.get(at) == Some(&b'(')).then_some(at)
}

/// Путь к файлу `to` от папки `dir` через `/` (с `..`, если файл выше): так сцена
/// называет модели и скрипты.
pub(crate) fn relative(dir: &Path, to: &Path) -> Option<String> {
    let dir = dir.canonicalize().ok()?;
    let to = to.canonicalize().ok()?;
    let a: Vec<_> = dir.components().collect();
    let b: Vec<_> = to.components().collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same == 0 {
        return None;
    }
    let mut parts: Vec<String> = vec!["..".into(); a.len() - same];
    parts.extend(
        b[same..]
            .iter()
            .map(|c| c.as_os_str().to_string_lossy().into_owned()),
    );
    Some(parts.join("/"))
}

/// Скобка записи предмета `i` в списке `objects`.
pub(crate) fn object_open(text: &str, i: usize) -> Option<usize> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let f = fields(s, root)?.into_iter().find(|f| f.name == "objects")?;
    let mut at = *items(s, f.value.start)?.get(i)?;
    // `Box(…)`-подобная запись: имя, а за ним скобки.
    while at < s.len() && s[at] != b'(' {
        at += 1;
    }
    Some(at)
}

/// Дать предмету `i` поведение-скрипт `file` (путь от папки сцены, Ур.7): в конец его
/// `behaviours`. У предмета старая запись `script` — ошибка, чтобы не стало двух.
pub(crate) fn add_behaviour(text: &str, i: usize, file: &str) -> Result<String, EditError> {
    let open = object_open(text, i).ok_or_else(|| EditError(format!("нет предмета №{}", i + 1)))?;
    let s = text.as_bytes();
    let f = fields(s, open).ok_or_else(|| EditError("не разобрать предмет".into()))?;
    if f.iter().any(|f| f.name == "script") {
        return Err(EditError(
            "у предмета уже есть скрипт старой записью script: замените её в файле".into(),
        ));
    }
    let item = format!("(file: {})", quoted(file));
    match f.iter().find(|f| f.name == "behaviours") {
        Some(b) if s.get(b.value.start) == Some(&b'[') => {
            insert_item_at(text, b.value.start, usize::MAX, &item)
        }
        Some(_) => Err(EditError("behaviours должен быть списком [ ]".into())),
        None => set_field_at(text, open, "behaviours", &format!("[{item}]")),
    }
}

/// Новая модель из файла glTF (`file` — путь от папки сцены) на месте `at` (Ур.7).
pub(crate) fn add_mesh(text: &str, file: &str, at: [f64; 3]) -> Result<(String, usize), EditError> {
    let stem = file.rsplit('/').next().unwrap_or(file);
    let name = stem.rsplit_once('.').map_or(stem, |(n, _)| n);
    let index = meshes(text).len();
    let item = format!(
        "(name: {}, mesh: Model(file: {}), at: {})",
        quoted(name),
        quoted(file),
        triple(at)
    );
    insert_item(text, &[], "meshes", usize::MAX, &item).map(|t| (t, index))
}

/// Новый монитор (заготовка уровня, `Monitor`) с экраном `ui` (пусто — выключен) на
/// месте `at`: стоит подставкой на том, что под ним. Ответ — текст и номер модели.
pub(crate) fn add_monitor(
    text: &str,
    ui: &str,
    at: [f64; 3],
) -> Result<(String, usize), EditError> {
    let taken: Vec<String> = meshes(text).into_iter().flatten().map(|m| m.name).collect();
    let index = meshes(text).len();
    let item = format!(
        "(name: {}, at: {}, mesh: {})",
        quoted(&unique("Монитор", &taken)),
        triple(at),
        monitor_text(&Monitor::new(ui))
    );
    insert_item(text, &[], "meshes", usize::MAX, &item).map(|t| (t, index))
}

/// Монитор уровня, как его видит инспектор: экран, размер стекла и подставка
/// (остальное — как в файле).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Monitor {
    pub ui: String,
    pub size: [f32; 2],
    pub pixels: [u32; 2],
    pub glow: f32,
    pub stand: bool,
    /// Один живой экран на все общие мониторы с этим экраном.
    pub shared: bool,
}

impl Monitor {
    fn new(ui: &str) -> Self {
        Self {
            ui: ui.to_owned(),
            size: [0.6, 0.34],
            pixels: [0, 0],
            glow: 1.0,
            stand: true,
            shared: false,
        }
    }

    /// Монитор из формы модели (`None` — модель не монитор).
    pub(crate) fn of(mesh: &reyvec_sdf::mesh3d::Mesh3) -> Option<Self> {
        match mesh {
            reyvec_sdf::mesh3d::Mesh3::Monitor {
                ui,
                size,
                pixels,
                glow,
                stand,
                shared,
            } => Some(Self {
                ui: ui.clone(),
                size: *size,
                pixels: *pixels,
                glow: *glow,
                stand: *stand,
                shared: *shared,
            }),
            _ => None,
        }
    }
}

/// Форма монитора текстом RON: пишется только то, что не как обычно.
pub(crate) fn monitor_text(m: &Monitor) -> String {
    let mut parts = vec![format!("ui: {}", quoted(&m.ui))];
    if m.size != [0.6, 0.34] {
        parts.push(format!(
            "size: ({}, {})",
            num(f64::from(m.size[0])),
            num(f64::from(m.size[1]))
        ));
    }
    if m.pixels != [0, 0] {
        parts.push(format!("pixels: ({}, {})", m.pixels[0], m.pixels[1]));
    }
    if m.glow != 1.0 {
        parts.push(format!("glow: {}", num(f64::from(m.glow))));
    }
    if !m.stand {
        parts.push("stand: false".into());
    }
    if m.shared {
        parts.push("shared: true".into());
    }
    format!("Monitor({})", parts.join(", "))
}

/// Экраны, которые видит сцена из папки `scene_dir`: папка `ui` проекта (ближайшая
/// сверху папка с `project.ron`), а вне проекта — ближайшая сверху папка `ui` (так
/// экран ищет песочница).
pub(crate) fn screens_for_scene(scene_dir: &Path) -> Vec<String> {
    match super::world_screens::ui_dir_for(scene_dir) {
        Some(ui) => project_screens(ui.parent().unwrap_or(&ui)),
        None => Vec::new(),
    }
}

/// Экраны проекта для монитора: файлы `ui/**/*.rui` в папке проекта `root` — путь от
/// папки `ui` без `.rui` (так их называет `Monitor(ui: …)`), по алфавиту.
pub(crate) fn project_screens(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, base: &Path, out: &mut Vec<String>) {
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for e in list.flatten() {
            let p = e.path();
            let hidden = p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'));
            if hidden {
                continue;
            }
            if p.is_dir() {
                walk(&p, base, out);
            } else if p.extension().is_some_and(|x| x == "rui")
                && let Ok(rel) = p.with_extension("").strip_prefix(base)
            {
                let name: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.push(name.join("/"));
            }
        }
    }
    let base = root.join("ui");
    let mut out = Vec::new();
    walk(&base, &base, &mut out);
    out.sort();
    out
}

/// Модели сцены по порядку (`meshes`, Ур.3; `None` — запись не читается). Поле-«может
/// быть» в записи пишут и без `Some(…)`, как читает движок.
pub(crate) fn meshes(text: &str) -> Vec<Option<MeshEntry>> {
    list(text, "meshes").into_iter().map(read).collect()
}

/// Поле `field` модели `i` (значение уже текстом RON).
pub(crate) fn set_mesh(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "meshes", i, field, value)
}

/// Место модели `i`.
pub(crate) fn move_mesh(text: &str, i: usize, at: [f64; 3]) -> Result<String, EditError> {
    set_mesh(text, i, "at", &triple(at))
}

pub(crate) fn remove_mesh(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "meshes", i)
}

/// Скобка записи героя (`hero: (…)` или `hero: Some((…))`).
fn hero_open(text: &str) -> Option<usize> {
    let s = text.as_bytes();
    let root = skip_ws(s, 0);
    let f = fields(s, root)?.into_iter().find(|f| f.name == "hero")?;
    let mut at = f.value.start;
    if text[at..].starts_with("Some") {
        at = skip_ws(s, at + 4);
        if s.get(at) != Some(&b'(') {
            return None;
        }
        at = skip_ws(s, at + 1);
    }
    (s.get(at) == Some(&b'(')).then_some(at)
}

/// Где стоит герой сцены 3D в начале (`hero.at`), если герой есть.
pub(crate) fn hero_at(text: &str) -> Option<[f32; 3]> {
    let open = hero_open(text)?;
    let s = text.as_bytes();
    let f = fields(s, open)?.into_iter().find(|f| f.name == "at")?;
    ron::from_str::<(f32, f32, f32)>(&text[f.value.clone()])
        .ok()
        .map(|(x, y, z)| [x, y, z])
}

/// Поставить героя в начале на место `at`.
pub(crate) fn move_hero(text: &str, at: [f64; 3]) -> Result<String, EditError> {
    let open = hero_open(text).ok_or_else(|| EditError("в сцене нет героя".into()))?;
    set_field_at(text, open, "at", &triple(at))
}

/// Цвет для палитры (sRGB, байты).
pub(crate) fn srgb(c: &Color3) -> [u8; 3] {
    let lin = c.linear().unwrap_or([0.5; 3]);
    lin.map(|v| {
        let v = v.clamp(0.0, 1.0);
        let s = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0).round() as u8
    })
}

/// Цвет для файла: `"#rrggbb"`.
pub(crate) fn hex(c: [u8; 3]) -> String {
    format!("\"#{:02x}{:02x}{:02x}\"", c[0], c[1], c[2])
}

/// Имя, которого ещё нет среди `taken`: `base`, `base 2`, `base 3`…
fn unique(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_owned();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken.iter().any(|t| t == n))
        .unwrap_or_default()
}

/// Имена предметов сцены.
fn object_names(text: &str) -> Vec<String> {
    shape_edit::parse(text)
        .map(|r| r.children.into_iter().filter_map(|c| c.name).collect())
        .unwrap_or_default()
}

/// Материал для нового предмета: первый материал сцены без сетки (сетка — у пола). В
/// сцене нет материалов — появляется серый.
fn default_material(text: &str) -> Result<(String, String), EditError> {
    let all = materials(text);
    let pick = all
        .iter()
        .flatten()
        .find(|m| !m.grid)
        .or_else(|| all.iter().flatten().next());
    if let Some(m) = pick {
        return Ok((text.to_owned(), m.name.clone()));
    }
    let t = insert_item(
        text,
        &[],
        "materials",
        usize::MAX,
        &format!("(name: {}, color: \"#9a9a9a\")", quoted(FALLBACK)),
    )?;
    Ok((t, FALLBACK.to_owned()))
}

/// Новый предмет в конце списка `objects`: имя (с номером, если такое уже есть), форма
/// текстом и место. Ответ — текст и номер предмета.
pub(crate) fn add_object(
    text: &str,
    name: &str,
    shape: &str,
    at: [f64; 3],
) -> Result<(String, usize), EditError> {
    let (text, material) = default_material(text)?;
    let name = unique(name, &object_names(&text));
    let count = shape_edit::parse(&text)?.children.len();
    let item = format!(
        "(name: {}, material: {}, at: {},\n    shape: {shape})",
        quoted(&name),
        quoted(&material),
        triple(at),
    );
    let t = insert_item(&text, &[], "objects", usize::MAX, &item)?;
    Ok((t, count))
}

/// Как модель из файла `path` называется в `Use` сцены, лежащей в папке `dir`: путь
/// внутри `dir/models` без окончания. `None` — модель не из папки моделей этой сцены.
pub(crate) fn model_for_scene(dir: &Path, path: &Path) -> Option<String> {
    let (root, name) = super::shapes::model_of(path)?;
    let same = match (root.canonicalize(), dir.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => root == dir,
    };
    same.then_some(name)
}

/// Предмет-копия модели `model` на месте `at`; имя — последнее слово пути модели.
pub(crate) fn add_model(
    text: &str,
    model: &str,
    at: [f64; 3],
) -> Result<(String, usize), EditError> {
    let name = model.rsplit('/').next().unwrap_or(model);
    add_object(text, name, &format!("Use(model: {})", quoted(model)), at)
}

/// Новая лампа на месте `at`: тёплый свет средней силы.
pub(crate) fn add_lamp(text: &str, at: [f64; 3]) -> Result<String, EditError> {
    insert_item(
        text,
        &[],
        "lamps",
        usize::MAX,
        &format!(
            "(at: {}, color: \"#fff0dc\", power: 4.0, range: 6.0)",
            triple(at)
        ),
    )
}

/// Поле `field` лампы `i` (значение уже текстом RON).
pub(crate) fn set_lamp(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "lamps", i, field, value)
}

/// Место лампы `i`.
pub(crate) fn move_lamp(text: &str, i: usize, at: [f64; 3]) -> Result<String, EditError> {
    set_lamp(text, i, "at", &triple(at))
}

pub(crate) fn remove_lamp(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "lamps", i)
}

/// Камеры уровня по порядку (Кам.2; `None` — запись не читается).
pub(crate) fn cameras(text: &str) -> Vec<Option<Camera3Entry>> {
    list(text, "cameras").into_iter().map(read).collect()
}

/// Новая камера уровня с местом `eye` и взглядом на `look_at` (Кам.2): имя «Камера»,
/// «Камера 2»… Ответ — текст и номер новой камеры.
pub(crate) fn add_camera(
    text: &str,
    eye: [f64; 3],
    look_at: [f64; 3],
) -> Result<(String, usize), EditError> {
    let all = cameras(text);
    let taken: Vec<String> = all.iter().flatten().map(|c| c.name.clone()).collect();
    let name = unique("Камера", &taken);
    let t = insert_item(
        text,
        &[],
        "cameras",
        usize::MAX,
        &format!(
            "(name: {}, eye: {}, look_at: {})",
            quoted(&name),
            triple(eye),
            triple(look_at)
        ),
    )?;
    Ok((t, all.len()))
}

/// Поле `field` камеры `i` (значение уже текстом RON).
pub(crate) fn set_camera(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "cameras", i, field, value)
}

/// Камеру `i` переносят целиком: глаз встаёт в `eye`, точка взгляда сдвигается так же —
/// камера смотрит в ту же сторону.
pub(crate) fn move_camera(text: &str, i: usize, eye: [f64; 3]) -> Result<String, EditError> {
    let Some(Some(c)) = cameras(text).get(i).cloned() else {
        return Err(EditError("камера не читается: правьте файл".into()));
    };
    let d: [f64; 3] = std::array::from_fn(|k| eye[k] - f64::from(c.eye[k]));
    let look: [f64; 3] = std::array::from_fn(|k| f64::from(c.look_at[k]) + d[k]);
    let t = set_camera(text, i, "eye", &triple(eye))?;
    set_camera(&t, i, "look_at", &triple(rounded_f64(look)))
}

/// Зона камеры `i`: коробка с серединой `at` и размерами `size`; `None` — без зоны.
pub(crate) fn set_camera_zone(
    text: &str,
    i: usize,
    zone: Option<([f64; 3], [f64; 3])>,
) -> Result<String, EditError> {
    let value = match zone {
        Some((at, size)) => format!("(at: {}, size: {})", triple(at), triple(size)),
        None => "None".to_owned(),
    };
    set_camera(text, i, "zone", &value)
}

pub(crate) fn remove_camera(text: &str, i: usize) -> Result<String, EditError> {
    remove_item(text, &[], "cameras", i)
}

/// Округлить до миллиметра, как места из окна ([`rounded`]).
fn rounded_f64(v: [f64; 3]) -> [f64; 3] {
    v.map(|x| (x * 1000.0).round() / 1000.0)
}

/// Новый материал с именем, которого ещё нет. Ответ — текст и имя.
pub(crate) fn add_material(text: &str) -> Result<(String, String), EditError> {
    let taken: Vec<String> = materials(text)
        .into_iter()
        .flatten()
        .map(|m| m.name)
        .collect();
    let name = unique("материал", &taken);
    let t = insert_item(
        text,
        &[],
        "materials",
        usize::MAX,
        &format!("(name: {}, color: \"#b0a090\")", quoted(&name)),
    )?;
    Ok((t, name))
}

/// Поле `field` материала `i` (значение уже текстом RON).
pub(crate) fn set_material(
    text: &str,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    set_item_field(text, &[], "materials", i, field, value)
}

/// Свечение материала (0 — не светится).
pub(crate) fn set_glow(text: &str, i: usize, glow: f64) -> Result<String, EditError> {
    set_material(text, i, "glow", &num(glow.max(0.0)))
}

/// Сетка на материале (как у пола).
pub(crate) fn set_grid(text: &str, i: usize, grid: bool) -> Result<String, EditError> {
    set_material(text, i, "grid", if grid { "true" } else { "false" })
}

/// Сколько предметов красит материал `name`.
pub(crate) fn uses_of(text: &str, name: &str) -> usize {
    shape_edit::parse(text)
        .map(|r| {
            r.children
                .iter()
                .filter(|c| {
                    shape_edit::read_string(text, c.moved, "material").as_deref() == Some(name)
                })
                .count()
        })
        .unwrap_or(0)
}

/// Убрать материал `i`: нельзя, пока им покрашен хоть один предмет.
pub(crate) fn remove_material(text: &str, i: usize) -> Result<String, EditError> {
    let all = materials(text);
    let name = all
        .get(i)
        .and_then(|m| m.as_ref().map(|m| m.name.clone()))
        .ok_or_else(|| EditError(format!("нет материала №{}", i + 1)))?;
    let n = uses_of(text, &name);
    if n > 0 {
        return Err(EditError(format!(
            "материалом «{name}» покрашено предметов: {n}. Сначала смените им материал"
        )));
    }
    remove_item(text, &[], "materials", i)
}

/// Переименовать материал `i`: предметы, покрашенные им, получают новое имя.
pub(crate) fn rename_material(text: &str, i: usize, new: &str) -> Result<String, EditError> {
    let new = new.trim();
    if new.is_empty() {
        return Err(EditError("у материала должно быть имя".into()));
    }
    let all = materials(text);
    let old = all
        .get(i)
        .and_then(|m| m.as_ref().map(|m| m.name.clone()))
        .ok_or_else(|| EditError(format!("нет материала №{}", i + 1)))?;
    if old == new {
        return Ok(text.to_owned());
    }
    if all.iter().flatten().any(|m| m.name == new) {
        return Err(EditError(format!("материал «{new}» уже есть")));
    }
    let mut t = set_material(text, i, "name", &quoted(new))?;
    // Предметы по одному: после каждой правки места в тексте сдвигаются.
    loop {
        let root = shape_edit::parse(&t)?;
        let Some(o) = root.children.iter().find_map(|c| {
            (shape_edit::read_string(&t, c.moved, "material").as_deref() == Some(old.as_str()))
                .then_some(c.moved)
                .flatten()
        }) else {
            return Ok(t);
        };
        t = set_field_at(&t, o, "material", &quoted(new))?;
    }
}

/// Точка, где луч `origin + dir·t` встречает пол (плоскость y = 0) не дальше `far`.
pub(crate) fn on_floor(origin: glam::Vec3, dir: glam::Vec3, far: f32) -> Option<glam::Vec3> {
    if dir.y.abs() < 1e-6 {
        return None;
    }
    let t = -origin.y / dir.y;
    (t > 0.0 && t <= far).then(|| origin + dir * t)
}

/// Точка в метрах, округлённая до миллиметра (для файла).
pub(crate) fn rounded(p: glam::Vec3) -> [f64; 3] {
    p.to_array()
        .map(|v| (f64::from(v) * 1000.0).round() / 1000.0)
}

/// Роль предмета в игре (Жн.27): «Место» (`spot`) или враг/NPC (`npc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Spot,
    Npc,
}

impl Role {
    pub(crate) fn field(self) -> &'static str {
        match self {
            Role::Spot => "spot",
            Role::Npc => "npc",
        }
    }

    /// Что ставится кнопкой «+»: «Место» с подсказкой, враг, который идёт за героем.
    fn fresh(self) -> &'static str {
        match self {
            Role::Spot => "(say: \"Осмотреть\", look: \"\")",
            Role::Npc => "(act: Follow)",
        }
    }
}

/// Скобка роли у предмета со скобкой `o`; `None` — роли нет.
pub(crate) fn role(text: &str, o: usize, r: Role) -> Option<usize> {
    let s = text.as_bytes();
    let f = fields(s, o)?;
    let v = f.iter().find(|f| f.name == r.field())?.value.start;
    (s.get(v) == Some(&b'(')).then_some(v)
}

/// Дать предмету роль (уже есть — текст как был).
pub(crate) fn add_role(text: &str, o: usize, r: Role) -> Result<String, EditError> {
    if role(text, o, r).is_some() {
        return Ok(text.to_owned());
    }
    set_field_at(text, o, r.field(), r.fresh())
}

/// Поле `sub` роли (`say`, `speed`…): значение уже в записи RON.
pub(crate) fn set_role_field(
    text: &str,
    o: usize,
    r: Role,
    sub: &str,
    value: &str,
) -> Result<String, EditError> {
    let open =
        role(text, o, r).ok_or_else(|| EditError(format!("у предмета нет {}", r.field())))?;
    set_field_at(text, open, sub, value)
}

/// Убрать роль у предмета.
pub(crate) fn remove_role(text: &str, o: usize, r: Role) -> Result<String, EditError> {
    let s = text.as_bytes();
    let f = fields(s, o).ok_or_else(|| EditError("не разобрать поля предмета".into()))?;
    Ok(match f.iter().find(|f| f.name == r.field()) {
        Some(found) => remove_span(text, found.name_start, found.value.end),
        None => text.to_owned(),
    })
}

/// Арена предмета (Жн.17 в 3D), если она есть и читается.
pub(crate) fn arena(text: &str, o: usize) -> Option<Arena3Entry> {
    let s = text.as_bytes();
    let f = fields(s, o)?.into_iter().find(|f| f.name == "arena")?;
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(&text[f.value.start..f.value.end])
        .ok()
}

/// Арена `a` у предмета целиком (новая или вместо старой).
pub(crate) fn set_arena(text: &str, o: usize, a: &Arena3Entry) -> Result<String, EditError> {
    let names = |l: &[String]| {
        let inner: Vec<String> = l.iter().map(|n| quoted(n)).collect();
        format!("[{}]", inner.join(", "))
    };
    let waves: Vec<String> = a.waves.iter().map(|w| names(w)).collect();
    let value = format!(
        "(size: ({}, {}, {}), waves: [{}], doors: {}, reward: {}, pick: {})",
        num(f64::from(a.size[0])),
        num(f64::from(a.size[1])),
        num(f64::from(a.size[2])),
        waves.join(", "),
        names(&a.doors),
        names(&a.reward),
        a.pick
    );
    set_field_at(text, o, "arena", &value)
}

/// Новая арена: коробка 6×3×6 м, одна пустая волна.
pub(crate) fn add_arena(text: &str, o: usize) -> Result<String, EditError> {
    set_arena(
        text,
        o,
        &Arena3Entry {
            size: [6.0, 3.0, 6.0],
            waves: vec![Vec::new()],
            ..Arena3Entry::default()
        },
    )
}

/// Убрать арену.
pub(crate) fn remove_arena(text: &str, o: usize) -> Result<String, EditError> {
    let s = text.as_bytes();
    let f = fields(s, o).ok_or_else(|| EditError("не разобрать поля предмета".into()))?;
    Ok(match f.iter().find(|f| f.name == "arena") {
        Some(found) => remove_span(text, found.name_start, found.value.end),
        None => text.to_owned(),
    })
}

/// Имена врагов (`npc`) сцены 3D: кого ставить в волны арены.
pub(crate) fn enemy_names(text: &str) -> Vec<String> {
    let Ok(t) = shape_edit::parse(text) else {
        return Vec::new();
    };
    t.children
        .into_iter()
        .filter(|c| c.moved.is_some_and(|o| has_field(text, o, "npc")))
        .filter_map(|c| c.name)
        .collect()
}

/// Провод предмета (Жн.27): скобка, сигнал, кому, что сделать.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wire {
    pub open: usize,
    pub on: String,
    pub to: String,
    pub act: String,
}

/// Скобка `[` списка проводов предмета.
fn wire_list(text: &str, o: usize) -> Option<usize> {
    let s = text.as_bytes();
    let v = fields(s, o)?
        .into_iter()
        .find(|f| f.name == "wires")?
        .value
        .start;
    (s.get(v) == Some(&b'[')).then_some(v)
}

/// Провода предмета со скобкой `o`.
pub(crate) fn wires(text: &str, o: usize) -> Vec<Wire> {
    let Some(list) = wire_list(text, o) else {
        return Vec::new();
    };
    items(text.as_bytes(), list)
        .unwrap_or_default()
        .into_iter()
        .map(|open| Wire {
            open,
            on: shape_edit::read_word(text, Some(open), "on").unwrap_or_default(),
            to: shape_edit::read_string(text, Some(open), "to").unwrap_or_default(),
            act: shape_edit::read_word(text, Some(open), "do").unwrap_or_default(),
        })
        .collect()
}

/// Новый провод в конец списка: на сигнал `on` показать предмет `to`.
pub(crate) fn add_wire(text: &str, o: usize, to: &str, on: &str) -> Result<String, EditError> {
    let item = format!("(on: {on}, to: {}, do: Show)", quoted(to));
    match wire_list(text, o) {
        Some(list) => super::ron_edit::insert_item_at(text, list, usize::MAX, &item),
        None => set_field_at(text, o, "wires", &format!("[{item}]")),
    }
}

/// Поле провода `i` (`on`, `to`, `do`): значение уже в записи RON.
pub(crate) fn set_wire(
    text: &str,
    o: usize,
    i: usize,
    field: &str,
    value: &str,
) -> Result<String, EditError> {
    let w = wires(text, o);
    let open = w
        .get(i)
        .ok_or_else(|| EditError(format!("нет провода №{}", i + 1)))?
        .open;
    set_field_at(text, open, field, value)
}

/// Убрать провод `i`; последний — вместе со списком.
pub(crate) fn remove_wire(text: &str, o: usize, i: usize) -> Result<String, EditError> {
    let w = wires(text, o);
    let open = w
        .get(i)
        .ok_or_else(|| EditError(format!("нет провода №{}", i + 1)))?
        .open;
    if w.len() == 1 {
        let s = text.as_bytes();
        let f = fields(s, o).ok_or_else(|| EditError("не разобрать поля предмета".into()))?;
        if let Some(found) = f.iter().find(|f| f.name == "wires") {
            return Ok(remove_span(text, found.name_start, found.value.end));
        }
    }
    let end =
        value_end(text.as_bytes(), open).ok_or_else(|| EditError("не разобрать провод".into()))?;
    Ok(remove_span(text, open, end))
}

/// Есть ли у предмета со скобкой `o` поле `name` (`button`, `door`, `spot`, `npc`…).
pub(crate) fn has_field(text: &str, o: usize, name: &str) -> bool {
    fields(text.as_bytes(), o).is_some_and(|f| f.iter().any(|f| f.name == name))
}

/// Имена предметов сцены 3D: кому можно вести провод.
pub(crate) fn names(text: &str) -> Vec<String> {
    object_names(text)
}

#[cfg(test)]
mod tests {

    /// Кам.2: камера появляется с новым именем, переносится целиком (смотрит в ту же
    /// сторону), зона ставится и убирается; файл после правок читается движком.
    #[test]
    fn cameras_are_added_moved_and_zoned() {
        let scene = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"м\", color: \"#808080\")],\n    objects: [],\n)\n";
        let (t, i) = add_camera(scene, [0.0, 2.0, 5.0], [0.0, 1.0, 0.0]).unwrap();
        assert_eq!(i, 0);
        let (t, j) = add_camera(&t, [3.0, 2.0, 5.0], [0.0, 1.0, 0.0]).unwrap();
        assert_eq!(j, 1);
        let cams = cameras(&t);
        assert_eq!(cams[0].as_ref().unwrap().name, "Камера");
        assert_eq!(cams[1].as_ref().unwrap().name, "Камера 2");
        let t = move_camera(&t, 0, [1.0, 3.0, 5.0]).unwrap();
        let c = cameras(&t)[0].clone().unwrap();
        assert_eq!(c.eye, [1.0, 3.0, 5.0]);
        assert_eq!(
            c.look_at,
            [1.0, 2.0, 0.0],
            "взгляд сдвинулся вместе с камерой"
        );
        let t = set_camera_zone(&t, 1, Some(([3.0, 1.0, 5.0], [4.0, 3.0, 4.0]))).unwrap();
        assert!(
            cameras(&t)[1]
                .as_ref()
                .unwrap()
                .zone
                .unwrap()
                .contains([3.0, 0.5, 6.0])
        );
        let t = set_camera(&t, 1, "follow", "true").unwrap();
        let space = reyvec_space::SpaceScene::parse(&t).unwrap();
        assert_eq!(space.cameras.len(), 2);
        assert!(space.cameras[1].follow);
        let t = set_camera_zone(&t, 1, None).unwrap();
        assert!(cameras(&t)[1].as_ref().unwrap().zone.is_none());
        let t = remove_camera(&t, 0).unwrap();
        assert_eq!(cameras(&t).len(), 1);
        reyvec_space::SpaceScene::parse(&t).unwrap();
    }

    #[test]
    fn earth_soil_replaces_building_fields() {
        let text = "(format: \"reyvec-space\", version: 1,\n    materials: [\n        (name: \"земля\", color: \"#556633\", solid: (matter: \"pine\", size: (8.0, 0.2, 6.0), burn: 0.3, wet: 0.2)),\n    ],\n)";
        let t = set_solid_kind(text, 0, "loam", true).unwrap();
        let m = materials(&t)[0].clone().unwrap().solid.unwrap();
        assert_eq!(m.matter, "loam");
        assert_eq!(m.source, reyvec_sdf::solid_material::SolidSource::Earth);
        assert!(!t.contains("size") && !t.contains("burn"), "{t}");
        assert!(t.contains("wet: 0.2"), "{t}");
        let t = set_solid(&t, 0, "cover", "0.8").unwrap();
        assert!((materials(&t)[0].clone().unwrap().solid.unwrap().cover - 0.8).abs() < 1e-6);
        let t = set_solid_kind(&t, 0, "brick", false).unwrap();
        let m = materials(&t)[0].clone().unwrap().solid.unwrap();
        assert_eq!(m.source, reyvec_sdf::solid_material::SolidSource::Matsynth);
        assert!(!t.contains("cover") && !t.contains("source"), "{t}");
    }

    #[test]
    fn solid_materials_are_read_and_set() {
        let text = "(format: \"reyvec-space\", version: 1,\n    materials: [\n        (name: \"бетон\", color: \"#888888\", solid: (matter: \"concrete\", size: (8.0, 0.2, 6.0))),\n        (name: \"камень\", color: \"#777777\"),\n    ],\n)";
        let m = materials(text);
        assert!(m.iter().all(Option::is_some), "запись без Some читается");
        let solid = m[0].as_ref().unwrap().solid.as_ref().unwrap();
        assert_eq!(solid.matter, "concrete");
        let t = set_solid_matter(text, 0, "brick").unwrap();
        assert!(
            t.contains("solid: (matter: \"brick\", size: (8.0, 0.2, 6.0))"),
            "{t}"
        );
        let t = set_solid(&t, 0, "burn", "0.5").unwrap();
        assert_eq!(
            materials(&t)[0]
                .as_ref()
                .unwrap()
                .solid
                .as_ref()
                .unwrap()
                .burn,
            0.5
        );
        let t = set_solid_matter(&t, 1, "pine").unwrap();
        assert_eq!(
            materials(&t)[1]
                .as_ref()
                .unwrap()
                .solid
                .as_ref()
                .unwrap()
                .matter,
            "pine"
        );
        let t = set_solid_matter(&t, 1, "").unwrap();
        assert!(materials(&t)[1].as_ref().unwrap().solid.is_none(), "{t}");
    }

    #[test]
    fn dropped_script_and_model_are_written() {
        let text = "(format: \"reyvec-space\", version: 1,\n    objects: [\n        (name: \"дверь\", material: \"м\", shape: Box(size: (1.0, 2.0, 0.1))),\n        (name: \"старая\", material: \"м\", script: \"a.luau\", shape: Box(size: (1.0, 1.0, 1.0))),\n    ],\n)";
        let t = add_behaviour(text, 0, "scripts/door.luau").unwrap();
        assert!(
            t.contains("behaviours: [(file: \"scripts/door.luau\")]"),
            "{t}"
        );
        let t = add_behaviour(&t, 0, "scripts/glow.luau").unwrap();
        let f = crate::editor::shapes::read_space(&t).expect("читается");
        assert_eq!(f.objects[0].behaviours.len(), 2);
        assert!(add_behaviour(text, 1, "b.luau").is_err(), "старый script");
        let (t, i) = add_mesh(text, "../models/страж.glb", [1.0, 0.0, 2.0]).unwrap();
        assert_eq!(i, 0);
        let m = meshes(&t);
        assert_eq!(m[0].as_ref().map(|m| m.name.as_str()), Some("страж"), "{t}");
    }

    /// «+ Монитор» пишет заготовку уровня, её читает и движок; смена экрана, размера и
    /// подставки переписывает только форму; экраны берутся из папки ui проекта.
    #[test]
    fn monitor_is_added_and_its_screen_is_changed() {
        let text = "(format: \"reyvec-space\", version: 1,\n    meshes: [\n        (name: \"Монитор\", at: (0.0, 0.0, 0.0), mesh: Monitor(ui: \"menu\")),\n    ],\n)";
        let (t, i) = add_monitor(text, "hud", [1.0, 0.72, 2.0]).unwrap();
        assert_eq!(i, 1);
        let m = meshes(&t)[1].clone().expect("читается");
        assert_eq!(m.name, "Монитор 2", "{t}");
        assert_eq!(m.at, [1.0, 0.72, 2.0]);
        let mon = Monitor::of(&m.mesh).expect("монитор");
        assert_eq!(mon.ui, "hud");
        assert!(t.contains("mesh: Monitor(ui: \"hud\")"), "{t}");
        reyvec_space::SpaceScene::parse(&t).expect("движок читает");
        let other = Monitor {
            ui: "menu/main".into(),
            size: [1.2, 0.7],
            stand: false,
            ..mon.clone()
        };
        let t = set_mesh(&t, 1, "mesh", &monitor_text(&other)).unwrap();
        assert!(
            t.contains("mesh: Monitor(ui: \"menu/main\", size: (1.2, 0.7), stand: false)"),
            "{t}"
        );
        assert_eq!(
            Monitor::of(&meshes(&t)[1].clone().unwrap().mesh),
            Some(other)
        );
        let common = Monitor {
            shared: true,
            ..mon.clone()
        };
        assert_eq!(monitor_text(&common), "Monitor(ui: \"hud\", shared: true)");
        let off = Monitor {
            ui: String::new(),
            ..mon
        };
        assert_eq!(monitor_text(&off), "Monitor(ui: \"\")");
        // Экраны: папка ui проекта (с project.ron), вложенные — через «/».
        let dir = std::env::temp_dir().join(format!("reyvec-monitor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/menu")).unwrap();
        std::fs::create_dir_all(dir.join("scenes/3d")).unwrap();
        std::fs::write(dir.join("project.ron"), "()").unwrap();
        for f in ["ui/hud.rui", "ui/menu/main.rui", "ui/styles.ruis"] {
            std::fs::write(dir.join(f), "").unwrap();
        }
        assert_eq!(
            screens_for_scene(&dir.join("scenes/3d")),
            ["hud", "menu/main"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn meshes_and_hero_move_in_text() {
        let text = "(format: \"reyvec-space\", version: 1,\n    hero: Some((at: (0.0, 0.0, 4.0), distance: 4.0)),\n    meshes: [\n        // страж\n        (name: \"страж\", at: (1.0, 0.0, 2.0), mesh: Model(file: \"m.glb\"), play: \"Wave\"),\n    ],\n)";
        let m = meshes(text);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].as_ref().map(|m| m.name.as_str()), Some("страж"));
        let moved = move_mesh(text, 0, [2.0, 0.0, 3.0]).unwrap();
        assert!(moved.contains("at: (2.0, 0.0, 3.0), mesh"), "{moved}");
        assert!(moved.contains("// страж"), "комментарий на месте");
        assert_eq!(hero_at(text), Some([0.0, 0.0, 4.0]));
        let hero = move_hero(text, [1.0, 0.0, 5.0]).unwrap();
        assert_eq!(hero_at(&hero), Some([1.0, 0.0, 5.0]));
        let plain = text.replace(
            "Some((at: (0.0, 0.0, 4.0), distance: 4.0))",
            "(at: (0.0, 0.0, 4.0))",
        );
        assert_eq!(hero_at(&plain), Some([0.0, 0.0, 4.0]), "герой без Some");
        assert!(remove_mesh(text, 0).unwrap().contains("meshes: ["));
    }
    use super::*;
    use reyvec_space::space_file::SpaceFile;

    const SCENE: &str = r##"// Пример.
(
    format: "reyvec-space",
    version: 1,
    materials: [
        (name: "пол", color: (0.2, 0.2, 0.2), grid: true),
        (name: "дерево", color: "#6b4a2b"),
    ],
    lamps: [
        (at: (1.0, 2.0, 1.0), color: (1.0, 0.9, 0.8), power: 6.0, range: 7.0),
    ],
    objects: [
        (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
        // Пень.
        (name: "пень", material: "дерево", at: (0.0, 0.25, 0.0),
            shape: Cylinder(height: 0.5, radius: 0.22)),
    ],
)
"##;

    fn file(t: &str) -> SpaceFile {
        ron::from_str(t).unwrap_or_else(|e| panic!("{e}\n{t}"))
    }

    #[test]
    fn new_objects_get_unique_names_and_a_material() {
        let (t, i) = add_model(SCENE, "кузница/пень", [0.5, 0.0, -0.25]).unwrap();
        assert_eq!(i, 2);
        let (t, j) = add_model(&t, "кузница/пень", [0.0; 3]).unwrap();
        assert_eq!(j, 3);
        let (t, _) =
            add_object(&t, "Коробка", &shape_edit::part_shape("Box", 0.2), [0.0; 3]).unwrap();
        let f = file(&t);
        let names: Vec<&str> = f.objects.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["пол", "пень", "пень 2", "пень 3", "Коробка"]);
        // Не пол с сеткой, а первый обычный материал.
        assert_eq!(f.objects[2].material, "дерево");
        assert_eq!(f.objects[2].at, [0.5, 0.0, -0.25]);
        assert!(t.contains("// Пень."), "комментарии на месте");
        assert_eq!(shape_edit::parse(&t).unwrap().children.len(), 5);
        // В сцене без материалов появляется серый.
        let bare = "(format: \"reyvec-space\", version: 1, objects: [])";
        let (t, _) = add_model(bare, "склад/ящик", [0.0; 3]).unwrap();
        let f = file(&t);
        assert_eq!(f.materials[0].name, FALLBACK);
        assert_eq!(f.objects[0].material, FALLBACK);
    }

    /// Жн.27: «Место» и враг ставятся, правятся и убираются в тексте; файл читается.
    #[test]
    fn spot_and_enemy_roles_are_added_edited_and_removed() {
        let file = |t: &str| -> SpaceFile {
            ron::Options::default()
                .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
                .from_str(t)
                .unwrap_or_else(|e| panic!("{e}\n{t}"))
        };
        let o = shape_edit::parse(SCENE).unwrap().children[1].moved.unwrap();
        let t = add_role(SCENE, o, Role::Spot).unwrap();
        let o = shape_edit::parse(&t).unwrap().children[1].moved.unwrap();
        let t = set_role_field(&t, o, Role::Spot, "look", &quoted("Старый пень")).unwrap();
        let t = add_role(&t, o, Role::Npc).unwrap();
        let o = shape_edit::parse(&t).unwrap().children[1].moved.unwrap();
        let t = set_role_field(&t, o, Role::Npc, "climb", &num(1.0)).unwrap();
        let f = file(&t);
        let spot = f.objects[1].spot.clone().expect("место");
        assert_eq!(
            (spot.say.as_str(), spot.look.as_str()),
            ("Осмотреть", "Старый пень")
        );
        assert_eq!(f.objects[1].npc.as_ref().unwrap().climb, 1.0);
        let o = shape_edit::parse(&t).unwrap().children[1].moved.unwrap();
        let t = remove_role(&t, o, Role::Spot).unwrap();
        let f = file(&t);
        assert!(f.objects[1].spot.is_none() && f.objects[1].npc.is_some());
        assert!(t.contains("// Пень."), "комментарии на месте");
    }

    /// Жн.27: провода предмета добавляются, правятся и убираются; файл читается.
    #[test]
    fn wires_are_added_edited_and_removed() {
        let o = |t: &str| shape_edit::parse(t).unwrap().children[1].moved.unwrap();
        let t = add_wire(SCENE, o(SCENE), "пол", "Pressed").unwrap();
        let t = add_wire(&t, o(&t), "пень", "Pressed").unwrap();
        let t = set_wire(&t, o(&t), 1, "do", "Hide").unwrap();
        let t = set_wire(&t, o(&t), 0, "on", "Touched").unwrap();
        let w = wires(&t, o(&t));
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].on.as_str(), w[0].to.as_str()), ("Touched", "пол"));
        assert_eq!((w[1].act.as_str(), w[1].to.as_str()), ("Hide", "пень"));
        let f = file(&t);
        assert_eq!(f.objects[1].wires.len(), 2);
        let t = remove_wire(&t, o(&t), 0).unwrap();
        assert_eq!(file(&t).objects[1].wires.len(), 1);
        let t = remove_wire(&t, o(&t), 0).unwrap();
        assert!(!t.contains("wires"), "{t}");
        assert!(t.contains("// Пень."));
    }

    /// Жн.17 в 3D: арена добавляется, правится целиком и убирается; файл читается.
    #[test]
    fn arena_is_added_edited_and_removed() {
        let file = |t: &str| -> SpaceFile {
            ron::Options::default()
                .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
                .from_str(t)
                .unwrap_or_else(|e| panic!("{e}\n{t}"))
        };
        let o = |t: &str| shape_edit::parse(t).unwrap().children[1].moved.unwrap();
        let t = add_arena(SCENE, o(SCENE)).unwrap();
        let mut a = arena(&t, o(&t)).unwrap();
        assert_eq!(a.size, [6.0, 3.0, 6.0]);
        a.waves[0].push("пень".into());
        a.doors.push("пол".into());
        a.pick = true;
        let t = set_arena(&t, o(&t), &a).unwrap();
        assert_eq!(arena(&t, o(&t)), Some(a));
        assert!(file(&t).objects[1].arena.is_some());
        let t = remove_arena(&t, o(&t)).unwrap();
        assert!(!t.contains("arena"), "{t}");
    }

    #[test]
    fn lamps_are_added_moved_recoloured_and_removed() {
        let t = add_lamp(SCENE, [0.0, 1.5, 0.0]).unwrap();
        let t = move_lamp(&t, 1, [0.25, 1.0, -0.5]).unwrap();
        let t = set_lamp(&t, 0, "color", &hex([255, 0, 0])).unwrap();
        let t = set_lamp(&t, 1, "power", "2.5").unwrap();
        let f = file(&t);
        assert_eq!(f.lamps.len(), 2);
        assert_eq!(f.lamps[1].at, [0.25, 1.0, -0.5]);
        assert_eq!(f.lamps[1].power, 2.5);
        assert_eq!(srgb(&f.lamps[0].color), [255, 0, 0]);
        assert_eq!(lamps(&t).len(), 2);
        let t = remove_lamp(&t, 0).unwrap();
        assert_eq!(file(&t).lamps[0].at, [0.25, 1.0, -0.5]);
    }

    #[test]
    fn materials_are_added_renamed_and_kept_while_used() {
        let (t, name) = add_material(SCENE).unwrap();
        assert_eq!(name, "материал");
        let (t, name2) = add_material(&t).unwrap();
        assert_eq!(name2, "материал 2");
        let t = set_glow(&t, 2, 2.0).unwrap();
        let t = set_grid(&t, 2, true).unwrap();
        let f = file(&t);
        assert_eq!((f.materials[2].glow, f.materials[2].grid), (2.0, true));
        // Переименование меняет имя и у предметов.
        let t = rename_material(&t, 1, "дуб").unwrap();
        let f = file(&t);
        assert_eq!(f.materials[1].name, "дуб");
        assert_eq!(f.objects[1].material, "дуб");
        assert!(rename_material(&t, 1, "пол").is_err());
        // Используемый не убрать, свободный — можно.
        assert!(remove_material(&t, 1).is_err());
        let t = remove_material(&t, 3).unwrap();
        assert_eq!(file(&t).materials.len(), 3);
        assert_eq!(uses_of(&t, "пол"), 1);
        // Цвет туда и обратно.
        let c = Color3::Hex("#6b4a2b".into());
        assert_eq!(hex(srgb(&c)), "\"#6b4a2b\"");
    }

    #[test]
    fn models_from_other_folders_do_not_go_into_the_scene() {
        let dir = Path::new("/p/scenes/3d");
        assert_eq!(
            model_for_scene(dir, Path::new("/p/scenes/3d/models/склад/ящик.shape.ron")).as_deref(),
            Some("склад/ящик")
        );
        assert!(model_for_scene(dir, Path::new("/p/other/models/ящик.shape.ron")).is_none());
        let o = glam::Vec3::new(0.0, 2.0, 0.0);
        let hit = on_floor(o, glam::Vec3::new(0.0, -1.0, 1.0).normalize(), 100.0).unwrap();
        assert!((hit - glam::Vec3::new(0.0, 0.0, 2.0)).length() < 1e-5);
        assert!(on_floor(o, glam::Vec3::Y, 100.0).is_none());
        assert_eq!(
            rounded(glam::Vec3::new(0.12345, 0.0, -1.0)),
            [0.123, 0.0, -1.0]
        );
    }
}
