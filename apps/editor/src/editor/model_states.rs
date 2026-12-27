//! Состояния модели (Сс.1, Пд.6) в тексте её файла: словарь `states` — «открыт»,
//! «пустой», «заполненный». Состояние — значения ручек (`params`), убранные детали
//! (`hide`) и модели на точках крепления (`put`). Меняется только запись нужного
//! состояния: комментарии над другими остаются.

use std::collections::BTreeMap;

use reyvec_sdf::shape_model::{ModelFile, ModelState};

use super::ron_edit::{EditError, num};
use super::shape_edit::quoted;
use super::socket_edit::{remove_entry, set_entry};

/// Состояния модели из текста её файла (файл не читается — пусто).
pub(crate) fn states(text: &str) -> BTreeMap<String, ModelState> {
    ModelFile::parse(text).map(|f| f.states).unwrap_or_default()
}

/// Значение состояния для файла: пустые части не пишутся.
fn state_text(s: &ModelState) -> String {
    let mut parts = Vec::new();
    if !s.params.is_empty() {
        let list: Vec<String> = s
            .params
            .iter()
            .map(|(k, v)| format!("{}: {}", quoted(k), num(f64::from(*v))))
            .collect();
        parts.push(format!("params: {{{}}}", list.join(", ")));
    }
    if !s.hide.is_empty() {
        let list: Vec<String> = s
            .hide
            .iter()
            .map(|p| {
                let n: Vec<String> = p.iter().map(usize::to_string).collect();
                format!("[{}]", n.join(", "))
            })
            .collect();
        parts.push(format!("hide: [{}]", list.join(", ")));
    }
    if !s.put.is_empty() {
        let list: Vec<String> = s
            .put
            .iter()
            .map(|(k, v)| format!("{}: {}", quoted(k), quoted(v)))
            .collect();
        parts.push(format!("put: {{{}}}", list.join(", ")));
    }
    format!("({})", parts.join(", "))
}

/// Свободное имя нового состояния: «состояние», «состояние 2», …
fn new_name(taken: &BTreeMap<String, ModelState>) -> String {
    let base = "состояние";
    if !taken.contains_key(base) {
        return base.to_owned();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken.contains_key(n))
        .unwrap_or_default()
}

/// Новое состояние из того, что сейчас на подставке: значения ручек `params` (только
/// отличные от файла) и спрятанные детали `hide`. Ответ — текст и имя состояния.
pub(crate) fn add_state(
    text: &str,
    params: &BTreeMap<String, f32>,
    hide: &[Vec<usize>],
) -> Result<(String, String), EditError> {
    let name = new_name(&states(text));
    let s = ModelState {
        params: params.clone(),
        hide: hide.to_vec(),
        put: BTreeMap::new(),
    };
    Ok((set_entry(text, "states", &name, &state_text(&s))?, name))
}

/// Состояние `name` целиком (новые значения).
pub(crate) fn set_state(text: &str, name: &str, s: &ModelState) -> Result<String, EditError> {
    set_entry(text, "states", name, &state_text(s))
}

pub(crate) fn remove_state(text: &str, name: &str) -> Result<String, EditError> {
    remove_entry(text, "states", name)
}

/// Новое имя состояния `from` → `to`: запись пишется под новым именем на место старой.
pub(crate) fn rename_state(text: &str, from: &str, to: &str) -> Result<String, EditError> {
    let to = to.trim();
    let all = states(text);
    if to.is_empty() {
        return Err(EditError("у состояния должно быть имя".into()));
    }
    if from != to && all.contains_key(to) {
        return Err(EditError(format!("состояние «{to}» уже есть")));
    }
    let s = all
        .get(from)
        .ok_or_else(|| EditError(format!("нет состояния «{from}»")))?;
    let t = remove_entry(text, "states", from)?;
    set_entry(&t, "states", to, &state_text(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пд.6: у шкафа читаются его три состояния; новое состояние из ручек и спрятанной
    /// детали встаёт рядом, переименовывается и уходит, а комментарии и другие записи
    /// файла остаются; модель после каждой правки читается.
    #[test]
    fn states_are_added_renamed_and_removed_in_place() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scenes/3d/models/мебель/шкаф.rshape");
        let text = std::fs::read_to_string(path).unwrap();
        let all = states(&text);
        assert_eq!(
            all.keys().map(String::as_str).collect::<Vec<_>>(),
            ["заполненный", "открыт", "пустой"]
        );
        let params = BTreeMap::from([("дверца".to_owned(), 45.0)]);
        let (t, name) = add_state(&text, &params, &[vec![2]]).unwrap();
        assert_eq!(name, "состояние");
        let s = &states(&t)[&name];
        assert_eq!(s.params["дверца"], 45.0);
        assert_eq!(s.hide, vec![vec![2]]);
        assert!(t.contains("// Угол дверцы"), "комментарии на месте");
        let t = rename_state(&t, "состояние", "приоткрыт").unwrap();
        assert!(states(&t).contains_key("приоткрыт"));
        assert!(rename_state(&t, "приоткрыт", "открыт").is_err());
        let t = remove_state(&t, "приоткрыт").unwrap();
        assert_eq!(states(&t), all);
        ModelFile::parse(&t).unwrap();
        // Последнее состояние уходит — уходит и поле.
        let mut t = t;
        for n in all.keys() {
            t = remove_state(&t, n).unwrap();
        }
        assert!(!t.contains("states:"));
        ModelFile::parse(&t).unwrap();
    }
}
