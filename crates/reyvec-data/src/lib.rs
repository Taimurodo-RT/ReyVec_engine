//! Таблицы данных игры: всё, что много и однотипно и не меняется во время игры —
//! предметы, враги, еда, умения. Как CastleDB у Dead Cells (docs/game-data.md): у каждой
//! таблицы столбцы со строгими видами (число, текст, выбор из списка, ссылка на строку
//! другой таблицы…), и проверка ловит то, что в таблицу вписали не так.
//!
//! Таблица — файл `data/<имя>.ron` проекта (можно в подпапках, имя таблицы — имя файла).
//! Строка — запись с постоянным именем: `data.eda.yabloko.lechit` в скриптах.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Версия формата файлов таблиц.
pub const VERSION: u32 = 1;

/// Таблица: `data/<имя>.ron`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    /// Название для людей: «Еда».
    #[serde(default)]
    pub title: String,
    /// Зачем таблица (видно над листом).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub columns: Vec<Column>,
    #[serde(default)]
    pub rows: Vec<Row>,
}

/// Столбец таблицы.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Column {
    /// Имя в коде: `lechit`.
    pub id: String,
    /// Название для людей: «Лечит».
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    pub kind: Kind,
    /// Пустым быть нельзя.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Подсказка к столбцу.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// Вид столбца: что в нём может стоять.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Строка текста.
    Text,
    /// Целое число, можно с пределами.
    Int {
        #[serde(default)]
        min: Option<f64>,
        #[serde(default)]
        max: Option<f64>,
    },
    /// Дробное число, можно с пределами.
    Float {
        #[serde(default)]
        min: Option<f64>,
        #[serde(default)]
        max: Option<f64>,
    },
    /// Да или нет.
    Bool,
    /// Одно из списка.
    Choice(Vec<String>),
    /// Имя строки другой таблицы.
    Ref(String),
    /// Путь к файлу проекта (картинка, модель, звук).
    Asset,
    /// Цвет `#RRGGBB`.
    Color,
    /// Условие или формула Luau.
    Code,
    /// Имя из сюжета: персонаж, диалог, задание или переменная.
    Story(StoryKind),
    /// Вложенный список строк со своими столбцами (состав рецепта).
    List(Vec<Column>),
    /// Несколько строк другой таблицы (Д.12): в файле — имена через запятую,
    /// `"mech, luk"`; скрипт получает массив имён.
    Refs(String),
    /// Шанс в процентах, от 0 до 100 (Д.12). Если во вложенном списке сумма шансов
    /// больше 100 — предупреждение.
    Chance,
    /// Диапазон чисел «от–до» (Д.12): в файле — текст `3..7`; скрипт получает
    /// `{ min = 3, max = 7 }`.
    Range {
        #[serde(default)]
        min: Option<f64>,
        #[serde(default)]
        max: Option<f64>,
    },
}

/// Что именно из сюжета.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryKind {
    Character,
    Dialog,
    Quest,
    Var,
}

impl Kind {
    /// Название вида для людей.
    pub fn name(&self) -> &'static str {
        match self {
            Kind::Text => "текст",
            Kind::Int { .. } => "целое число",
            Kind::Float { .. } => "дробное число",
            Kind::Bool => "да / нет",
            Kind::Choice(_) => "выбор из списка",
            Kind::Ref(_) => "ссылка на таблицу",
            Kind::Asset => "файл проекта",
            Kind::Color => "цвет",
            Kind::Code => "условие Luau",
            Kind::Story(_) => "имя из сюжета",
            Kind::List(_) => "вложенный список",
            Kind::Refs(_) => "несколько ссылок",
            Kind::Chance => "шанс, %",
            Kind::Range { .. } => "диапазон от–до",
        }
    }

    /// Пустое значение этого вида.
    pub fn empty(&self) -> Value {
        match self {
            Kind::Int { .. } | Kind::Float { .. } | Kind::Chance => Value::Number(0.0),
            Kind::Bool => Value::Bool(false),
            Kind::List(_) => Value::List(Vec::new()),
            _ => Value::Text(String::new()),
        }
    }
}

