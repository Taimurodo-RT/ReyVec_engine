//! Режим «Анимация» (Роман, 2026-12-28): всё про движение экрана в одном месте.
//!
//! Справа — раздел «Движение» выбранного блока (появление, отклик, внимание, плавность,
//! поворот, масштаб, сдвиг; в «Визуальном» его больше нет) и «Движение темы»: как по
//! умолчанию двигаются все блоки каждого вида. Это базовые стили темы
//! (`style Button { .transition(…) .enter(…) }` внутри `theme X { }`): правка пишется в
//! файл темы и сразу действует на всех экранах с этой темой. Системная тема (`system:…`)
//! только читается — для правки нужна своя тема проекта (шестерёнка → «Файл темы»).
//!
//! Под холстом — «Проиграть»: появление и анимации экрана сначала.

use super::styles::theme_vars;
use super::*;

/// Виды блоков в «Движении темы»: имя вида и подпись.
pub(super) const MOTION_KINDS: [(&str, &str); 10] = [
    ("Button", "Кнопка"),
    ("Toggle", "Переключатель"),
    ("Slider", "Ползунок"),
    ("TextField", "Поле ввода"),
    ("Bar", "Полоска"),
    ("Text", "Текст"),
    ("Icon", "Значок"),
    ("Rect", "Прямоугольник"),
    ("Column", "Столбец"),
    ("Row", "Строка"),
];

/// Готовые секунды плавности: значение и подпись (0 — без плавности).
const SPEEDS: [(f32, &str); 6] = [
    (0.0, "Нет"),
    (0.1, "Быстро · 0.1 с"),
    (0.15, "Обычно · 0.15 с"),
    (0.2, "Мягко · 0.2 с"),
    (0.3, "Медленно · 0.3 с"),
    (0.5, "Очень медленно · 0.5 с"),
];

/// Появление по умолчанию: слово `.enter(…)` и подпись; пустое — без появления.
const ENTER_WORDS: [(&str, &str); 7] = [
    ("", "Нет"),
    ("fade", "Проявление"),
    ("bottom", "Выезд снизу"),
    ("top", "Выезд сверху"),
    ("left", "Выезд слева"),
    ("right", "Выезд справа"),
    ("zoom", "Увеличение"),
];

/// Движение одного вида блока в теме, как написано в его базовом стиле.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct KindMotion {
    /// Аргументы `.transition(…)` строками (`None` — модификатора нет).
    pub(super) transition: Option<Vec<(Option<String>, String)>>,
    /// Аргументы `.enter(…)`.
    pub(super) enter: Option<Vec<(Option<String>, String)>>,
}

impl KindMotion {
    /// Секунды плавности: последнее значение без имени — число или `var(имя)`.
    pub(super) fn transition_secs(&self, vars: &dyn Fn(&str) -> Option<f32>) -> f32 {
        let Some(args) = &self.transition else {
            return 0.0;
        };
        args.iter()
            .rev()
            .find(|(k, _)| k.is_none())
            .and_then(|(_, v)| number_of(v, vars))
            .unwrap_or(0.0)
    }

    /// Слово появления (`fade`…) или пусто.
    pub(super) fn enter_word(&self) -> &str {
        self.enter
            .as_ref()
            .and_then(|a| a.iter().find(|(k, _)| k.is_none()))
            .map_or("", |(_, v)| v.as_str())
    }
}

/// Число из значения стиля: `0.15` или `var(motion_short_3)` (переменная темы или шкалы).
fn number_of(v: &str, vars: &dyn Fn(&str) -> Option<f32>) -> Option<f32> {
    let v = v.trim();
    if let Ok(n) = v.parse::<f32>() {
        return Some(n);
    }
    let name = v.strip_prefix("var(")?.strip_suffix(')')?.trim();
    vars(name)
}

/// Движение вида `kind` в теме `theme` файла `src`.
pub(super) fn kind_motion(src: &str, theme: Option<&str>, kind: &str) -> KindMotion {
    let Some(r) = super::theme_table::base_style(src, theme, kind) else {
        return KindMotion::default();
    };
    let virt = format!("X{}", &src[r]);
    let Some(block) = reyvec_ui::edit::block_at(&virt, 1, 1) else {
        return KindMotion::default();
    };
    let mut out = KindMotion::default();
    for m in block.mods.iter().filter(|m| !m.inner) {
        let args = m
            .args
            .clone()
            .map(|a| reyvec_ui::edit::split_args(&virt[a]))
            .unwrap_or_default();
        match m.name.as_str() {
            "transition" => out.transition = Some(args),
            "enter" => out.enter = Some(args),
            _ => {}
        }
    }
    out
}

