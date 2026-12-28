//! Живой фон в карточке стиля (Пд.4, Эф.2): эффекты игры (`ui/fx`) и полки движка
//! (`engine:/fx`, «Огонь», «Портал»…) списком по именам и ползунки настроек из шапки
//! файла эффекта (`// @param`, `@choice`, `@color`).
//!
//! Правка пишет запись `shader("путь", имя: значение, …)` и меняет в ней только ту
//! настройку, которую тронули: настройка из данных игры (`speed: game.hero.hp / 3`)
//! остаётся как была, ползунка у неё нет — только подпись, откуда она.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{RichText, Ui};
use reyvec_ui::effect::{EffectSpec, ParamKind};

use super::style_card::{Card, num};
use crate::editor::theme::*;

/// Приставка полки движка в пути эффекта.
const ENGINE: &str = "engine:/";

/// Эффект на выбор: путь, как в экране, и подпись в списке.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FxFile {
    pub path: String,
    pub label: String,
}

/// Файл эффекта на диске: от папки `ui/` игры или с полки движка.
fn file_of(ui_dir: Option<&Path>, path: &str) -> Option<PathBuf> {
    match path.strip_prefix(ENGINE) {
        Some(rest) => Some(reyvec_files::engine_root().join(rest)),
        None => ui_dir.map(|d| d.join(path)),
    }
}

type SpecCache = HashMap<PathBuf, (Option<SystemTime>, Result<EffectSpec, String>)>;

thread_local! {
    static SPECS: RefCell<SpecCache> = RefCell::new(HashMap::new());
}

/// Шапка эффекта `path` (файл с диска, пока не поменялся — из памяти).
pub(crate) fn spec_of(ui_dir: Option<&Path>, path: &str) -> Result<EffectSpec, String> {
    let file = file_of(ui_dir, path).ok_or_else(|| "нет папки ui/".to_owned())?;
    let time = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    SPECS.with(|c| {
        if let Some((t, s)) = c.borrow().get(&file)
            && *t == time
        {
            return s.clone();
        }
        let s = std::fs::read_to_string(&file)
            .map_err(|e| format!("{}: {e}", file.display()))
            .and_then(|t| EffectSpec::parse(&t));
        c.borrow_mut().insert(file, (time, s.clone()));
        s
    })
}

/// Подпись эффекта в списке: имя из шапки (`@name`), иначе имя файла.
fn label_of(ui_dir: Option<&Path>, path: &str) -> String {
    let title = spec_of(ui_dir, path).map(|s| s.title).unwrap_or_default();
    let file = path.rsplit('/').next().unwrap_or(path);
    match (title.is_empty(), path.starts_with(ENGINE)) {
        (false, true) => format!("{title} (полка движка)"),
        (false, false) => format!("{title} ({file})"),
        (true, _) => path.to_owned(),
    }
}

/// Эффекты на выбор: сперва свои файлы игры (`own` — пути от `ui/`), потом полка движка.
pub(crate) fn choices(ui_dir: Option<&Path>, own: &[String]) -> Vec<FxFile> {
    let mut out: Vec<FxFile> = own
        .iter()
        .map(|p| FxFile {
            path: p.clone(),
            label: label_of(ui_dir, p),
        })
        .collect();
    let mut shelf: Vec<String> = std::fs::read_dir(reyvec_files::engine_root().join("fx"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".slang")
                .then(|| format!("{ENGINE}fx/{name}"))
        })
        .collect();
    shelf.sort();
    out.extend(shelf.into_iter().map(|p| FxFile {
        label: label_of(ui_dir, &p),
        path: p,
    }));
    out
}

/// Запись `shader(…)`: путь и настройки текстом, как их написали.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ShaderCall {
    pub path: String,
    pub args: Vec<(String, String)>,
}

/// Куски через запятую верхнего уровня (не внутри скобок и кавычек).
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, false, 0);
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if quote => i += 1,
            b'"' => quote = !quote,
            b'(' | b'[' | b'{' if !quote => depth += 1,
            b')' | b']' | b'}' if !quote => depth -= 1,
            b',' if !quote && depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