/// Значение в ячейке.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<BTreeMap<String, Value>>),
}

impl Value {
    /// Пусто: пустой текст или пустой список.
    pub fn is_empty(&self) -> bool {
        match self {
            Value::Text(t) => t.trim().is_empty(),
            Value::List(l) => l.is_empty(),
            _ => false,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }
}

/// Строка таблицы.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    /// Имя в коде: `yabloko`.
    pub id: String,
    /// Образец (Д.13): строка этой же таблицы, у которой берутся поля, не заданные здесь.
    /// «Огненный меч» = «меч» + свой урон и цвет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
}

/// Имя «столбца» в [`Data::refs_to`], когда строка — образец другой строки (Д.13).
pub const BASE_COLUMN: &str = "образец";

/// Сколько образцов подряд можно пройти: дальше считаем, что они идут по кругу.
pub const BASE_DEPTH: usize = 16;

impl Table {
    /// Новая таблица с одним столбцом «Название».
    pub fn new(title: &str) -> Self {
        Self {
            format: FORMAT.into(),
            version: VERSION,
            title: title.into(),
            note: String::new(),
            columns: vec![Column {
                id: "name".into(),
                title: "Название".into(),
                kind: Kind::Text,
                required: false,
                note: String::new(),
            }],
            rows: Vec::new(),
        }
    }

    pub fn column(&self, id: &str) -> Option<&Column> {
        self.columns.iter().find(|c| c.id == id)
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    /// Значение ячейки (своё или у образца) или пустое значение вида столбца.
    pub fn value(&self, row: &Row, col: &Column) -> Value {
        self.inherited(row, &col.id)
            .cloned()
            .unwrap_or_else(|| col.kind.empty())
    }

    /// Строки-образцы `row` по порядку: образец, образец образца… Без повторов и не
    /// дальше [`BASE_DEPTH`]. Образца нет в таблице — цепочка на нём кончается.
    pub fn bases(&self, row: &Row) -> Vec<&Row> {
        let mut out: Vec<&Row> = Vec::new();
        let mut at = row.base.as_deref();
        while let Some(id) = at {
            if out.len() >= BASE_DEPTH || id == row.id || out.iter().any(|r| r.id == id) {
                break;
            }
            let Some(b) = self.row(id) else { break };
            out.push(b);
            at = b.base.as_deref();
        }
        out
    }

    /// Образцы строки идут по кругу (или длиннее [`BASE_DEPTH`]).
    pub fn base_loops(&self, row: &Row) -> bool {
        let chain = self.bases(row);
        if chain.len() >= BASE_DEPTH {
            return true;
        }
        let next = chain
            .last()
            .map_or(row.base.as_deref(), |l| l.base.as_deref());
        next.is_some_and(|x| x == row.id || chain.iter().any(|b| b.id == x))
    }

    /// Значение поля `col` у строки или ближайшего образца, где оно задано.
    pub fn inherited<'a>(&'a self, row: &'a Row, col: &str) -> Option<&'a Value> {
        row.values
            .get(col)
            .or_else(|| self.bases(row).into_iter().find_map(|b| b.values.get(col)))
    }

    /// Все поля строки с полями образцов (свои главнее).
    pub fn resolved(&self, row: &Row) -> BTreeMap<String, Value> {
        let mut out = BTreeMap::new();
        for b in self.bases(row).into_iter().rev() {
            out.extend(b.values.clone());
        }
        out.extend(row.values.clone());
        out
    }

    /// Строки, у которых `id` — образец (прямо или через другие образцы).
    pub fn based_on(&self, id: &str) -> Vec<&Row> {
        self.rows
            .iter()
            .filter(|r| r.id != id && self.bases(r).iter().any(|b| b.id == id))
            .collect()
    }
}

/// `format` файла таблицы.
pub const FORMAT: &str = "reyvec-table";

fn version() -> u32 {
    VERSION
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Ошибка или предупреждение в таблицах.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Файл таблицы относительно `data/`.
    pub file: String,
    /// Строка (и столбец через `.`), пусто — вся таблица.
    pub place: String,
    pub text: String,
    pub warning: bool,
}

impl Problem {
    pub fn error(file: &str, place: &str, text: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            place: place.into(),
            text: text.into(),
            warning: false,
        }
    }