/// Новая правка `.transition` вида с секундами `secs`: названные свойства (`value`) и
/// плавность (`ease:`) остаются; 0 — убрать.
pub(super) fn transition_edit(now: &KindMotion, secs: f32) -> Edit {
    if secs <= 0.0 {
        return Edit::Remove("transition");
    }
    let mut parts: Vec<String> = Vec::new();
    let args = now.transition.clone().unwrap_or_default();
    let plain: Vec<&String> = args
        .iter()
        .filter(|(k, _)| k.is_none())
        .map(|(_, v)| v)
        .collect();
    // Все значения без имени, кроме последнего (секунд), — названия свойств.
    if let Some((_, names)) = plain.split_last() {
        parts.extend(names.iter().map(|s| (*s).clone()));
    }
    parts.push(super::style_card::num(secs));
    parts.extend(
        args.iter()
            .filter_map(|(k, v)| k.as_ref().map(|k| format!("{k}: {v}"))),
    );
    Edit::Set("transition", parts.join(", "))
}

/// Новая правка `.enter` вида: слово `word` (пусто — убрать), секунды и плавность — как
/// были.
pub(super) fn enter_edit(now: &KindMotion, word: &str) -> Edit {
    if word.is_empty() {
        return Edit::Remove("enter");
    }
    let args = now.enter.clone().unwrap_or_default();
    let mut parts = vec![word.to_owned()];
    parts.extend(
        args.iter()
            .filter(|(k, _)| k.is_none())
            .skip(1)
            .map(|(_, v)| v.clone()),
    );
    parts.extend(
        args.iter()
            .filter_map(|(k, v)| k.as_ref().map(|k| format!("{k}: {v}"))),
    );
    Edit::Set("enter", parts.join(", "))
}

/// Подпись секунд в узком поле: «Нет» или «0.25 с».
fn speed_label(secs: f32) -> String {
    if secs <= 0.0 {
        "Нет".to_owned()
    } else {
        format!("{} с", super::style_card::num(secs))
    }
}

/// Ширина списков «Плавность» и «Появление»: панель справа узкая.
const SPEED_W: f32 = 76.0;
const ENTER_W: f32 = 104.0;

/// Куда писать движение темы: файл и имя темы, или почему нельзя.
enum ThemeTarget {
    File(PathBuf, Option<String>),
    ReadOnly(String),
}

impl UiScreens {
    /// Правая панель в режиме «Анимация».
    pub(super) fn motion_props(&mut self, ui: &mut Ui) {
        let table = self.theme_table();
        let picked = self
            .open
            .as_ref()
            .and_then(|o| o.selected.as_ref())
            .is_some();
        if table {
            heading(ui, "АНИМАЦИЯ ТЕМЫ");
        } else {
            self.about(ui);
        }
        if picked {
            // Тот же раздел «Движение», что был во «Виде»: карточка показывает только его.
            self.edit_card(ui);
            ui.add_space(GAP_L);
        }
        self.theme_motion(ui);
    }

    /// Файл темы, в которую пишется «Движение темы».
    fn motion_theme(&self) -> Option<ThemeTarget> {
        let open = self.open.as_ref()?;
        let name = open
            .screen
            .as_ref()
            .and_then(|s| s.theme())
            .map(str::to_owned);
        if open.table {
            return Some(ThemeTarget::File(Self::path_of(open), name));
        }
        let (theme, _) = super::theme_table::head_of(&open.src);
        let Some(theme) = theme else {
            return Some(ThemeTarget::ReadOnly(
                "У экрана нет своей темы: он берёт системную.".into(),
            ));
        };
        match super::text::head_target(&open.dir, &theme, true) {
            Some(file) => Some(ThemeTarget::File(file, name)),
            None => Some(ThemeTarget::ReadOnly(format!(
                "Тема «{theme}» — системная, её не правят."
            ))),
        }
    }