impl ShaderCall {
    /// Из текста модификатора `background(…)`: `shader("fx/a.slang", speed: 2)`.
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let inner = raw.trim().strip_prefix("shader")?.trim();
        let inner = inner.strip_prefix('(')?.strip_suffix(')')?;
        let mut parts = split_top(inner).into_iter();
        let path = parts
            .next()?
            .strip_prefix('"')?
            .strip_suffix('"')?
            .to_owned();
        let args = parts
            .filter_map(|p| {
                let (n, v) = p.split_once(':')?;
                Some((n.trim().to_owned(), v.trim().to_owned()))
            })
            .collect();
        Some(Self { path, args })
    }

    pub(crate) fn text(&self) -> String {
        let mut s = format!("shader(\"{}\"", self.path);
        for (n, v) in &self.args {
            s.push_str(&format!(", {n}: {v}"));
        }
        s.push(')');
        s
    }

    pub(crate) fn get(&self, name: &str) -> Option<&str> {
        self.args
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// Та же запись с настройкой `name` = `value` (текст); остальные — как были.
    pub(crate) fn with(&self, name: &str, value: String) -> Self {
        let mut out = self.clone();
        match out.args.iter_mut().find(|(n, _)| n == name) {
            Some(a) => a.1 = value,
            None => out.args.push((name.to_owned(), value)),
        }
        out
    }
}

/// Число из текста настройки; `None` — это не число, а, например, путь к данным.
fn literal_number(v: &str) -> Option<f32> {
    v.trim().parse().ok()
}

