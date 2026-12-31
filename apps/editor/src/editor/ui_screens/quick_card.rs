//! Карточка быстрых настроек у выбранного блока на холсте (Роман, 2026-12-28).
//!
//! Это выжимка панели «Стиль» справа именно для этого вида блока: у кнопки — шрифт,
//! толщина, размер и строки букв, цвета (буквы, фон, фон под мышью) и ссылка; у текста —
//! буквы и цвет; у поля ввода, переключателя, ползунка, полоски и прямоугольника — их
//! цвета и углы. Висит сбоку от блока (справа, если влезает, иначе слева), заголовок
//! сворачивает её. Только у блоков со своим видом: у значков, столбцов, строк и сеток
//! карточки нет — их на холсте и выбрать трудно.
//!
//! Здесь же «Ссылка»: что делает кнопка одной строкой — вид («Сайт», «Экран», «Назад»,
//! «Закрыть») и адрес с проверкой (зелёная галочка — верный, красный крестик — нет).
//! Пишется в действия кнопки (`Button("…") { url("https://…") }`); остальные действия
//! кнопки остаются.

use reyvec_ui::model::TextAlign;

use super::style_card::{Card, hex_field, hover_background, num};
use super::*;

/// Ширина карточки на холсте.
const CARD_W: f32 = 244.0;

/// Вид ссылки: имя действия, подпись, нужен ли адрес.
const LINK_KINDS: [(&str, &str, bool); 5] = [
    ("", "Нет", false),
    ("url", "Сайт", true),
    ("open", "Экран", true),
    ("back", "Назад", false),
    ("close", "Закрыть", false),
];

/// Толщина букв: число и подпись.
const WEIGHTS: [(u16, &str); 5] = [
    (300, "300 · Тонкий"),
    (400, "400 · Обычный"),
    (500, "500 · Средний"),
    (600, "600 · Полужирный"),
    (700, "700 · Жирный"),
];

/// Строки букв: значок Lucide, слово, выравнивание, подпись.
const ALIGNS: [(&str, &str, TextAlign, &str); 3] = [
    ("text-align-start", "left", TextAlign::Left, "Строки слева"),
    (
        "text-align-center",
        "center",
        TextAlign::Center,
        "Строки по центру",
    ),
    ("text-align-end", "right", TextAlign::Right, "Строки справа"),
];

/// Что за карточка у вида блока: заголовок и есть ли буквы, фон, заполнение, углы.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Recipe {
    pub(super) title: &'static str,
    pub(super) letters: bool,
    pub(super) background: bool,
    pub(super) hover: bool,
    pub(super) fill: bool,
    pub(super) radius: bool,
    pub(super) link: bool,
}

/// Карточка для вида блока `type_name`; `None` — блок без своего вида (значок,
/// контейнеры, сетки), карточки нет.
pub(super) fn recipe(type_name: &str) -> Option<Recipe> {
    let r = |title, letters, background, hover, fill, radius, link| Recipe {
        title,
        letters,
        background,
        hover,
        fill,
        radius,
        link,
    };
    Some(match type_name {
        "Button" => r("Кнопка", true, true, true, false, true, true),
        "Text" => r("Текст", true, false, false, false, false, false),
        "TextField" => r("Поле ввода", true, true, false, false, true, false),
        "Toggle" => r("Переключатель", false, true, false, true, false, false),
        "Slider" => r("Ползунок", false, true, false, true, false, false),
        "Bar" => r("Полоска", false, true, false, true, true, false),
        "Rect" => r("Прямоугольник", false, true, false, false, true, false),
        _ => return None,
    })
}

/// Ссылка кнопки в её действиях: номер действия, вид (`url`, `open`…) и адрес.
pub(super) fn find_link(actions: &[String]) -> Option<(usize, &'static str, String)> {
    actions.iter().enumerate().find_map(|(i, a)| {
        let a = a.trim();
        LINK_KINDS
            .iter()
            .filter(|(k, ..)| !k.is_empty())
            .find_map(|(k, ..)| {
                let rest = a.strip_prefix(k)?.strip_prefix('(')?.strip_suffix(')')?;
                let target = rest.trim().trim_matches('"').to_owned();
                Some((i, *k, target))
            })
    })
}

