//! Порядок строк в листе (Д.4): сортировка по столбцу и поиск — только вид, файл не
//! меняется; перестановка и копия строки — правки таблицы с отменой.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use reyvec_data::{Row, Table, Value};

/// По чему отсортирован лист.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum SortBy {
    /// По имени в коде.
    Id,
    /// По столбцу с этим именем в коде.
    Column(String),
}

/// Вид листа: сортировка, поиск и выбранные строки. Сбрасывается при открытии другой
/// таблицы.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SheetView {
    /// Столбец и «по убыванию».
    pub sort: Option<(SortBy, bool)>,
    pub query: String,
    /// Строки, выбранные галочками (Д.10), по имени в коде.
    pub selected: std::collections::BTreeSet<String>,
}

impl SheetView {
    /// Строки идут в порядке файла и все видны: тогда их можно перетаскивать.
    pub fn is_plain(&self) -> bool {
        self.sort.is_none() && self.query.trim().is_empty()
    }

    /// Щелчок по стрелке столбца: нет → по возрастанию → по убыванию → нет.
    pub fn cycle(&mut self, by: SortBy) {
        self.sort = match self.sort.take() {
            Some((b, false)) if b == by => Some((by, true)),
            Some((b, true)) if b == by => None,
            _ => Some((by, false)),
        };
    }

    /// Значок Lucide у заголовка столбца.
    pub fn arrow(&self, by: &SortBy) -> &'static str {
        match &self.sort {
            Some((b, false)) if b == by => "arrow-up",
            Some((b, true)) if b == by => "arrow-down",
            _ => "arrow-up-down",
        }
    }
}

/// Номера строк, которые видно в листе, в порядке показа.
pub(super) fn visible(t: &Table, view: &SheetView) -> Vec<usize> {
    let q = view.query.trim().to_lowercase();
    let mut out: Vec<usize> = (0..t.rows.len())
        .filter(|&i| q.is_empty() || row_matches(&t.rows[i], &q))
        .collect();
    if let Some((by, desc)) = &view.sort {
        // Сортировка устойчивая: равные строки остаются в порядке файла.
        out.sort_by(|&a, &b| {
            let o = match by {
                SortBy::Id => cmp_text(&t.rows[a].id, &t.rows[b].id),
                SortBy::Column(c) => cmp_cell(t.rows[a].values.get(c), t.rows[b].values.get(c)),
            };
            if *desc { o.reverse() } else { o }
        });
    }
    out
}

/// Есть ли `q` (уже строчными) в имени строки или в любом её значении, вложенные
/// списки тоже.
fn row_matches(r: &Row, q: &str) -> bool {
    r.id.to_lowercase().contains(q) || values_match(&r.values, q)
}

fn values_match(values: &BTreeMap<String, Value>, q: &str) -> bool {
    values.values().any(|v| match v {
        Value::Text(t) => t.to_lowercase().contains(q),
        Value::Number(n) => n.to_string().contains(q),
        Value::Bool(b) => (if *b { "да" } else { "нет" }).contains(q),
        Value::List(l) => l.iter().any(|m| values_match(m, q)),
    })
}