    pub fn warning(file: &str, place: &str, text: impl Into<String>) -> Self {
        Self {
            warning: true,
            ..Self::error(file, place, text)
        }
    }
}

/// Все таблицы проекта.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    /// Имя таблицы → таблица.
    pub tables: BTreeMap<String, Table>,
    /// Имя таблицы → файл относительно `data/` (`predmety/eda.ron`).
    pub files: BTreeMap<String, String>,
}

/// Имя в коде: латиница, цифры и `_`, не с цифры.
pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Читает RON с расширением «Some можно не писать».
pub fn parse_table(text: &str) -> Result<Table, String> {
    let t: Table = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())?;
    if t.format != FORMAT {
        return Err(format!("это не таблица: format «{}»", t.format));
    }
    Ok(t)
}

/// Текст файла таблицы.
pub fn write_table(t: &Table) -> String {
    let cfg = ron::ser::PrettyConfig::new()
        .struct_names(false)
        .indentor("    ".to_string());
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .to_string_pretty(t, cfg)
        .unwrap_or_default()
}

/// Окончание файла таблицы: `eda.rtable` (внутри — RON).
pub const EXT: &str = "rtable";
/// Прежнее окончание; движок читает и его.
pub const OLD_EXT: &str = "ron";

/// Файл с таким именем — таблица (новое окончание или старое).
pub fn is_table_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXT) || e.eq_ignore_ascii_case(OLD_EXT))
}

/// Имя таблицы по файлу: `predmety/eda.rtable` → `eda` (и старое `eda.ron` → `eda`).
pub fn table_id(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.strip_suffix(".rtable")
        .or_else(|| name.strip_suffix(".ron"))
        .unwrap_or(name)
        .to_string()
}

impl Data {
    /// Читает таблицы из текстов «путь в `data/` → содержимое» и проверяет их.
    pub fn from_texts(files: &[(&str, &str)]) -> (Data, Vec<Problem>) {
        let mut data = Data::default();
        let mut problems = Vec::new();
        for (path, text) in files {
            let rel = path.replace('\\', "/");
            let id = table_id(&rel);
            match parse_table(text) {
                Ok(t) => {
                    if let Some(other) = data.files.get(&id) {
                        problems.push(Problem::error(
                            &rel,
                            "",
                            format!("таблица «{id}» уже есть: {other}"),
                        ));
                        continue;
                    }
                    data.files.insert(id.clone(), rel);
                    data.tables.insert(id, t);
                }
                Err(e) => problems.push(Problem::error(&rel, "", e)),
            }
        }
        problems.extend(data.check());
        (data, problems)
    }

    /// Читает папку `data/` (и подпапки). Нет папки — пусто, без ошибок.
    pub fn load_dir(dir: &Path) -> (Data, Vec<Problem>) {
        fn walk(dir: &Path, base: &Path, depth: usize, out: &mut Vec<(String, String)>) {
            let Ok(rd) = std::fs::read_dir(dir) else {
                return;
            };
            let mut paths: Vec<_> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
            paths.sort();
            for p in paths {
                if p.is_dir() {
                    if depth < 6 {
                        walk(&p, base, depth + 1, out);
                    }
                } else if is_table_file(&p)
                    // Рядом лежит тот же файл с новым окончанием — старый не нужен.
                    && !(p.extension().is_some_and(|e| e.eq_ignore_ascii_case(OLD_EXT))
                        && p.with_extension(EXT).is_file())
                    && let Ok(text) = std::fs::read_to_string(&p)
                {
                    let rel = p
                        .strip_prefix(base)
                        .unwrap_or(&p)
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.push((rel, text));
                }
            }
        }
        let mut texts = Vec::new();
        walk(dir, dir, 0, &mut texts);
        let refs: Vec<(&str, &str)> = texts
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        Data::from_texts(&refs)
    }

