//! Обмен листом с Excel и Google-таблицами (Д.7) через буфер обмена.
//!
//! Копирование кладёт видимые строки текстом с табуляциями: первая строка — заголовки
//! («имя в коде» и названия столбцов). Такой текст Excel и Google-таблицы вставляют
//! клетками. Вставка читает то же самое (или CSV через `;` и `,`): если первая строка —
//! заголовки, столбцы находятся по названию или имени в коде, иначе идут по порядку
//! столбцов листа. Строка с тем же именем в коде обновляется, новая — добавляется.

use reyvec_data::{Kind, Row, Table, Value, valid_id};

/// Подпись столбца имён в первой строке.
pub(super) const ID_HEADER: &str = "имя в коде";

/// Что сделала вставка.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Pasted {
    pub added: usize,
    pub updated: usize,
    /// Столбцы из буфера, которых в таблице нет.
    pub unknown: Vec<String>,
}

impl Pasted {
    /// Строка для консоли: «Вставлено: 3 новых, 2 обновлено».
    pub fn summary(&self) -> String {
        let mut s = format!(
            "Вставлено в таблицу: новых строк {}, обновлено {}",
            self.added, self.updated
        );
        if !self.unknown.is_empty() {
            s.push_str(&format!(
                "; нет таких столбцов: {}",
                self.unknown.join(", ")
            ));
        }
        s
    }
}

/// Куда идёт клетка буфера.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Id,
    Column(usize),
    Skip,
}

/// Текст для буфера: заголовки и строки `rows` (номера в таблице), через табуляцию.
/// Вложенные списки не копируются.
pub(super) fn to_tsv(t: &Table, rows: &[usize]) -> String {
    let cols: Vec<usize> = (0..t.columns.len())
        .filter(|&i| !matches!(t.columns[i].kind, Kind::List(_)))
        .collect();
    let mut out = String::new();
    let mut line: Vec<String> = vec![ID_HEADER.to_string()];
    line.extend(cols.iter().map(|&i| title(t, i)));
    push_line(&mut out, &line);
    for &ri in rows {
        let Some(r) = t.rows.get(ri) else { continue };
        let mut line = vec![r.id.clone()];
        for &i in &cols {
            line.push(match r.values.get(&t.columns[i].id) {
                Some(Value::Text(s)) => s.clone(),
                Some(Value::Number(n)) => number_text(*n),
                Some(Value::Bool(b)) => (if *b { "да" } else { "нет" }).into(),
                Some(Value::List(_)) | None => String::new(),
            });
        }
        push_line(&mut out, &line);
    }
    out
}

fn title(t: &Table, i: usize) -> String {
    let c = &t.columns[i];
    if c.title.trim().is_empty() {
        c.id.clone()
    } else {
        c.title.clone()
    }
}

/// Число без лишнего «.0»; дробная часть — через запятую, как в русском Excel.
fn number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        n.to_string().replace('.', ",")
    }
}

fn push_line(out: &mut String, cells: &[String]) {
    let cells: Vec<String> = cells
        .iter()
        .map(|c| {
            if c.contains(['\t', '\n', '\r', '"']) {
                format!("\"{}\"", c.replace('"', "\"\""))
            } else {
                c.clone()
            }
        })
        .collect();
    out.push_str(&cells.join("\t"));
    out.push('\n');
}

/// Разбор текста буфера в клетки. Разделитель — табуляция, если она есть в первой
/// строке, иначе `;`, иначе `,`. Клетки в кавычках могут содержать разделитель и
/// перевод строки (`""` внутри — одна кавычка). Пустые строки пропускаются.
pub(super) fn parse_grid(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or_default();
    let sep = if first.contains('\t') {
        '\t'
    } else if first.contains(';') {
        ';'
    } else {
        ','
    };
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    cell.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}

/// Первая строка — заголовки? Да, если хотя бы половина её непустых клеток — названия
/// или имена столбцов (или «имя в коде»).
fn header_targets(t: &Table, first: &[String]) -> Option<Vec<Target>> {
    let targets: Vec<Target> = first
        .iter()
        .map(|cell| {
            let c = cell.trim().to_lowercase();
            if c == ID_HEADER || c == "id" {
                return Target::Id;
            }
            t.columns
                .iter()
                .position(|col| col.id.to_lowercase() == c || col.title.trim().to_lowercase() == c)
                .map_or(Target::Skip, Target::Column)
        })
        .collect();
    let filled = first.iter().filter(|c| !c.trim().is_empty()).count();
    let known = targets.iter().filter(|t| **t != Target::Skip).count();
    (known > 0 && known * 2 >= filled).then_some(targets)
}