fn cmp_text(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

/// Сравнение ячеек одного столбца: числа по величине, текст без учёта регистра. Пустые
/// ячейки — первыми по возрастанию и последними по убыванию.
fn cmp_cell(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    fn rank(v: Option<&Value>) -> u8 {
        match v {
            None => 0,
            Some(v) if v.is_empty() => 0,
            Some(Value::Bool(_)) => 1,
            Some(Value::Number(_)) => 2,
            Some(Value::Text(_)) => 3,
            Some(Value::List(_)) => 4,
        }
    }
    match (a, b) {
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.total_cmp(y),
        (Some(Value::Text(x)), Some(Value::Text(y))) if !x.is_empty() && !y.is_empty() => {
            cmp_text(x, y)
        }
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x.cmp(y),
        (Some(Value::List(x)), Some(Value::List(y))) => x.len().cmp(&y.len()),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// Перенести строку `from` так, чтобы она встала перед строкой `before` (номер до
/// переноса; `rows.len()` — в конец). `true`, если порядок поменялся.
pub(super) fn move_row(t: &mut Table, from: usize, before: usize) -> bool {
    let n = t.rows.len();
    if from >= n || before > n || before == from || before == from + 1 {
        return false;
    }
    let r = t.rows.remove(from);
    let to = if before > from { before - 1 } else { before };
    t.rows.insert(to, r);
    true
}

/// Копия строки `i` сразу под ней со свободным именем `<имя>_2`, `<имя>_3`…
/// Возвращает номер копии.
pub(super) fn copy_row(t: &mut Table, i: usize) -> Option<usize> {
    let src = t.rows.get(i)?.clone();
    // `mech_2` копируется в `mech_3`, а не в `mech_2_2`.
    let base = match src.id.rsplit_once('_') {
        Some((b, n)) if !b.is_empty() && n.parse::<u32>().is_ok() => b.to_string(),
        _ => src.id.clone(),
    };
    let id = (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|id| t.row(id).is_none())?;
    t.rows.insert(i + 1, Row { id, ..src });
    Some(i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let mut t = Table::new("Еда");
        let row = |id: &str, name: &str, heal: f64| Row {
            id: id.into(),
            base: None,
            values: BTreeMap::from([
                ("name".into(), Value::Text(name.into())),
                ("heal".into(), Value::Number(heal)),
            ]),
        };
        t.rows = vec![
            row("yabloko", "Яблоко", 5.0),
            row("hleb", "Хлеб", 12.0),
            row("myaso", "мясо жареное", 30.0),
            row("voda", "", 2.0),
        ];
        t
    }

    fn ids(t: &Table, v: &[usize]) -> Vec<String> {
        v.iter().map(|&i| t.rows[i].id.clone()).collect()
    }

    #[test]
    fn sort_by_number_text_and_id_and_back() {
        let t = table();
        let mut view = SheetView::default();
        assert_eq!(
            visible(&t, &view),
            vec![0, 1, 2, 3],
            "без сортировки — как в файле"
        );
        view.cycle(SortBy::Column("heal".into()));
        assert_eq!(
            ids(&t, &visible(&t, &view)),
            ["voda", "yabloko", "hleb", "myaso"]
        );
        assert_eq!(view.arrow(&SortBy::Column("heal".into())), "arrow-up");
        view.cycle(SortBy::Column("heal".into()));
        assert_eq!(
            ids(&t, &visible(&t, &view)),
            ["myaso", "hleb", "yabloko", "voda"]
        );
        view.cycle(SortBy::Column("heal".into()));
        assert!(view.is_plain(), "третий щелчок снимает сортировку");
        // Текст без учёта регистра, пустое — первым по возрастанию.
        view.cycle(SortBy::Column("name".into()));
        assert_eq!(
            ids(&t, &visible(&t, &view)),
            ["voda", "myaso", "hleb", "yabloko"]
        );
        view.cycle(SortBy::Id);
        assert_eq!(
            ids(&t, &visible(&t, &view)),
            ["hleb", "myaso", "voda", "yabloko"]
        );
        assert!(!view.is_plain());
    }

    #[test]
    fn search_finds_names_values_and_lists() {
        let mut t = table();
        t.rows[3].values.insert(
            "sostav".into(),
            Value::List(vec![BTreeMap::from([(
                "chto".into(),
                Value::Text("Родниковая".into()),
            )])]),
        );
        let mut view = SheetView {
            query: "МЯСО".into(),
            ..Default::default()
        };
        assert_eq!(ids(&t, &visible(&t, &view)), ["myaso"], "регистр не важен");
        view.query = "hle".into();
        assert_eq!(ids(&t, &visible(&t, &view)), ["hleb"], "имя в коде");
        view.query = "12".into();
        assert_eq!(ids(&t, &visible(&t, &view)), ["hleb"], "число");
        view.query = "роднико".into();
        assert_eq!(ids(&t, &visible(&t, &view)), ["voda"], "вложенный список");
        view.query = "о".into();
        view.cycle(SortBy::Column("heal".into()));
        assert_eq!(
            ids(&t, &visible(&t, &view)),
            ["voda", "yabloko", "myaso"],
            "поиск и сортировка вместе"
        );
    }

    #[test]
    fn move_rows_up_down_and_to_end() {
        let mut t = table();
        assert!(move_row(&mut t, 3, 0));
        assert_eq!(ids(&t, &[0, 1, 2, 3]), ["voda", "yabloko", "hleb", "myaso"]);
        assert!(move_row(&mut t, 0, 4), "в конец");
        assert_eq!(ids(&t, &[0, 1, 2, 3]), ["yabloko", "hleb", "myaso", "voda"]);
        assert!(move_row(&mut t, 0, 2));
        assert_eq!(ids(&t, &[0, 1, 2, 3]), ["hleb", "yabloko", "myaso", "voda"]);
        assert!(!move_row(&mut t, 1, 1), "на своё место");
        assert!(!move_row(&mut t, 1, 2), "сразу под собой — тоже своё место");
        assert!(!move_row(&mut t, 9, 0));
    }

    #[test]
    fn copy_gets_free_name_under_the_source() {
        let mut t = table();
        assert_eq!(copy_row(&mut t, 0), Some(1));
        assert_eq!(t.rows[1].id, "yabloko_2");
        assert_eq!(t.rows[1].values, t.rows[0].values);
        assert_eq!(copy_row(&mut t, 1), Some(2));
        assert_eq!(t.rows[2].id, "yabloko_3", "копия копии — следующий номер");
        assert_eq!(copy_row(&mut t, 9), None);
    }
}
