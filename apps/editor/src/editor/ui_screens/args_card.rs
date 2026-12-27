//! Значения в скобках блока мышью (СВ.1): связь ползунка, переключателя и поля ввода с
//! данными игры, пределы и шаг ползунка, подсказка и длина поля, число столбцов сетки,
//! имя значка у блока «Значок» и значение полоски.

use super::sample::{Found, Sort};
use super::style_card::Card;
use super::*;

/// Данные, которые есть почти в каждой игре: в списках путей они первыми, сразу за
/// тем, что экран уже читает.
const COMMON: [&str; 12] = [
    "game.hero.hp",
    "game.hero.hp_max",
    "game.hero.coins",
    "game.hero.keys",
    "game.hero.dead",
    "game.level.name",
    "game.level.done",
    "settings.audio.volume",
    "settings.audio.music",
    "settings.player.name",
    "settings.lang",
    "story.talking",
];

/// Что экран читает, общие данные и все пути схемы данных игры (Ст.5; без повторов):
/// для списков путей. Списки и пути с `*` схемы не попадают — их не вставить одной
/// строкой.
pub(super) fn known(src: &str, dir: &Path) -> Found {
    use reyvec_ui::schema::DataKind;
    let mut found = super::sample::find(src);
    let schema = super::panels::data_schema(dir);
    let mut entries: Vec<_> = schema.entries().collect();
    entries.sort_by_key(|(p, _)| COMMON.iter().position(|c| c == p).unwrap_or(usize::MAX));
    for (p, e) in entries {
        let sort = match e.kind {
            DataKind::Number => Sort::Number,
            DataKind::Flag => Sort::Flag,
            DataKind::Text => Sort::Text,
            DataKind::List | DataKind::Point => continue,
        };
        if p.contains("[]") || p.contains('*') || found.values.iter().any(|(q, _)| q == p) {
            continue;
        }
        found.values.push((p.to_owned(), sort));
    }
    found
}

/// Поле, которое сейчас набирают: у какого блока, какое значение и что набрано.
pub(super) type Typing = Option<(Vec<usize>, &'static str, String)>;

/// Однострочное поле, которое записывается, когда из него ушли (Enter или щелчок мимо):
/// тогда `Some(набранное)`, если оно другое.
#[allow(clippy::too_many_arguments)]
pub(super) fn typed(
    ui: &mut Ui,
    typing: &mut Typing,
    path: &[usize],
    key: &'static str,
    now: &str,
    hint: &str,
    label: &str,
    width: f32,
) -> Option<String> {
    if typing
        .as_ref()
        .is_some_and(|(p, k, _)| p.as_slice() != path || *k != key)
    {
        // Набранное для другого поля не переносится сюда.
        let r = ui.add(
            crate::editor::widgets::line(&mut now.to_owned())
                .hint_text(hint)
                .desired_width(width),
        );
        if r.gained_focus() {
            *typing = Some((path.to_vec(), key, now.to_owned()));
        }
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
        return None;
    }
    let (_, _, text) = typing.get_or_insert_with(|| (path.to_vec(), key, now.to_owned()));
    let r = ui.add(
        crate::editor::widgets::line(text)
            .hint_text(hint)
            .desired_width(width),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, label));
    if r.lost_focus() {
        let (_, _, t) = typing.take().unwrap_or_default();
        let t = t.trim().to_owned();
        return (t != now).then_some(t);
    } else if !r.has_focus() {
        *typing = None;
    }
    None
}

/// Значение в скобках по имени (`from: 0`), без имени — первое.
pub(super) fn arg<'a>(args: &'a [(Option<String>, String)], name: Option<&str>) -> Option<&'a str> {
    match name {
        Some(n) => args
            .iter()
            .find(|(k, _)| k.as_deref() == Some(n))
            .map(|(_, v)| v.as_str()),
        None => args
            .first()
            .filter(|(k, _)| k.is_none())
            .map(|(_, v)| v.as_str()),
    }
}

/// Строка для файла: в кавычках, если это не ключ языка `tr(…)` и не уже строка.
pub(super) fn quoted(t: &str) -> String {
    if t.starts_with('"') || t.starts_with("tr(") {
        t.to_owned()
    } else {
        reyvec_ui::edit::quote(t)
    }
}

/// Строка из файла без кавычек (для поля); ключ языка остаётся как есть.
pub(super) fn unquoted(t: &str) -> String {
    t.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .map_or_else(
            || t.to_owned(),
            |t| t.replace("\\\"", "\"").replace("\\\\", "\\"),
        )
}

/// Подпись данных по виду: что можно привязать.
fn sort_word(sort: Sort) -> &'static str {
    match sort {
        Sort::Flag => "да/нет",
        Sort::Number => "число",
        Sort::Text => "текст",
    }
}

