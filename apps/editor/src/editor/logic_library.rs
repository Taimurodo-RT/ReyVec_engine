//! Библиотека справа от поведения (ЛН.2, раскладка Романа 2026-12-09): все узлы по
//! смыслу, группы свёрнуты, сверху поиск. Узел тянут мышью на холст или ставят двойным
//! щелчком — следом за выделенным и сразу с проводом. У файла кода те же группы, только
//! вместо узлов слова каталога (`scene.open(…)`, `me.x`): их тянут в код.
//!
//! Группы — по тому, что человек хочет сделать, а не по таблицам Luau: «Звук и эффекты»
//! собирает `scene.sound` и `scene.shake`, «Память» — настройки, свои поля, поля героя и
//! переменные мира.

use egui::{Color32, FontId, Frame, Margin, RichText, Sense, Stroke, Ui, vec2};

#[cfg(test)]
use super::code_book;
use super::code_book::Snippet;
use super::icons;
use super::logic_nodes;
use super::luau_text::{FUNC_TABLES, HERO, Hint, ME};
use super::theme::*;

/// Группа библиотеки: название и чем она помогает.
pub(crate) const GROUPS: [(&str, &str); 13] = [
    (
        "События",
        "С чего начинается поведение: касание, вход, сигнал, каждый шаг",
    ),
    ("Ход", "Подождать и выбрать ветку"),
    ("Проверки и числа", "Сравнить, «не», просто число или текст"),
    (
        "Память",
        "Настройки поведения, свои поля предмета, поля героя, переменные мира",
    ),
    (
        "Предметы уровня",
        "Найти, показать, открыть, толкнуть, создать, сигнал другому",
    ),
    (
        "Уровни и земля",
        "Перейти на другой уровень, копать и засыпать",
    ),
    ("Звук и эффекты", "Звук, музыка, частицы, тряска"),
    ("Ввод", "Кнопки игрока"),
    ("Сюжет и задания", "Разговоры, задания, персонажи"),
    (
        "Экраны",
        "Скрипт экрана: нажали, открылся, клавиша; данные screen.*; открыть, назад, закрыть",
    ),
    (
        "Списки и циклы",
        "Список из текста, элемент, добавить, убрать; «Для каждого», «Повторить N раз»",
    ),
    (
        "Свои узлы",
        "Свой узел: начало, «Вернуть», вызвать. Быстрее — выделить узлы и «Сделать узлом»",
    ),
    ("Общее", "Остальное"),
];

/// Номер группы в [`GROUPS`] для вида узла или слова кода (`scene.open`, `me.x`, `wait`).
pub(crate) fn group_of(kind: &str) -> usize {
    let (table, name) = kind.split_once('.').unwrap_or(("", kind));
    match (table, name) {
        ("handlers", _) => 0,
        ("flow", "each" | "repeat") => 10,
        ("fn", _) => 11,
        ("flow", _) | ("", "wait") => 1,
        // ease(имя, t) — число по кривой: к значениям.
        ("", "ease") => 2,
        ("value", "compare" | "not" | "const" | "math" | "pick" | "formula" | "template")
        | ("value", "number" | "text" | "calc") => 2,
        ("value" | "set", "screen") | ("ui" | "game" | "screen", _) => 9,
        ("list", _) | ("value" | "set", "field") => 10,
        ("value" | "set" | "clear" | "me" | "hero", _) | ("story", "get" | "set") => 3,
        ("scene", "travel" | "dig" | "fill") => 5,
        ("scene", "sound" | "music" | "burst" | "shake") => 6,
        ("scene", _) => 4,
        ("input", _) => 7,
        ("story" | "quest" | "npc", _) => 8,
        _ => 12,
    }
}

/// Груз перетаскивания узла из библиотеки: вид узла. Принимает холст.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NodeDrag(pub(crate) String);

/// Что выбрали двойным щелчком.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Picked {
    /// Поставить узел следом за выделенным.
    Node(String),
    /// Вставить слово у курсора в коде.
    Code(Snippet),
}

/// Строка библиотеки: что показать и что отдать.
struct Item {
    group: usize,
    title: String,
    /// Подпись мелко справа: `scene.open` или `me.x`.
    key: String,
    about: String,
    icon: &'static str,
    color: Color32,
    pick: Picked,
}

