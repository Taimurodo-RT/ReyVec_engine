//! Ручки рецепта в свойствах (Фб.1б, `docs/roadmap/fabrika.md`): у выбранного файла
//! `.rrecipe` справа — число случайности и все ручки его генератора (числа ползунками,
//! «да/нет» флажками, варианты списком), с пределами и подсказками из самого генератора
//! (`reyvec_sdf::recipe::ParamSpec`).
//!
//! Пока ползунок тянут, правка живёт в черновике (`Explorer::recipe_draft`); файл
//! пишется, когда ползунок отпустили, и тогда миниатюра пересобирается, а открытая сцена
//! с этим рецептом перечитывается сама (движок следит за `.rrecipe`). Комментарии в начале
//! файла остаются, остальное записывается заново в одном виде.

use std::fmt::Write as _;

use reyvec_sdf::recipe::{self, ParamKind, RecipeFile, Value};

use super::*;
use crate::editor::ron_edit::num;
use crate::editor::shape_edit::quoted;

/// Ширина подписи ручки: как у строк свойств (`fact`).
const LABEL: f32 = 110.0;

impl Explorer {
    /// Ручки выбранного рецепта.
    pub(super) fn recipe_knobs(&mut self, ui: &mut Ui, item: &Item) {
        if item.folder || !recipe::is_recipe_file(&item.name) {
            return;
        }
        ui.add_space(GAP_M);
        ui.label(RichText::new("Ручки рецепта").color(TEXT).strong());
        let text = match std::fs::read_to_string(&item.path) {
            Ok(t) => t,
            Err(e) => {
                ui.label(RichText::new(format!("Файл не читается: {e}")).color(WARN));
                return;
            }
        };
        let saved = match RecipeFile::parse(&text) {
            Ok(f) => f,
            Err(e) => {
                ui.label(RichText::new(format!("Рецепт не читается: {e}")).color(WARN));
                return;
            }
        };
        // `parse` уже проверил, что генератор есть.
        let Some(generator) = recipe::generator(&saved.generator) else {
            return;
        };
        let mut file = match &self.recipe_draft {
            Some((p, f)) if p == &item.path => f.clone(),
            _ => saved.clone(),
        };
        fact(
            ui,
            "Генератор",
            &format!("«{}», версия {}", generator.name(), file.generator_version),
        );
        if file.generator_version < generator.version() {
            ui.label(
                RichText::new(format!(
                    "У генератора есть версия {}: рецепт строится по старой, пока в нём \
                     записана {}.",
                    generator.version(),
                    file.generator_version
                ))
                .small()
                .color(MUTED),
            );
        }
        let mut knob = Knob::default();
        row(
            ui,
            "Случайность",
            "Другое число — соседний вариант того же рецепта",
            |ui| {
                let mut seed = file.seed;
                knob.take(ui.add(egui::DragValue::new(&mut seed).speed(0.1)));
                if ui
                    .button("Другой")
                    .on_hover_text("Взять следующее число случайности")
                    .clicked()
                {
                    seed = seed.wrapping_add(1);
                    knob.commit = true;
                }
                file.seed = seed;
            },
        );
        for spec in generator.params() {
            let name = spec.name.to_owned();
            let now = file.params.get(&name).cloned();
            row(ui, spec.name, spec.hint, |ui| match &spec.kind {
                ParamKind::Number {
                    default,
                    min,
                    max,
                    unit,
                } => {
                    let mut v = match now {
                        Some(Value::Number(v)) => v,
                        _ => *default,
                    };
                    let mut slider = egui::Slider::new(&mut v, *min..=*max);
                    if !unit.is_empty() {
                        slider = slider.suffix(format!(" {unit}"));
                    }
                    if knob.take(ui.add(slider)) {
                        file.params.insert(name, Value::Number(v));
                    }
                }
                ParamKind::Flag { default } => {
                    let mut v = match now {
                        Some(Value::Flag(v)) => v,
                        _ => *default,
                    };
                    if knob.take(ui.checkbox(&mut v, "")) {
                        file.params.insert(name, Value::Flag(v));
                    }
                }
                ParamKind::Choice { options } => {
                    let current = match &now {
                        Some(Value::Text(t)) => t.clone(),
                        _ => options
                            .first()
                            .map_or_else(String::new, |o| (*o).to_owned()),
                    };
                    let mut picked = current.clone();
                    crate::editor::widgets::combo(("рецепт", spec.name))
                        .selected_text(&picked)
                        .show_ui(ui, |ui| {
                            for o in *options {
                                ui.selectable_value(&mut picked, (*o).to_owned(), *o);
                            }
                        });
                    if picked != current {
                        file.params.insert(name, Value::Text(picked));
                        knob.commit = true;
                    }
                }
            });
        }
        if !file.params.is_empty()
            && ui
                .button("Ручки по умолчанию")
                .on_hover_text("Убрать из рецепта все ручки; число случайности остаётся")
                .clicked()
        {
            file.params.clear();
            knob.commit = true;
        }
        if file == saved {
            self.recipe_draft = None;
            return;
        }
        if !knob.commit {
            self.recipe_draft = Some((item.path.clone(), file));
            return;
        }
        self.recipe_draft = None;
        if let Err(e) = file.values() {
            self.say(format!("Рецепт не записан: {e}"), true);
            return;
        }
        match crate::editor::disk::write(&item.path, recipe_text(&text, &file)) {
            Ok(()) => {
                self.thumbs.stale(&item.path);
                self.out.push(Out::FilesChanged);
            }
            Err(e) => self.say(format!("Рецепт не записан: {e}"), true),
        }
    }
}

