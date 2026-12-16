//! Вкладка «Состояния» панели «Стиль» (СП.3): как блок меняется при наведении, нажатии,
//! фокусе и других состояниях. Выбрали состояние — поля пишут внутрь его фигурных
//! скобок (`.hover { .color(#FFFFFF) }`), а холст показывает блок в этом состоянии.
//! В состояниях только то, что не двигает раскладку: цвета, видимость, обводка,
//! поворот, масштаб и сдвиг (размер букв и места раскладываются заранее).

use reyvec_ui::UiScreen;
use reyvec_ui::model::Kind;
use reyvec_vector::Color;

use super::style_card::{Card, hex_of, num};
use super::*;

/// Состояния: слово в файле, подпись, когда бывает.
const STATES: [(&str, &str, &str); 14] = [
    ("hover", "Наведение", "Мышь над блоком"),
    (
        "pressed",
        "Нажатие",
        "Блок зажат: кнопку мыши держат на нём",
    ),
    (
        "held",
        "Удерживают",
        "Кнопку мыши держат на блоке дольше полсекунды",
    ),
    ("focus", "Фокус", "Блок выбран клавишами или геймпадом"),
    (
        "disabled",
        "Выключен",
        "Блок с .disabled() или выключенный по данным",
    ),
    ("checked", "Отмечен", "Включённый переключатель, .toggle"),
    ("selected", "Выбран", "Выбранный из группы, .choose"),
    (
        "dragged",
        "Тащат",
        "Ползунок или блок с .drag, пока его тянут",
    ),
    ("open", "Открыт", "Раскрытый блок, .expand"),
    (
        "drop_hover",
        "Над ним несут",
        "Над блоком с «принимает брошенное» несут то, что тащится",
    ),
    ("first", "Первый", "Первый среди соседей"),
    ("last", "Последний", "Последний среди соседей"),
    (
        "odd",
        "Нечётный",
        "1-й, 3-й, 5-й… среди соседей: полосатый список",
    ),
    ("even", "Чётный", "2-й, 4-й… среди соседей"),
];

/// Модификаторы условий со своими скобками.
const COND_MODS: [&str; 2] = ["when", "nth"];

/// Условия для «+ Условие»: что пишется, подпись, когда бывает.
const CONDITIONS: [(&str, &str, &str); 8] = [
    (
        "when(narrow)",
        "Узкое окно",
        "Окно уже 3:2: телефон, окно сбоку",
    ),
    (
        "when(wide)",
        "Широкое окно",
        "Окно шире 2:1: широкий монитор",
    ),
    ("when(portrait)", "Окно стоя", "Окно выше, чем шире"),
    ("when(input: gamepad)", "Геймпад", "Игрок играет геймпадом"),
    ("when(input: mouse)", "Мышь", "Игрок играет мышью"),
    ("when(lang: en)", "Язык", "Выбран этот язык игры"),
    (
        "when(game.hero.hp < 2)",
        "По данным игры",
        "Условие на данные: здоровье, монеты, флажки",
    ),
    ("nth(3)", "Каждый N-й", "Каждый третий среди соседей"),
];

/// Условие словами для кнопки: `when(narrow)` → «узкое окно».
fn cond_words(cond: &str) -> String {
    let (name, inner) = cond.split_once('(').unwrap_or((cond, ""));
    let inner = inner.strip_suffix(')').unwrap_or(inner).trim();
    if name == "nth" {
        return format!("каждый {inner}-й");
    }
    match inner {
        "narrow" => "узкое окно".into(),
        "wide" => "широкое окно".into(),
        "portrait" => "окно стоя".into(),
        "input: gamepad" => "геймпад".into(),
        "input: mouse" => "мышь".into(),
        "input: keyboard" => "клавиатура".into(),
        _ => inner.to_owned(),
    }
}

/// Значение модификатора в состоянии, если оно записано числом или цветом.
fn color_in(args: &str) -> Option<Color> {
    let [r, g, b, a] = reyvec_ui::syntax::color_from_text(args.trim())?;
    let mut c = Color::from_srgb8(r, g, b);
    c.a = f32::from(a) / 255.0;
    Some(c)
}

fn numbers_in(args: &str) -> Vec<f32> {
    args.split(',')
        .filter_map(|a| {
            let v = a.rsplit(':').next()?.trim();
            v.parse().ok()
        })
        .collect()
}