fn node_items() -> Vec<Item> {
    reyvec_script::graph::kinds()
        .into_iter()
        .filter_map(|kind| {
            let (title, icon, color) = logic_nodes::kind_look(&kind)?;
            Some(Item {
                group: group_of(&kind),
                about: logic_nodes::about(&kind),
                key: kind.clone(),
                title,
                icon,
                color,
                pick: Picked::Node(kind),
            })
        })
        .collect()
}

fn code_items() -> Vec<Item> {
    let mut out = Vec::new();
    let mut push = |table: &str, cap: &Hint, func: bool, color: Color32| {
        let key = format!("{table}.{}", cap.name);
        out.push(Item {
            group: group_of(&key),
            title: cap.title.to_owned(),
            about: cap.about.to_owned(),
            icon: if func { "play" } else { "variable" },
            color,
            pick: Picked::Code(Snippet::of(table, cap, func)),
            key: if func {
                format!("{key}{}", cap.args)
            } else {
                key
            },
        });
    };
    for (table, caps) in [("me", ME), ("hero", HERO)] {
        for cap in caps {
            push(
                table,
                cap,
                false,
                if cap.by_script { ACCENT } else { KIND_SCRIPT },
            );
        }
    }
    for table in FUNC_TABLES {
        for cap in super::luau_text::funcs_of(table).unwrap_or_default() {
            push(table, cap, true, SELECT);
        }
    }
    out
}

/// Подходит ли строка под поиск: русское название, имя, подсказка.
fn fits(find: &str, it: &Item) -> bool {
    find.is_empty()
        || it.title.to_lowercase().contains(find)
        || it.key.to_lowercase().contains(find)
        || it.about.to_lowercase().contains(find)
}

/// Нарисовать библиотеку на всю высоту `ui`. `nodes` — открыт граф узлов (иначе код).
/// Ответ — то, по чему дважды щёлкнули.
pub(crate) fn panel(ui: &mut Ui, nodes: bool, find: &mut String) -> Option<Picked> {
    let mut picked = None;
    ui.label(
        RichText::new(if nodes {
            "Узлы"
        } else {
            "Справочник"
        })
        .size(FONT_HEADING)
        .color(Color32::WHITE),
    );
    ui.add_space(GAP_XS);
    ui.label(
        RichText::new(if nodes {
            "Тяните узел на холст или щёлкните дважды — встанет следом за выделенным"
        } else {
            "Тяните слово в код или щёлкните дважды — встанет у курсора"
        })
        .small()
        .color(MUTED),
    );
    ui.add_space(GAP_S);
    ui.add(
        crate::editor::widgets::line(find)
            .hint_text(if nodes {
                "Найти узел: ждать, звук, сигнал…"
            } else {
                "Найти: открыть, прыжок, me.x…"
            })
            .desired_width(f32::INFINITY),
    );
    ui.add_space(GAP_S);
    let needle = find.trim().to_lowercase();
    let items = if nodes { node_items() } else { code_items() };
    let searching = !needle.is_empty();
    egui::ScrollArea::vertical()
        .id_salt(("logic-library-items", nodes))
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut any = false;
            for (g, (title, about)) in GROUPS.iter().enumerate() {
                let list: Vec<&Item> = items
                    .iter()
                    .filter(|it| it.group == g && fits(&needle, it))
                    .collect();
                if list.is_empty() {
                    continue;
                }
                any = true;
                let head = RichText::new(format!("{title}  ·  {}", list.len())).color(TEXT);
                let mut h = crate::editor::widgets::fold(head)
                    .id_salt(("logic-library-group", nodes, g))
                    .default_open(false);
                if searching {
                    h = h.open(Some(true));
                }
                let r = h.show(ui, |ui| {
                    for it in list {
                        if let Some(p) = row(ui, it) {
                            picked = Some(p);
                        }
                    }
                });
                r.header_response.on_hover_text(*about);
            }
            if !any {
                ui.label(RichText::new("Ничего не нашлось").small().color(MUTED));
            }
        });
    picked
}