    /// «Движение темы»: плавность и появление по умолчанию для каждого вида блока.
    fn theme_motion(&mut self, ui: &mut Ui) {
        heading(ui, "ДВИЖЕНИЕ ТЕМЫ — ДЛЯ ВСЕХ БЛОКОВ");
        ui.label(
            RichText::new(
                "Как по умолчанию двигаются блоки каждого вида на всех экранах с этой темой. \
                 Своё у блока (выше) сильнее.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(GAP_S);
        let (file, theme) = match self.motion_theme() {
            Some(ThemeTarget::File(f, t)) => (f, t),
            Some(ThemeTarget::ReadOnly(why)) => {
                ui.label(
                    RichText::new(format!(
                        "{why} Чтобы задать движение для всех блоков, выберите свою тему \
                         проекта: шестерёнка → «Файл темы»."
                    ))
                    .small()
                    .color(TEXT_DIM),
                );
                return;
            }
            None => return,
        };
        let src = std::fs::read_to_string(&file).unwrap_or_default();
        let vars_list = theme_vars(&src);
        let vars = |name: &str| -> Option<f32> {
            let own = vars_list
                .iter()
                .find(|v| v.name == name && theme.as_ref().is_none_or(|t| *t == v.theme))
                .and_then(|v| src[v.value.clone()].trim().parse::<f32>().ok());
            own.or_else(|| {
                reyvec_ui::scales::scale_vars()
                    .iter()
                    .find(|(n, _)| n == name)
                    .and_then(|(_, v)| match v {
                        reyvec_ui::syntax::Value::Number(n) => Some(*n),
                        _ => None,
                    })
            })
        };
        let now: Vec<KindMotion> = MOTION_KINDS
            .iter()
            .map(|(k, _)| kind_motion(&src, theme.as_deref(), k))
            .collect();
        // Что поменяли: какие виды и правка.
        let mut change: Vec<(&str, Edit)> = Vec::new();
        egui::Grid::new("ui-theme-motion")
            .num_columns(3)
            .spacing([GAP_M, GAP_S])
            .show(ui, |ui| {
                ui.label(RichText::new("").small());
                ui.label(RichText::new("Плавность").small().color(TEXT_DIM))
                    .on_hover_text("За сколько секунд вид блока перетекает: наведение, нажатие");
                ui.label(RichText::new("Появление").small().color(TEXT_DIM))
                    .on_hover_text("Как блок появляется, когда экран открылся");
                ui.end_row();
                // Всем сразу.
                ui.label(RichText::new("Все виды").strong());
                crate::editor::widgets::combo("ui-theme-motion-all-speed")
                    .width(SPEED_W)
                    .selected_text("секунды…")
                    .show_ui(ui, |ui| {
                        for (s, l) in SPEEDS {
                            if ui.selectable_label(false, l).clicked() {
                                for (i, (k, _)) in MOTION_KINDS.iter().enumerate() {
                                    change.push((k, transition_edit(&now[i], s)));
                                }
                            }
                        }
                    });
                crate::editor::widgets::combo("ui-theme-motion-all-enter")
                    .width(ENTER_W)
                    .selected_text("способ…")
                    .show_ui(ui, |ui| {
                        for (w, l) in ENTER_WORDS {
                            if ui.selectable_label(false, l).clicked() {
                                for (i, (k, _)) in MOTION_KINDS.iter().enumerate() {
                                    change.push((k, enter_edit(&now[i], w)));
                                }
                            }
                        }
                    });
                ui.end_row();
                for (i, (kind, label)) in MOTION_KINDS.iter().enumerate() {
                    ui.label(*label);
                    let secs = now[i].transition_secs(&vars);
                    crate::editor::widgets::combo(("ui-theme-motion-speed", *kind))
                        .width(SPEED_W)
                        .selected_text(speed_label(secs))
                        .show_ui(ui, |ui| {
                            for (s, l) in SPEEDS {
                                let on = (s - secs).abs() < 1e-3;
                                if ui.selectable_label(on, l).clicked() && !on {
                                    change.push((kind, transition_edit(&now[i], s)));
                                }
                            }
                        });
                    let word = now[i].enter_word().to_owned();
                    let shown = ENTER_WORDS
                        .iter()
                        .find(|(w, _)| *w == word)
                        .map_or(word.as_str(), |(_, l)| l);
                    crate::editor::widgets::combo(("ui-theme-motion-enter", *kind))
                        .width(ENTER_W)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (w, l) in ENTER_WORDS {
                                let on = w == word;
                                if ui.selectable_label(on, l).clicked() && !on {
                                    change.push((kind, enter_edit(&now[i], w)));
                                }
                            }
                        });
                    ui.end_row();
                }
            });
        if change.is_empty() {
            return;
        }
        let mut text = src.clone();
        for (kind, edit) in &change {
            match super::theme_table::edit_base(
                &text,
                theme.as_deref(),
                kind,
                std::slice::from_ref(edit),
            ) {
                Ok(t) => text = t,
                Err(e) => {
                    self.said
                        .push((BAD, format!("движение темы не записано: {e}")));
                    return;
                }
            }
        }
        if text == src {
            return;
        }
        match crate::editor::disk::write(&file, text) {
            Ok(()) => self.reload(),
            Err(e) => self
                .said
                .push((BAD, format!("движение темы не записано: {e}"))),
        }
    }