/// Строки вкладки: что правят и куда пишут.
struct Rows<'a> {
    state: String,
    /// Свои модификаторы блока в этом состоянии: имя и текст в скобках.
    own: &'a [(String, String)],
    edits: Edits,
}

impl Rows<'_> {
    fn args(&self, name: &str) -> Option<&str> {
        self.own
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, a)| a.as_str())
    }

    /// Точка: оранжевая — задано в состоянии (щелчок убирает), серая — как обычно.
    fn dot(&mut self, ui: &mut Ui, name: &'static str) {
        let own = self.args(name).is_some();
        let (rect, r) = ui.allocate_exact_size(
            vec2(12.0, 18.0),
            if own { Sense::click() } else { Sense::hover() },
        );
        let color = if !own {
            MUTED.gamma_multiply(0.45)
        } else if r.hovered() {
            Color32::WHITE
        } else {
            ACCENT
        };
        ui.painter().circle_filled(rect.center(), 3.0, color);
        if own {
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Убрать из состояния")
            });
            if r.on_hover_text(format!(
                ".{name} задано в .{}. Щёлкните — будет как обычно",
                self.state
            ))
            .clicked()
            {
                self.edits
                    .push((Edit::StateRemove(self.state.clone(), name), true));
            }
        } else {
            r.on_hover_text(format!("В .{} .{name} как обычно", self.state));
        }
    }

    fn color(&mut self, ui: &mut Ui, label: &str, name: &'static str, base: Option<Color>) {
        ui.horizontal(|ui| {
            Card::label(ui, label);
            let now = self.args(name).and_then(color_in).or(base);
            if let Some(hex) = Card::color_button(ui, now) {
                self.edits
                    .push((Edit::StateSet(self.state.clone(), name, hex), false));
            }
            self.dot(ui, name);
        });
    }

    fn number(
        &mut self,
        ui: &mut Ui,
        label: &str,
        name: &'static str,
        base: f32,
        range: std::ops::RangeInclusive<f32>,
        suffix: &str,
    ) {
        ui.horizontal(|ui| {
            Card::label(ui, label);
            let now = self
                .args(name)
                .and_then(|a| numbers_in(a).first().copied())
                .unwrap_or(base);
            if let Some((v, done)) = Card::number(ui, now, range, suffix) {
                self.edits
                    .push((Edit::StateSet(self.state.clone(), name, num(v)), done));
            }
            self.dot(ui, name);
        });
    }
}

impl UiScreens {
    /// Какое состояние правится сейчас.
    fn edited_state(&self) -> String {
        if self.style_state.is_empty() {
            "hover".to_owned()
        } else {
            self.style_state.clone()
        }
    }

    /// Холст показывает выбранный блок в правимом состоянии, пока открыта вкладка
    /// «Состояния»; иначе — как обычно.
    pub(super) fn sync_shown_state(&mut self) {
        let state = self.edited_state();
        // В «Симуляции» состояния — от мыши, как в игре.
        let on = self.style_tab == StyleTab::States && !self.hide_state && self.live.is_none();
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let at = open
            .selected
            .clone()
            .filter(|p| on && !p.is_empty())
            .and_then(|p| Some((p, UiScreen::state_bit(&state)?)));
        if let Some(screen) = open.screen.as_mut() {
            screen.show_state(at);
        }
    }