    /// Файл таблицы относительно `data/`.
    pub fn file(&self, table: &str) -> String {
        self.files
            .get(table)
            .cloned()
            .unwrap_or_else(|| format!("{table}.{EXT}"))
    }

    /// Проверка: имена, виды значений, пределы, обязательные поля, ссылки.
    pub fn check(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        for (id, t) in &self.tables {
            let file = self.file(id);
            if !valid_id(id) {
                out.push(Problem::error(
                    &file,
                    "",
                    format!("имя таблицы «{id}»: только латиница, цифры и _"),
                ));
            }
            self.check_columns(&file, "", &t.columns, &mut out);
            let mut seen = BTreeSet::new();
            for r in &t.rows {
                if !valid_id(&r.id) {
                    out.push(Problem::error(
                        &file,
                        &r.id,
                        format!("имя строки «{}»: только латиница, цифры и _", r.id),
                    ));
                }
                if !seen.insert(r.id.as_str()) {
                    out.push(Problem::error(&file, &r.id, "две строки с одним именем"));
                }
                if let Some(b) = &r.base {
                    if b == &r.id {
                        out.push(Problem::error(&file, &r.id, "строка — образец сама себе"));
                    } else if t.row(b).is_none() {
                        out.push(Problem::error(
                            &file,
                            &r.id,
                            format!("образца «{b}» нет в таблице"),
                        ));
                    } else if t.base_loops(r) {
                        out.push(Problem::error(&file, &r.id, "образцы идут по кругу"));
                    }
                }
                // Обязательное поле может прийти от образца (Д.13).
                let mut values = r.values.clone();
                if r.base.is_some() {
                    for c in t.columns.iter().filter(|c| c.required) {
                        if !values.contains_key(&c.id)
                            && let Some(v) = t.inherited(r, &c.id)
                        {
                            values.insert(c.id.clone(), v.clone());
                        }
                    }
                }
                self.check_values(&file, &r.id, &t.columns, &values, &mut out);
            }
        }
        // Таблицы, которые движок понимает сам: события (Сц.5), рецепты (Иг.4), рынок (Иг.5).
        out.extend(happenings::check(self));
        out.extend(crafting::check(self));
        out.extend(progression::check(self));
        out.extend(skills::check(self));
        out.extend(documents::check(self));
        out.extend(economy::check(self));
        out.extend(residents::check(self));
        out.extend(factions::check(self));
        out
    }

    fn check_columns(&self, file: &str, place: &str, cols: &[Column], out: &mut Vec<Problem>) {
        let mut seen = BTreeSet::new();
        for c in cols {
            let at = join(place, &c.id);
            if !valid_id(&c.id) {
                out.push(Problem::error(
                    file,
                    &at,
                    format!("имя столбца «{}»: только латиница, цифры и _", c.id),
                ));
            }
            if !seen.insert(c.id.as_str()) {
                out.push(Problem::error(file, &at, "два столбца с одним именем"));
            }
            match &c.kind {
                Kind::Ref(t) | Kind::Refs(t) if !self.tables.contains_key(t) => {
                    out.push(Problem::error(file, &at, format!("нет таблицы «{t}»")));
                }
                Kind::Choice(list) if list.is_empty() => {
                    out.push(Problem::warning(file, &at, "в списке выбора пусто"));
                }
                Kind::List(inner) => self.check_columns(file, &at, inner, out),
                _ => {}
            }
        }
    }

