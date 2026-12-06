//! Быстрые панели текстового режима (И.14б): правой панели в тексте нет, значения правят
//! маленькие всплывающие окна прямо у кода.
//!
//! Открыть: квадратик цвета перед `#RRGGBB` в тексте, Ctrl+щелчок по значению или
//! Ctrl+Пробел, когда курсор стоит на значении. Esc или щелчок мимо — закрыть. Правка в
//! панели сразу меняет текст (через [`super::text::CHECK_AFTER`] он проверится и
//! запишется, как набранный руками), поэтому Ctrl+Z отменяет её как обычную правку.
//!
//! Сейчас панели две: цвет (№1 плана) и число (№2). Остальные из утверждённого списка
//! (размер, выравнивание, отступы, шрифт…) — И.14е.

use std::ops::Range;

use egui::{Color32, Pos2, RichText, Ui, vec2};

use super::text::{Tok, tokens};
use crate::editor::theme::*;

/// Ширина места под квадратик цвета перед `#RRGGBB` (доля высоты строки).
pub(super) const SWATCH: f32 = 1.1;

/// Что правит открытая панель.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Color(Color32),
    Number(Num),
}

/// Число в тексте и как его писать обратно.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Num {
    pub(crate) value: f64,
    /// Знаков после точки (0 — целое).
    decimals: usize,
    /// Со знаком `%`.
    percent: bool,
}

impl Num {
    fn parse(s: &str) -> Option<Self> {
        let (body, percent) = match s.strip_suffix('%') {
            Some(b) => (b, true),
            None => (s, false),
        };
        let value: f64 = body.parse().ok()?;
        let decimals = body.split_once('.').map_or(0, |(_, d)| d.len().clamp(1, 3));
        Some(Self {
            value,
            decimals,
            percent,
        })
    }

    /// Текст числа для файла (без лишних нулей).
    pub(crate) fn text(&self) -> String {
        let mut s = if self.decimals == 0 {
            format!("{}", self.value.round() as i64)
        } else {
            // Дробное пишется до сотых, даже если было `0.5`: ползунок даёт `0.25`.
            let s = format!("{:.*}", self.decimals.max(2), self.value);
            let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
            if s == "-0" { "0".to_owned() } else { s }
        };
        if self.percent {
            s.push('%');
        }
        s
    }

    /// Пределы ползунка: проценты 0…100, доли 0…1, остальное — от нуля до вдвое больше.
    pub(crate) fn range(&self) -> (f64, f64) {
        if self.percent {
            (0.0, 100.0_f64.max(self.value))
        } else if self.decimals > 0 && (0.0..=1.0).contains(&self.value) {
            (0.0, 1.0)
        } else if self.value < 0.0 {
            (self.value * 2.0, -self.value * 2.0)
        } else {
            (0.0, (self.value * 2.0).max(100.0))
        }
    }

    /// Шаг кнопок «−» и «+».
    fn step(&self) -> f64 {
        match self.decimals {
            0 => 1.0,
            1 => 0.1,
            _ => 0.01,
        }
    }
}

/// Цвет `#RRGGBB[AA]` для квадратика и панели.
pub(super) fn color_of(text: &str) -> Option<Color32> {
    let [r, g, b, a] = super::styles::parse_hex(text)?;
    Some(Color32::from_rgba_unmultiplied(r, g, b, a))
}

/// Значение под байтом `at` текста: где оно и что это. Минус перед числом — часть числа.
pub(crate) fn value_at(text: &str, at: usize) -> Option<(Range<usize>, Value)> {
    // Курсор внутри значения или сразу за ним (`12|)`).
    let all = tokens(text);
    let value = |t: &Tok| matches!(t, Tok::Color | Tok::Number);
    let (r, tok) = all
        .iter()
        .find(|(r, t)| r.start <= at && at < r.end && value(t))
        .or_else(|| all.iter().find(|(r, t)| r.end == at && value(t)))
        .cloned()?;
    match tok {
        Tok::Color => Some((r.clone(), Value::Color(color_of(&text[r])?))),
        Tok::Number => {
            let mut r = r;
            if r.start > 0 && text.as_bytes()[r.start - 1] == b'-' {
                r.start -= 1;
            }
            Some((r.clone(), Value::Number(Num::parse(&text[r])?)))
        }
        _ => None,
    }
}

/// Текст значения для файла.
pub(crate) fn write(v: &Value) -> String {
    match v {
        Value::Color(c) => reyvec_ui::edit::hex(c.to_srgba_unmultiplied()),
        Value::Number(n) => n.text(),
    }
}