/// Что сделали с ручками в этом кадре.
#[derive(Default)]
struct Knob {
    /// Записать файл: ползунок отпустили, щёлкнули флажок или выбрали вариант.
    commit: bool,
}

impl Knob {
    /// Учитывает ответ поля; `true` — значение поменялось.
    fn take(&mut self, r: egui::Response) -> bool {
        // Пока тянут, пишем только черновик; отпустили или ввели число — в файл.
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            self.commit = true;
        }
        r.changed()
    }
}

/// Строка ручки: подпись (с подсказкой) и поле.
fn row(ui: &mut Ui, name: &str, hint: &str, field: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(LABEL, 18.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL);
                ui.label(RichText::new(name).color(MUTED))
                    .on_hover_text(hint);
            },
        );
        field(ui);
    });
}

/// Текст файла рецепта: комментарии из начала старого текста и рецепт в одном виде.
pub(super) fn recipe_text(old: &str, f: &RecipeFile) -> String {
    let mut out = String::new();
    for line in old.lines() {
        let t = line.trim_start();
        if !t.starts_with("//") && !t.is_empty() {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    let _ = writeln!(out, "(");
    let _ = writeln!(out, "    format: {},", quoted(&f.format));
    let _ = writeln!(out, "    version: {},", f.version);
    let _ = writeln!(out, "    generator: {},", quoted(&f.generator));
    let _ = writeln!(out, "    generator_version: {},", f.generator_version);
    let _ = writeln!(out, "    seed: {},", f.seed);
    if f.params.is_empty() {
        let _ = writeln!(out, "    params: {{}},");
    } else {
        let _ = writeln!(out, "    params: {{");
        for (name, v) in &f.params {
            let v = match v {
                Value::Number(n) => num(f64::from(*n)),
                Value::Flag(b) => b.to_string(),
                Value::Text(t) => quoted(t),
            };
            let _ = writeln!(out, "        {}: {v},", quoted(name));
        }
        let _ = writeln!(out, "    }},");
    }
    out.push_str(")\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recipe_text_keeps_comments_and_reads_back() {
        let old = "// Забор у сада.\n// Вторая строка.\n\n(\n    format: \"reyvec-recipe\",\n    \
                   version: 1,\n    generator: \"забор\",\n    generator_version: 1,\n    \
                   seed: 3,\n    params: { \"длина\": 6.0 },\n)\n";
        let mut f = RecipeFile::parse(old).unwrap();
        f.params.insert("калитка".into(), Value::Flag(true));
        f.params
            .insert("краска".into(), Value::Text("белая".into()));
        f.params.insert("высота".into(), Value::Number(1.0));
        f.seed = 9;
        let text = recipe_text(old, &f);
        assert!(
            text.starts_with("// Забор у сада.\n// Вторая строка.\n\n(\n"),
            "{text}"
        );
        assert_eq!(RecipeFile::parse(&text).unwrap(), f);
        // Целое число пишется с точкой: в файле видно, что это число, а не номер.
        assert!(text.contains("\"высота\": 1.0,"), "{text}");
        f.params.clear();
        let bare = recipe_text(&text, &f);
        assert!(bare.contains("params: {},"));
        assert_eq!(RecipeFile::parse(&bare).unwrap(), f);
    }
}
