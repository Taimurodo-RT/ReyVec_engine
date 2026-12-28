//! Окно «Эффекты экрана» песочницы (Эф.1): библиотека живых фонов с ползунками.
//!
//! Эффекты — файлы `.slang` с полки движка (`engine-content/fx`, в экране
//! `shader("engine:/fx/ogon.slang")`) и свои у игры (`ui/fx`). Ползунки берутся из шапки
//! файла (`reyvec_ui::effect`). Окно показывает поверх сцены либо все эффекты плитками,
//! либо выбранный на всё окно, и строку для экрана `.rui` с выставленными значениями.
//!
//! Экран окна собирается текстом один раз на вид; настройки в нём — пути данных
//! `screen.fx<номер>.<имя>`, так что ползунок меняет только данные: файл эффекта не
//! перечитывается и программа видеокарты не пересобирается.

use std::path::{Path, PathBuf};

use reyvec_ui::UiScreen;
use reyvec_ui::effect::{EffectSpec, ParamKind};

use crate::rui_demo::Layer;

/// Номер атласа букв окна (у экранов песочницы свои номера, до 15).
const SLOT: u64 = 15;

/// Как показывать эффекты.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View {
    /// Все плитками на тёмном фоне, выбранный обведён.
    All,
    /// Выбранный на всё окно поверх сцены: прозрачные (огонь, дым) видны над игрой.
    One,
}

/// Эффект из библиотеки и его нынешние настройки.
pub(crate) struct Entry {
    /// Путь для `shader(…)`: `engine:/fx/ogon.slang` или `fx/sparks.slang` (от `ui/`).
    pub path: String,
    pub spec: EffectSpec,
    /// Ошибка шапки файла: ползунков нет.
    pub error: Option<String>,
    pub values: Vec<f32>,
    /// sRGB.
    pub color: [u8; 3],
}

impl Entry {
    fn read(path: String, file: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(file).ok()?;
        let (spec, error) = match EffectSpec::parse(&text) {
            Ok(s) => (s, None),
            Err(e) => (EffectSpec::default(), Some(e)),
        };
        let values = spec.params.iter().map(|p| p.default_value()).collect();
        let color = spec.color.as_ref().map_or([255; 3], |c| c.default);
        Some(Self {
            path,
            spec,
            error,
            values,
            color,
        })
    }

    /// Имя для списка: `@name` или имя файла.
    pub fn title(&self) -> String {
        if self.spec.title.is_empty() {
            Path::new(&self.path)
                .file_stem()
                .map_or_else(|| self.path.clone(), |s| s.to_string_lossy().into_owned())
        } else {
            self.spec.title.clone()
        }
    }

    /// Вернуть настройки по умолчанию.
    pub fn reset(&mut self) {
        self.values = self.spec.params.iter().map(|p| p.default_value()).collect();
        self.color = self.spec.color.as_ref().map_or([255; 3], |c| c.default);
    }

    /// `shader(…)` с теми настройками, что отличаются от умолчания, — для экрана `.rui`.
    pub fn call(&self) -> String {
        let mut out = format!("shader(\"{}\"", self.path);
        for (p, v) in self.spec.params.iter().zip(&self.values) {
            if (v - p.default_value()).abs() < 1e-4 {
                continue;
            }
            match &p.kind {
                ParamKind::Number { .. } => out.push_str(&format!(", {}: {}", p.name, num(*v))),
                ParamKind::Choice { options, .. } => {
                    let o = options.get(*v as usize).map_or("", String::as_str);
                    out.push_str(&format!(", {}: \"{o}\"", p.name));
                }
            }
        }
        if let Some(c) = &self.spec.color
            && c.default != self.color
        {
            out.push_str(&format!(", {}: {}", c.name, hex(self.color)));
        }
        out.push(')');
        out
    }