impl Card<'_> {
    /// Раздел «Данные и пределы»: есть только у блоков со значениями в скобках.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn values_section(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        kind: &str,
        args: &[(Option<String>, String)],
        found: &Found,
    ) {
        let title = match kind {
            "Slider" | "Toggle" | "TextField" | "Bar" => "Связь с данными",
            "Grid" => "Сетка",
            "Icon" => "Значок",
            _ => return,
        };
        Card::section(ui, title, |ui| match kind {
            "Slider" | "Toggle" | "TextField" => {
                let want = match kind {
                    "Slider" => Sort::Number,
                    "Toggle" => Sort::Flag,
                    _ => Sort::Text,
                };
                self.bind_row(ui, typing, path, args, found, want);
                if kind == "Slider" {
                    let from = num_arg(args, "from").unwrap_or(0.0);
                    let to = num_arg(args, "to").unwrap_or(1.0);
                    let step = num_arg(args, "step").unwrap_or(0.0);
                    self.arg_number(ui, "От", "from", from, -1.0e6..=1.0e6, false);
                    self.arg_number(ui, "До", "to", to, -1.0e6..=1.0e6, false);
                    self.arg_number(ui, "Шаг", "step", step, 0.0..=1.0e5, false);
                    if to <= from {
                        ui.label(
                            RichText::new("«До» должно быть больше «От»")
                                .small()
                                .color(WARN),
                        );
                    }
                }
                if kind == "TextField" {
                    ui.horizontal(|ui| {
                        Card::label(ui, "Подсказка");
                        let now = arg(args, Some("hint")).map(unquoted).unwrap_or_default();
                        if let Some(t) = typed(
                            ui,
                            typing,
                            path,
                            "hint",
                            &now,
                            "Серый текст в пустом поле",
                            "Подсказка поля",
                            170.0,
                        ) {
                            self.edits.push((
                                Edit::Arg("hint", (!t.is_empty()).then(|| quoted(&t))),
                                true,
                            ));
                        }
                    });
                    let max = num_arg(args, "max").unwrap_or(reyvec_ui::model::FIELD_MAX as f32);
                    self.arg_number(ui, "Длина", "max", max, 1.0..=10_000.0, true);
                }
            }
            "Grid" => {
                let n = num_arg(args, "columns").unwrap_or(1.0);
                self.arg_number(ui, "Столбцы", "columns", n, 1.0..=100.0, true);
            }
            "Icon" => {
                ui.horizontal(|ui| {
                    Card::label(ui, "Имя");
                    let now = arg(args, None).map(unquoted).unwrap_or_default();
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "icon",
                        &now,
                        "sword, ph:gear, gi:anvil…",
                        "Имя значка",
                        170.0,
                    ) && !t.is_empty()
                    {
                        self.edits.push((Edit::First(quoted(&t)), true));
                    }
                });
                ui.label(
                    RichText::new(
                        "Значки Lucide по имени; ph: — Phosphor, gi: — игровые game-icons.net",
                    )
                    .small()
                    .color(MUTED),
                );
            }
            "Bar" => {
                ui.horizontal(|ui| {
                    Card::label(ui, "Из данных");
                    let now = arg(args, None).unwrap_or_default().to_owned();
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "bar",
                        &now,
                        "game.hero.hp / game.hero.hp_max",
                        "Значение полоски из данных",
                        200.0,
                    ) && !t.is_empty()
                    {
                        self.edits.push((Edit::First(t), true));
                    }
                });
                let numbers: Vec<&str> = found
                    .values
                    .iter()
                    .filter(|(_, s)| *s == Sort::Number)
                    .map(|(p, _)| p.as_str())
                    .collect();
                if !numbers.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        Card::label(ui, "");
                        ui.menu_button(
                            crate::editor::widgets::with_arrow(ui, "Данные экрана"),
                            |ui| {
                                for p in numbers {
                                    if ui.button(p).clicked() {
                                        self.edits.push((Edit::First(p.to_owned()), true));
                                        ui.close();
                                    }
                                }
                            },
                        );
                    });
                }
            }
            _ => {}
        });
    }

    /// Связь `$путь`: поле и список путей того же вида, которые экран уже читает.
    fn bind_row(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        args: &[(Option<String>, String)],
        found: &Found,
        want: Sort,
    ) {
        let now = arg(args, None)
            .map(|v| v.trim_start_matches('$').to_owned())
            .unwrap_or_default();
        let mut bad = false;
        ui.horizontal(|ui| {
            Card::label(ui, "Данные");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "bind",
                &now,
                "settings.audio.volume",
                "Связь с данными",
                170.0,
            ) {
                let t = t.trim_start_matches('$').to_owned();
                if reyvec_ui::data::is_path(&t) {
                    self.edits.push((Edit::First(format!("${t}")), true));
                } else {
                    bad = true;
                }
            }
            let same: Vec<&str> = found
                .values
                .iter()
                .filter(|(p, s)| *s == want && *p != now)
                .map(|(p, _)| p.as_str())
                .collect();
            if !same.is_empty() {
                ui.menu_button(
                    crate::editor::widgets::arrow(ui, "Данные экрана"),
                    |ui| {
                        for p in same {
                            if ui.button(p).clicked() {
                                self.edits.push((Edit::First(format!("${p}")), true));
                                ui.close();
                            }
                        }
                    },
                )
                .response
                .on_hover_text(format!(
                    "Данные вида «{}», которые экран уже читает",
                    sort_word(want)
                ));
            }
        });
        let note = if bad {
            Some(("Путь в данных игры: settings.… или game.…", WARN))
        } else if now.is_empty() {
            Some(("Блок ни с чем не связан", WARN))
        } else {
            None
        };
        if let Some((t, c)) = note {
            ui.label(RichText::new(t).small().color(c));
        }
    }

    /// Число в скобках по имени (`from: 0`); `whole` — целое.
    fn arg_number(
        &mut self,
        ui: &mut Ui,
        label: &str,
        name: &'static str,
        now: f32,
        range: std::ops::RangeInclusive<f32>,
        whole: bool,
    ) {
        ui.horizontal(|ui| {
            Card::label(ui, label);
            if let Some((v, done)) = Card::number(ui, now, range, "") {
                let v = if whole { v.round() } else { v };
                self.edits
                    .push((Edit::Arg(name, Some(reyvec_ui::edit::number(v))), done));
            }
        });
    }
}

/// Число в скобках по имени.
pub(super) fn num_arg(args: &[(Option<String>, String)], name: &str) -> Option<f32> {
    arg(args, Some(name)).and_then(|v| v.parse().ok())
}
