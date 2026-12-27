//! Факты экрана для логики (ЛЭ.1): что из файла `.rui` видно скрипту экрана — имена
//! экранов, блоки с `.id(…)` и какие события они шлют, ключи `screen.*`, которые файл
//! читает. По ним вкладка «Логика» заполняет списки узлов и подсказки Luau
//! (`ui.on_click("buy", …)`), а проверка находит опечатки в именах.
//!
//! Факты берутся из разобранного файла (после подстановки элементов библиотеки), а не
//! из собранного экрана: блок внутри `for` виден, даже когда список ещё пуст.

use crate::syntax::{Arg, Modifier, Node, ScreenDecl, Value};

/// Что видно скрипту экрана в одном файле `.rui`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScreenFacts {
    /// Экраны файла по порядку: для `ui.on_open("Shop", …)` и `ui.open("Shop")`.
    pub screens: Vec<String>,
    /// Блоки с `.id(…)`; одно имя на экране — одна запись.
    pub elements: Vec<ElementFact>,
    /// Ключи `screen.…`, которые файл читает (тексты, условия, списки `for`), по
    /// алфавиту, без повторов.
    pub reads: Vec<String>,
}

/// Блок с именем для логики.
#[derive(Clone, Debug, PartialEq)]
pub struct ElementFact {
    /// `.id(…)` блока.
    pub id: String,
    /// На каком экране файла он стоит.
    pub screen: String,
    /// Вид блока: `Button`, `TextField`, `Row`…
    pub kind: String,
    /// События, которые он шлёт скрипту: `click`, `change`, `submit`, `drop` (имена как
    /// в `ui.on_click`, `ui.on_change`…). Пусто — блок только назван.
    pub events: Vec<&'static str>,
    /// Стоит внутри `for`: обработчик получает номер строки.
    pub in_row: bool,
}

impl ScreenFacts {
    /// Проверка имён скрипта экрана (ЛЭ.7): обработчики `ui.on_*` (вид и имя) против
    /// экранов и блоков `.id(…)` файла. Ответ — что сказать автору, по строке на ошибку.
    pub fn check_handlers(&self, handlers: &[(&str, String)]) -> Vec<String> {
        let mut out = Vec::new();
        for (kind, key) in handlers {
            let call = format!("ui.on_{kind}(\"{key}\")");
            if *kind == "key" {
                if *key != "*" && !crate::KEY_NAMES.contains(&key.as_str()) {
                    let known: Vec<&str> = crate::KEY_NAMES.to_vec();
                    out.push(format!(
                        "{call}: такой клавиши нет — обработчик не сработает.{}",
                        maybe(key, &known)
                    ));
                }
                continue;
            }
            if matches!(*kind, "open" | "close") {
                if !self.screens.iter().any(|s| s == key) {
                    let known: Vec<&str> = self.screens.iter().map(String::as_str).collect();
                    out.push(format!(
                        "{call}: экрана «{key}» в файле нет.{}",
                        maybe(key, &known)
                    ));
                }
                continue;
            }
            let named: Vec<&ElementFact> = self.elements.iter().filter(|e| &e.id == key).collect();
            if named.is_empty() {
                let known: Vec<&str> = self.elements.iter().map(|e| e.id.as_str()).collect();
                out.push(format!(
                    "{call}: блока с .id({key}) на экранах файла нет — обработчик не сработает.{}",
                    maybe(key, &known)
                ));
            } else if !named.iter().any(|e| e.events.contains(kind)) {
                let e = named[0];
                let sends = if e.events.is_empty() {
                    "ничего не шлёт".to_owned()
                } else {
                    format!("шлёт {}", e.events.join(", "))
                };
                out.push(format!(
                    "{call}: блок .id({key}) ({}) не шлёт {kind}, он {sends}",
                    e.kind
                ));
            }
        }
        out
    }
}

fn maybe(word: &str, known: &[&str]) -> String {
    crate::model::suggest(word, known)
        .map(|s| format!(" Может, {s}?"))
        .unwrap_or_default()
}

/// Факты по объявлениям экранов файла.
pub(crate) fn of(decls: &[ScreenDecl]) -> ScreenFacts {
    let mut out = ScreenFacts::default();
    for d in decls {
        out.screens.push(d.name.clone());
        for m in &d.modifiers {
            reads_in_modifier(m, &mut out.reads);
        }
        for n in &d.children {
            walk(n, &d.name, false, &mut out);
        }
    }
    out.reads.sort();
    out.reads.dedup();
    out
}

