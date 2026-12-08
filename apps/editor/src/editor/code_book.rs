//! Справочник под кодом поведения (ЛК.5): всё, что движок даёт скрипту, из каталога
//! возможностей (ЛА.1). Слово перетаскивают в код или вставляют двойным щелчком у курсора.

use egui::{FontId, Frame, Margin, RichText, Sense, Stroke, Ui, vec2};

use super::luau_text::{FUNC_TABLES, HERO, Hint, ME};
use super::theme::*;

/// Что вставить в код: текст и где после него встанет курсор (символов от начала вставки).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snippet {
    pub(crate) text: String,
    pub(crate) caret: usize,
}

impl Snippet {
    /// Поле `me.x` — как есть; функция `scene.open(…)` — со скобками, курсор в них.
    pub(crate) fn of(table: &str, cap: &Hint, func: bool) -> Self {
        if func {
            let text = format!("{table}.{}()", cap.name);
            let empty = cap.args.trim().trim_matches(['(', ')']).trim().is_empty();
            let caret = text.chars().count() - usize::from(!empty);
            Self { text, caret }
        } else {
            let text = format!("{table}.{}", cap.name);
            Self {
                caret: text.chars().count(),
                text,
            }
        }
    }
}

/// Раздел справочника: заголовок, таблица Luau, слова, функции ли это.
struct Section {
    title: &'static str,
    table: &'static str,
    caps: &'static [Hint],
    func: bool,
}

fn sections() -> Vec<Section> {
    let mut out = vec![
        Section {
            title: "me — этот предмет",
            table: "me",
            caps: ME,
            func: false,
        },
        Section {
            title: "hero — герой",
            table: "hero",
            caps: HERO,
            func: false,
        },
    ];
    for table in FUNC_TABLES {
        if let (Some(s), Some(funcs)) = (
            reyvec_app::for_editor::catalog::section(table),
            super::luau_text::funcs_of(table),
        ) {
            out.push(Section {
                title: s.title,
                table,
                caps: funcs,
                func: true,
            });
        }
    }
    out
}

/// Подходит ли слово под поиск: имя, русское название или подсказка.
fn fits(find: &str, table: &str, cap: &Hint) -> bool {
    let find = find.trim().to_lowercase();
    find.is_empty()
        || format!("{table}.{}", cap.name)
            .to_lowercase()
            .contains(&find)
        || cap.title.to_lowercase().contains(&find)
        || cap.about.to_lowercase().contains(&find)
}

/// Нарисовать справочник. Ответ — слово, по которому дважды щёлкнули (вставить у курсора).
/// Перетаскиваемое слово уходит в `egui` как груз [`Snippet`]: его принимает поле кода.
pub(crate) fn book(ui: &mut Ui, find: &mut String) -> Option<Snippet> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Справочник").color(TEXT).strong());
        ui.add_space(GAP_M);
        ui.add(
            egui::TextEdit::singleline(find)
                .hint_text("найти: открыть, прыжок, timer…")
                .desired_width(240.0),
        );
        ui.add_space(GAP_M);
        ui.label(
            RichText::new("перетащите слово в код или щёлкните дважды — встанет у курсора")
                .small()
                .color(MUTED),
        );
    });
    ui.add_space(GAP_S);
    egui::ScrollArea::vertical()
        .id_salt("code-book")
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut any = false;
            for s in sections() {
                let caps: Vec<&Hint> = s.caps.iter().filter(|c| fits(find, s.table, c)).collect();
                if caps.is_empty() {
                    continue;
                }
                any = true;
                ui.label(RichText::new(s.title).small().color(TEXT_DIM));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP_S, GAP_S);
                    for cap in caps {
                        let snippet = Snippet::of(s.table, cap, s.func);
                        if let Some(p) = chip(ui, s.table, cap, s.func, snippet) {
                            picked = Some(p);
                        }
                    }
                });
                ui.add_space(GAP_M);
            }
            if !any {
                ui.label(RichText::new("Ничего не нашлось").small().color(MUTED));
            }
        });
    picked
}

/// Одно слово справочника: тянется мышью, двойной щелчок — вставить.
fn chip(ui: &mut Ui, table: &str, cap: &Hint, func: bool, snippet: Snippet) -> Option<Snippet> {
    let color = if func {
        SELECT
    } else if cap.by_script {
        ACCENT
    } else {
        KIND_SCRIPT
    };
    let label = if func {
        format!("{}{}", cap.name, cap.args)
    } else {
        cap.name.to_owned()
    };
    let r = Frame::NONE
        .fill(RAISED)
        .stroke(Stroke::new(LINE, color.gamma_multiply(0.5)))
        .corner_radius(RADIUS_S)
        .inner_margin(Margin::symmetric(GAP_S as i8, 2))
        .show(ui, |ui| {
            ui.label(
                RichText::new(&label)
                    .monospace()
                    .size(FONT_MONO)
                    .color(color),
            );
        })
        .response
        .interact(Sense::click_and_drag());
    let r = r.on_hover_text(format!("{table}.{label}\n{}\n{}", cap.title, cap.about));
    if r.drag_started() || r.dragged() {
        r.dnd_set_drag_payload(snippet.clone());
        if let Some(at) = ui.ctx().pointer_interact_pos() {
            // Слово летит за мышью.
            egui::Area::new(egui::Id::unique("code-book-drag"))
                .order(egui::Order::Tooltip)
                .fixed_pos(at + vec2(GAP_M, GAP_M))
                .interactable(false)
                .show(ui.ctx(), |ui| {
                    Frame::NONE
                        .fill(RAISED)
                        .stroke(Stroke::new(LINE, color))
                        .corner_radius(RADIUS_S)
                        .inner_margin(Margin::symmetric(GAP_S as i8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&snippet.text)
                                    .font(FontId::monospace(FONT_MONO))
                                    .color(color),
                            );
                        });
                });
        }
    }
    r.double_clicked().then_some(snippet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_put_caret_inside_brackets() {
        let open = super::super::luau_text::funcs_of("scene")
            .unwrap()
            .iter()
            .find(|f| !f.args.trim_matches(['(', ')']).is_empty())
            .unwrap();
        let s = Snippet::of("scene", open, true);
        assert!(s.text.ends_with("()"));
        assert_eq!(s.caret, s.text.chars().count() - 1, "курсор между скобок");
        let x = ME.iter().find(|c| c.name == "x").unwrap();
        let s = Snippet::of("me", x, false);
        assert_eq!(s.text, "me.x");
        assert_eq!(s.caret, 4);
    }

    #[test]
    fn search_finds_by_russian_title() {
        let all: Vec<_> = sections()
            .iter()
            .flat_map(|s| s.caps.iter().map(move |c| (s.table, c)))
            .collect();
        assert!(all.len() > 20, "весь каталог в справочнике");
        let found: Vec<_> = all.iter().filter(|(t, c)| fits("открыть", t, c)).collect();
        assert!(!found.is_empty());
        assert!(all.iter().all(|(t, c)| fits("", t, c)));
    }
}