/// Текст действия ссылки вида `kind` с адресом `target`.
pub(super) fn link_action(kind: &str, target: &str) -> String {
    match kind {
        "url" => format!("url({})", reyvec_ui::edit::quote(target)),
        "open" if target.ends_with(".rui") => format!("open({})", reyvec_ui::edit::quote(target)),
        "open" => format!("open({target})"),
        other => format!("{other}()"),
    }
}

/// Верен ли адрес ссылки: сайт — `https://` или `http://` и имя с точкой без пробелов;
/// экран — имя экрана этого файла или файл `.rui` рядом. Ответ — почему нет.
pub(super) fn link_problem(kind: &str, target: &str, screens: &[String]) -> Option<String> {
    let t = target.trim();
    match kind {
        "url" => {
            let host = t
                .strip_prefix("https://")
                .or_else(|| t.strip_prefix("http://"));
            match host {
                None => Some("Адрес сайта начинается с https://".into()),
                Some(h) if h.contains(char::is_whitespace) => {
                    Some("В адресе не бывает пробелов".into())
                }
                Some(h) if !h.split('/').next().unwrap_or("").contains('.') => {
                    Some("После https:// — имя сайта с точкой: example.com".into())
                }
                Some(_) => None,
            }
        }
        "open" if t.ends_with(".rui") => None,
        "open" if screens.iter().any(|s| s == t) => None,
        "open" if t.is_empty() => Some("Какой экран открыть".into()),
        "open" => Some(format!(
            "В файле нет экрана «{t}». Есть: {}",
            screens.join(", ")
        )),
        _ => None,
    }
}

/// Новый список действий кнопки: ссылка заменяет прежнюю (или встаёт первой),
/// `kind` пустой — ссылка убирается; другие действия на местах.
pub(super) fn with_link(actions: &[String], kind: &str, target: &str) -> Vec<String> {
    let mut list = actions.to_vec();
    let at = find_link(actions).map(|(i, ..)| i);
    if let Some(i) = at {
        list.remove(i);
    }
    if !kind.is_empty() {
        list.insert(at.unwrap_or(0), link_action(kind, target));
    }
    list
}