fn walk(n: &Node, screen: &str, in_row: bool, out: &mut ScreenFacts) {
    for a in &n.args {
        reads_in(&a.value, &mut out.reads);
    }
    for m in &n.modifiers {
        reads_in_modifier(m, &mut out.reads);
    }
    let row = in_row || n.kind == "for";
    if let Some(id) = id_of(&n.modifiers) {
        let events = events_of(n);
        match out
            .elements
            .iter_mut()
            .find(|e| e.id == id && e.screen == screen)
        {
            Some(e) => {
                for ev in events {
                    if !e.events.contains(&ev) {
                        e.events.push(ev);
                    }
                }
                e.in_row |= in_row;
            }
            None => out.elements.push(ElementFact {
                id,
                screen: screen.to_owned(),
                kind: n.kind.clone(),
                events,
                in_row,
            }),
        }
    }
    for c in n.children.iter().flatten() {
        walk(c, screen, row, out);
    }
}

fn id_of(modifiers: &[Modifier]) -> Option<String> {
    modifiers
        .iter()
        .rev()
        .find(|m| m.name == "id")
        .and_then(|m| match m.args.first() {
            Some(Arg {
                value: Value::Name(n) | Value::Text(n),
                ..
            }) => Some(n.clone()),
            _ => None,
        })
}

/// Какие события шлёт блок — так же, как его понимает модель (`model.rs`).
fn events_of(n: &Node) -> Vec<&'static str> {
    let has = |name: &str| n.modifiers.iter().any(|m| m.name == name);
    let mut out = Vec::new();
    if n.kind == "Button" || has("press") {
        out.push("click");
    }
    // Поле (Вт.15) шлёт `change` на каждую букву и `submit` на Enter.
    if matches!(n.kind.as_str(), "Slider" | "Toggle" | "TextField")
        || has("toggle")
        || has("expand")
        || has("slide")
        || has("choose")
    {
        out.push("change");
    }
    if n.kind == "TextField" {
        out.push("submit");
    }
    if has("drop") {
        out.push("drop");
    }
    // Мышь над блоком и удержание (Вз.7) — у всего, что ловит мышь.
    let pointer = ["drag", "hotkey", "repeat", "hold", "double", "focusable"];
    if !out.is_empty() || pointer.iter().any(|m| has(m)) {
        out.extend(["hover", "leave", "hold"]);
    }
    out
}

fn reads_in_modifier(m: &Modifier, out: &mut Vec<String>) {
    for a in &m.args {
        reads_in(&a.value, out);
    }
    for i in m.inner.iter().flatten() {
        reads_in_modifier(i, out);
    }
}

fn reads_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Name(p) | Value::Bind(p) => push_screen_path(p, out),
        // Вставки в текст: "Цена: \(screen.price)".
        Value::Text(t) => {
            let mut rest = t.as_str();
            while let Some(at) = rest.find("screen.") {
                let before = rest[..at].chars().next_back();
                let tail = &rest[at..];
                let end = tail
                    .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
                    .unwrap_or(tail.len());
                if !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
                    push_screen_path(tail[..end].trim_end_matches('.'), out);
                }
                rest = &tail[end.max(1)..];
            }
        }
        Value::Call(_, args) => args.iter().for_each(|a| reads_in(&a.value, out)),
        Value::Op(a, _, b) => {
            reads_in(a, out);
            reads_in(b, out);
        }
        Value::If(c, a, b) => {
            reads_in(c, out);
            reads_in(a, out);
            reads_in(b, out);
        }
        _ => {}
    }
}

fn push_screen_path(p: &str, out: &mut Vec<String>) {
    if p.strip_prefix("screen.").is_some_and(|r| !r.is_empty()) {
        out.push(p.to_owned());
    }
}

#[cfg(test)]
mod check_tests {
    use super::*;

    /// ЛЭ.7: опечатка в имени обработчика, не тот вид события, чужой экран.
    #[test]
    fn handler_names_are_checked_against_blocks_and_screens() {
        let doc = crate::syntax::parse_file(
            "screen Shop {\n    Button(\"Купить\").id(buy)\n    Slider($screen.v).id(volume)\n    Text(\"x\").id(label)\n}\n",
            0,
        )
        .unwrap();
        let f = of(&doc.screens);
        let h = |k: &'static str, n: &str| (k, n.to_owned());
        let out = f.check_handlers(&[
            h("click", "buy"),
            h("change", "volume"),
            h("open", "Shop"),
            h("click", "by"),
            h("change", "buy"),
            h("close", "Shp"),
            h("click", "label"),
        ]);
        assert_eq!(out.len(), 4, "{out:#?}");
        assert!(
            out[0].contains("ui.on_click(\"by\")") && out[0].contains("Может, buy?"),
            "{out:?}"
        );
        assert!(
            out[1].contains("не шлёт change") && out[1].contains("шлёт click"),
            "{out:?}"
        );
        assert!(
            out[2].contains("Shp") && out[2].contains("Может, Shop?"),
            "{out:?}"
        );
        assert!(out[3].contains("ничего не шлёт"), "{out:?}");
        // Вт.1: клавиши — по списку имён, без .id.
        let out = f.check_handlers(&[h("key", "up"), h("key", "*"), h("key", "entr")]);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].contains("Может, enter?"), "{out:?}");
    }
}