/// Вставить клетки в таблицу. Без заголовков клетки идут по столбцам листа по порядку
/// (вложенные списки пропускаются). Имя строки — из столбца «имя в коде», иначе из
/// первого текстового столбца латиницей («Яблоко» → `yabloko`), иначе `stroka_N`.
pub(super) fn apply(t: &mut Table, grid: &[Vec<String>]) -> Pasted {
    let mut done = Pasted::default();
    let Some(first) = grid.first() else {
        return done;
    };
    let (targets, body) = match header_targets(t, first) {
        Some(targets) => {
            for (cell, target) in first.iter().zip(&targets) {
                if *target == Target::Skip && !cell.trim().is_empty() {
                    done.unknown.push(cell.trim().to_string());
                }
            }
            (targets, &grid[1..])
        }
        None => (
            (0..t.columns.len())
                .filter(|&i| !matches!(t.columns[i].kind, Kind::List(_)))
                .map(Target::Column)
                .collect(),
            grid,
        ),
    };
    let name_col = t.columns.iter().position(|c| matches!(c.kind, Kind::Text));
    for line in body {
        let cell_of = |want: &Target| {
            targets
                .iter()
                .position(|t| t == want)
                .and_then(|i| line.get(i))
                .map(|s| s.trim().to_string())
        };
        let id = cell_of(&Target::Id)
            .filter(|s| !s.is_empty())
            .map(|s| to_id(&s))
            .or_else(|| {
                name_col
                    .and_then(|i| cell_of(&Target::Column(i)))
                    .filter(|s| !s.is_empty())
                    .map(|s| to_id(&s))
            })
            .filter(|s| valid_id(s));
        let at = match id
            .as_deref()
            .and_then(|id| t.rows.iter().position(|r| r.id == id))
        {
            Some(i) => {
                done.updated += 1;
                i
            }
            None => {
                let id = id.unwrap_or_else(|| free_id(t, "stroka"));
                t.rows.push(Row {
                    id,
                    base: None,
                    values: Default::default(),
                });
                done.added += 1;
                t.rows.len() - 1
            }
        };
        for (i, target) in targets.iter().enumerate() {
            let Target::Column(ci) = target else { continue };
            let c = &t.columns[*ci];
            if matches!(c.kind, Kind::List(_)) {
                continue;
            }
            let cell = line.get(i).map(|s| s.trim()).unwrap_or_default();
            let key = c.id.clone();
            match parse_value(&c.kind, cell) {
                Some(v) => {
                    t.rows[at].values.insert(key, v);
                }
                None => {
                    t.rows[at].values.remove(&key);
                }
            }
        }
    }
    done
}

/// Значение клетки по виду столбца. Пустая клетка — `None` (значения нет). Число, которое
/// не читается, остаётся текстом: «Проверка» покажет ошибку, а данные не пропадут.
fn parse_value(kind: &Kind, cell: &str) -> Option<Value> {
    if cell.is_empty() {
        return None;
    }
    Some(match kind {
        Kind::Int { .. } | Kind::Float { .. } => {
            let s: String = cell
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .replace(',', ".");
            s.parse::<f64>()
                .map(Value::Number)
                .unwrap_or_else(|_| Value::Text(cell.into()))
        }
        Kind::Bool => match cell.to_lowercase().as_str() {
            "да" | "true" | "истина" | "1" | "yes" | "+" => Value::Bool(true),
            "нет" | "false" | "ложь" | "0" | "no" | "-" => Value::Bool(false),
            _ => Value::Text(cell.into()),
        },
        _ => Value::Text(cell.into()),
    })
}

/// Свободное имя `<base>_N`.
fn free_id(t: &Table, base: &str) -> String {
    (1..)
        .map(|n| format!("{base}_{n}"))
        .find(|id| t.row(id).is_none())
        .unwrap_or_default()
}

/// Имя в коде из названия: латиница, цифры и `_` («Пирог с мясом» → `pirog_s_myasom`).
pub(super) fn to_id(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        match latin(c) {
            Some(l) => out.push_str(l),
            None if c.is_ascii_alphanumeric() => out.push(c),
            None if !out.ends_with('_') => out.push('_'),
            None => {}
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        format!("_{out}")
    } else {
        out
    }
}

