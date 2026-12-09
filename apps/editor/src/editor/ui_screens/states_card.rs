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
const STATES: [(&str, &str, &str); 12] = [
    ("hover", "Наведение", "Мышь над блоком"),
    ("pressed", "Нажатие", "Кнопку мыши держат на блоке"),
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
    ("first", "Первый", "Первый среди соседей"),
    ("last", "Последний", "Последний среди соседей"),
    (
        "odd",
        "Нечётный",
        "1-й, 3-й, 5-й… среди соседей: полосатый список",
    ),
    ("even", "Чётный", "2-й, 4-й… среди соседей"),
];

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
    state: &'static str,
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
                self.edits.push((Edit::StateRemove(self.state, name), true));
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
                    .push((Edit::StateSet(self.state, name, hex), false));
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
                    .push((Edit::StateSet(self.state, name, num(v)), done));
            }
            self.dot(ui, name);
        });
    }
}

impl UiScreens {
    /// Какое состояние правится сейчас.
    fn edited_state(&self) -> &'static str {
        if self.style_state.is_empty() {
            "hover"
        } else {
            self.style_state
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
            .and_then(|p| Some((p, UiScreen::state_bit(state)?)));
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
        let (l, c) = (el.pos.line, el.pos.column);
        ui.label(
            RichText::new("Как блок меняется. Выберите состояние: поля ниже пишут в его скобки.")
                .small()
                .color(MUTED),
        );
        ui.add_space(GAP_S);
        // Кнопки состояний; у заданных — точка в подписи.
        let mut pick = None;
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
                    pick = Some(word);
                }
            }
        });
        if let Some(w) = pick {
            self.style_state = w;
        }
        let state = self.edited_state();
        if UiScreen::state_bit(state).is_some() {
            let mut show = !self.hide_state;
            if ui
                .checkbox(&mut show, "Показывать на холсте")
                .on_hover_text("Холст рисует блок в этом состоянии, пока открыта вкладка")
                .changed()
            {
                self.hide_state = !show;
            }
        }
        let own = reyvec_ui::edit::state_modifiers(&src, l, c, state);
        let mut rows = Rows {
            state,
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
                        Edit::StateSet(state, "border", format!("{a}, {}", num(w))),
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
                        Edit::StateSet(state, "offset", format!("{}, {}", num(nx), num(ny))),
                        done,
                    ));
                }
                rows.dot(ui, "offset");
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
        // Что в состоянии задано, но мышью здесь не правится: остаётся в файле.
        let other: Vec<String> = own
            .iter()
            .filter(|(n, _)| {
                !matches!(
                    n.as_str(),
                    "color" | "background" | "opacity" | "border" | "rotate" | "scale" | "offset"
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
        for (edit, now) in rows.edits {
            if now {
                if let Some(o) = self.open.as_mut() {
                    o.pending = None;
                }
                self.apply(&edit, pos);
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
}