/// Цвет `#RRGGBB` из текста настройки.
fn literal_color(v: &str) -> Option<[u8; 3]> {
    let h = v.trim().trim_matches('"').strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Вариант выбора словом (`"Сетка"` или `Сетка`).
fn literal_word(v: &str) -> &str {
    v.trim().trim_matches('"')
}

/// Ползунки настроек эффекта под выбором файла. Ответ — новая запись фона и
/// «окончательная ли правка» (`false` — ползунок ещё тянут).
pub(crate) fn sliders(
    ui: &mut Ui,
    ui_dir: Option<&Path>,
    call: &ShaderCall,
) -> Option<(String, bool)> {
    let spec = match spec_of(ui_dir, &call.path) {
        Ok(s) => s,
        Err(e) => {
            ui.label(
                RichText::new(format!("Шапка эффекта: {e}"))
                    .color(BAD)
                    .size(FONT_SMALL),
            );
            return None;
        }
    };
    if !spec.about.trim().is_empty() {
        ui.label(
            RichText::new(spec.about.trim())
                .color(MUTED)
                .size(FONT_SMALL),
        );
    }
    let mut out = None;
    let from_data = |ui: &mut Ui, label: &str, v: &str| {
        ui.horizontal(|ui| {
            Card::label(ui, label);
            ui.label(
                RichText::new(format!("из данных: {v}"))
                    .color(MUTED)
                    .size(FONT_SMALL),
            )
            .on_hover_text("Значение считается из данных игры: правьте его в тексте экрана");
        });
    };
    for p in &spec.params {
        let now = call.get(&p.name);
        match &p.kind {
            ParamKind::Number { min, max, default } => {
                let value = match now {
                    None => *default,
                    Some(v) => match literal_number(v) {
                        Some(x) => x,
                        None => {
                            from_data(ui, &p.label, v);
                            continue;
                        }
                    },
                };
                ui.horizontal(|ui| {
                    Card::label(ui, &p.label);
                    let mut x = value;
                    let r = ui.add(egui::Slider::new(&mut x, *min..=*max));
                    // Имя ползунка для чтения с экрана и сценариев: подпись слева — отдельная
                    // надпись, сам ползунок без неё безымянный.
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Slider, true, p.label.as_str())
                    });
                    if r.changed() {
                        let x = (x * 1000.0).round() / 1000.0;
                        out = Some((call.with(&p.name, num(x)).text(), !r.dragged()));
                    }
                    if r.drag_stopped() {
                        out = Some((call.with(&p.name, num(x)).text(), true));
                    }
                });
            }
            ParamKind::Choice { options, default } => {
                let current = match now {
                    None => options.get(*default).cloned().unwrap_or_default(),
                    Some(v) => literal_word(v).to_owned(),
                };
                ui.horizontal(|ui| {
                    Card::label(ui, &p.label);
                    crate::editor::widgets::combo(("fx-choice", p.name.as_str()))
                        .selected_text(current.as_str())
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for o in options {
                                if ui.selectable_label(*o == current, o).clicked() && *o != current
                                {
                                    out =
                                        Some((call.with(&p.name, format!("\"{o}\"")).text(), true));
                                }
                            }
                        });
                });
            }
        }
    }
    if let Some(c) = &spec.color {
        let now = call.get(&c.name);
        match now.map(literal_color) {
            Some(None) => from_data(ui, &c.label, now.unwrap_or_default()),
            rgb => {
                let [r, g, b] = rgb.flatten().unwrap_or(c.default);
                ui.horizontal(|ui| {
                    Card::label(ui, &c.label);
                    let color = reyvec_vector::Color::from_srgb8(r, g, b);
                    if let Some(hex) = Card::color_button(ui, Some(color)) {
                        // Эффекту нужен цвет без прозрачности: #RRGGBB.
                        let hex: String = hex.chars().take(7).collect();
                        out = Some((call.with(&c.name, hex).text(), true));
                    }
                });
            }
        }
    }
    if !call.args.is_empty()
        && ui
            .button("Как в эффекте")
            .on_hover_text("Убрать свои настройки: все ползунки — по умолчанию из шапки файла")
            .clicked()
    {
        let plain = ShaderCall {
            path: call.path.clone(),
            args: Vec::new(),
        };
        out = Some((plain.text(), true));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пд.4: запись фона разбирается и пишется обратно; правка одной настройки не трогает
    /// другие, в том числе настройку из данных игры.
    #[test]
    fn shader_call_keeps_untouched_and_data_args() {
        let raw = "shader(\"engine:/fx/ogon.slang\", speed: game.hero.hp / 3, tint: #FF8000)";
        let c = ShaderCall::parse(raw).unwrap();
        assert_eq!(c.path, "engine:/fx/ogon.slang");
        assert_eq!(c.args.len(), 2);
        assert_eq!(c.text(), raw);
        let c2 = c
            .with("height", "1.2".into())
            .with("tint", "#3AA0FF".into());
        assert_eq!(
            c2.text(),
            "shader(\"engine:/fx/ogon.slang\", speed: game.hero.hp / 3, tint: #3AA0FF, height: 1.2)"
        );
        assert_eq!(literal_number("game.hero.hp / 3"), None);
        assert_eq!(literal_color("#3AA0FF"), Some([0x3A, 0xA0, 0xFF]));
        let plain = ShaderCall::parse("shader(\"fx/a.slang\")").unwrap();
        assert!(plain.args.is_empty());
        assert!(ShaderCall::parse("gradient(#000, #fff, 0)").is_none());
        // Запятая в кавычках и в скобках — не граница настройки.
        let c =
            ShaderCall::parse("shader(\"fx/a,b.slang\", shape: \"Полосы, круги\", k: max(1, 2))")
                .unwrap();
        assert_eq!(c.path, "fx/a,b.slang");
        assert_eq!(c.args[1], ("k".into(), "max(1, 2)".into()));
    }

    /// Пд.4: эффекты полки движка видны в списке по именам из шапки, у каждого шапка
    /// читается (иначе ползунков не будет).
    #[test]
    fn engine_shelf_effects_are_listed_by_name() {
        let all = choices(None, &[]);
        let fire = all
            .iter()
            .find(|f| f.path == "engine:/fx/ogon.slang")
            .expect("огонь на полке");
        assert_eq!(fire.label, "Огонь (полка движка)");
        for f in &all {
            let spec = spec_of(None, &f.path).unwrap_or_else(|e| panic!("{}: {e}", f.path));
            assert!(!spec.title.is_empty(), "{} без @name", f.path);
        }
        let spec = spec_of(None, "engine:/fx/ogon.slang").unwrap();
        assert!(spec.params.iter().any(|p| p.name == "speed"));
        assert!(spec.color.is_some());
    }
}