    fn check_values(
        &self,
        file: &str,
        row: &str,
        cols: &[Column],
        values: &BTreeMap<String, Value>,
        out: &mut Vec<Problem>,
    ) {
        for key in values.keys() {
            if !cols.iter().any(|c| c.id == *key) {
                out.push(Problem::warning(
                    file,
                    &join(row, key),
                    format!("нет столбца «{key}»: значение лишнее"),
                ));
            }
        }
        for c in cols {
            let at = join(row, &c.id);
            let Some(v) = values.get(&c.id) else {
                if c.required {
                    out.push(Problem::error(file, &at, "пусто, а столбец обязательный"));
                }
                continue;
            };
            if c.required && v.is_empty() {
                out.push(Problem::error(file, &at, "пусто, а столбец обязательный"));
            }
            if let Some(e) = self.value_problem(&c.kind, v) {
                out.push(Problem::error(file, &at, e));
            }
            if let (Kind::List(inner), Value::List(items)) = (&c.kind, v) {
                for (i, item) in items.iter().enumerate() {
                    self.check_values(file, &format!("{at}.{}", i + 1), inner, item, out);
                }
                for ch in inner.iter().filter(|ch| ch.kind == Kind::Chance) {
                    let sum: f64 = items
                        .iter()
                        .filter_map(|item| item.get(&ch.id).and_then(Value::as_number))
                        .sum();
                    if sum > 100.0 + 1e-9 {
                        out.push(Problem::warning(
                            file,
                            &join(&at, &ch.id),
                            format!("сумма шансов {sum} % больше 100"),
                        ));
                    }
                }
            }
        }
    }

    /// Что не так со значением для этого вида столбца.
    pub fn value_problem(&self, kind: &Kind, v: &Value) -> Option<String> {
        let range = |n: f64, min: &Option<f64>, max: &Option<f64>| {
            if min.is_some_and(|m| n < m) {
                Some(format!("{n} меньше {}", min.unwrap_or_default()))
            } else if max.is_some_and(|m| n > m) {
                Some(format!("{n} больше {}", max.unwrap_or_default()))
            } else {
                None
            }
        };
        match (kind, v) {
            (Kind::Int { min, max }, Value::Number(n)) => {
                if n.fract() != 0.0 {
                    Some(format!("{n} — не целое"))
                } else {
                    range(*n, min, max)
                }
            }
            (Kind::Float { min, max }, Value::Number(n)) => range(*n, min, max),
            (Kind::Chance, Value::Number(n)) => {
                (!(0.0..=100.0).contains(n)).then(|| format!("шанс {n} %: нужно от 0 до 100"))
            }
            (Kind::Int { .. } | Kind::Float { .. } | Kind::Chance, _) => {
                Some("здесь нужно число".into())
            }
            (Kind::Bool, Value::Bool(_)) => None,
            (Kind::Bool, _) => Some("здесь нужно да или нет".into()),
            (Kind::List(_), Value::List(_)) => None,
            (Kind::List(_), _) => Some("здесь нужен список".into()),
            (_, Value::Text(t)) => match kind {
                Kind::Choice(list) if !t.is_empty() && !list.contains(t) => {
                    Some(format!("«{t}» нет в списке выбора"))
                }
                Kind::Ref(table) if !t.is_empty() => match self.tables.get(table) {
                    Some(tt) if tt.row(t).is_none() => {
                        Some(format!("в таблице «{table}» нет строки «{t}»"))
                    }
                    _ => None,
                },
                Kind::Refs(table) => match self.tables.get(table) {
                    Some(tt) => split_refs(t)
                        .into_iter()
                        .find(|id| tt.row(id).is_none())
                        .map(|id| format!("в таблице «{table}» нет строки «{id}»")),
                    None => None,
                },
                Kind::Range { min, max } if !t.trim().is_empty() => match parse_range(t) {
                    None => Some(format!(
                        "«{t}» — не диапазон, нужно «от..до», например 3..7"
                    )),
                    Some((a, b)) if a > b => Some(format!("начало {a} больше конца {b}")),
                    Some((a, b)) => range(a, min, max).or_else(|| range(b, min, max)),
                },
                Kind::Color if !t.is_empty() && !is_color(t) => {
                    Some(format!("«{t}» — не цвет, нужно #RRGGBB"))
                }
                _ => None,
            },
            (_, _) => Some("здесь нужен текст".into()),
        }
    }