    /// Вкладка «Состояния» выбранного блока.
    pub(super) fn states_card(&mut self, ui: &mut Ui) {
        let state = self.edited_state();
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.clone()) else {
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let src = open.src.clone();
        let sounds = super::behaviour_card::sound_choices(Some(open.dir.as_path()));
        let (l, c) = (el.pos.line, el.pos.column);
        ui.label(
            RichText::new("Как блок меняется. Выберите состояние: поля ниже пишут в его скобки.")
                .small()
                .color(MUTED),
        );
        ui.add_space(GAP_S);
        // Кнопки состояний; у заданных — точка в подписи.
        let mut pick: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (word, label, hint) in STATES {
                let set = !reyvec_ui::edit::state_modifiers(&src, l, c, word).is_empty();
                let text = if set {
                    format!("{label} •")
                } else {
                    label.to_owned()
                };
                if ui
                    .add(egui::Button::selectable(word == state, text))
                    .on_hover_text(format!("{hint} (.{word})"))
                    .clicked()
                {
                    pick = Some(word.to_owned());
                }
            }
        });
        // Условия (СВ.4): `.when(narrow) { … }`, `.nth(3) { … }` — свои кнопки и «+».
        let mut conds = reyvec_ui::edit::conditions(&src, l, c);
        conds.retain(|c| COND_MODS.iter().any(|m| c.starts_with(&format!("{m}("))));
        let fresh = UiScreen::state_bit(&state).is_none() && !conds.contains(&state);
        if fresh {
            conds.push(state.clone());
        }
        let mut rename: Option<String> = None;
        let mut drop = false;
        ui.add_space(GAP_S);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            ui.label(RichText::new("Условия").small().color(MUTED));
            for cond in &conds {
                let text = format!("когда {}", cond_words(cond));
                if ui
                    .add(egui::Button::selectable(*cond == state, text))
                    .on_hover_text(format!(".{cond} {{ … }}"))
                    .clicked()
                {
                    pick = Some(cond.clone());
                }
            }
            ui.menu_button("+ Условие", |ui| {
                for (cond, label, hint) in CONDITIONS {
                    if ui.button(label).on_hover_text(hint).clicked() {
                        pick = Some(cond.to_owned());
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_text(
                "Блок выглядит иначе, когда окно узкое, у игрока геймпад, по данным игры…",
            );
        });
        if UiScreen::state_bit(&state).is_none() {
            // Само условие правится полем; «Убрать» — вместе со всем внутри.
            ui.horizontal(|ui| {
                Card::label(ui, "Когда");
                let (name, inner) = state.split_once('(').unwrap_or((state.as_str(), ""));
                let inner = inner.strip_suffix(')').unwrap_or(inner).to_owned();
                if let Some(t) = super::args_card::typed(
                    ui,
                    &mut self.cond_typing,
                    &path,
                    "cond",
                    &inner,
                    "narrow, game.hero.hp < 2",
                    "Условие",
                    170.0,
                ) && !t.is_empty()
                {
                    rename = Some(format!("{name}({t})"));
                }
                if !fresh
                    && ui
                        .small_button("Убрать")
                        .on_hover_text("Убрать условие вместе со всем, что в нём")
                        .clicked()
                {
                    drop = true;
                }
            });
            if fresh {
                ui.label(
                    RichText::new("Пока пусто: условие появится в файле с первым полем ниже.")
                        .small()
                        .color(MUTED),
                );
            }
        }
        if let Some(w) = pick {
            self.style_state = w;
        }
        let state = self.edited_state();
        if UiScreen::state_bit(&state).is_some() {
            let mut show = !self.hide_state;
            if ui
                .checkbox(&mut show, "Показывать на холсте")
                .on_hover_text("Холст рисует блок в этом состоянии, пока открыта вкладка")
                .changed()
            {
                self.hide_state = !show;
            }
        }
        let own = reyvec_ui::edit::state_modifiers(&src, l, c, &state);
        let mut rows = Rows {
            state: state.clone(),
            own: &own,
            edits: Vec::new(),
        };
        let look = el.look;
        let is_text = matches!(el.kind, Kind::Text(_));
        Card::section(ui, "Цвета", |ui| {
            rows.color(ui, "Текст", "color", Some(el.color));
            if !is_text {
                rows.color(ui, "Фон", "background", look.background);
            }
            rows.number(ui, "Видимость", "opacity", look.opacity, 0.0..=1.0, "");
        });
        Card::section(ui, "Обводка", |ui| {
            ui.horizontal(|ui| {
                Card::label(ui, "Цвет");
                let args = rows.args("border").map(str::to_owned);
                let (base_c, base_w) = look.border.unwrap_or((Color::WHITE, 0.0));
                let now_c = args
                    .as_deref()
                    .and_then(|a| color_in(a.split(',').next()?))
                    .unwrap_or(base_c);
                let now_w = args
                    .as_deref()
                    .and_then(|a| numbers_in(a.split_once(',')?.1).first().copied())
                    .unwrap_or(base_w);
                let a = Card::color_button(ui, Some(now_c));
                let w = Card::number(ui, now_w, 0.0..=40.0, "");
                if a.is_some() || w.is_some() {
                    let a = a.unwrap_or_else(|| hex_of(now_c));
                    let (w, done) = w.unwrap_or((now_w.max(1.0), true));
                    rows.edits.push((
                        Edit::StateSet(state.clone(), "border", format!("{a}, {}", num(w))),
                        done,
                    ));
                }
                rows.dot(ui, "border");
            });
        });
        Card::section(ui, "Движение", |ui| {
            rows.number(ui, "Поворот", "rotate", look.rotate, -360.0..=360.0, "°");
            rows.number(ui, "Масштаб", "scale", look.scale, 0.1..=10.0, "×");
            ui.horizontal(|ui| {
                Card::label(ui, "Сдвиг");
                let now = rows
                    .args("offset")
                    .map(numbers_in)
                    .filter(|v| v.len() == 2)
                    .map_or(look.offset, |v| [v[0], v[1]]);
                let x = Card::number(ui, now[0], -400.0..=400.0, " x");
                let y = Card::number(ui, now[1], -400.0..=400.0, " y");
                if let Some((nx, ny, done)) = match (x, y) {
                    (Some((v, d)), _) => Some((v, now[1], d)),
                    (_, Some((v, d))) => Some((now[0], v, d)),
                    _ => None,
                } {
                    rows.edits.push((
                        Edit::StateSet(
                            state.clone(),
                            "offset",
                            format!("{}, {}", num(nx), num(ny)),
                        ),
                        done,
                    ));
                }
                rows.dot(ui, "offset");
            });
            // Проиграть движение (Вз.2): один раз, когда блок входит в состояние.
            ui.horizontal(|ui| {
                Card::label(ui, "Проиграть");
                let now = rows
                    .args("animation")
                    .and_then(|a| a.split(',').next())
                    .map(|n| n.trim().to_owned());
                let shown = match now.as_deref() {
                    None => "Нет".to_owned(),
                    Some(n) => super::style_card::ATTENTION
                        .iter()
                        .find(|a| a.0 == n)
                        .map_or_else(|| n.to_owned(), |a| a.1.to_owned()),
                };
                egui::ComboBox::from_id_salt("ui-state-motion")
                    .selected_text(shown)
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(now.is_none(), "Нет").clicked() && now.is_some() {
                            rows.edits
                                .push((Edit::StateRemove(state.clone(), "animation"), true));
                        }
                        for (name, label) in super::style_card::ATTENTION {
                            if ui
                                .selectable_label(now.as_deref() == Some(name), label)
                                .clicked()
                                && now.as_deref() != Some(name)
                            {
                                rows.edits.push((
                                    Edit::StateSet(
                                        state.clone(),
                                        "animation",
                                        format!("{name}, 0.6"),
                                    ),
                                    true,
                                ));
                            }
                        }
                    })
                    .response
                    .on_hover_text("Движение один раз, когда блок входит в состояние");
                rows.dot(ui, "animation");
            });
            // Звук (Вз.6): когда блок входит в состояние.
            ui.horizontal(|ui| {
                Card::label(ui, "Звук");
                let now = rows.args("sound").map(super::args_card::unquoted);
                if let Some(pick) = super::behaviour_card::sound_combo(
                    ui,
                    "ui-state-sound",
                    now.as_deref(),
                    &sounds,
                    "Звук, когда блок входит в это состояние",
                ) {
                    rows.edits.push((
                        match pick {
                            Some(p) => {
                                Edit::StateSet(state.clone(), "sound", super::args_card::quoted(&p))
                            }
                            None => Edit::StateRemove(state.clone(), "sound"),
                        },
                        true,
                    ));
                }
                rows.dot(ui, "sound");
            });
            if !own.iter().any(|(n, _)| n == "transition") && look.transition <= 0.0 {
                ui.label(
                    RichText::new(
                        "Без «Плавности» во вкладке «Вид» блок меняется сразу, без перехода.",
                    )
                    .small()
                    .color(MUTED),
                );
            }
        });
        // Показать часть (Вз.2, Ст.6б): дочерний блок виден, только пока родитель в
        // состоянии — `.show_on(состояние)` (состояния наследуются). Старая запись
        // `.opacity(0)` + `.<состояние> { .opacity(1) }` тоже узнаётся и снимается.
        let mut parts_edits: Vec<(Edit, reyvec_ui::Pos)> = Vec::new();
        if UiScreen::state_bit(&state).is_some() {
            let parts: Vec<(String, reyvec_ui::Pos, bool, bool)> = el
                .children
                .iter()
                .enumerate()
                .filter(|(_, ch)| ch.pos.file == 0 && ch.pos != el.pos)
                .filter_map(|(i, ch)| {
                    let b = reyvec_ui::edit::block_at(&src, ch.pos.line, ch.pos.column)?;
                    let hidden = b
                        .mods
                        .iter()
                        .rev()
                        .find(|m| m.name == "opacity" && !m.inner)
                        .and_then(|m| m.args.clone())
                        .is_some_and(|r| src[r].trim() == "0");
                    let shown =
                        reyvec_ui::edit::state_modifiers(&src, ch.pos.line, ch.pos.column, &state)
                            .iter()
                            .any(|(n, a)| n == "opacity" && a.trim() == "1");
                    let show_on = b
                        .mods
                        .iter()
                        .filter(|m| m.name == "show_on" && !m.inner)
                        .filter_map(|m| m.args.clone())
                        .any(|r| src[r].split(',').any(|w| w.trim() == state));
                    let mut p = path.clone();
                    p.push(i);
                    Some((
                        title(ch, screen, &p),
                        ch.pos,
                        show_on || (hidden && shown),
                        hidden && shown,
                    ))
                })
                .collect();
            if !parts.is_empty() {
                Card::section(ui, "Показать часть", |ui| {
                    ui.label(
                        RichText::new("Отмеченные части видны, только пока блок в этом состоянии")
                            .small()
                            .color(MUTED),
                    );
                    for (name, pos, on, legacy) in parts {
                        let mut now = on;
                        if ui
                            .checkbox(&mut now, name)
                            .on_hover_text(format!(
                                "Часть спрятана и не ловит мышь, а в .{state} — видна (.show_on({state}))"
                            ))
                            .changed()
                        {
                            if now {
                                parts_edits.push((Edit::Set("show_on", state.clone()), pos));
                            } else {
                                parts_edits.push((Edit::Remove("show_on"), pos));
                            }
                            if legacy {
                                parts_edits
                                    .push((Edit::StateRemove(state.clone(), "opacity"), pos));
                                parts_edits.push((Edit::Remove("opacity"), pos));
                            }
                        }
                    }
                });
            }
        }
        // Что в состоянии задано, но мышью здесь не правится: остаётся в файле.
        let other: Vec<String> = own
            .iter()
            .filter(|(n, _)| {
                !matches!(
                    n.as_str(),
                    "color"
                        | "background"
                        | "opacity"
                        | "border"
                        | "rotate"
                        | "scale"
                        | "offset"
                        | "animation"
                )
            })
            .map(|(n, a)| format!(".{n}({a})"))
            .collect();
        if !other.is_empty() {
            ui.add_space(GAP_S);
            ui.label(
                RichText::new(format!("Ещё в .{state}: {}", other.join(" ")))
                    .small()
                    .color(MUTED),
            )
            .on_hover_text("Это правится в тексте файла");
        }
        let pos = el.pos;
        let mut edits = rows.edits;
        if let Some(new) = rename {
            if fresh {
                self.style_state = new;
            } else {
                edits.push((Edit::StateRename(state.clone(), new.clone()), true));
                self.style_state = new;
            }
        }
        if drop {
            edits.push((Edit::StateDrop(state.clone()), true));
            self.style_state = String::new();
        }
        for (edit, at) in parts_edits {
            self.apply(&edit, at);
        }
        for (edit, now) in edits {
            if now {
                if let Some(o) = self.open.as_mut() {
                    o.pending = None;
                }
                self.apply_chosen(&edit, pos);
            } else if let Some(o) = self.open.as_mut() {
                o.pending = Some((edit, pos, Instant::now()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::mouse_build::Bot;

    /// СП.3: вкладка «Состояния» пишет внутрь `.pressed { }` и `.hover { }`, точка
    /// убирает своё из состояния, экран читается без ошибок.
    #[test]
    fn states_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-sp3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить кнопку");
        bot.settle();
        bot.click("Состояния");
        bot.settle();
        bot.click("Нажатие");
        bot.settle();
        let field = bot.numbers_right_of("Видимость", 0)[0].clone();
        bot.set_number(&field, 0.5);
        bot.settle();
        bot.click("Наведение");
        bot.settle();
        let field = bot.numbers_right_of("Поворот", 0)[0].clone();
        bot.set_number(&field, 5.0);
        bot.settle();
        let src = read();
        assert!(src.contains(".pressed { .opacity(0.5) }"), "{src}");
        assert!(src.contains(".hover { .rotate(5) }"), "{src}");
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert!(s.element(&[0]).is_some());
        // Подпись заданного состояния — с точкой; точка у поля убирает своё.
        bot.find("Нажатие •");
        bot.click("Убрать из состояния");
        bot.settle();
        let src = read();
        assert!(!src.contains(".hover"), "{src}");
        assert!(src.contains(".pressed { .opacity(0.5) }"), "{src}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вз.6: звук нажатия — в «Логика» → «Звук», звук наведения — в «Состояния».
    #[test]
    fn press_and_hover_sounds_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-vz6-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("assets/sounds")).unwrap();
        std::fs::write(dir.join("assets/sounds/klik.ogg"), b"x").unwrap();
        std::fs::write(dir.join("assets/sounds/navod.wav"), b"x").unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить блок");
        bot.pick("Кнопка");
        bot.settle();
        bot.ui_tab("Логика");
        bot.settle();
        bot.choose("Без звука", "assets/sounds/klik.ogg");
        bot.settle();
        assert!(
            read().contains(".sound(\"assets/sounds/klik.ogg\")"),
            "{}",
            read()
        );
        bot.ui_tab("Стиль");
        bot.settle();
        bot.click("Состояния");
        bot.settle();
        bot.click("Наведение");
        bot.settle();
        bot.choose("Без звука", "assets/sounds/navod.wav");
        bot.settle();
        assert!(
            read().contains(".hover { .sound(\"assets/sounds/navod.wav\") }"),
            "{}",
            read()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вз.2: «Удерживают» и «Над ним несут» в списке; «Проиграть» пишет движение в
    /// состояние, «Показать часть» прячет дочерний блок до наведения.
    #[test]
    fn state_motion_and_parts_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-vz2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить столбец");
        bot.settle();
        bot.click("Добавить текст");
        bot.settle();
        assert!(read().contains("Column"), "{}", read());
        bot.select_ui("Column");
        bot.settle();
        bot.click("Состояния");
        bot.settle();
        bot.find("Удерживают");
        bot.find("Над ним несут");
        bot.click("Наведение");
        bot.settle();
        bot.choose("Нет", "Пульс");
        bot.settle();
        assert!(
            read().contains(".hover { .animation(pulse, 0.6) }"),
            "{}",
            read()
        );
        let part = bot
            .widgets
            .iter()
            .find(|w| w.role == egui::accesskit::Role::CheckBox && w.label.starts_with("Text"))
            .expect("часть «Text» в «Показать часть»")
            .clone();
        bot.click_at(part.rect.center());
        bot.settle();
        let src = read();
        assert!(src.contains(".show_on(hover)"), "{src}");
        assert!(reyvec_ui::UiScreen::parse(&src).is_ok(), "{src}");
        // Снять галочку — часть видна всегда.
        let part = bot
            .widgets
            .iter()
            .find(|w| w.role == egui::accesskit::Role::CheckBox && w.label.starts_with("Text"))
            .unwrap()
            .clone();
        bot.click_at(part.rect.center());
        bot.settle();
        let src = read();
        assert!(!src.contains(".show_on("), "{src}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.4: условие `.when(…)` добавляется из «+ Условие», правится полем и уходит
    /// кнопкой «Убрать»; внутрь пишут те же поля, что у состояний.
    #[test]
    fn conditions_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-sv4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить кнопку");
        bot.settle();
        bot.click("Состояния");
        bot.click("+ Условие");
        bot.click("Узкое окно");
        let field = bot.numbers_right_of("Видимость", 0)[0].clone();
        bot.set_number(&field, 0.5);
        bot.settle();
        assert!(
            read().contains(".when(narrow) { .opacity(0.5) }"),
            "{}",
            read()
        );
        let w = bot
            .widgets
            .iter()
            .find(|w| w.role == egui::accesskit::Role::TextInput && w.label == "Условие")
            .expect("поле условия")
            .clone();
        assert_eq!(w.value, "narrow");
        bot.click_at(w.rect.center());
        bot.type_text("wide");
        assert!(
            read().contains(".when(wide) { .opacity(0.5) }"),
            "{}",
            read()
        );
        bot.find("когда широкое окно");
        bot.click("Убрать");
        bot.settle();
        assert!(!read().contains(".when"), "{}", read());
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok(), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