    /// Тот же вызов, но настройки — пути данных окна (`screen.fx<i>.<имя>`).
    fn bound_call(&self, i: usize) -> String {
        let mut out = format!("shader(\"{}\"", self.path);
        for p in &self.spec.params {
            out.push_str(&format!(", {0}: screen.fx{i}.{0}", p.name));
        }
        if let Some(c) = &self.spec.color {
            out.push_str(&format!(", {0}: screen.fx{i}.{0}", c.name));
        }
        out.push(')');
        out
    }
}

fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-" {
        "0".into()
    } else {
        s.to_owned()
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Окно «Эффекты экрана».
pub(crate) struct FxLab {
    pub open: bool,
    pub view: View,
    pub chosen: usize,
    pub entries: Vec<Entry>,
    /// Эффекты букв (`letter(…)`, ТК.7б) из тех же папок: не фоны, в окне их нет, но
    /// по имени (`--fx-lab blesk`) окно объясняет, где их смотреть.
    pub letters: Vec<String>,
    /// Папка `ui/` песочницы: свои эффекты игры (`ui/fx`) и пути экрана.
    ui_dir: PathBuf,
    screen: Option<UiScreen>,
    /// Экран надо собрать заново (сменился вид или выбранный эффект).
    rebuild: bool,
    /// Ошибка сборки экрана окна.
    pub error: Option<String>,
}

impl FxLab {
    pub fn new(ui_dir: &Path) -> Self {
        Self {
            open: false,
            view: View::All,
            chosen: 0,
            entries: Vec::new(),
            letters: Vec::new(),
            ui_dir: ui_dir.to_path_buf(),
            screen: None,
            rebuild: true,
            error: None,
        }
    }

    /// Открыть или закрыть окно. При открытии библиотека читается заново: новые и
    /// поправленные файлы видны.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        if self.open {
            self.scan();
        } else {
            self.screen = None;
        }
    }

    /// Открыть окно сразу (`--fx-lab`): `all` — все плитками, имя файла эффекта без
    /// `.slang` — он на всё окно.
    pub fn open_with(&mut self, which: &str) {
        if !self.open {
            self.toggle();
        }
        let found = self.entries.iter().position(|e| {
            Path::new(&e.path)
                .file_stem()
                .is_some_and(|s| s.to_string_lossy() == which)
        });
        match found {
            Some(i) => {
                self.choose(i);
                self.set_view(View::One);
            }
            None => {
                if let Some(note) = self.missing_note(which) {
                    tracing::warn!("{note}");
                }
                self.set_view(View::All);
            }
        }
    }

    /// Что сказать, если `--fx-lab` назвал эффект, которого в окне нет.
    fn missing_note(&self, which: &str) -> Option<String> {
        if which == "all" {
            None
        } else if self.letters.iter().any(|l| l == which) {
            Some(format!(
                "окно эффектов: «{which}» — эффект букв, а не фона: его видно в тексте \
                 (\"{{fx={which}}}слово{{/fx}}\"), в этом окне только фоны. Показаны все"
            ))
        } else {
            Some(format!(
                "окно эффектов: нет эффекта «{which}», показаны все"
            ))
        }
    }

    /// Читает эффекты полки движка и игры.
    pub fn scan(&mut self) {
        let chosen = self.entries.get(self.chosen).map(|e| e.path.clone());
        let mut entries = Vec::new();
        self.letters.clear();
        let roots = [
            (reyvec_files::engine_root().join("fx"), "engine:/fx/"),
            (self.ui_dir.join("fx"), "fx/"),
        ];
        for (dir, prefix) in roots {
            let Ok(list) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut files: Vec<PathBuf> = list
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "slang"))
                .collect();
            files.sort();
            for f in files {
                let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else {
                    continue;
                };
                let text = std::fs::read_to_string(&f).unwrap_or_default();
                // Эффекты букв (`letter(…)`) — не фоны.
                if !text.contains("effect(") {
                    if let Some(stem) = f.file_stem() {
                        self.letters.push(stem.to_string_lossy().into_owned());
                    }
                    continue;
                }
                if let Some(e) = Entry::read(format!("{prefix}{name}"), &f) {
                    entries.push(e);
                }
            }
        }
        self.entries = entries;
        self.chosen = chosen
            .and_then(|c| self.entries.iter().position(|e| e.path == c))
            .unwrap_or(0);
        self.rebuild = true;
    }

    pub fn set_view(&mut self, view: View) {
        if self.view != view {
            self.view = view;
            self.rebuild = true;
        }
    }

    pub fn choose(&mut self, i: usize) {
        if i != self.chosen && i < self.entries.len() {
            self.chosen = i;
            self.rebuild = true;
        }
    }

    /// Текст экрана окна для нынешнего вида.
    pub fn screen_text(&self) -> String {
        let mut out = String::from(
            "// Окно «Эффекты экрана» песочницы (собрано кодом, fx_lab.rs).\nscreen Effects {\n",
        );
        match self.view {
            View::One => {
                if let Some(e) = self.entries.get(self.chosen) {
                    out.push_str(&format!(
                        "    Rect().size(100%, 100%).background({})\n",
                        e.bound_call(self.chosen)
                    ));
                }
            }
            View::All => {
                out.push_str("    Rect().size(100%, 100%).background(#0B0C10)\n");
                out.push_str("    Grid(columns: 3, spacing: 18) {\n");
                for (i, e) in self.entries.iter().enumerate() {
                    let ring = if i == self.chosen {
                        ".border(#F5A54A, 3)"
                    } else {
                        ".border(#2A2D35, 1)"
                    };
                    out.push_str(&format!(
                        "        Column(spacing: 6) {{\n            Stack {{\n                Rect().size(380, 200).radius(10).background(#16181E)\n                Rect().size(380, 200).radius(10).background({call})\n                Rect().size(380, 200).radius(10){ring}\n            }}\n            Text(\"{title}\").color(#E6E8EE).text_size(20)\n        }}\n",
                        call = e.bound_call(i),
                        title = e.title().replace('"', "'"),
                    ));
                }
                out.push_str("    }\n    .anchor(right, margin: 40)\n");
            }
        }
        out.push_str("}\n");
        out
    }

    /// Нынешние настройки — в данные экрана окна.
    fn push_values(&self, s: &mut UiScreen) {
        for (i, e) in self.entries.iter().enumerate() {
            for (p, v) in e.spec.params.iter().zip(&e.values) {
                s.set_number(&format!("screen.fx{i}.{}", p.name), f64::from(*v));
            }
            if let Some(c) = &e.spec.color {
                s.set_text(&format!("screen.fx{i}.{}", c.name), &hex(e.color));
            }
        }
    }

    /// Замечания экрана окна к эффектам: незнакомая настройка, ошибка шапки.
    pub fn notes(&self) -> Vec<String> {
        self.screen
            .as_ref()
            .map(UiScreen::effect_notes)
            .unwrap_or_default()
    }

    /// Слой для видеокарты поверх остальных экранов; окно закрыто — ничего.
    pub fn frame(&mut self, viewport: [f32; 2]) -> Option<Layer<'_>> {
        if !self.open || self.entries.is_empty() {
            return None;
        }
        if self.rebuild || self.screen.is_none() {
            self.rebuild = false;
            let text = self.screen_text();
            let mut old = self.screen.take();
            let before = reyvec_ui::Before {
                old: old.as_mut(),
                ..reyvec_ui::Before::default()
            };
            match UiScreen::load_before(&self.ui_dir, "fx-lab.rui", Some(&text), before) {
                Ok(s) => {
                    self.screen = Some(s);
                    self.error = None;
                }
                Err(e) => {
                    tracing::warn!("окно эффектов: {e}");
                    self.error = Some(e.to_string());
                    return None;
                }
            }
        }
        let mut screen = self.screen.take()?;
        self.push_values(&mut screen);
        self.screen = Some(screen);
        let screen = self.screen.as_mut()?;
        let (draw, atlas) = screen.draw_with_atlas(viewport);
        let key = (SLOT << 60) | atlas.stamp() & ((1 << 60) - 1);
        Some((draw, atlas, key))
    }

    /// Окно egui с ползунками; крестик закрывает окно и его слой.
    pub fn window(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let mut open = true;
        let mut view = self.view;
        let mut chosen = self.chosen;
        let mut rescan = false;
        egui::Window::new("Эффекты экрана")
            .open(&mut open)
            .default_pos([12.0, 12.0])
            .default_width(330.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut view, View::All, "Все сразу");
                    ui.selectable_value(&mut view, View::One, "Один на всё окно");
                    if ui
                        .small_button("⟳")
                        .on_hover_text("Перечитать библиотеку: новые и поправленные файлы")
                        .clicked()
                    {
                        rescan = true;
                    }
                });
                let names: Vec<String> = self.entries.iter().map(Entry::title).collect();
                egui::ComboBox::from_label("эффект")
                    .selected_text(names.get(chosen).cloned().unwrap_or_default())
                    .show_ui(ui, |ui| {
                        for (i, n) in names.iter().enumerate() {
                            ui.selectable_value(&mut chosen, i, n);
                        }
                    });
                let Some(e) = self.entries.get_mut(self.chosen) else {
                    ui.label("Эффектов нет: engine-content/fx и ui/fx пусты");
                    return;
                };
                if !e.spec.about.is_empty() {
                    ui.label(egui::RichText::new(&e.spec.about).weak());
                }
                if let Some(err) = &e.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 90, 80), err);
                }
                for (p, v) in e.spec.params.iter().zip(e.values.iter_mut()) {
                    match &p.kind {
                        ParamKind::Number { min, max, .. } => {
                            ui.add(egui::Slider::new(v, *min..=*max).text(&p.label));
                        }
                        ParamKind::Choice { options, .. } => {
                            let mut k = (*v as usize).min(options.len() - 1);
                            egui::ComboBox::from_label(&p.label)
                                .selected_text(&options[k])
                                .show_ui(ui, |ui| {
                                    for (j, o) in options.iter().enumerate() {
                                        ui.selectable_value(&mut k, j, o);
                                    }
                                });
                            *v = k as f32;
                        }
                    }
                }
                if let Some(c) = &e.spec.color {
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut e.color);
                        ui.label(&c.label);
                    });
                }
                if ui.button("По умолчанию").clicked() {
                    e.reset();
                }
                ui.separator();
                ui.label("В экран .rui:");
                let mut line = format!(".background({})", e.call());
                ui.add(
                    egui::TextEdit::multiline(&mut line)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                );
                if ui.button("Копировать").clicked() {
                    ui.ctx().copy_text(line);
                }
                ui.label(
                    egui::RichText::new(
                        "Время видеокарты — строка «интерфейс» в «Проходах видеокарты» (F1). \
                         Мерить — в виде «Один на всё окно».",
                    )
                    .weak(),
                );
                for n in self.notes() {
                    ui.colored_label(egui::Color32::from_rgb(255, 170, 60), n);
                }
                if let Some(err) = &self.error {
                    ui.colored_label(egui::Color32::from_rgb(255, 90, 80), err);
                }
            });
        if rescan {
            self.scan();
        }
        self.set_view(view);
        self.choose(chosen);
        if !open {
            self.toggle();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lab() -> FxLab {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let mut l = FxLab::new(&dir);
        l.scan();
        l
    }

    /// Библиотека читается: эффекты полки движка и свой фон песочницы (`ui/fx/sparks`),
    /// у эффектов полки есть ползунки.
    #[test]
    fn library_is_read_with_sliders() {
        let l = lab();
        assert!(l.entries.len() >= 11, "{}", l.entries.len());
        assert!(l.entries.iter().any(|e| e.path == "engine:/fx/ogon.slang"));
        assert!(l.entries.iter().any(|e| e.path == "fx/sparks.slang"));
        for e in l.entries.iter().filter(|e| e.path.starts_with("engine:")) {
            assert!(e.error.is_none(), "{}: {:?}", e.path, e.error);
            assert!(!e.spec.params.is_empty(), "{}: нет ползунков", e.path);
        }
    }

    /// Из одного эффекта обратно в галерею: у всех эффектов те же ключи, что и при первом
    /// показе галереи, — видеокарта берёт уже собранные программы, а не собирает все
    /// заново (было: заметное подвисание при каждом возврате, ПК Романа 2026-12-28).
    #[test]
    fn back_to_gallery_keeps_compiled_effects() {
        let mut l = lab();
        l.open = true;
        let keys = |l: &mut FxLab| {
            let mut k: Vec<u64> = l
                .frame([1280.0, 720.0])
                .expect("окно открыто")
                .0
                .effects
                .iter()
                .map(|e| e.key)
                .collect();
            k.sort_unstable();
            k
        };
        l.set_view(View::All);
        let first = keys(&mut l);
        assert!(first.len() >= 11, "{}", first.len());
        l.choose(0);
        l.set_view(View::One);
        let one = keys(&mut l);
        assert_eq!(one.len(), 1);
        assert!(first.contains(&one[0]));
        l.set_view(View::All);
        assert_eq!(keys(&mut l), first);
    }

    /// `--fx-lab blesk`: эффект букв в окне не показывается, но окно говорит, что это
    /// эффект букв и где его видно, а не «нет эффекта».
    #[test]
    fn letter_effect_by_name_is_explained() {
        let l = lab();
        assert!(l.letters.iter().any(|n| n == "blesk"), "{:?}", l.letters);
        let note = l.missing_note("blesk").unwrap();
        assert!(
            note.contains("эффект букв") && note.contains("{fx=blesk}"),
            "{note}"
        );
        assert!(l.missing_note("nope").unwrap().contains("нет эффекта"));
        assert!(l.missing_note("all").is_none());
    }

    /// Строка для экрана: только изменённые настройки; выбор — словом, цвет — #RRGGBB.
    #[test]
    fn call_lists_changed_settings() {
        let mut l = lab();
        let i = l
            .entries
            .iter()
            .position(|e| e.path == "engine:/fx/gradient.slang")
            .unwrap();
        let e = &mut l.entries[i];
        assert_eq!(e.call(), "shader(\"engine:/fx/gradient.slang\")");
        let shape = e.spec.index("shape").unwrap();
        e.values[shape] = 1.0;
        let speed = e.spec.index("speed").unwrap();
        e.values[speed] = 1.25;
        e.color = [255, 0, 16];
        assert_eq!(
            e.call(),
            "shader(\"engine:/fx/gradient.slang\", shape: \"Круг\", speed: 1.25, tint: #FF0010)"
        );
    }

    /// Экран окна собирается в обоих видах, и ползунок доходит до прямоугольника
    /// эффекта без новой сборки экрана.
    #[test]
    fn screen_builds_and_sliders_reach_the_quad() {
        let mut l = lab();
        l.open = true;
        for view in [View::All, View::One] {
            l.set_view(view);
            assert!(
                l.frame([1920.0, 1080.0]).is_some(),
                "{view:?}: {:?}",
                l.error
            );
        }
        let i = l.chosen;
        let quad_numbers = |l: &mut FxLab| {
            let (draw, _, _) = l.frame([1920.0, 1080.0]).unwrap();
            draw.quads
                .iter()
                .find_map(|q| match q.kind {
                    reyvec_ui::QuadKind::Effect { numbers, .. } => Some(numbers),
                    _ => None,
                })
                .unwrap()
        };
        let before = quad_numbers(&mut l);
        let generation = l.screen.as_ref().unwrap().generation();
        l.entries[i].values[0] += 0.5;
        let after = quad_numbers(&mut l);
        assert!(
            (after[0] - before[0] - 0.5).abs() < 1e-4,
            "{before:?} → {after:?}"
        );
        assert_eq!(
            l.screen.as_ref().unwrap().generation(),
            generation,
            "без новой сборки"
        );
        assert!(l.notes().is_empty(), "{:?}", l.notes());
    }
}