    /// Кто ссылается на строку `row` таблицы `table`: (таблица, строка, столбец).
    pub fn refs_to(&self, table: &str, row: &str) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        for (tid, t) in &self.tables {
            for r in &t.rows {
                if tid == table && r.base.as_deref() == Some(row) {
                    out.push((tid.clone(), r.id.clone(), BASE_COLUMN.to_string()));
                }
                collect_refs(
                    &t.columns,
                    &r.values,
                    table,
                    row,
                    &r.id,
                    &mut |place, col| {
                        out.push((tid.clone(), place.to_string(), col.to_string()));
                    },
                );
            }
        }
        out
    }
}

fn collect_refs(
    cols: &[Column],
    values: &BTreeMap<String, Value>,
    table: &str,
    row: &str,
    place: &str,
    found: &mut dyn FnMut(&str, &str),
) {
    for c in cols {
        match (&c.kind, values.get(&c.id)) {
            (Kind::Ref(t), Some(Value::Text(v))) if t == table && v == row => found(place, &c.id),
            (Kind::Refs(t), Some(Value::Text(v))) if t == table && split_refs(v).contains(&row) => {
                found(place, &c.id)
            }
            (Kind::List(inner), Some(Value::List(items))) => {
                for item in items {
                    collect_refs(inner, item, table, row, place, found);
                }
            }
            _ => {}
        }
    }
}

/// Имена из ячейки «несколько ссылок»: через запятую, пустые пропускаются.
pub fn split_refs(text: &str) -> Vec<&str> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

/// Имена для ячейки «несколько ссылок»: `a, b, c`.
pub fn join_refs<S: AsRef<str>>(ids: &[S]) -> String {
    ids.iter()
        .map(|s| s.as_ref())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Диапазон из текста: `3..7`, `3-7`, `3–7` или одно число `5` (это `5..5`).
pub fn parse_range(text: &str) -> Option<(f64, f64)> {
    let t = text.trim();
    let num = |s: &str| s.trim().replace(',', ".").parse::<f64>().ok();
    if let Some(n) = num(t) {
        return Some((n, n));
    }
    for sep in ["..", "–", "—"] {
        if let Some((a, b)) = t.split_once(sep) {
            return Some((num(a)?, num(b)?));
        }
    }
    // Дефис: первый после начала, чтобы «-3-5» читалось как от −3 до 5.
    let at = t.char_indices().skip(1).find(|(_, c)| *c == '-')?.0;
    Some((num(&t[..at])?, num(&t[at + 1..])?))
}

/// Текст диапазона для файла: `3..7`.
pub fn format_range(from: f64, to: f64) -> String {
    format!("{from}..{to}")
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.to_string()
    } else {
        format!("{a}.{b}")
    }
}

