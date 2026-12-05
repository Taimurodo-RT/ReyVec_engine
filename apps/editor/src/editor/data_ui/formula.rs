//! Ячейка «условие Luau» (Д.9): проверка тем же Luau, что у движка, опечатки в
//! `data.<таблица>.<строка>.<поле>` и подсказка имён по Tab — как в редакторе кода.
//!
//! В ячейке пишут выражение (`hero.hp < 10`, `data.eda.yabloko.lechit * 2`) или
//! несколько строк кода. Выражение проверяется как `return (…)`, а если так не
//! читается — как код целиком. Скрипт не запускается: Luau только переводит его в
//! байт-код.

use std::cell::RefCell;
use std::collections::HashMap;

use egui::{Id, RichText, TextEdit, Ui};
use reyvec_data::Data;

use super::super::luau_text::{self, DataNames};
use super::super::theme::*;

/// Сколько проверок помнить (ячейки перерисовываются каждый кадр).
const CACHE: usize = 4096;
/// Имя куска в сообщениях Luau.
const NAME: &str = "ячейка";

thread_local! {
    static LUA: mlua::Lua = mlua::Lua::new();
    static CHECKED: RefCell<HashMap<String, Option<String>>> = RefCell::new(HashMap::new());
}

/// Имена таблиц, строк и полей для подсказок и проверки `data.…`.
pub(super) fn names_of(data: &Data) -> DataNames {
    DataNames {
        tables: data
            .tables
            .iter()
            .map(|(id, t)| {
                let rows = t.rows.iter().map(|r| r.id.clone()).collect();
                let mut fields: Vec<String> = t.columns.iter().map(|c| c.id.clone()).collect();
                fields.push("id".into());
                (id.clone(), (rows, fields))
            })
            .collect(),
    }
}

/// Ошибка Luau в тексте ячейки по-русски (без проверки имён). Пустое — без ошибки.
fn syntax(text: &str) -> Option<String> {
    if text.trim().is_empty() {
        return None;
    }
    if let Some(have) = CHECKED.with(|c| c.borrow().get(text).cloned()) {
        return have;
    }
    let found = LUA.with(|lua| {
        let compiles = |code: &str| {
            lua.load(code)
                .set_name(format!("={NAME}"))
                .into_function()
                .map(|_| ())
                .map_err(|e| e.to_string())
        };
        let as_expr = compiles(&format!("return ({text}\n)"));
        match as_expr {
            Ok(()) => None,
            Err(e) => match compiles(text) {
                Ok(()) => None,
                // Сообщение от попытки «выражением»: оно понятнее для одной строки.
                Err(block) => Some(message(if text.contains('\n') { &block } else { &e })),
            },
        }
    });
    CHECKED.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() >= CACHE {
            c.clear();
        }
        c.insert(text.to_string(), found.clone());
    });
    found
}

/// «ячейка:1: Expected …» → «Ожидалось …» (строку не пишем: ячейка маленькая).
fn message(raw: &str) -> String {
    let first = raw.lines().next().unwrap_or(raw);
    let tail = first
        .find(&format!("{NAME}:"))
        .map(|at| &first[at + NAME.len() + 1..])
        .map(|t| t.trim_start_matches(|c: char| c.is_ascii_digit()))
        .map(|t| t.trim_start_matches(':').trim())
        .unwrap_or(first);
    format!("ошибка Luau: {}", luau_text::russian(tail))
}

/// Ошибка ячейки «условие Luau»: Luau не читает текст или в `data.…` опечатка.
pub(super) fn problem(text: &str, names: &DataNames) -> Option<String> {
    syntax(text).or_else(|| {
        luau_text::data_warnings(text, names)
            .into_iter()
            .next()
            .map(|w| w.text)
    })
}

/// Что подсказать у курсора: (начало слова, байт; набранное; варианты).
pub(super) fn suggest(
    text: &str,
    cursor: usize,
    names: &DataNames,
) -> Option<(usize, String, Vec<String>)> {
    luau_text::data_complete(text, cursor, names).or_else(|| luau_text::complete(text, cursor))
}