    /// Полоса под холстом в «Анимации»: проиграть появление и анимации экрана сначала.
    pub(super) fn motion_bar(&mut self, ui: &mut Ui, area: Rect) {
        let Some(screen) = self.open.as_mut().and_then(|o| o.screen.as_mut()) else {
            return;
        };
        let bar = Rect::from_center_size(area.center(), vec2(320.0, 30.0));
        let mut play = false;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                play = ui
                    .button("▶ Проиграть экран")
                    .on_hover_text("Появление и анимации всех блоков экрана — сначала")
                    .clicked();
                ui.label(
                    RichText::new("Выбранный блок — справа, движение темы — ниже")
                        .small()
                        .color(MUTED),
                );
            },
        );
        if play {
            screen.restart_enter();
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<f32> {
        None
    }

    /// Движение вида читается из базового стиля и пишется, не теряя названий и плавности.
    #[test]
    fn kind_motion_reads_and_edits_keep_the_rest() {
        let src = "theme T {\n    style Toggle { .transition(value, 0.2, ease: out_back) .enter(fade, 0.4) }\n    style Text { }\n}\n";
        let m = kind_motion(src, Some("T"), "Toggle");
        assert!((m.transition_secs(&none) - 0.2).abs() < 1e-6);
        assert_eq!(m.enter_word(), "fade");
        match transition_edit(&m, 0.3) {
            Edit::Set(n, a) => {
                assert_eq!(n, "transition");
                assert_eq!(a, "value, 0.3, ease: out_back");
            }
            other => panic!("{other:?}"),
        }
        match enter_edit(&m, "zoom") {
            Edit::Set(_, a) => assert_eq!(a, "zoom, 0.4"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            transition_edit(&m, 0.0),
            Edit::Remove("transition")
        ));
        let empty = kind_motion(src, Some("T"), "Text");
        assert_eq!(empty, KindMotion::default());
        match transition_edit(&empty, 0.15) {
            Edit::Set(_, a) => assert_eq!(a, "0.15"),
            other => panic!("{other:?}"),
        }
        // `var(…)` берётся из переменных темы или шкал.
        let v = "theme T {\n    style Button { .transition(var(motion_short_3)) }\n}\n";
        let m = kind_motion(v, Some("T"), "Button");
        let vars = |n: &str| (n == "motion_short_3").then_some(0.15);
        assert!((m.transition_secs(&vars) - 0.15).abs() < 1e-6);
    }

    /// «Движение темы» мышью: «всем» пишет плавность в базовый стиль каждого вида
    /// темы проекта, один вид — своё появление; системная тема только читается.
    #[test]
    fn theme_motion_is_set_for_all_blocks_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-motion-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/themes")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let theme = dir.join("ui/themes/t.rui");
        std::fs::write(
            &theme,
            "theme T {\n    accent = #F5A54A\n    style Toggle { .transition(value, 0.1) }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "head { theme(\"themes/t\") }\n\nscreen Main {\n    Button(\"Да\")\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Button «Да»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        bot.settle();
        bot.click("Анимация");
        bot.settle();
        bot.choose("секунды…", "Мягко · 0.2 с");
        bot.settle();
        let t = std::fs::read_to_string(&theme).unwrap();
        // Названное свойство у переключателя осталось, у остальных — просто секунды.
        assert!(
            t.contains("style Toggle { .transition(value, 0.2) }"),
            "{t}"
        );
        assert!(t.contains("style Button { .transition(0.2) }"), "{t}");
        assert!(t.contains("style Row { .transition(0.2) }"), "{t}");
        // Появление одного вида: нижний список «Нет» — у строки.
        bot.choose("Нет", "Проявление");
        bot.settle();
        let t = std::fs::read_to_string(&theme).unwrap();
        assert!(
            t.contains("style Row { .transition(0.2).enter(fade) }"),
            "{t}"
        );
        assert_eq!(t.matches(".enter(").count(), 1, "{t}");
        // «Всем» — появление у каждого вида.
        bot.choose("способ…", "Выезд снизу");
        bot.settle();
        let t = std::fs::read_to_string(&theme).unwrap();
        assert_eq!(
            t.matches(".enter(bottom)").count(),
            MOTION_KINDS.len(),
            "{t}"
        );
        // Своя тема пропала — системная только читается.
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Button(\"Да\")\n}\n",
        )
        .unwrap();
        bot.ui.ui_screens_mut().reload();
        bot.settle();
        assert!(bot.all("секунды…").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