fn is_color(t: &str) -> bool {
    t.len() == 7 && t.starts_with('#') && t[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// Пример для проекта движка: еда и предметы (как таблица еды у Dead Cells).
pub const EXAMPLE: &[(&str, &str)] = &[
    ("eda.rtable", include_str!("../../../data/eda.rtable")),
    (
        "predmety.rtable",
        include_str!("../../../data/predmety.rtable"),
    ),
    (
        "dobycha.rtable",
        include_str!("../../../data/dobycha.rtable"),
    ),
    (
        "bloki/harakteristiki.rtable",
        include_str!("../../../data/bloki/harakteristiki.rtable"),
    ),
    (
        "bloki/torgovlya.rtable",
        include_str!("../../../data/bloki/torgovlya.rtable"),
    ),
];

pub mod crafting;
pub mod documents;
pub mod economy;
pub mod factions;
pub mod happenings;
pub mod items;
pub mod materials;
pub mod progression;
pub mod residents;
pub mod skills;
pub mod town_day;
pub mod town_life;
pub mod town_talk;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_reads_without_problems() {
        let (d, problems) = Data::from_texts(EXAMPLE);
        assert!(problems.is_empty(), "{problems:#?}");
        let eda = &d.tables["eda"];
        let yabloko = eda.row("yabloko").expect("яблоко");
        assert_eq!(yabloko.values["lechit"], Value::Number(10.0));
        // На «муку» ссылается состав пирога (и добыча, Д.12).
        assert_eq!(
            d.refs_to("predmety", "muka"),
            vec![
                ("dobycha".into(), "volk".into(), "chto".into()),
                ("dobycha".into(), "razboinik".into(), "vsegda".into()),
                ("eda".into(), "pirog".into(), "chto".into()),
            ]
        );
    }

    #[test]
    fn refs_chance_and_range_kinds() {
        let (d, problems) = Data::from_texts(EXAMPLE);
        assert!(problems.is_empty(), "{problems:#?}");
        // «Несколько ссылок»: каждая строка видна в «Где используется».
        let refs = d.refs_to("predmety", "muka");
        assert!(refs.contains(&("dobycha".into(), "razboinik".into(), "vsegda".into())));
        assert!(refs.contains(&("dobycha".into(), "volk".into(), "chto".into())));
        let refs = Kind::Refs("predmety".into());
        assert_eq!(
            d.value_problem(&refs, &Value::Text("nozh,  muka".into())),
            None
        );
        assert_eq!(
            d.value_problem(&refs, &Value::Text("nozh, luk".into()))
                .as_deref(),
            Some("в таблице «predmety» нет строки «luk»")
        );
        assert_eq!(split_refs(" a, ,b "), ["a", "b"]);
        assert_eq!(join_refs(&["a", "b"]), "a, b");
        // Шанс: от 0 до 100.
        assert!(
            d.value_problem(&Kind::Chance, &Value::Number(100.0))
                .is_none()
        );
        assert!(
            d.value_problem(&Kind::Chance, &Value::Number(120.0))
                .is_some()
        );
        assert!(
            d.value_problem(&Kind::Chance, &Value::Text("x".into()))
                .is_some()
        );
        // Диапазон: разные записи, порядок, пределы.
        assert_eq!(parse_range("3..7"), Some((3.0, 7.0)));
        assert_eq!(parse_range("3 – 7"), Some((3.0, 7.0)));
        assert_eq!(parse_range("-3-5"), Some((-3.0, 5.0)));
        assert_eq!(parse_range("2,5"), Some((2.5, 2.5)));
        assert_eq!(parse_range("много"), None);
        assert_eq!(format_range(1.0, 2.5), "1..2.5");
        let range = Kind::Range {
            min: Some(1.0),
            max: None,
        };
        assert!(
            d.value_problem(&range, &Value::Text("1..3".into()))
                .is_none()
        );
        assert!(
            d.value_problem(&range, &Value::Text("3..1".into()))
                .is_some()
        );
        assert!(
            d.value_problem(&range, &Value::Text("0..1".into()))
                .is_some()
        );
        assert!(
            d.value_problem(&range, &Value::Text("от и до".into()))
                .is_some()
        );
        assert!(
            d.value_problem(&range, &Value::Text(String::new()))
                .is_none()
        );
    }

    #[test]
    fn chance_sum_over_100_in_a_list_is_a_warning() {
        let (mut d, _) = Data::from_texts(EXAMPLE);
        let t = d.tables.get_mut("dobycha").unwrap();
        let volk = t.rows.iter_mut().find(|r| r.id == "volk").unwrap();
        let Some(Value::List(items)) = volk.values.get_mut("spisok") else {
            panic!("список");
        };
        items[1].insert("shans".into(), Value::Number(50.0));
        let p: Vec<Problem> = d.check();
        assert_eq!(p.len(), 1, "{p:#?}");
        assert!(p[0].warning);
        assert_eq!(p[0].place, "volk.spisok.shans");
        assert!(p[0].text.contains("110"), "{}", p[0].text);
    }

    #[test]
    fn row_takes_missing_fields_from_its_base() {
        let text = r##"(
            format: "reyvec-table",
            title: "Оружие",
            columns: [
                (id: "name", title: "Название", kind: Text, required: true),
                (id: "uron", kind: Int(min: 0)),
                (id: "cvet", kind: Color),
            ],
            rows: [
                (id: "mech", values: {"name": "Меч", "uron": 10, "cvet": "#888888"}),
                (id: "ognenny", base: "mech", values: {"name": "Огненный меч", "uron": 15}),
                (id: "ochen", base: "ognenny", values: {"cvet": "#FF0000"}),
            ],
        )"##;
        let (d, problems) = Data::from_texts(&[("oruzhie.rtable", text)]);
        assert!(problems.is_empty(), "{problems:#?}");
        let t = &d.tables["oruzhie"];
        let ochen = t.row("ochen").unwrap();
        let cvet = t.column("cvet").unwrap();
        let uron = t.column("uron").unwrap();
        assert_eq!(t.value(ochen, cvet), Value::Text("#FF0000".into()));
        assert_eq!(t.value(ochen, uron), Value::Number(15.0));
        let all = t.resolved(ochen);
        assert_eq!(all["name"], Value::Text("Огненный меч".into()));
        assert_eq!(all["cvet"], Value::Text("#FF0000".into()));
        let ids = |rows: Vec<&Row>| rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>();
        assert_eq!(ids(t.bases(ochen)), ["ognenny", "mech"]);
        assert_eq!(ids(t.based_on("mech")), ["ognenny", "ochen"]);
        // «Где используется» у образца: кто на нём основан.
        assert_eq!(
            d.refs_to("oruzhie", "mech"),
            vec![("oruzhie".into(), "ognenny".into(), BASE_COLUMN.into())]
        );
        // Файл без образцов пишется как раньше, с образцом — с полем `base`.
        let back = write_table(t);
        assert!(back.contains("base: \"mech\""), "{back}");
        assert_eq!(parse_table(&back).unwrap(), *t);

        // Ошибки: образца нет, сам себе, по кругу.
        let broken = text.replace(r#"base: "mech""#, r#"base: "ochen""#).replace(
            r#"(id: "mech", values"#,
            r#"(id: "mech", base: "net", values"#,
        );
        let (_, problems) = Data::from_texts(&[("oruzhie.rtable", &broken)]);
        let texts: Vec<&str> = problems.iter().map(|p| p.text.as_str()).collect();
        assert!(texts.contains(&"образца «net» нет в таблице"), "{texts:?}");
        assert!(texts.contains(&"образцы идут по кругу"), "{texts:?}");
        let selfish = text.replace(r#"base: "mech""#, r#"base: "ognenny""#);
        let (_, problems) = Data::from_texts(&[("oruzhie.rtable", &selfish)]);
        assert!(
            problems
                .iter()
                .any(|p| p.text == "строка — образец сама себе"),
            "{problems:#?}"
        );
    }

    #[test]
    fn write_and_read_back() {
        let (d, _) = Data::from_texts(EXAMPLE);
        for t in d.tables.values() {
            let text = write_table(t);
            assert_eq!(&parse_table(&text).unwrap(), t, "{text}");
        }
    }

    #[test]
    fn check_finds_mistakes() {
        let (mut d, _) = Data::from_texts(EXAMPLE);
        let eda = d.tables.get_mut("eda").unwrap();
        let r = &mut eda.rows[0];
        r.values.insert("lechit".into(), Value::Number(2.5));
        r.values.insert("vid".into(), Value::Text("kamen".into()));
        r.values.insert("lishnee".into(), Value::Bool(true));
        eda.rows.push(eda.rows[0].clone());
        let texts: Vec<String> = d.check().into_iter().map(|p| p.text).collect();
        let has = |s: &str| texts.iter().any(|t| t.contains(s));
        assert!(has("не целое"), "{texts:?}");
        assert!(has("нет в списке"), "{texts:?}");
        assert!(has("лишнее"), "{texts:?}");
        assert!(has("две строки"), "{texts:?}");
        // Битая ссылка.
        let p = d.tables.get_mut("predmety").unwrap();
        p.rows.retain(|r| r.id != "muka");
        assert!(
            d.check()
                .iter()
                .any(|p| p.text.contains("нет строки «muka»"))
        );
    }

    #[test]
    fn ids() {
        assert!(valid_id("yabloko_2"));
        assert!(!valid_id("Яблоко"));
        assert!(!valid_id("2a"));
        assert_eq!(table_id("predmety/eda.ron"), "eda");
    }
}