/// Поле ячейки «условие Luau» с подсказкой: под полем варианты, Tab берёт первый.
/// Возвращает новый текст, если его поменяли.
pub(super) fn field(
    ui: &mut Ui,
    salt: Id,
    current: &str,
    w: f32,
    names: &DataNames,
) -> Option<String> {
    let mut s = current.to_string();
    // Пока есть подсказка, Tab не уводит из поля, а вставляет имя.
    let lock_id = salt.with("tab-lock");
    let lock = ui.data(|d| d.get_temp::<bool>(lock_id)).unwrap_or(false);
    let out = TextEdit::singleline(&mut s)
        .id(salt)
        .lock_focus(lock)
        .hint_text("условие Luau")
        .font(egui::TextStyle::Monospace)
        .desired_width(w)
        .show(ui);
    let focused = out.response.has_focus();
    let cursor = out.cursor_range.map(|r| r.primary.index.0);
    let mut offered = false;
    if focused && let Some(at) = cursor {
        let byte = s.char_indices().nth(at).map_or(s.len(), |(b, _)| b);
        if let Some((start, typed, found)) = suggest(&s, byte, names) {
            let tab = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            if tab && let Some(first) = found.first() {
                s.replace_range(start..byte, first);
                let new_at = s[..start + first.len()].chars().count();
                let mut state = out.state.clone();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(
                        egui::text::CCursor::new(new_at),
                    )));
                state.store(ui.ctx(), salt);
            } else {
                hint(ui, out.response.rect, salt, &typed, &found);
            }
            offered = true;
        }
    }
    if offered != lock {
        ui.data_mut(|d| d.insert_temp(lock_id, offered));
    }
    (s != current).then_some(s)
}

/// Варианты под полем, поверх листа.
fn hint(ui: &Ui, field: egui::Rect, salt: Id, typed: &str, found: &[String]) {
    egui::Area::new(salt.with("hint"))
        .order(egui::Order::Tooltip)
        .fixed_pos(field.left_bottom() + egui::vec2(0.0, 2.0))
        .show(ui.ctx(), |ui| {
            super::card_frame().show(ui, |ui| {
                for (i, f) in found.iter().take(8).enumerate() {
                    let text = RichText::new(f).monospace().size(FONT_SMALL);
                    ui.label(if i == 0 {
                        text.color(SELECT)
                    } else {
                        text.color(TEXT)
                    });
                }
                if found.len() > 8 {
                    ui.label(
                        RichText::new(format!("и ещё {}", found.len() - 8))
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                }
                ui.label(
                    RichText::new(format!("Tab — вставить первое вместо «{typed}»"))
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> DataNames {
        let (data, _) = Data::from_texts(reyvec_data::EXAMPLE);
        names_of(&data)
    }

    #[test]
    fn expressions_and_blocks_are_checked_like_the_engine() {
        let n = names();
        assert_eq!(problem("hero.hp < 10 and not hero.dead", &n), None);
        assert_eq!(problem("data.eda.yabloko.lechit * 2", &n), None);
        assert_eq!(
            problem("local x = 1\nreturn x + 1", &n),
            None,
            "код в несколько строк"
        );
        assert_eq!(problem("", &n), None, "пусто — не ошибка");
        let bad = problem("hero.hp <", &n).expect("незаконченное выражение");
        assert!(bad.starts_with("ошибка Luau: "), "{bad}");
        assert!(!bad.contains("ячейка:"), "без служебного имени: {bad}");
        let typo = problem("data.eda.yabloco.lechit", &n).expect("опечатка в строке");
        assert!(
            typo.contains("yabloco") && typo.contains("yabloko"),
            "{typo}"
        );
    }

    #[test]
    fn suggestions_after_data_and_words() {
        let n = names();
        let text = "data.eda.ya";
        let (start, typed, found) = suggest(text, text.len(), &n).expect("строки таблицы");
        assert_eq!((start, typed.as_str()), (9, "ya"));
        assert_eq!(found, ["yabloko"]);
        let text = "data.e";
        let (_, _, found) = suggest(text, text.len(), &n).expect("таблицы");
        assert!(found.contains(&"eda".to_string()), "{found:?}");
    }
}