/// Русская буква латиницей (как в именах `kuznec`, `yabloko`).
fn latin(c: char) -> Option<&'static str> {
    const ABC: [(char, &str); 33] = [
        ('а', "a"),
        ('б', "b"),
        ('в', "v"),
        ('г', "g"),
        ('д', "d"),
        ('е', "e"),
        ('ё', "e"),
        ('ж', "zh"),
        ('з', "z"),
        ('и', "i"),
        ('й', "y"),
        ('к', "k"),
        ('л', "l"),
        ('м', "m"),
        ('н', "n"),
        ('о', "o"),
        ('п', "p"),
        ('р', "r"),
        ('с', "s"),
        ('т', "t"),
        ('у', "u"),
        ('ф', "f"),
        ('х', "h"),
        ('ц', "c"),
        ('ч', "ch"),
        ('ш', "sh"),
        ('щ', "sch"),
        ('ъ', ""),
        ('ы', "y"),
        ('ь', ""),
        ('э', "e"),
        ('ю', "yu"),
        ('я', "ya"),
    ];
    ABC.iter().find(|(r, _)| *r == c).map(|(_, l)| *l)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eda() -> Table {
        let (data, _) = reyvec_data::Data::from_texts(reyvec_data::EXAMPLE);
        data.tables["eda"].clone()
    }

    #[test]
    fn copy_and_paste_back_is_the_same_table() {
        let t = eda();
        let all: Vec<usize> = (0..t.rows.len()).collect();
        let text = to_tsv(&t, &all);
        assert!(text.starts_with("имя в коде\tНазвание\tЛечит\t"), "{text}");
        assert!(text.contains("yabloko\tЯблоко\t10\tfrukt"), "{text}");
        let mut back = t.clone();
        let done = apply(&mut back, &parse_grid(&text));
        assert_eq!((done.added, done.updated), (0, 3));
        assert!(done.unknown.is_empty());
        assert_eq!(back, t, "вложенные списки не трогаются, остальное то же");
    }

    #[test]
    fn excel_rows_without_header_and_with_russian_numbers() {
        let mut t = eda();
        // Как копирует Excel: клетки через табуляцию, строки через \r\n.
        let text = "Морковь\t7\tfrukt\t#FF8800\r\nСуп из «капусты»\t12,5\t\t\r\n";
        let done = apply(&mut t, &parse_grid(text));
        assert_eq!((done.added, done.updated), (2, 0));
        let m = t.row("morkov").expect("имя латиницей из названия");
        assert_eq!(m.values["lechit"], Value::Number(7.0));
        assert_eq!(m.values["cvet"], Value::Text("#FF8800".into()));
        let s = t.row("sup_iz_kapusty").expect("знаки — в `_`");
        assert_eq!(s.values["lechit"], Value::Number(12.5), "запятая в числе");
        assert!(
            !s.values.contains_key("vid"),
            "пустая клетка — нет значения"
        );
    }

    #[test]
    fn header_by_titles_updates_matching_rows_and_reports_unknown() {
        let mut t = eda();
        let text = "Лечит;Название;Вес\n99;Яблоко;3\nабв;Груша;1\n";
        let done = apply(&mut t, &parse_grid(text));
        assert_eq!((done.added, done.updated), (1, 1));
        assert_eq!(done.unknown, ["Вес"]);
        assert_eq!(
            t.row("yabloko").unwrap().values["lechit"],
            Value::Number(99.0)
        );
        assert_eq!(
            t.row("yabloko").unwrap().values["vid"],
            Value::Text("frukt".into()),
            "столбцы, которых не было в буфере, не трогаются"
        );
        assert_eq!(
            t.row("grusha").unwrap().values["lechit"],
            Value::Text("абв".into()),
            "нечисло остаётся текстом — ошибка в «Проверке», данные целы"
        );
    }

    #[test]
    fn quoted_cells_keep_tabs_and_newlines() {
        let grid = parse_grid("a\t\"b\tc\"\t\"d\nе \"\"ж\"\"\"\n\n1,2\n");
        assert_eq!(grid, [vec!["a", "b\tc", "d\nе \"ж\""], vec!["1,2"]]);
        let mut t = Table::new("X");
        t.rows.push(Row {
            id: "a".into(),
            base: None,
            values: [("name".into(), Value::Text("x\ty \"z\"".into()))].into(),
        });
        let text = to_tsv(&t, &[0]);
        assert_eq!(parse_grid(&text)[1], ["a", "x\ty \"z\""]);
    }

    #[test]
    fn names_from_titles() {
        assert_eq!(to_id("Пирог с мясом"), "pirog_s_myasom");
        assert_eq!(to_id("  Щит №2 "), "schit_2");
        assert_eq!(to_id("2 яблока"), "_2_yabloka");
        assert_eq!(to_id("Ёж"), "ezh");
    }
}