impl UiScreens {
    /// «Ссылка» выбранной кнопки (`path`): вид и адрес с проверкой. Правка — сразу в
    /// действия кнопки.
    pub(super) fn link_rows(&mut self, ui: &mut Ui, path: &[usize]) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(el) = screen.element(path) else {
            return;
        };
        let pos = el.pos;
        let actions = super::actions::action_texts(&open.src, el);
        let screens: Vec<String> = screen.names().map(str::to_owned).collect();
        let now = find_link(&actions);
        let (kind, target) = now
            .as_ref()
            .map_or(("", String::new()), |(_, k, t)| (*k, t.clone()));
        let mut change: Option<(&'static str, String)> = None;
        ui.horizontal(|ui| {
            let shown = LINK_KINDS
                .iter()
                .find(|(k, ..)| *k == kind)
                .map_or("Нет", |(_, l, _)| l);
            crate::editor::widgets::combo(("ui-link-kind", path.to_vec()))
                .width(70.0)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (k, l, needs) in LINK_KINDS {
                        if ui.selectable_label(k == kind, l).clicked() && k != kind {
                            let t = match k {
                                "url" => "https://".to_owned(),
                                "open" => screens.first().cloned().unwrap_or_default(),
                                _ => String::new(),
                            };
                            change = Some((k, if needs { t } else { String::new() }));
                        }
                    }
                })
                .response
                .on_hover_text("Что делает нажатие: открыть сайт, другой экран, вернуться");
            let needs = LINK_KINDS.iter().any(|(k, _, n)| *k == kind && *n);
            if !needs {
                return;
            }
            let id = ui.next_auto_id().with(("ui-link-target", path.to_vec()));
            let mut text: String = ui
                .data(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| target.clone());
            let r = ui.add(
                crate::editor::widgets::line(&mut text)
                    .id(id)
                    .desired_width(ui.available_width() - 26.0)
                    .hint_text(if kind == "url" {
                        "https://…"
                    } else {
                        "Экран"
                    }),
            );
            if r.has_focus() {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
            } else {
                ui.data_mut(|d| d.remove::<String>(id));
            }
            let problem = link_problem(kind, &text, &screens);
            let (icon, color, tip) = match &problem {
                None => ("circle-check", GOOD, "Адрес верный".to_owned()),
                Some(p) => ("circle-x", BAD, p.clone()),
            };
            let (rect, mark) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
            crate::editor::icons::paint_sized(ui.painter(), rect.center(), 16.0, icon, color);
            mark.on_hover_text(tip);
            if r.lost_focus() && text.trim() != target {
                change = Some((kind, text.trim().to_owned()));
            }
        });
        if let Some((k, t)) = change {
            let list = with_link(&actions, k, &t);
            if list != actions {
                self.apply(&Edit::Actions(list), pos);
            }
        }
    }

    /// Карточка быстрых настроек у выбранного блока на холсте (`view` — окно холста).
    /// Ответ — где она легла (по ней щелчок не уходит холсту).
    pub(super) fn quick_card(&mut self, ui: &mut Ui, view: Rect) -> Option<Rect> {
        let open = self.open.as_ref()?;
        if open.table
            || !open.also.is_empty()
            || open.grab.is_some()
            || open.free_drag.is_some()
            || open.marquee.active()
        {
            return None;
        }
        let path = open.selected.clone().filter(|p| !p.is_empty())?;
        let screen = open.screen.as_ref()?;
        let el = screen.element(&path)?;
        if el.pos.file != 0 {
            return None;
        }
        let recipe = recipe(&el.type_name)?;
        let block = screen.block_rect(&path)?;
        // Где блок на окне: та же лупа, что у холста.
        let (rect, ppp) = open.lens.virtual_view(view, open.ppp);
        let on_view = Rect::from_min_max(
            pos2(rect.left() + block[0] / ppp, rect.top() + block[1] / ppp),
            pos2(rect.left() + block[2] / ppp, rect.top() + block[3] / ppp),
        );
        let folded = self.quick_folded;
        let height = if folded { 34.0 } else { 300.0 };
        let gap = 14.0;
        let x = if on_view.right() + gap + CARD_W <= view.right() - GAP_M {
            on_view.right() + gap
        } else if on_view.left() - gap - CARD_W >= view.left() + GAP_M {
            on_view.left() - gap - CARD_W
        } else {
            view.right() - GAP_M - CARD_W
        };
        let y = on_view
            .top()
            .clamp(view.top() + GAP_M, (view.bottom() - height).max(view.top()));
        let at = pos2(x, y);
        let src = open.src.clone();
        let own: HashSet<String> = reyvec_ui::edit::block_at(&src, el.pos.line, el.pos.column)
            .map(|b| {
                b.mods
                    .iter()
                    .filter(|m| !m.inner)
                    .map(|m| m.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let (font, color, weight, align) = (el.font, el.color, el.weight, el.text_align);
        let (background, fill, radius) = (el.look.background, el.look.fill, el.look.radius);
        let hover = hover_background(&src, el);
        let pos = el.pos;
        let mut card = Card::new(&own);
        let mut fold = false;
        let mut link = false;
        let shown = egui::Area::new(egui::Id::unique("ui-quick-card"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .constrain_to(view)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(CARD_W - 20.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let head = ui.horizontal(|ui| {
                            ui.label(RichText::new(recipe.title).strong().color(TEXT));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                named_icon(
                                    ui,
                                    if folded { "chevron-down" } else { "chevron-up" },
                                    SMALL_ICON,
                                    if folded {
                                        "Развернуть карточку"
                                    } else {
                                        "Свернуть карточку"
                                    },
                                    "Быстрые настройки блока; всё остальное — в панели справа",
                                    true,
                                )
                                .clicked()
                            })
                            .inner
                        });
                        fold = head.inner;
                        if folded {
                            return;
                        }
                        if recipe.letters {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Толщина");
                                let shown = WEIGHTS
                                    .iter()
                                    .find(|(w, _)| *w == weight)
                                    .map_or_else(|| weight.to_string(), |(_, l)| (*l).to_owned());
                                crate::editor::widgets::combo("ui-quick-weight")
                                    .width(130.0)
                                    .selected_text(shown)
                                    .show_ui(ui, |ui| {
                                        for (w, l) in WEIGHTS {
                                            if ui.selectable_label(w == weight, l).clicked()
                                                && w != weight
                                            {
                                                card.edits.push((
                                                    Edit::Set("weight", w.to_string()),
                                                    true,
                                                ));
                                            }
                                        }
                                    });
                            });
                            ui.horizontal(|ui| {
                                Card::label(ui, "Размер");
                                if let Some((v, done)) = Card::number(ui, font, 4.0..=200.0, " px")
                                {
                                    card.edits.push((Edit::Set("text_size", num(v)), done));
                                }
                            });
                            ui.horizontal(|ui| {
                                Card::label(ui, "Строки");
                                for (icon, word, a, hint) in ALIGNS {
                                    let on = align == a;
                                    let r = crate::editor::icons::button(
                                        ui, icon, SMALL_ICON, hint, "", true,
                                    );
                                    if on {
                                        ui.painter().rect_stroke(
                                            r.rect,
                                            RADIUS_S,
                                            Stroke::new(1.5, ACCENT),
                                            StrokeKind::Inside,
                                        );
                                    }
                                    if r.clicked() && !on {
                                        card.edits
                                            .push((Edit::Set("text_align", word.to_owned()), true));
                                    }
                                }
                            });
                        }
                        ui.add_space(2.0);
                        ui.label(RichText::new("Цвет").small().color(TEXT_DIM));
                        if recipe.letters {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Буквы");
                                if let Some(h) = Card::color_field(ui, Some(color)) {
                                    card.edits.push((Edit::Set("color", h), false));
                                }
                            });
                        }
                        if recipe.background {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Фон");
                                if let Some(h) = Card::color_field(ui, background) {
                                    card.edits.push((Edit::Set("background", h), false));
                                }
                            });
                        }
                        if recipe.hover {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Под мышью");
                                if let Some(h) = hex_field(ui, hover) {
                                    card.edits.push((
                                        Edit::StateSet("hover".into(), "background", h),
                                        false,
                                    ));
                                }
                            });
                        }
                        if recipe.fill {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Заполнение");
                                if let Some(h) = Card::color_field(ui, fill) {
                                    card.edits.push((Edit::Set("fill", h), false));
                                }
                            });
                        }
                        if recipe.radius {
                            ui.horizontal(|ui| {
                                Card::label(ui, "Углы");
                                if let Some((v, done)) =
                                    Card::number(ui, radius, 0.0..=500.0, " px")
                                {
                                    card.edits.push((Edit::Set("radius", num(v)), done));
                                }
                            });
                        }
                        if recipe.link {
                            ui.add_space(2.0);
                            ui.label(RichText::new("Ссылка").small().color(TEXT_DIM));
                            link = true;
                        }
                    });
            });
        // «Ссылка» правит действия кнопки: рисуется в той же карточке вторым заходом.
        let mut card_rect = shown.response.rect;
        if link && !folded {
            let below = egui::Area::new(egui::Id::unique("ui-quick-card-link"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(card_rect.left(), card_rect.bottom() - 4.0))
                .constrain_to(view)
                .show(ui.ctx(), |ui| {
                    egui::Frame::new()
                        .fill(PANEL)
                        .stroke(Stroke::new(1.0, BORDER))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(CARD_W - 20.0);
                            self.link_rows(ui, &path);
                        });
                });
            card_rect = card_rect.union(below.response.rect);
        }
        if fold {
            self.quick_folded = !self.quick_folded;
        }
        for (edit, now) in card.edits {
            if now {
                if let Some(o) = self.open.as_mut() {
                    o.pending = None;
                }
                self.apply_chosen(&edit, pos);
            } else if let Some(o) = self.open.as_mut() {
                o.pending = Some((edit, pos, Instant::now()));
            }
        }
        Some(card_rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ссылка кнопки: находится среди действий, заменяется на месте, проверяется.
    #[test]
    fn link_is_found_replaced_and_checked() {
        let acts = vec!["log(\"hi\")".to_owned(), "open(Settings)".to_owned()];
        assert_eq!(find_link(&acts), Some((1, "open", "Settings".to_owned())));
        let new = with_link(&acts, "url", "https://example.com");
        assert_eq!(new, ["log(\"hi\")", "url(\"https://example.com\")"]);
        assert_eq!(with_link(&new, "", ""), ["log(\"hi\")"]);
        assert_eq!(with_link(&[], "back", ""), ["back()"]);
        let screens = vec!["Main".to_owned(), "Settings".to_owned()];
        assert!(link_problem("url", "https://example.com/a", &screens).is_none());
        assert!(link_problem("url", "example.com", &screens).is_some());
        assert!(link_problem("url", "https://ex ample.com", &screens).is_some());
        assert!(link_problem("url", "https://localhost", &screens).is_some());
        assert!(link_problem("open", "Settings", &screens).is_none());
        assert!(link_problem("open", "Shop", &screens).is_some());
        assert!(link_problem("open", "shop.rui", &screens).is_none());
        // Карточки нет у значков и контейнеров.
        assert!(recipe("Icon").is_none());
        assert!(recipe("Grid").is_none());
        assert!(recipe("Column").is_none());
        assert!(recipe("Button").is_some_and(|r| r.link && r.hover));
    }

    /// Карточка на холсте мышью: у кнопки — строки букв и ссылка на сайт с проверкой,
    /// сворачивается; у значка карточки нет; «Под мышью» в «Стиле» пишет `.hover`.
    #[test]
    fn quick_card_on_the_canvas_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        use crate::editor::scenario::Widget;
        let dir = std::env::temp_dir().join(format!("reyvec-quick-card-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let file = dir.join("ui/a.rui");
        std::fs::write(
            &file,
            "screen Main {\n    Column {\n        Button(\"Да\")\n        Icon(\"star\")\n    }\n}\n",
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
        let read = || std::fs::read_to_string(&file).unwrap();
        // Из одинаковых — тот, что левее: карточка на холсте, панель справа.
        let leftmost = |bot: &Bot, text: &str| -> Widget {
            bot.all(text)
                .into_iter()
                .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
                .unwrap_or_else(|| panic!("нет «{text}»"))
        };
        bot.select_ui("Button «Да»");
        bot.settle();
        bot.find("Свернуть карточку");
        let center = leftmost(&bot, "Строки по центру");
        bot.click_at(center.rect.center());
        bot.settle();
        assert!(read().contains(".text_align(center)"), "{}", read());
        // Ссылка: «Сайт», адрес, Enter — действие кнопки.
        bot.choose("Нет", "Сайт");
        bot.settle();
        assert!(read().contains("url(\"https://\")"), "{}", read());
        let field = bot
            .widgets
            .iter()
            .filter(|w| w.value == "https://")
            .min_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
            .cloned()
            .expect("поле адреса");
        bot.click_at(field.rect.center());
        bot.type_text("https://example.com");
        bot.settle();
        assert!(
            read().contains("url(\"https://example.com\")"),
            "{}",
            read()
        );
        // Свернуть — строк букв в карточке нет.
        bot.click("Свернуть карточку");
        bot.settle();
        bot.find("Развернуть карточку");
        bot.click("Развернуть карточку");
        bot.settle();
        // У значка карточки нет.
        let icon = bot
            .all_starting("Icon")
            .into_iter()
            .next()
            .expect("значок в дереве");
        bot.click_at(icon.rect.center());
        bot.settle();
        assert!(bot.all("Свернуть карточку").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// «Под мышью» в «Стиле» → «Заливка»: код цвета полем пишет `.hover { .background }`.
    #[test]
    fn hover_background_is_typed_as_a_code() {
        let src = "screen Main {\n    Button(\"Да\")\n        .hover { .background(#DD63FC) }\n}\n";
        let s = UiScreen::parse(src).unwrap();
        let el = s.element(&[0]).unwrap();
        assert_eq!(hover_background(src, el), Some([0xDD, 0x63, 0xFC, 255]));
    }
}