/// Открытая быстрая панель.
pub(crate) struct Quick {
    /// Где в тексте значение (байты).
    pub(crate) range: Range<usize>,
    pub(crate) value: Value,
    /// Левый верхний угол панели.
    pub(crate) at: Pos2,
    /// Кадр, в котором открыли: щелчок, открывший панель, не закрывает её.
    pub(crate) opened: u64,
}

/// Что сделали в панели за кадр.
pub(crate) enum Did {
    Nothing,
    Changed,
    Close,
}

impl Quick {
    /// Панель у текста; меняет `self.value`.
    pub(crate) fn show(&mut self, ui: &Ui) -> Did {
        let ctx = ui.ctx().clone();
        let mut changed = false;
        let mut close = false;
        let title = match self.value {
            Value::Color(_) => "Быстрая панель: цвет",
            Value::Number(_) => "Быстрая панель: число",
        };
        let area = egui::Area::new(egui::Id::unique("rui-quick-panel"))
            .order(egui::Order::Foreground)
            .fixed_pos(self.at)
            .constrain(true)
            .show(&ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(260.0);
                    let r = ui.label(RichText::new(title).small().color(TEXT_DIM));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, title));
                    match &mut self.value {
                        Value::Color(c) => {
                            changed |= egui::color_picker::color_picker_color32(
                                ui,
                                c,
                                egui::color_picker::Alpha::OnlyBlend,
                            );
                            ui.label(
                                RichText::new(reyvec_ui::edit::hex(c.to_srgba_unmultiplied()))
                                    .monospace()
                                    .color(TEXT),
                            );
                        }
                        Value::Number(n) => {
                            let (lo, hi) = n.range();
                            let step = n.step();
                            let digits = n.decimals;
                            ui.horizontal(|ui| {
                                ui.label("Значение");
                                if crate::editor::icons::button(
                                    ui,
                                    "minus",
                                    20.0,
                                    "Меньше на шаг",
                                    "",
                                    true,
                                )
                                .clicked()
                                {
                                    n.value -= step;
                                    changed = true;
                                }
                                changed |= ui
                                    .add(
                                        egui::DragValue::new(&mut n.value)
                                            .speed(step)
                                            .max_decimals(digits),
                                    )
                                    .changed();
                                if crate::editor::icons::button(
                                    ui,
                                    "plus",
                                    20.0,
                                    "Больше на шаг",
                                    "",
                                    true,
                                )
                                .clicked()
                                {
                                    n.value += step;
                                    changed = true;
                                }
                            });
                            ui.spacing_mut().slider_width = 220.0;
                            changed |= ui
                                .add(
                                    egui::Slider::new(&mut n.value, lo..=hi)
                                        .max_decimals(digits)
                                        .show_value(false)
                                        .clamping(egui::SliderClamping::Never),
                                )
                                .changed();
                        }
                    }
                    ui.add_space(GAP_S);
                    ui.label(
                        RichText::new("Esc или щелчок мимо — закрыть")
                            .small()
                            .color(MUTED),
                    );
                });
            });
        let now = ctx.cumulative_pass_nr();
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if now > self.opened
            && ctx.input(|i| i.pointer.any_pressed())
            && let Some(p) = ctx.input(|i| i.pointer.interact_pos())
            && !area.response.rect.expand(4.0).contains(p)
        {
            close = true;
        }
        if close {
            Did::Close
        } else if changed {
            Did::Changed
        } else {
            Did::Nothing
        }
    }
}