/// Строка: значок цвета группы узла, название, ключ мелко. Тянется, двойной щелчок —
/// выбрать.
fn row(ui: &mut Ui, it: &Item) -> Option<Picked> {
    let width = ui.available_width();
    let (rect, r) = ui.allocate_exact_size(vec2(width, 24.0), Sense::click_and_drag());
    if r.hovered() || r.dragged() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let p = ui.painter();
    icons::paint(
        p,
        egui::pos2(rect.left() + 12.0, rect.center().y),
        it.icon,
        it.color,
    );
    let title = p.layout_no_wrap(it.title.clone(), FontId::proportional(13.5), TEXT);
    let title_w = title.size().x;
    p.galley(
        egui::pos2(rect.left() + 26.0, rect.center().y - title.size().y / 2.0),
        title,
        TEXT,
    );
    // Имя мелко справа (`scene.open`, `me.x`), если помещается; аргументы — в подсказке.
    let key = match &it.pick {
        Picked::Node(_) if it.key.starts_with("handlers.") => "",
        _ => it.key.split('(').next().unwrap_or_default(),
    };
    let key = p.layout_no_wrap(key.to_owned(), FontId::monospace(10.5), MUTED);
    if 26.0 + title_w + GAP_L + key.size().x + 4.0 <= rect.width() {
        p.galley(
            egui::pos2(
                rect.right() - 4.0 - key.size().x,
                rect.center().y - key.size().y / 2.0,
            ),
            key,
            MUTED,
        );
    }
    let r = r
        .on_hover_text(format!("{}   {}\n{}", it.title, it.key, it.about))
        .on_hover_cursor(egui::CursorIcon::Grab);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &it.title));
    if r.drag_started() || r.dragged() {
        match &it.pick {
            Picked::Node(kind) => r.dnd_set_drag_payload(NodeDrag(kind.clone())),
            Picked::Code(s) => r.dnd_set_drag_payload(s.clone()),
        }
        if let Some(at) = ui.ctx().pointer_interact_pos() {
            // Узел или слово летит за мышью.
            egui::Area::new(egui::Id::unique("logic-library-drag"))
                .order(egui::Order::Tooltip)
                .fixed_pos(at + vec2(GAP_M, GAP_M))
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(RAISED)
                        .stroke(Stroke::new(LINE, it.color))
                        .corner_radius(RADIUS_S)
                        .inner_margin(Margin::symmetric(GAP_M as i8, 3))
                        .show(ui, |ui| {
                            ui.label(RichText::new(&it.title).color(it.color));
                        });
                });
        }
    }
    r.double_clicked().then(|| it.pick.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_node_has_a_group_and_a_title() {
        let items = node_items();
        assert_eq!(items.len(), reyvec_script::graph::kinds().len());
        // «Общее» почти пусто: у каждого узла своё место по смыслу.
        let other: Vec<&str> = items
            .iter()
            .filter(|i| i.group == GROUPS.len() - 1)
            .map(|i| i.key.as_str())
            .collect();
        assert!(other.is_empty(), "без группы: {other:?}");
        for (g, (title, _)) in GROUPS.iter().enumerate().take(GROUPS.len() - 1) {
            assert!(items.iter().any(|i| i.group == g), "пустая группа {title}");
        }
        let sound = items.iter().find(|i| i.key == "scene.sound").unwrap();
        assert_eq!(GROUPS[sound.group].0, "Звук и эффекты");
        assert!(items.iter().all(|i| !i.title.is_empty()));
        // Вт.7: узлы экрана и списков — в своих группах, значки есть в наборе Lucide.
        for (key, group) in [
            ("ui.on_click", "Экраны"),
            ("ui.open", "Экраны"),
            ("screen.write", "Экраны"),
            ("flow.each", "Списки и циклы"),
            ("list.split", "Списки и циклы"),
            ("value.formula", "Проверки и числа"),
            ("value.template", "Проверки и числа"),
        ] {
            let it = items
                .iter()
                .find(|i| i.key == key)
                .unwrap_or_else(|| panic!("{key}"));
            assert_eq!(GROUPS[it.group].0, group, "{key}");
        }
        for it in &items {
            assert!(
                reyvec_icons::svg(it.icon, 2.0, "#FFFFFF").is_some(),
                "нет значка {} у {}",
                it.icon,
                it.key
            );
        }
    }

    #[test]
    fn code_has_the_same_words_as_the_old_book() {
        assert_eq!(code_items().len(), code_book::count());
        let find = "открыть";
        assert!(code_items().iter().any(|i| fits(find, i)));
    }
}