/// Сдвиг панели от места значения: под строкой.
pub(super) fn below(rect: egui::Rect) -> Pos2 {
    rect.left_bottom() + vec2(0.0, 4.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn values_under_the_cursor() {
        let src = "Text(\"x\").padding(12).opacity(0.5).width(40%).offset(-8).color(#FF8800)";
        let at = |s: &str| src.find(s).unwrap();
        let (r, v) = value_at(src, at("12") + 1).unwrap();
        assert_eq!(&src[r], "12");
        let Value::Number(n) = v else { panic!() };
        assert_eq!(
            (n.value, n.text(), n.range()),
            (12.0, "12".into(), (0.0, 100.0))
        );
        let (_, v) = value_at(src, at("0.5")).unwrap();
        let Value::Number(mut n) = v else { panic!() };
        assert_eq!(n.range(), (0.0, 1.0));
        n.value = 0.25;
        assert_eq!(n.text(), "0.25");
        n.value = 1.0;
        assert_eq!(n.text(), "1");
        let (r, v) = value_at(src, at("40%") + 2).unwrap();
        assert_eq!(&src[r], "40%");
        let Value::Number(n) = v else { panic!() };
        assert_eq!((n.text(), n.range()), ("40%".into(), (0.0, 100.0)));
        let (r, _) = value_at(src, at("8)")).unwrap();
        assert_eq!(&src[r], "-8");
        let (r, v) = value_at(src, at("#FF") + 3).unwrap();
        assert_eq!(&src[r.clone()], "#FF8800");
        assert_eq!(v, Value::Color(Color32::from_rgb(255, 136, 0)));
        assert_eq!(write(&v), "#FF8800");
        assert_eq!(
            write(&Value::Color(Color32::from_rgba_unmultiplied(
                255, 0, 0, 128
            ))),
            "#FF000080"
        );
        // Слова и тексты — не значения.
        assert!(value_at(src, at("padding")).is_none());
        assert!(value_at(src, at("\"x\"")).is_none());
        // Неверный цвет панели не открывает.
        assert!(value_at("#XYZ", 1).is_none());
    }

    fn esc(bot: &mut crate::editor::mouse_build::Bot) {
        bot.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        bot.settle();
    }

    /// Ctrl+щелчок с зажатой Ctrl во всех кадрах.
    fn ctrl_click(bot: &mut crate::editor::mouse_build::Bot, at: Pos2) {
        use egui::{Event, Modifiers, PointerButton};
        let m = Modifiers::COMMAND;
        bot.frame(vec![Event::ModifiersChanged(m), Event::PointerMoved(at)]);
        for pressed in [true, false] {
            bot.frame(vec![
                Event::ModifiersChanged(m),
                Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: m,
                },
            ]);
        }
        bot.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        bot.settle();
    }

    #[test]
    fn quick_panels_in_text_mode_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-quick-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let file = dir.join("ui/quick.rui");
        std::fs::write(
            &file,
            "screen QuickPanels {\n    Text(\"x\").background(#FF8800).color(#000000)\n    .padding(12)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("QuickPanels");
        assert!(
            !bot.all("Стиль").is_empty(),
            "в визуальном режиме правая панель есть"
        );
        bot.click("Текстовый");
        // Правой панели в текстовом режиме нет: её место у быстрых панелей.
        assert!(bot.all("Стиль").is_empty(), "правая панель не спряталась");
        // Квадратик перед цветом открывает панель цвета; Esc закрывает.
        let a = bot.find("Цвет #FF8800").rect;
        let b = bot.find("Цвет #000000").rect;
        bot.click("Цвет #FF8800");
        bot.find("Быстрая панель: цвет");
        esc(&mut bot);
        assert!(bot.all("Быстрая панель: цвет").is_empty());
        // Где буквы: «#» первого цвета в столбце 25, второго — в 40, у каждого перед
        // ним место квадратика.
        let swatch = a.width() + 6.0;
        let row = a.height() + 6.0;
        let cw = (b.right() - a.right() - swatch) / 15.0;
        let x0 = a.right() + 3.0 - swatch - 25.0 * cw;
        // Ctrl+щелчок по самому цвету — та же панель.
        ctrl_click(&mut bot, pos2(a.right() + 3.0 + 2.5 * cw, a.center().y));
        bot.find("Быстрая панель: цвет");
        // Панель легла на строку ниже: закрыть, чтобы щёлкнуть по числу под ней.
        esc(&mut bot);
        // Ctrl+щелчок по числу 12 в следующей строке — панель числа; «+» правит текст.
        ctrl_click(&mut bot, pos2(x0 + 13.5 * cw, a.center().y + row));
        bot.find("Быстрая панель: число");
        bot.click("Больше на шаг");
        bot.click("Больше на шаг");
        let t = bot.ui.ui_screens().text.as_ref().unwrap();
        assert!(t.text.contains(".padding(14)"), "{}", t.text);
        // Через паузу правка проверена и записана в файл.
        std::thread::sleep(super::super::text::CHECK_AFTER + std::time::Duration::from_millis(50));
        bot.settle();
        let disk = std::fs::read_to_string(&file).unwrap();
        assert!(disk.contains(".padding(14)"), "{disk}");
        bot.find("Быстрая панель: число");
        bot.click("Визуальный");
        assert!(!bot.all("Стиль").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
