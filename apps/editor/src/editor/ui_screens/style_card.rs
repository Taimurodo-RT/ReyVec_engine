//! Карточка «Своё у блока» во вкладке «Стиль» (И.5б, разделами — И.13г): что можно
//! поменять мышью. Разделы как в Figma: «Текст», «Раскладка», «Заливка», «Обводка»,
//! «Эффекты», «Движение». Каждое поле пишет в файл один свой модификатор блока
//! (`.border(#FFFFFF40, 2)`, `.shadow(#00000080, 16, x: 0, y: 6)`); крестик убирает его, и
//! снова видно значение из стиля. Правка ползунком ждёт [`SETTLE`], остальные пишутся
//! сразу.

use reyvec_ui::model::{Edge, Enter, Len, TextAlign};
use reyvec_vector::Color;

use super::ease_pick::{ease_pick, ease_tail};
use super::*;

/// Сетка места у родителя (СП.2): клетки 3×3 по строкам — слово `.align(…)` и подпись.
const PLACE_GRID: [[(&str, &str); 3]; 3] = [
    [
        ("top_left", "сверху слева"),
        ("top", "сверху"),
        ("top_right", "сверху справа"),
    ],
    [
        ("left", "слева"),
        ("center", "посередине"),
        ("right", "справа"),
    ],
    [
        ("bottom_left", "снизу слева"),
        ("bottom", "снизу"),
        ("bottom_right", "снизу справа"),
    ],
];

/// Выравнивание строк (СП.2): значок Lucide, слово `.text_align(…)`, подпись.
const TEXT_ALIGNS: [(&str, &str, TextAlign, &str); 4] = [
    ("text-align-start", "left", TextAlign::Left, "Строки слева"),
    (
        "text-align-center",
        "center",
        TextAlign::Center,
        "Строки по центру",
    ),
    ("text-align-end", "right", TextAlign::Right, "Строки справа"),
    (
        "text-align-justify",
        "justify",
        TextAlign::Justify,
        "Строки по ширине",
    ),
];

/// Появление блока (АН.1): `.enter(слово)` и подпись; первое — без появления.
const ENTERS: [(Option<Enter>, &str, &str); 7] = [
    (None, "", "Нет"),
    (Some(Enter::Fade), "fade", "Проявление"),
    (Some(Enter::Bottom), "bottom", "Выезд снизу"),
    (Some(Enter::Top), "top", "Выезд сверху"),
    (Some(Enter::Left), "left", "Выезд слева"),
    (Some(Enter::Right), "right", "Выезд справа"),
    (Some(Enter::Zoom), "zoom", "Увеличение"),
];

/// Готовые движения «Внимание» (АН.1): имя анимации движка и подпись.
pub(super) const ATTENTION: [(&str, &str); 4] = [
    ("pulse", "Пульс"),
    ("shake", "Тряска"),
    ("float", "Парение"),
    ("swing", "Покачивание"),
];

/// Виды кнопки из темы (МЭ.5, `.look(…)`): слово и подпись; первое — без своего вида.
const BUTTON_LOOKS: [(&str, &str); 6] = [
    ("", "Как в теме"),
    ("filled", "Залитая"),
    ("tonal", "Мягкая"),
    ("outlined", "Контур"),
    ("text", "Только текст"),
    ("elevated", "Приподнятая"),
];

/// Режим ширины или высоты (СП.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeMode {
    Own,
    Content,
    Fill,
    Percent,
}

impl SizeMode {
    const ALL: [Self; 4] = [Self::Own, Self::Content, Self::Fill, Self::Percent];

    fn of(len: Len) -> Self {
        match len {
            Len::Auto => Self::Content,
            Len::Px(_) => Self::Own,
            Len::Percent(p) if (p - 100.0).abs() < 1e-3 => Self::Fill,
            Len::Percent(_) => Self::Percent,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Own => "Своя",
            Self::Content => "Авто",
            Self::Fill => "Во всё",
            Self::Percent => "Доля %",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Own => "Число пикселей экрана 1920×1080",
            Self::Content => "По содержимому: сколько нужно тому, что внутри",
            Self::Fill => "Во всё место родителя (fill)",
            Self::Percent => "Доля места родителя (50%)",
        }
    }
}

/// Вид заливки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fill {
    None,
    Color,
    Gradient,
    Image,
    Frame,
    Vector,
    Shader,
}

impl Fill {
    fn label(self) -> &'static str {
        match self {
            Fill::None => "нет",
            Fill::Color => "цвет",
            Fill::Gradient => "градиент",
            Fill::Image => "картинка",
            Fill::Frame => "рамка из 9 частей",
            Fill::Vector => "рисунок SVG",
            Fill::Shader => "живой фон (шейдер)",
        }
    }
}

/// Цвет как в файле: `#RRGGBBAA`.
pub(super) fn hex_of(c: Color) -> String {
    reyvec_ui::edit::hex(rgba_of(c))
}

fn rgba_of(c: Color) -> [u8; 4] {
    c.to_srgb_array()
        .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Свой фон блока под мышью (`.hover { .background(#…) }`), если записан цветом.
pub(super) fn hover_background(src: &str, el: &Element) -> Option<[u8; 4]> {
    reyvec_ui::edit::state_modifiers(src, el.pos.line, el.pos.column, "hover")
        .iter()
        .rev()
        .find(|(n, _)| n == "background")
        .and_then(|(_, a)| super::styles::parse_hex(a.trim()))
}

/// Код цвета для поля: без прозрачности — шесть знаков.
fn short_hex(c: [u8; 4]) -> String {
    if c[3] == 255 {
        format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
    } else {
        reyvec_ui::edit::hex(c)
    }
}

/// Кружок образца и поле кода цвета (см. [`Card::color_field`]). `now` — `None`, когда
/// своего цвета нет: кружок пустой, в поле подсказка.
pub(super) fn hex_field(ui: &mut Ui, now: Option<[u8; 4]>) -> Option<String> {
    let mut out = None;
    let rgba = now.unwrap_or([0, 0, 0, 0]);
    let mut c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
    if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::OnlyBlend)
        .changed()
    {
        out = Some(reyvec_ui::edit::hex(c.to_srgba_unmultiplied()));
    }
    let id = ui.next_auto_id().with("ui-hex-field");
    let shown = now.map(short_hex).unwrap_or_default();
    let mut text: String = ui
        .data(|d| d.get_temp::<String>(id))
        .unwrap_or_else(|| shown.clone());
    let r = ui.add(
        crate::editor::widgets::line(&mut text)
            .id(id)
            .desired_width(78.0)
            .font(egui::TextStyle::Monospace)
            .hint_text("#RRGGBB"),
    );
    let typed = text.trim().to_uppercase();
    let typed = if typed.starts_with('#') {
        typed
    } else {
        format!("#{typed}")
    };
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    if r.lost_focus()
        && let Some(v) = super::styles::parse_hex(&typed)
        && Some(v) != now
    {
        out = Some(reyvec_ui::edit::hex(v));
    }
    out
}

pub(super) fn num(v: f32) -> String {
    reyvec_ui::edit::number(v)
}

/// Слово `.align(…)` по месту у родителя (`""` — не задано).
fn align_word(a: (Option<Edge>, Option<Edge>)) -> &'static str {
    use Edge::*;
    match a {
        (Some(Center), Some(Center)) => "center",
        (Some(Center), Some(Start)) => "top",
        (Some(Center), Some(End)) => "bottom",
        (Some(Start), Some(Center)) => "left",
        (Some(End), Some(Center)) => "right",
        (Some(Start), Some(Start)) => "top_left",
        (Some(End), Some(Start)) => "top_right",
        (Some(Start), Some(End)) => "bottom_left",
        (Some(End), Some(End)) => "bottom_right",
        (Some(Stretch), Some(Stretch)) => "stretch",
        _ => "",
    }
}

/// Картинки папки `ui/images` (и подпапок) с окончанием `ext`: пути от `ui/`.
fn images(ui_dir: Option<&Path>, ext: &str) -> Vec<String> {
    files_in(ui_dir, "images", ext)
}

/// Файлы папки `ui/<folder>` (и подпапок) с окончанием `ext`: пути от `ui/`.
fn files_in(ui_dir: Option<&Path>, folder: &str, ext: &str) -> Vec<String> {
    let Some(root) = ui_dir else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![root.join(folder)];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p
                .extension()
                .is_some_and(|x| x.to_string_lossy().eq_ignore_ascii_case(ext))
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Ширина подписи слева от поля.
const LABEL_W: f32 = 84.0;
/// Ширина поля числа.
const FIELD_W: f32 = 64.0;

/// Строки карточки: подпись слева, поле, справа крестик (своё значение) или «из стиля».
pub(super) struct Card<'a> {
    own: &'a HashSet<String>,
    pub(super) edits: Edits,
}

impl<'a> Card<'a> {
    /// Карточка без правок; `own` — какие модификаторы заданы у блока своими.
    pub(super) fn new(own: &'a HashSet<String>) -> Self {
        Card {
            own,
            edits: Vec::new(),
        }
    }

    /// Точка у поля (СП.1): оранжевая — значение своё у блока (щелчок возвращает
    /// значение стиля), серая — пришло из стиля или темы.
    pub(super) fn chip(&mut self, ui: &mut Ui, name: &'static str) {
        let own = self.own.contains(name);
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
                egui::WidgetInfo::labeled(egui::Role::Button, true, "Убрать своё значение")
            });
            if r.on_hover_text(format!(
                ".{name} своё у блока. Щёлкните — будет как в стиле"
            ))
            .clicked()
            {
                self.edits.push((Edit::Remove(name), true));
            }
        } else {
            r.on_hover_text(format!(".{name} — как в стиле или теме"));
        }
    }

    /// Длинная подпись («При нажатии», «Направление») — мельче, чтобы влезла целиком.
    fn label_text(text: &str) -> RichText {
        let t = RichText::new(text).color(MUTED);
        if text.chars().count() > 10 {
            t.size(FONT_SMALL)
        } else {
            t
        }
    }

    /// Подпись, как [`Self::label`], с подсказкой при наведении.
    pub(super) fn label_tip(ui: &mut Ui, text: &str, tip: &str) {
        ui.allocate_ui_with_layout(
            vec2(LABEL_W, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL_W);
                ui.add(egui::Label::new(Self::label_text(text)).truncate())
                    .on_hover_text(tip);
            },
        );
    }

    /// Подпись слева от поля: прижата влево, одна ширина у всех (СП.1).
    pub(super) fn label(ui: &mut Ui, text: &str) {
        ui.allocate_ui_with_layout(
            vec2(LABEL_W, 22.0),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(LABEL_W);
                ui.add(egui::Label::new(Self::label_text(text)).truncate());
            },
        );
    }

    /// Кнопка цвета; `Some` — новый цвет.
    pub(super) fn color_button(ui: &mut Ui, now: Option<Color>) -> Option<String> {
        let rgba = now.map_or([0, 0, 0, 0], rgba_of);
        let mut c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
        egui::color_picker::color_edit_button_srgba(
            ui,
            &mut c,
            egui::color_picker::Alpha::OnlyBlend,
        )
        .changed()
        .then(|| reyvec_ui::edit::hex(c.to_srgba_unmultiplied()))
    }

    /// Цвет строкой (Роман, 2026-12-28): кружок образца (щелчок — выбор цвета) и код
    /// `#RRGGBB` полем — вписать или вставить, Enter или щелчок мимо записывает. Код без
    /// прозрачности короче: `#B009DB`. `Some` — новый цвет.
    pub(super) fn color_field(ui: &mut Ui, now: Option<Color>) -> Option<String> {
        hex_field(ui, now.map(rgba_of))
    }

    /// Поле числа; `Some((число, записать сразу))` — поменяли.
    pub(super) fn number(
        ui: &mut Ui,
        now: f32,
        range: std::ops::RangeInclusive<f32>,
        suffix: &str,
    ) -> Option<(f32, bool)> {
        let mut v = now;
        let speed = if *range.end() <= 1.0 { 0.01 } else { 0.5 };
        let r = ui.add_sized(
            [FIELD_W, 22.0],
            egui::DragValue::new(&mut v)
                .range(range)
                .speed(speed)
                .suffix(suffix),
        );
        r.changed().then(|| (v, !r.dragged()))
    }

    /// Цвет одного модификатора `.name(#цвет)`.
    fn color_row(&mut self, ui: &mut Ui, label: &str, name: &'static str, now: Option<Color>) {
        ui.horizontal(|ui| {
            Self::label(ui, label);
            if let Some(hex) = Self::color_field(ui, now) {
                self.edits.push((Edit::Set(name, hex), false));
            }
            self.chip(ui, name);
        });
    }

    /// Число одного модификатора `.name(число)`.
    fn number_row(
        &mut self,
        ui: &mut Ui,
        label: &str,
        name: &'static str,
        now: f32,
        range: std::ops::RangeInclusive<f32>,
        suffix: &str,
    ) {
        ui.horizontal(|ui| {
            Self::label(ui, label);
            if let Some((v, done)) = Self::number(ui, now, range, suffix) {
                self.edits.push((Edit::Set(name, num(v)), done));
            }
            self.chip(ui, name);
        });
    }

    /// Раздел карточки (СП.1): черта, заголовок, поля. Щелчок по заголовку сворачивает
    /// раздел (раунд 10): свёрнутые разделы панель помнит по названию, для всех блоков.
    pub(super) fn section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
        let part = card_part(ui.ctx());
        if part.is_some_and(|motion| motion != (title == MOTION_SECTION)) {
            return;
        }
        ui.add_space(GAP_M);
        let w = ui.available_width();
        let (line, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
        ui.painter()
            .hline(line.x_range(), line.center().y, Stroke::new(1.0, BORDER));
        ui.add_space(GAP_S);
        let id = egui::Id::unique(("ui-card-section", title));
        // Раздел, которого ещё не открывали, свёрнут (Роман, 2026-12-13): в панели видны
        // только заголовки. Робот тестов открывает их сразу (`SECTIONS_OPEN`).
        let open_first = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(egui::Id::unique(SECTIONS_OPEN)))
            .unwrap_or(false);
        // В «Анимации» раздел один — он открыт сразу.
        let open_first = open_first || part == Some(true);
        let closed = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(id))
            .unwrap_or(!open_first);
        let (row, r) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
        let r = r.on_hover_text(if closed {
            "Развернуть раздел"
        } else {
            "Свернуть раздел"
        });
        if r.hovered() {
            ui.painter().rect_filled(row, RADIUS_S, HOVER);
        }
        crate::editor::icons::paint_sized(
            ui.painter(),
            egui::pos2(row.left() + 9.0, row.center().y),
            14.0,
            if closed {
                "chevron-right"
            } else {
                "chevron-down"
            },
            TEXT_DIM,
        );
        ui.painter().text(
            egui::pos2(row.left() + 20.0, row.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
        if r.clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(id, !closed));
        }
        if closed {
            return;
        }
        ui.add_space(GAP_S);
        ui.spacing_mut().item_spacing.y = 6.0;
        body(ui);
    }

    /// Кнопка выбора из нескольких (СП.2): выбранная — с оранжевой рамкой.
    pub(super) fn pick(ui: &mut Ui, on: bool, text: &str, hint: &str) -> bool {
        let r = ui
            .add(egui::Button::selectable(on, text).min_size(vec2(0.0, 22.0)))
            .on_hover_text(hint);
        r.clicked() && !on
    }

    /// Значок выбора из нескольких (СП.2): выбранный — с оранжевой рамкой.
    fn pick_icon(ui: &mut Ui, on: bool, icon: &str, label: &str) -> bool {
        let r = named_icon(ui, icon, 22.0, label, label, true);
        if on {
            ui.painter().rect_stroke(
                r.rect,
                RADIUS_S,
                Stroke::new(1.0, ACCENT),
                StrokeKind::Inside,
            );
        }
        r.on_hover_text(label).clicked() && !on
    }

    /// Ширина или высота с режимом (СП.2): «Своя» и «%» — с числом, «По содержимому»
    /// — сколько вышло сейчас.
    fn size_row(&mut self, ui: &mut Ui, label: &str, name: &'static str, len: Len, now: f32) {
        ui.horizontal(|ui| {
            Self::label(ui, label);
            let mode = SizeMode::of(len);
            crate::editor::widgets::combo(("ui-style-size", name))
                .selected_text(mode.label())
                .width(86.0)
                .show_ui(ui, |ui| {
                    for m in SizeMode::ALL {
                        if ui
                            .selectable_label(m == mode, m.label())
                            .on_hover_text(m.hint())
                            .clicked()
                            && m != mode
                        {
                            self.edits.push((
                                match m {
                                    SizeMode::Content => Edit::Remove(name),
                                    SizeMode::Fill => Edit::Set(name, "fill".into()),
                                    SizeMode::Own => Edit::Set(name, num(now.round())),
                                    SizeMode::Percent => Edit::Set(name, "50%".into()),
                                },
                                true,
                            ));
                        }
                    }
                });
            match (mode, len) {
                (SizeMode::Own, Len::Px(v)) => {
                    if let Some((v, done)) = Self::number(ui, v, 0.0..=4000.0, "") {
                        self.edits.push((Edit::Set(name, num(v)), done));
                    }
                }
                (SizeMode::Percent, Len::Percent(p)) => {
                    if let Some((v, done)) = Self::number(ui, p, 1.0..=100.0, "%") {
                        self.edits
                            .push((Edit::Set(name, format!("{}%", num(v))), done));
                    }
                }
                _ => {
                    ui.add_sized(
                        [FIELD_W, 22.0],
                        egui::Label::new(RichText::new(num(now.round())).color(MUTED)),
                    )
                    .on_hover_text("Сколько вышло сейчас");
                }
            }
            self.chip(ui, name);
        });
    }

    /// Место у родителя сеткой 3×3 и «Растянуть» (СП.2). Щелчок по выбранной клетке
    /// возвращает «как решит родитель».
    fn place_grid(&mut self, ui: &mut Ui, now: &str) {
        ui.horizontal(|ui| {
            Self::label(ui, "Место");
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
                for row in PLACE_GRID {
                    ui.horizontal(|ui| {
                        for (word, hint) in row {
                            let on = word == now;
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(20.0, 14.0), Sense::click());
                            r.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Button,
                                    true,
                                    format!("Место: {hint}"),
                                )
                            });
                            let fill = if on {
                                ACCENT
                            } else if r.hovered() {
                                Color32::WHITE
                            } else {
                                MUTED.gamma_multiply(0.5)
                            };
                            ui.painter().rect_filled(rect, RADIUS_S, RAISED);
                            ui.painter().circle_filled(rect.center(), 2.5, fill);
                            if r.on_hover_text(hint).clicked() {
                                self.edits.push((
                                    if on {
                                        Edit::Remove("align")
                                    } else {
                                        Edit::Set("align", word.to_owned())
                                    },
                                    true,
                                ));
                            }
                        }
                    });
                }
            });
            let stretch = now == "stretch";
            if ui
                .add(egui::Button::selectable(stretch, "Растянуть"))
                .on_hover_text("Во всю ширину и высоту родителя (.align(stretch))")
                .clicked()
            {
                self.edits.push((
                    if stretch {
                        Edit::Remove("align")
                    } else {
                        Edit::Set("align", "stretch".into())
                    },
                    true,
                ));
            }
            self.chip(ui, "align");
        });
    }
}

/// Строка в кавычках из файла — текст между кавычками, как в файле (вставки `\(…)`
/// остаются), только `\"` становится `"`.
fn text_body(first: &str) -> String {
    first
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(first)
        .replace("\\\"", "\"")
}

/// Обратно в файл: в кавычках, `"` внутри — `\"`, вставки `\(…)` как есть.
fn body_text(body: &str) -> String {
    format!("\"{}\"", body.replace('"', "\\\""))
}

impl UiScreens {
    /// Карточка «Своё у блока» разделами.
    pub(super) fn edit_card(&mut self, ui: &mut Ui) {
        let ui_dir = self.dir.clone();
        let scripts = self
            .project
            .as_deref()
            .map(super::script_help::project_scripts)
            .unwrap_or_default();
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.clone()) else {
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        let src = open.src.clone();
        let table = open.table;
        let motion_mode = self.mode == Mode::Motion;
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique(CARD_PART), motion_mode));
        let block = reyvec_ui::edit::block_at(&src, el.pos.line, el.pos.column);
        let own: HashSet<String> = if table {
            // Таблица темы (И.14д2): «своё» — что задано в базовом стиле вида блока.
            let theme_src = self.shelf.text(&Self::path_of(open)).unwrap_or_default();
            super::theme_table::base_own(&theme_src, screen.theme(), &el.type_name)
        } else {
            block
                .as_ref()
                .map(|b| {
                    b.mods
                        .iter()
                        .filter(|m| !m.inner)
                        .map(|m| m.name.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut card = Card {
            own: &own,
            edits: Vec::new(),
        };
        // Шрифт языка: файл языка, вместо какого шрифта и какой (`None` — убрать).
        let mut lang_font: Option<(std::path::PathBuf, String, Option<String>)> = None;
        // Новый слой (СЛ.3): где и каким текстом.
        let mut add_layer: Option<(Place, String)> = None;
        // «Создать» у скрипта экрана (витрина UI).
        let mut make_script = None;
        if table {
            heading(ui, &format!("БАЗОВЫЙ СТИЛЬ: {}", el.type_name));
            ui.label(
                RichText::new(format!(
                    "Как выглядит каждый {} на экранах с этой темой, если экран не задал своё.",
                    el.type_name
                ))
                .small()
                .color(MUTED),
            );
        }
        let look = el.look;

        let found = super::args_card::known(&src, &open.dir);
        let pictures = inline_pictures(&open.dir);
        let lang_keys = {
            let langs = self.shelf.langs(&open.dir);
            langs
                .first()
                .and_then(|(_, f)| self.shelf.text(f))
                .map(|t| super::langs::lang_keys(&t))
                .unwrap_or_default()
        };
        // Текст.
        Card::section(ui, "Текст", |ui| {
            // Тип текста (как H1, p в вебе): стиль `Text.h1` движка или темы.
            if !table && matches!(el.kind, Kind::Text(_)) {
                let now = block.as_ref().and_then(|b| {
                    let m = b.mods.iter().rev().find(|m| m.name == "look" && !m.inner)?;
                    Some(src[m.args.clone()?].trim().to_owned())
                });
                ui.horizontal(|ui| {
                    Card::label(ui, "Тип");
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for ((word, label), short) in reyvec_ui::TEXT_TYPES
                        .iter()
                        .zip(["H1", "H2", "H3", "P", "S", "C"])
                    {
                        let on = now.as_deref() == Some(*word);
                        let r = ui
                            .add(egui::Button::selectable(on, short).min_size(vec2(26.0, 20.0)))
                            .on_hover_text(format!("{label}: стиль Text.{word} темы (или движка)"));
                        r.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                true,
                                on,
                                format!("Тип текста: {label}"),
                            )
                        });
                        if r.clicked() {
                            card.edits.push((
                                if on {
                                    Edit::Remove("look")
                                } else {
                                    Edit::Set("look", (*word).to_owned())
                                },
                                true,
                            ));
                        }
                    }
                });
            }
            let literal = block
                .as_ref()
                .and_then(|b| b.args.clone())
                .is_some_and(|r| src[r].trim_start().starts_with('"'));
            if !table && (matches!(el.kind, Kind::Text(_)) || el.type_name == "Button") {
                let first = reyvec_ui::edit::block_args(&src, el.pos.line, el.pos.column)
                    .into_iter()
                    .next()
                    .filter(|(k, _)| k.is_none())
                    .map(|(_, v)| v)
                    .unwrap_or_default();
                let inserts = first.starts_with('"') && first.contains("\\(");
                ui.horizontal(|ui| {
                    Card::label(ui, "Текст");
                    if inserts {
                        // Строка со вставками данных (СВ.3): правится как есть.
                        let body = text_body(&first);
                        if let Some(t) = super::args_card::typed(
                            ui,
                            &mut open.typing_arg,
                            &path,
                            "text_raw",
                            &body,
                            "Монет: \\(game.hero.coins)",
                            "Текст со вставками",
                            f32::INFINITY,
                        ) {
                            card.edits.push((Edit::First(body_text(&t)), true));
                        }
                    } else if literal {
                        let now = screen.text_inside(&path).unwrap_or_default();
                        // Набранное для другого блока не переносится на этот.
                        if open.typing.as_ref().is_some_and(|(p, _)| *p != path) {
                            open.typing = None;
                        }
                        let (_, text) = open
                            .typing
                            .get_or_insert_with(|| (path.clone(), now.clone()));
                        let shown = crate::editor::widgets::line(text)
                            .desired_width(f32::INFINITY)
                            .show(ui);
                        let r = shown.response.response;
                        // Выделенное запоминается для кнопок разметки ниже (ТК.3).
                        if r.has_focus()
                            && let Some(c) = shown.cursor_range
                        {
                            let sel = c.as_sorted_char_range();
                            open.text_pick = Some((path.clone(), sel.start.0..sel.end.0));
                        }
                        if r.lost_focus() {
                            let (_, t) = open.typing.take().unwrap_or_default();
                            if t != now {
                                // Набранная руками вставка `\(путь)` (проверка Б.3) —
                                // вставка данных, а не буквы: в файл как есть.
                                let edit = if t.contains("\\(") {
                                    Edit::First(body_text(&t))
                                } else {
                                    Edit::Text(t)
                                };
                                card.edits.push((edit, true));
                            }
                        } else if !r.has_focus() {
                            open.typing = None;
                        }
                    } else if el.type_name == "Button" && button_icon(el).is_some() && !has_text(el)
                    {
                        ui.label(RichText::new("только значок").small().color(MUTED));
                    } else if let Some(key) = super::langs::tr_key(&first) {
                        // Ключ языка (СВ.3): другой ключ из списка или обратно строкой.
                        let word = lang_keys
                            .iter()
                            .find(|(k, _)| *k == key)
                            .map(|(_, w)| w.clone());
                        ui.menu_button(
                            crate::editor::widgets::with_arrow(ui, key.to_string()),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(300.0)
                                    .show(ui, |ui| {
                                        for (k, w) in lang_keys.iter() {
                                            if ui
                                                .selectable_label(*k == key, k)
                                                .on_hover_text(w)
                                                .clicked()
                                            {
                                                card.edits.push((
                                                    Edit::First(format!(
                                                        "tr({})",
                                                        reyvec_ui::edit::quote(k)
                                                    )),
                                                    true,
                                                ));
                                                ui.close();
                                            }
                                        }
                                    });
                            },
                        )
                        .response
                        .on_hover_text("Ключ слова в файлах языков: выбрать другой");
                        if let Some(w) = word
                            && ui
                                .add(crate::editor::widgets::mini("Строкой"))
                                .on_hover_text(format!(
                                    "Вместо ключа — строка «{w}» прямо в экране (без перевода)"
                                ))
                                .clicked()
                        {
                            card.edits
                                .push((Edit::First(reyvec_ui::edit::quote(&w)), true));
                        }
                    } else {
                        ui.label(
                            RichText::new("значение из данных — правится в файле")
                                .small()
                                .color(MUTED),
                        );
                    }
                });
                // Разметка (ТК.3): выделенное в поле (или весь текст) — в тег.
                if literal {
                    let now = screen.text_inside(&path).unwrap_or_default();
                    ui.horizontal(|ui| {
                        // Вся справка по тегам — подсказкой у слова (ошибка тега теперь
                        // короткая, А.4).
                        Card::label_tip(ui, "Разметка", reyvec_text::markup::HELP);
                        let pick = open
                            .text_pick
                            .as_ref()
                            .filter(|(p, _)| *p == path)
                            .map(|(_, r)| r.clone());
                        let mut wrap = |open_tag: String, close: &str| {
                            card.edits.push((
                                Edit::Text(wrap_in_tag(&now, pick.clone(), &open_tag, close)),
                                true,
                            ));
                        };
                        for (look, tag, hint) in [
                            (RichText::new("Ж").strong(), "b", "Жирный: {b}…{/b}"),
                            (RichText::new("К").italics(), "i", "Наклонный: {i}…{/i}"),
                            (RichText::new("Ч").underline(), "u", "Подчёркнутый: {u}…{/u}"),
                            (
                                RichText::new("З").strikethrough(),
                                "s",
                                "Зачёркнутый: {s}…{/s}",
                            ),
                        ] {
                            if ui
                                .add(egui::Button::new(look).min_size(vec2(24.0, 22.0)))
                                .on_hover_text(format!(
                                    "{hint}. Выделите часть текста в поле выше — тег встанет вокруг неё, иначе вокруг всего текста"
                                ))
                                .clicked()
                            {
                                wrap(format!("{{{tag}}}"), &format!("{{/{tag}}}"));
                            }
                        }
                        if let Some(hex) = markup_color(ui) {
                            wrap(format!("{{color={hex}}}"), "{/color}");
                        }
                    });
                    // Вставки в строку (ТК.5): значок, картинка, клавиша действия — туда,
                    // где кончается выделение в поле (иначе в конец).
                    ui.horizontal(|ui| {
                        Card::label(ui, "");
                        let at = open
                            .text_pick
                            .as_ref()
                            .filter(|(p, _)| *p == path)
                            .map(|(_, r)| r.end);
                        let mut put = |tag: String| {
                            card.edits.push((Edit::Text(insert_at(&now, at, &tag)), true));
                        };
                        ui.menu_button(crate::editor::widgets::with_arrow(ui, "+ Вставить"), |ui| {
                            ui.menu_button("Значок", |ui| {
                                for name in INLINE_ICONS {
                                    if ui.button(*name).clicked() {
                                        put(format!("{{icon={name}}}"));
                                        ui.close();
                                    }
                                }
                            });
                            ui.menu_button("Клавиша действия", |ui| {
                                for (name, label) in INLINE_KEYS {
                                    if ui.button(*label).clicked() {
                                        put(format!("{{key={name}}}"));
                                        ui.close();
                                    }
                                }
                            });
                            ui.menu_button("Картинка", |ui| {
                                if pictures.is_empty() {
                                    ui.label(
                                        RichText::new("в папке images рядом с экраном пусто")
                                            .small()
                                            .color(MUTED),
                                    );
                                }
                                for p in &pictures {
                                    if ui.button(p).clicked() {
                                        put(format!("{{image={p}}}"));
                                        ui.close();
                                    }
                                }
                            });
                        })
                        .response
                        .on_hover_text(
                            "Значок, картинка или клавиша действия прямо в строке: {icon=…}, {image=…}, {key=…}. Клавишу игра показывает ту, что назначена сейчас",
                        );
                        // Эффекты по буквам (ТК.7): холст сразу их показывает.
                        ui.menu_button(crate::editor::widgets::with_arrow(ui, "Эффект"), |ui| {
                            for (tag, label) in LETTER_FX {
                                if ui.button(*label).clicked() {
                                    let pick = open
                                        .text_pick
                                        .as_ref()
                                        .filter(|(p, _)| *p == path)
                                        .map(|(_, r)| r.clone());
                                    card.edits.push((
                                        Edit::Text(wrap_in_tag(
                                            &now,
                                            pick,
                                            &format!("{{{tag}}}"),
                                            &format!("{{/{tag}}}"),
                                        )),
                                        true,
                                    ));
                                    ui.close();
                                }
                            }
                            // Свои эффекты букв шейдером (ТК.7б): файлы `fx/*.slang` с
                            // функцией `letter`. Читаются, только пока меню открыто.
                            let own = letter_shaders(&open.dir);
                            ui.separator();
                            if own.is_empty() {
                                ui.label(
                                    RichText::new("свои: файл fx/имя.slang с функцией letter")
                                        .small()
                                        .color(MUTED),
                                );
                            }
                            for name in own {
                                if ui.button(format!("Свой: {name}")).clicked() {
                                    let pick = open
                                        .text_pick
                                        .as_ref()
                                        .filter(|(p, _)| *p == path)
                                        .map(|(_, r)| r.clone());
                                    card.edits.push((
                                        Edit::Text(wrap_in_tag(
                                            &now,
                                            pick,
                                            &format!("{{fx={name}}}"),
                                            "{/fx}",
                                        )),
                                        true,
                                    ));
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Буквы двигаются или переливаются: {wave}…{/wave} и др. Сила — числом: {wave=2}. Свой эффект — шейдер fx/имя.slang с функцией letter: {fx=имя}. Выделите часть текста — эффект встанет вокруг неё",
                        );
                    });
                    ui.horizontal(|ui| {
                        Card::label(ui, "");
                        // Ссылки (ТК.8): выделенное становится ссылкой, как кнопка.
                        let screens: Vec<String> = screen.names().map(str::to_owned).collect();
                        ui.menu_button(crate::editor::widgets::with_arrow(ui, "Ссылка"), |ui| {
                            let mut targets: Vec<(String, String)> = screens
                                .iter()
                                .map(|n| (format!("На экран {n}"), format!("open({n})")))
                                .collect();
                            targets.push(("Назад".to_owned(), "back()".to_owned()));
                            targets.push(("На сайт".to_owned(), "https://".to_owned()));
                            for (label, target) in targets {
                                if ui.button(label).clicked() {
                                    let pick = open
                                        .text_pick
                                        .as_ref()
                                        .filter(|(p, _)| *p == path)
                                        .map(|(_, r)| r.clone());
                                    card.edits.push((
                                        Edit::Text(wrap_in_tag(
                                            &now,
                                            pick,
                                            &format!("{{a={target}}}"),
                                            "{/a}",
                                        )),
                                        true,
                                    ));
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Слова-ссылка: нажатие делает действие, как кнопка. {a=open(Settings)}…{/a} — экран, {a=back()} — назад, {a=https://…} — сайт в браузере, {a=имя} — скрипт экрана слышит ui.on_click(\"имя\", …). Выделите часть текста — ссылка встанет вокруг неё",
                        );
                        // Фуригана (ТК.9): мелкие буквы над выделенным словом.
                        if ui
                            .button("Фуригана")
                            .on_hover_text(
                                "Мелкие буквы над словом, как чтение над иероглифами: {rb}漢字{/rb}{rt}かんじ{/rt}. Выделите слово — после него встанет {rt}чтение{/rt}, впишите своё",
                            )
                            .clicked()
                        {
                            let pick = open
                                .text_pick
                                .as_ref()
                                .filter(|(p, _)| *p == path)
                                .map(|(_, r)| r.clone());
                            card.edits.push((
                                Edit::Text(wrap_in_tag(
                                    &now,
                                    pick,
                                    "{rb}",
                                    "{/rb}{rt}чтение{/rt}",
                                )),
                                true,
                            ));
                        }
                    });
                }
                // Вставить данные игры в строку (СВ.3): `\(путь)` в конец.
                if (literal || inserts) && !found.values.is_empty() {
                    ui.horizontal(|ui| {
                        Card::label(ui, "");
                        ui.menu_button(
                            crate::editor::widgets::with_arrow(ui, "+ Данные игры"),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(300.0)
                                    .show(ui, |ui| {
                                        for (p, _) in &found.values {
                                            if ui.button(p).clicked() {
                                                let body = text_body(&first);
                                                // «Монеты» + число без пробела слипаются: «Монеты12».
                                                let gap = match body.chars().last() {
                                                    Some(c)
                                                        if c.is_alphanumeric()
                                                            || ":,;.!?".contains(c) =>
                                                    {
                                                        " "
                                                    }
                                                    _ => "",
                                                };
                                                card.edits.push((
                                                    Edit::First(body_text(&format!(
                                                        "{body}{gap}\\({p})"
                                                    ))),
                                                    true,
                                                ));
                                                ui.close();
                                            }
                                        }
                                    });
                            },
                        )
                        .response
                        .on_hover_text("Вставить в конец строки значение из игры: \\(путь)");
                    });
                }
            }
            // Значок кнопки (раунд 9): `Button("Играть", icon: "play")`, без надписи —
            // `Button(icon: "settings")`. У кнопки со своими блоками в { } значок — блоком.
            let short = block.as_ref().is_some_and(|b| b.args.is_some()) || el.children.is_empty();
            if !table && el.type_name == "Button" && short {
                let now = button_icon(el).unwrap_or_default();
                ui.horizontal(|ui| {
                    Card::label(ui, "Значок");
                    if open.typing_icon.as_ref().is_some_and(|(p, _)| *p != path) {
                        open.typing_icon = None;
                    }
                    let (_, name) = open
                        .typing_icon
                        .get_or_insert_with(|| (path.clone(), now.clone()));
                    let r = ui.add(
                        crate::editor::widgets::line(name)
                            .hint_text("play, ph:gear…")
                            .desired_width(120.0),
                    );
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Значок кнопки")
                    });
                    if r.lost_focus() {
                        let (_, t) = open.typing_icon.take().unwrap_or_default();
                        let t = t.trim().to_owned();
                        if t != now && !t.is_empty() {
                            card.edits
                                .push((Edit::Arg("icon", Some(format!("\"{t}\""))), true));
                        }
                    } else if !r.has_focus() {
                        open.typing_icon = None;
                    }
                    // Выбор из списка (раунд 10): поиск и сетка, как в быстрой панели.
                    if open.icon_pick.as_ref().is_some_and(|(p, _)| *p != path) {
                        open.icon_pick = None;
                    }
                    let ui_dir = open.dir.clone();
                    let arrow = ui
                        .button(crate::editor::widgets::arrow(ui, "Выбрать значок"))
                        .on_hover_text("Выбрать значок из списка: свои из ui/icons и Lucide");
                    let mut chosen = false;
                    egui::Popup::from_toggle_button_response(&arrow)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .width(crate::editor::icon_pick::PICK_WIDTH)
                        .show(|ui| {
                            let (_, pick) = open.icon_pick.get_or_insert_with(|| {
                                (path.clone(), quick::IconPick::new(&now, Some(ui_dir)))
                            });
                            crate::editor::icon_pick::search_field(ui, pick, arrow.clicked());
                            if crate::editor::icon_pick::icon_grid(ui, pick) {
                                let t = pick.name().to_owned();
                                card.edits
                                    .push((Edit::Arg("icon", Some(format!("\"{t}\""))), true));
                                chosen = true;
                            }
                        });
                    if chosen {
                        open.icon_pick = None;
                        egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&arrow));
                    }
                    if !now.is_empty()
                        && has_text(el)
                        && crate::editor::widgets::cross(
                            ui,
                            true,
                            "Убрать значок, оставить надпись",
                        )
                        .clicked()
                    {
                        card.edits.push((Edit::Arg("icon", None), true));
                    }
                });
            }
            card.color_row(ui, "Цвет", "color", Some(el.color));
            // Размер букв — `.text_size(…)`, шрифт — `.font("…")` (Ст.6): два слова,
            // правка одного не трогает другое.
            ui.horizontal(|ui| {
                Card::label(ui, "Размер");
                if let Some((v, done)) = Card::number(ui, el.font, 4.0..=200.0, "") {
                    card.edits.push((Edit::Set("text_size", num(v)), done));
                }
                card.chip(ui, "text_size");
            });
            let fonts = ui_dir
                .as_deref()
                .map(reyvec_ui::fonts::read_dir)
                .unwrap_or_default();
            let now = el.family.map_or_else(
                || reyvec_text::DEFAULT_FAMILY.to_owned(),
                reyvec_ui::fonts::name,
            );
            // Список: сначала шрифты темы, потом файлы ui/fonts, где есть все буквы
            // языка просмотра; нынешний — всегда.
            let letters = screen.lang_letters();
            let (names, unfit) = font_choices(&screen.theme_fonts(), &fonts, &letters, &now);
            ui.horizontal(|ui| {
                Card::label(ui, "Шрифт");
                crate::editor::widgets::combo("ui-style-family")
                    .selected_text(now.as_str())
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        if !unfit.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "Без букв языка «{}»: {}",
                                    screen.lang(),
                                    unfit.join(", ")
                                ))
                                .small()
                                .color(MUTED),
                            );
                        }
                        for n in &names {
                            if ui
                                .selectable_label(n.eq_ignore_ascii_case(&now), n.as_str())
                                .clicked()
                                && !n.eq_ignore_ascii_case(&now)
                            {
                                card.edits.push((
                                    Edit::Set("font", reyvec_ui::edit::quote(n)),
                                    true,
                                ));
                            }
                        }
                        ui.separator();
                        if ui
                            .button("Найти в Google Fonts…")
                            .on_hover_text("Открытые шрифты: образец на своём тексте, добавить в проект")
                            .clicked()
                        {
                            crate::editor::font_library::ask_open(ui.ctx());
                        }
                    })
                    .response
                    .on_hover_text(
                        "Сначала шрифты темы, потом файлы .ttf и .otf из ui/fonts, где есть все буквы языка просмотра",
                    );
            });
            // Шрифт языка (файл языка, `fonts: { "Inter": "…" }`): при этом языке вместо
            // нынешнего шрифта берётся другой — у японского свои буквы.
            let langs = self.shelf.langs(&open.dir);
            let lang = screen.lang().to_owned();
            if langs.len() > 1
                && let Some((_, lang_file)) = langs.iter().find(|(c, _)| *c == lang)
            {
                let swap = screen.lang_fonts();
                let mine = swap
                    .iter()
                    .find(|(from, _)| from.eq_ignore_ascii_case(&now))
                    .map(|(_, to)| to.clone());
                ui.horizontal(|ui| {
                    Card::label(ui, &format!("Для «{lang}»"));
                    crate::editor::widgets::combo("ui-style-lang-family")
                        .selected_text(mine.clone().unwrap_or_else(|| "как у всех".into()))
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(mine.is_none(), "как у всех").clicked()
                                && mine.is_some()
                            {
                                lang_font = Some((lang_file.clone(), now.clone(), None));
                            }
                            for n in names.iter().filter(|n| !n.eq_ignore_ascii_case(&now)) {
                                if ui
                                    .selectable_label(mine.as_deref() == Some(n), n.as_str())
                                    .clicked()
                                {
                                    lang_font =
                                        Some((lang_file.clone(), now.clone(), Some(n.clone())));
                                }
                            }
                        })
                        .response
                        .on_hover_text(format!(
                            "Шрифт вместо «{now}», когда в игре язык «{lang}»: пишется в файл языка"
                        ));
                });
            }
            // Толщина и выравнивание букв (СП.2): у текста и для текстов внутри
            // контейнера. У значка `.weight` — толщина линий, она в файле.
            if !matches!(el.kind, Kind::Icon(_)) {
                ui.horizontal(|ui| {
                    Card::label(ui, "Толщина");
                    let bold = el.weight >= 550;
                    if Card::pick(ui, !bold, "Обычный", "Обычные буквы") {
                        card.edits.push((
                            if own.contains("weight") {
                                Edit::Remove("weight")
                            } else {
                                Edit::Set("weight", "regular".into())
                            },
                            true,
                        ));
                    }
                    if Card::pick(ui, bold, "Жирный", "Жирные буквы (.weight(bold))")
                    {
                        card.edits.push((Edit::Set("weight", "bold".into()), true));
                    }
                    card.chip(ui, "weight");
                });
                ui.horizontal(|ui| {
                    Card::label(ui, "Строки");
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (icon, word, align, label) in TEXT_ALIGNS {
                        if Card::pick_icon(ui, el.text_align == align, icon, label) {
                            card.edits.push((
                                if align == TextAlign::Left && own.contains("text_align") {
                                    Edit::Remove("text_align")
                                } else {
                                    Edit::Set("text_align", word.to_owned())
                                },
                                true,
                            ));
                        }
                    }
                    ui.add_space(GAP_S);
                    card.chip(ui, "text_align");
                });
                text_fx_rows(ui, &el.text_fx, &mut card);
                if matches!(el.kind, Kind::Text(_)) || !el.children.is_empty() {
                    text_lines_rows(ui, &el.text_lines, &mut card);
                }
            }
        });

        // Свои модификаторы блока (без состояний) и текст в их скобках.
        let own_mods: Vec<(String, String)> = block
            .as_ref()
            .map(|b| {
                b.mods
                    .iter()
                    .filter(|m| !m.inner)
                    .map(|m| {
                        let a = m.args.clone().map(|r| src[r].to_owned());
                        (m.name.clone(), a.unwrap_or_default())
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Значения в скобках (СВ.1): связь, пределы, столбцы, значок, полоска.
        if !table && let Some(b) = block.as_ref() {
            let args = reyvec_ui::edit::block_args(&src, el.pos.line, el.pos.column);
            card.values_section(ui, &mut open.typing_arg, &path, &b.kind, &args, &found);
            // Поведение (СВ.2) — во вкладке «Поведение» (И1).
            // Цвета темы (СВ.5): свой тон и свои переменные.
            card.theme_section(ui, &mut open.typing_arg, &path, &own_mods);
            // Показ и повтор (СВ.6): if и for вокруг блока.
            if !path.is_empty() && el.pos.file == 0 {
                let wraps = reyvec_ui::edit::wraps(&src, el.pos.line, el.pos.column);
                card.wraps_section(ui, &mut open.typing_arg, &path, &wraps);
            }
        }

        // Слой (СЛ.3): имя и «Мышь насквозь».
        if !table && let Some(name) = &el.layer_name {
            card.layer_section(
                ui,
                &mut open.typing_arg,
                &path,
                name,
                el.passthrough,
                el.modal,
            );
        }

        // Раскладка.
        // Холст (корень экрана): размер — всё окно игры, своё — только отступ внутри.
        let canvas = path.is_empty() && !table;
        if canvas {
            Card::section(ui, "Холст", |ui| {
                ui.label(
                    RichText::new(
                        "Холст занимает всё окно игры: размера и места у него нет. \
                         Блоки внутри раскладываются от его краёв.",
                    )
                    .small()
                    .color(MUTED),
                );
                card.number_row(
                    ui,
                    "Отступ",
                    "padding",
                    el.placement.padding[0],
                    0.0..=400.0,
                    "",
                );
                // Экран (СВ.5): роль, слой, скрипт.
                make_script = card.screen_rows(
                    ui,
                    &mut open.typing_arg,
                    &path,
                    &own_mods,
                    screen.script(),
                    &scripts,
                );
                // Слои (СЛ.3): новый — в конец экрана, поверх прежних.
                if el.pos.file == 0
                    && ui
                        .button("+ Слой")
                        .on_hover_text("Новый слой поверх прежних: холст на всё окно")
                        .clicked()
                {
                    add_layer = Some((
                        Place::Inside(el.pos.line, el.pos.column),
                        super::layers_card::new_layer(screen),
                    ));
                }
            });
        } else {
            Card::section(ui, "Раскладка", |ui| {
                let px = |l: Len| match l {
                    Len::Px(v) => Some(v),
                    _ => None,
                };
                let size = screen.block_rect(&path).map(|r| {
                    let scale = points_per_px(screen);
                    [(r[2] - r[0]) * scale, (r[3] - r[1]) * scale]
                });
                for (label, name, len, i) in [
                    ("Ширина", "width", el.placement.width, 0),
                    ("Высота", "height", el.placement.height, 1),
                ] {
                    let now = px(len).or(size.map(|s| s[i])).unwrap_or(0.0);
                    card.size_row(ui, label, name, len, now);
                }
                card.number_row(
                    ui,
                    "Отступ",
                    "padding",
                    el.placement.padding[0],
                    0.0..=400.0,
                    "",
                );
                card.number_row(
                    ui,
                    "Снаружи",
                    "margin",
                    el.placement.margin[0],
                    0.0..=400.0,
                    "",
                );
                if matches!(
                    el.kind,
                    Kind::Column | Kind::Row | Kind::Grid { .. } | Kind::Scroll
                ) {
                    card.number_row(
                        ui,
                        "Промежуток",
                        "spacing",
                        el.placement.spacing,
                        0.0..=400.0,
                        "",
                    );
                }
                card.place_grid(ui, align_word(el.placement.align));
                // Положение (круг 6): по раскладке, свободно (`.free` — x, y от угла
                // родителя) или сдвиг от места в раскладке (`.offset`).
                if !path.is_empty() && !table {
                    let k = points_per_px(screen);
                    let free = el.placement.free;
                    let shifted = free.is_none() && own.contains("offset");
                    let mode = if free.is_some() {
                        1
                    } else if shifted {
                        2
                    } else {
                        0
                    };
                    const MODES: [(&str, &str); 3] = [
                        (
                            "По раскладке",
                            "Место даёт родитель: столбец, строка, сетка",
                        ),
                        ("Свободно", "x, y от левого верхнего угла родителя (.free)"),
                        ("Сдвиг", "Место в раскладке, сдвинутое на x, y (.offset)"),
                    ];
                    ui.horizontal(|ui| {
                        Card::label(ui, "Положение");
                        crate::editor::widgets::combo("ui-style-position")
                            .selected_text(MODES[mode].0)
                            .width(150.0)
                            .show_ui(ui, |ui| {
                                for (i, (label, hint)) in MODES.iter().enumerate() {
                                    if !ui
                                        .selectable_label(i == mode, *label)
                                        .on_hover_text(*hint)
                                        .clicked()
                                        || i == mode
                                    {
                                        continue;
                                    }
                                    if mode == 1 {
                                        card.edits.push((Edit::Remove("free"), true));
                                    }
                                    if mode == 2 {
                                        card.edits.push((Edit::Remove("offset"), true));
                                    }
                                    match i {
                                        // Свободный блок остаётся, где стоял.
                                        1 => {
                                            let parent = &path[..path.len() - 1];
                                            let at = screen
                                                .block_rect(&path)
                                                .zip(screen.block_rect(parent))
                                                .map_or([0.0, 0.0], |(b, p)| {
                                                    [(b[0] - p[0]) * k, (b[1] - p[1]) * k]
                                                });
                                            card.edits.push((
                                                Edit::Set("free", free_args(at[0], at[1])),
                                                true,
                                            ));
                                        }
                                        2 => card
                                            .edits
                                            .push((Edit::Set("offset", "0, 0".into()), true)),
                                        _ => {}
                                    }
                                }
                            })
                            .response
                            .on_hover_text(
                                "Свободный блок тащится мышью куда угодно; с Ctrl — ложится в \
                             контейнер под мышью",
                            );
                    });
                    let xy = match mode {
                        1 => free.map(|f| ("free", f)),
                        2 => Some(("offset", el.look.offset)),
                        _ => None,
                    };
                    if let Some((name, [x, y])) = xy {
                        ui.horizontal(|ui| {
                            Card::label(ui, "x, y");
                            let a = Card::number(ui, x, -4000.0..=4000.0, "");
                            let b = Card::number(ui, y, -4000.0..=4000.0, "");
                            if let Some((nx, ny, done)) = match (a, b) {
                                (Some((v, d)), _) => Some((v, y, d)),
                                (_, Some((v, d))) => Some((x, v, d)),
                                _ => None,
                            } {
                                card.edits.push((Edit::Set(name, free_args(nx, ny)), done));
                            }
                            card.chip(ui, name);
                        });
                    }
                }
                // За точкой мира (И.9; из «Поведения» сюда — И1).
                if !path.is_empty() && !table {
                    card.follow_rows(ui, &mut open.typing_arg, &path, &own_mods);
                }
                card.number_row(ui, "Доля", "grow", el.placement.grow, 0.0..=20.0, "");
                // Виден ли в игре (СП.2): `.visible(false)`; по данным — правится в файле.
                let by_data = block.as_ref().and_then(|b| {
                    let m = b
                        .mods
                        .iter()
                        .rev()
                        .find(|m| m.name == "visible" && !m.inner)?;
                    let t = src[m.args.clone()?].trim().to_owned();
                    (t != "true" && t != "false").then_some(t)
                });
                ui.horizontal(|ui| {
                    Card::label(ui, "В игре");
                    if let Some(t) = &by_data {
                        // Видимость по данным (СВ.3): условие правится полем.
                        ui.label(RichText::new("когда").color(MUTED));
                        if let Some(n) = super::args_card::typed(
                            ui,
                            &mut open.typing_arg,
                            &path,
                            "visible",
                            t,
                            "game.hero.hp > 0",
                            "Условие видимости",
                            150.0,
                        ) {
                            card.edits.push((
                                if n.is_empty() {
                                    Edit::Remove("visible")
                                } else {
                                    Edit::Set("visible", n)
                                },
                                true,
                            ));
                        }
                    } else {
                        let mut shown = el.placement.visible;
                        if ui
                            .checkbox(&mut shown, "виден")
                            .on_hover_text(
                                "Снять — блока нет в игре и места он не занимает (.visible(false)). \
                                 Глаз в дереве прячет только в редакторе",
                            )
                            .changed()
                        {
                            card.edits.push((
                                if shown && own.contains("visible") {
                                    Edit::Remove("visible")
                                } else {
                                    Edit::Set("visible", shown.to_string())
                                },
                                true,
                            ));
                        }
                    }
                    card.chip(ui, "visible");
                });
                // Условие по данным игры: выбрать путь — блок виден, пока там «да» или
                // не ноль; дальше условие правится полем («> 0», «== \"easy\"», «!»).
                if !found.values.is_empty() {
                    ui.horizontal(|ui| {
                        Card::label(ui, "");
                        ui.menu_button(
                            crate::editor::widgets::with_arrow(ui, "Виден по данным"),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .max_height(300.0)
                                    .show(ui, |ui| {
                                        for (p, _) in &found.values {
                                            if ui.button(p).clicked() {
                                                card.edits
                                                    .push((Edit::Set("visible", p.clone()), true));
                                                ui.close();
                                            }
                                        }
                                    });
                            },
                        )
                        .response
                        .on_hover_text("Блок виден, только когда в данных игры это «да»");
                    });
                }
            });
        }

        // Полоска и ползунок (СП.2): значение и цвет заполнения, ручка.
        let bar = matches!(el.kind, Kind::Bar);
        let knob = el.bind.is_some() && matches!(el.type_name.as_str(), "Slider" | "Toggle");
        if bar || knob {
            Card::section(
                ui,
                if bar {
                    "Полоска"
                } else {
                    "Ползунок"
                },
                |ui| {
                    if bar {
                        card.number_row(ui, "Значение", "value", look.value, 0.0..=1.0, "");
                        card.color_row(ui, "Заполнение", "fill", look.fill);
                    }
                    if knob {
                        card.color_row(ui, "Ручка", "knob", look.knob);
                    }
                },
            );
        }

        // Заливка.
        // Текст своего модификатора блока в скобках (последнего), если он есть.
        let own_args = |name: &str| {
            let b = block.as_ref()?;
            let m = b.mods.iter().rev().find(|m| m.name == name && !m.inner)?;
            Some(src[m.args.clone()?].trim().to_owned())
        };
        let look_now = own_args("look").unwrap_or_default();
        let layer_off = own_args("state_layer").as_deref() == Some("off");
        Card::section(ui, "Заливка", |ui| {
            // Вид кнопки из темы (СП.5): `.look(outlined)`.
            if el.type_name == "Button" && !table {
                ui.horizontal(|ui| {
                    Card::label(ui, "Вид кнопки");
                    let shown = BUTTON_LOOKS
                        .iter()
                        .find(|l| l.0 == look_now)
                        .map_or(look_now.as_str(), |l| l.1);
                    crate::editor::widgets::combo("ui-style-look")
                        .selected_text(shown)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for (word, label) in BUTTON_LOOKS {
                                if ui.selectable_label(word == look_now, label).clicked()
                                    && word != look_now
                                {
                                    card.edits.push((
                                        if word.is_empty() {
                                            Edit::Remove("look")
                                        } else {
                                            Edit::Set("look", word.to_owned())
                                        },
                                        true,
                                    ));
                                }
                            }
                        })
                        .response
                        .on_hover_text(
                            "Готовый вид кнопки из темы (.look): стиль Button.outlined и т.п.",
                        );
                    card.chip(ui, "look");
                });
            }
            let fill = match (look.image, look.effect, look.gradient, look.background) {
                (Some(i), ..) if i.vector => Fill::Vector,
                (Some(i), ..) if i.slice > 0.0 => Fill::Frame,
                (Some(_), ..) => Fill::Image,
                (None, Some(_), ..) => Fill::Shader,
                (None, None, Some(_), _) => Fill::Gradient,
                (None, None, None, Some(_)) => Fill::Color,
                _ => Fill::None,
            };
            let base = look.background.map_or("#3A3F4AFF".to_owned(), hex_of);
            let pngs = images(ui_dir.as_deref(), "png");
            let svgs = images(ui_dir.as_deref(), "svg");
            let fxs = files_in(ui_dir.as_deref(), "fx", "slang");
            // Пд.4: эффекты игры и полки движка («Огонь», «Портал»…) с подписями.
            let fx_all = super::fx_card::choices(ui_dir.as_deref(), &fxs);
            let fx_raw = block
                .as_ref()
                .and_then(|b| {
                    b.mods
                        .iter()
                        .rev()
                        .find(|m| m.name == "background" && !m.inner)
                })
                .and_then(|m| m.args.clone())
                .and_then(|r| src.get(r))
                .and_then(super::fx_card::ShaderCall::parse);
            ui.horizontal(|ui| {
                Card::label(ui, "Вид");
                let mut to = fill;
                crate::editor::widgets::combo("ui-style-fill")
                    .selected_text(fill.label())
                    .width(150.0)
                    .height(320.0)
                    .show_ui(ui, |ui| {
                        for f in [
                            Fill::None,
                            Fill::Color,
                            Fill::Gradient,
                            Fill::Image,
                            Fill::Frame,
                            Fill::Vector,
                            Fill::Shader,
                        ] {
                            let can = match f {
                                Fill::Image | Fill::Frame => !pngs.is_empty(),
                                Fill::Vector => !svgs.is_empty(),
                                Fill::Shader => !fx_all.is_empty(),
                                _ => true,
                            };
                            let r =
                                ui.add_enabled(can, egui::Button::selectable(f == fill, f.label()));
                            let r = if can {
                                r
                            } else if f == Fill::Shader {
                                r.on_disabled_hover_text(
                                    "Нет эффектов: ни в папке ui/fx, ни на полке движка",
                                )
                            } else {
                                r.on_disabled_hover_text("В папке ui/images нет подходящих файлов")
                            };
                            if r.clicked() {
                                to = f;
                            }
                        }
                    });
                if to != fill {
                    let set = |v: String| Edit::Set("background", v);
                    card.edits.push((
                        match to {
                            Fill::None => Edit::Remove("background"),
                            Fill::Color => set(base.clone()),
                            Fill::Gradient => set(format!("gradient({base}, #15181EFF, 0)")),
                            Fill::Image => set(format!("image(\"{}\")", pngs[0])),
                            Fill::Frame => set(format!("frame(\"{}\", slice: 16)", pngs[0])),
                            Fill::Vector => set(format!("shape(\"{}\")", svgs[0])),
                            Fill::Shader => set(format!("shader(\"{}\")", fx_all[0].path)),
                        },
                        true,
                    ));
                }
                card.chip(ui, "background");
            });
            match fill {
                Fill::Color => {
                    ui.horizontal(|ui| {
                        Card::label(ui, "Цвет");
                        if let Some(hex) = Card::color_field(ui, look.background) {
                            card.edits.push((Edit::Set("background", hex), false));
                        }
                    });
                    // Фон под мышью (Роман, 2026-12-28: «Hover bg»): `.hover { .background }`.
                    if el.interactive && !table {
                        let now = hover_background(&src, el);
                        ui.horizontal(|ui| {
                            Card::label_tip(
                                ui,
                                "Под мышью",
                                "Фон, когда мышь над блоком (.hover { .background(…) })",
                            );
                            if let Some(hex) = hex_field(ui, now) {
                                card.edits.push((
                                    Edit::StateSet("hover".into(), "background", hex),
                                    false,
                                ));
                            }
                            if now.is_some()
                                && crate::editor::widgets::cross(
                                    ui,
                                    true,
                                    "Убрать свой фон под мышью: будет как в теме",
                                )
                                .clicked()
                            {
                                card.edits
                                    .push((Edit::StateRemove("hover".into(), "background"), true));
                            }
                        });
                    }
                }
                Fill::Gradient => {
                    let (to_color, angle) = look
                        .gradient
                        .unwrap_or((Color::linear(0.0, 0.0, 0.0, 1.0), 0.0));
                    let from = look.background;
                    ui.horizontal(|ui| {
                        Card::label(ui, "Цвета");
                        let a = Card::color_button(ui, from);
                        let b = Card::color_button(ui, Some(to_color));
                        let n = Card::number(ui, angle, -360.0..=360.0, "°");
                        if a.is_some() || b.is_some() || n.is_some() {
                            let a = a.unwrap_or_else(|| from.map_or(base.clone(), hex_of));
                            let b = b.unwrap_or_else(|| hex_of(to_color));
                            let (n, done) = n.unwrap_or((angle, false));
                            card.edits.push((
                                Edit::Set("background", format!("gradient({a}, {b}, {})", num(n))),
                                done,
                            ));
                        }
                    })
                    .response
                    .on_hover_text(
                        "Верхний цвет, нижний и угол: 0 — сверху вниз, 90 — слева направо",
                    );
                }
                Fill::Image | Fill::Frame | Fill::Vector => {
                    let img = look.image.expect("картинка");
                    let now = reyvec_ui::image::path(img.id);
                    let list = if fill == Fill::Vector { &svgs } else { &pngs };
                    let write = |file: &str, slice: f32| match fill {
                        Fill::Image => format!("image(\"{file}\")"),
                        Fill::Frame => format!("frame(\"{file}\", slice: {})", num(slice)),
                        _ => format!("shape(\"{file}\")"),
                    };
                    ui.horizontal(|ui| {
                        Card::label(ui, "Файл");
                        crate::editor::widgets::combo("ui-style-image")
                            .selected_text(now.as_str())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for f in list {
                                    if ui.selectable_label(*f == now, f.as_str()).clicked()
                                        && *f != now
                                    {
                                        card.edits.push((
                                            Edit::Set("background", write(f, img.slice)),
                                            true,
                                        ));
                                    }
                                }
                            });
                    });
                    if fill == Fill::Frame {
                        ui.horizontal(|ui| {
                            Card::label(ui, "Край");
                            if let Some((v, done)) = Card::number(ui, img.slice, 1.0..=512.0, "") {
                                card.edits
                                    .push((Edit::Set("background", write(&now, v)), done));
                            }
                        })
                        .response
                        .on_hover_text("Ширина края картинки в её пикселях: углы не растягиваются");
                    }
                }
                Fill::Shader => {
                    let now = look.effect.map(reyvec_ui::image::path).unwrap_or_default();
                    let call = fx_raw.clone().unwrap_or(super::fx_card::ShaderCall {
                        path: now.clone(),
                        args: Vec::new(),
                    });
                    let shown = fx_all
                        .iter()
                        .find(|f| f.path == now)
                        .map_or(now.clone(), |f| f.label.clone());
                    ui.horizontal(|ui| {
                        Card::label(ui, "Эффект");
                        crate::editor::widgets::combo("ui-style-fx")
                            .selected_text(shown)
                            .width(200.0)
                            .height(360.0)
                            .show_ui(ui, |ui| {
                                for f in &fx_all {
                                    if ui
                                        .selectable_label(f.path == now, f.label.as_str())
                                        .on_hover_text(f.path.as_str())
                                        .clicked()
                                        && f.path != now
                                    {
                                        // Другой эффект — свои настройки с нуля: у него
                                        // другие имена.
                                        card.edits.push((
                                            Edit::Set(
                                                "background",
                                                format!("shader(\"{}\")", f.path),
                                            ),
                                            true,
                                        ));
                                    }
                                }
                            });
                    })
                    .response
                    .on_hover_text(
                        "Живой фон: функция effect(uv, size, time) из файла .slang — своего \
                         в ui/fx или с полки движка; ползунки ниже — из шапки файла",
                    );
                    if fx_raw.is_some()
                        && let Some((v, done)) =
                            super::fx_card::sliders(ui, ui_dir.as_deref(), &call)
                    {
                        card.edits.push((Edit::Set("background", v), done));
                    }
                }
                Fill::None => {}
            }
            card.number_row(ui, "Углы", "radius", look.radius, 0.0..=400.0, "");
            card.number_row(ui, "Видимость", "opacity", look.opacity, 0.0..=1.0, "");
        });

        // Обводка.
        Card::section(ui, "Обводка", |ui| match look.border {
            Some((c, w)) => {
                ui.horizontal(|ui| {
                    Card::label(ui, "Цвет, толщина");
                    let a = Card::color_button(ui, Some(c));
                    let n = Card::number(ui, w, 0.0..=100.0, "");
                    if a.is_some() || n.is_some() {
                        let a = a.unwrap_or_else(|| hex_of(c));
                        let (n, done) = n.unwrap_or((w, false));
                        card.edits
                            .push((Edit::Set("border", format!("{a}, {}", num(n))), done));
                    }
                    card.chip(ui, "border");
                });
            }
            None => {
                if ui.button("+ Обводка").clicked() {
                    card.edits
                        .push((Edit::Set("border", "#FFFFFF66, 2".to_owned()), true));
                }
            }
        });

        // Эффекты.
        Card::section(ui, "Эффекты", |ui| {
            match look.shadow {
                Some(s) => {
                    ui.horizontal(|ui| {
                        Card::label(ui, "Тень");
                        let c = Card::color_button(ui, Some(s.color));
                        let b = Card::number(ui, s.blur, 0.0..=400.0, "");
                        let x = Card::number(ui, s.offset[0], -400.0..=400.0, " x");
                        let y = Card::number(ui, s.offset[1], -400.0..=400.0, " y");
                        if c.is_some() || b.is_some() || x.is_some() || y.is_some() {
                            let done = [b, x, y].iter().flatten().all(|(_, d)| *d);
                            let c = c.unwrap_or_else(|| hex_of(s.color));
                            let b = b.map_or(s.blur, |v| v.0);
                            let x = x.map_or(s.offset[0], |v| v.0);
                            let y = y.map_or(s.offset[1], |v| v.0);
                            card.edits.push((
                                Edit::Set(
                                    "shadow",
                                    format!("{c}, {}, x: {}, y: {}", num(b), num(x), num(y)),
                                ),
                                done,
                            ));
                        }
                        card.chip(ui, "shadow");
                    })
                    .response
                    .on_hover_text("Цвет, размытие и сдвиг тени");
                }
                None => {
                    if ui.button("+ Тень").clicked() {
                        card.edits.push((
                            Edit::Set("shadow", "#00000080, 16, x: 0, y: 6".to_owned()),
                            true,
                        ));
                    }
                }
            }
            match look.glow {
                Some((c, size)) => {
                    ui.horizontal(|ui| {
                        Card::label(ui, "Свечение");
                        let a = Card::color_button(ui, Some(c));
                        let n = Card::number(ui, size, 0.0..=400.0, "");
                        if a.is_some() || n.is_some() {
                            let a = a.unwrap_or_else(|| hex_of(c));
                            let (n, done) = n.unwrap_or((size, false));
                            card.edits
                                .push((Edit::Set("glow", format!("{a}, {}", num(n))), done));
                        }
                        card.chip(ui, "glow");
                    });
                }
                None => {
                    if ui.button("+ Свечение").clicked() {
                        card.edits
                            .push((Edit::Set("glow", "#F5A54A66, 12".to_owned()), true));
                    }
                }
            }
        });

        // Движение.
        let mut replay = false;
        Card::section(ui, "Движение", |ui| {
            // Готовые движения (АН.1): появление, отклик, внимание.
            ui.horizontal(|ui| {
                Card::label(ui, "Появление");
                let (now, secs) = look.enter.map_or((None, 0.25), |(e, s)| (Some(e), s));
                let enter_tail = ease_tail(look.enter_ease);
                let shown = ENTERS.iter().find(|e| e.0 == now).map_or("Нет", |e| e.2);
                crate::editor::widgets::combo("ui-style-enter")
                    .selected_text(shown)
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for (kind, word, label) in ENTERS {
                            if ui.selectable_label(kind == now, label).clicked() && kind != now {
                                card.edits.push((
                                    if kind.is_none() {
                                        Edit::Remove("enter")
                                    } else {
                                        Edit::Set(
                                            "enter",
                                            format!("{word}, {}{enter_tail}", num(secs)),
                                        )
                                    },
                                    true,
                                ));
                            }
                        }
                    })
                    .response
                    .on_hover_text("Как блок появляется, когда экран открылся (.enter)");
                if let Some(e) = now
                    && let Some((v, done)) = Card::number(ui, secs, 0.05..=5.0, " с")
                {
                    let word = ENTERS
                        .iter()
                        .find(|x| x.0 == Some(e))
                        .map_or("fade", |x| x.1);
                    card.edits.push((
                        Edit::Set("enter", format!("{word}, {}{enter_tail}", num(v))),
                        done,
                    ));
                }
                card.chip(ui, "enter");
            });
            // Плавность появления (общие кривые движка).
            if let Some((e, secs)) = look.enter {
                ui.horizontal(|ui| {
                    Card::label_tip(ui, "", "Как блок разгоняется и тормозит, появляясь (ease:)");
                    if let Some(new) = ease_pick(ui, "ui-style-enter-ease", look.enter_ease) {
                        let word = ENTERS
                            .iter()
                            .find(|x| x.0 == Some(e))
                            .map_or("fade", |x| x.1);
                        card.edits.push((
                            Edit::Set("enter", format!("{word}, {}{}", num(secs), ease_tail(new))),
                            true,
                        ));
                    }
                });
            }
            // Отклик: подпрыгнуть при наведении, сжаться при нажатии.
            if !table {
                for (state, label, args, hint) in [
                    (
                        "hover",
                        "подпрыгнуть при наведении",
                        "0, -4",
                        "Под мышью блок чуть поднимается (.hover { .offset(0, -4) })",
                    ),
                    (
                        "pressed",
                        "сжаться при нажатии",
                        "0.96",
                        "Нажатый блок чуть меньше (.pressed { .scale(0.96) })",
                    ),
                ] {
                    let what = if state == "hover" { "offset" } else { "scale" };
                    let on =
                        reyvec_ui::edit::state_modifiers(&src, el.pos.line, el.pos.column, state)
                            .iter()
                            .any(|(n, _)| n == what);
                    ui.horizontal(|ui| {
                        Card::label(ui, if state == "hover" { "Отклик" } else { "" });
                        let mut v = on;
                        if ui.checkbox(&mut v, label).on_hover_text(hint).changed() {
                            if v {
                                card.edits
                                    .push((Edit::StateSet(state.into(), what, args.into()), true));
                                if look.transition <= 0.0 && !own.contains("transition") {
                                    card.edits
                                        .push((Edit::Set("transition", "0.15".into()), true));
                                }
                            } else {
                                card.edits
                                    .push((Edit::StateRemove(state.into(), what), true));
                            }
                        }
                    });
                }
            }
            // Подсветка наведения и нажатия (МЭ.4): `.state_layer(off)` выключает.
            if el.interactive && !table {
                ui.horizontal(|ui| {
                    Card::label(ui, "");
                    let mut on = !layer_off;
                    if ui
                        .checkbox(&mut on, "подсветка при наведении")
                        .on_hover_text(
                            "Лёгкий слой поверх блока под мышью и при нажатии (.state_layer)",
                        )
                        .changed()
                    {
                        card.edits.push((
                            if on {
                                Edit::Remove("state_layer")
                            } else {
                                Edit::Set("state_layer", "off".into())
                            },
                            true,
                        ));
                    }
                });
            }
            // Внимание: готовая анимация по кругу.
            ui.horizontal(|ui| {
                Card::label(ui, "Внимание");
                let using = look.motion.and_then(|m| {
                    let name = el.motions.get(usize::from(m.index))?.name.clone();
                    Some((name, m.secs, m.repeat))
                });
                // Задержка и плавность анимации переживают правку секунд и вида.
                let motion_tail = look.motion.map_or_else(String::new, |m| {
                    let delay = if m.delay > 0.0 {
                        format!(", delay: {}", num(m.delay))
                    } else {
                        String::new()
                    };
                    format!("{delay}{}", ease_tail(m.ease))
                });
                let now = using.as_ref().map(|u| u.0.as_str());
                let shown = match now {
                    None => "Нет".to_owned(),
                    Some(n) => ATTENTION
                        .iter()
                        .find(|a| a.0 == n)
                        .map_or_else(|| n.to_owned(), |a| a.1.to_owned()),
                };
                let secs = using.as_ref().map_or(1.2, |u| u.1);
                crate::editor::widgets::combo("ui-style-attention")
                    .selected_text(shown)
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(now.is_none(), "Нет").clicked() && now.is_some() {
                            card.edits.push((Edit::Remove("animation"), true));
                        }
                        for (name, label) in ATTENTION {
                            if ui.selectable_label(now == Some(name), label).clicked()
                                && now != Some(name)
                            {
                                card.edits.push((
                                    Edit::Set(
                                        "animation",
                                        format!("{name}, {}, repeat{motion_tail}", num(secs)),
                                    ),
                                    true,
                                ));
                            }
                        }
                    })
                    .response
                    .on_hover_text("Движение по кругу, чтобы привлечь взгляд (.animation)");
                if let Some((name, secs, repeat)) = &using
                    && let Some((v, done)) = Card::number(ui, *secs, 0.1..=10.0, " с")
                {
                    let tail = if *repeat { ", repeat" } else { "" };
                    card.edits.push((
                        Edit::Set(
                            "animation",
                            format!("{name}, {}{tail}{motion_tail}", num(v)),
                        ),
                        done,
                    ));
                }
                card.chip(ui, "animation");
            });
            if let Some(m) = look.motion
                && let Some(motion) = el.motions.get(usize::from(m.index))
            {
                let (name, secs, repeat) = (&motion.name, &m.secs, &m.repeat);
                ui.horizontal(|ui| {
                    Card::label_tip(ui, "", "Как анимация идёт между кадрами (ease:)");
                    if let Some(new) = ease_pick(ui, "ui-style-motion-ease", m.ease) {
                        let rep = if *repeat { ", repeat" } else { "" };
                        let delay = if m.delay > 0.0 {
                            format!(", delay: {}", num(m.delay))
                        } else {
                            String::new()
                        };
                        card.edits.push((
                            Edit::Set(
                                "animation",
                                format!("{name}, {}{rep}{delay}{}", num(*secs), ease_tail(new)),
                            ),
                            true,
                        ));
                    }
                });
            }
            if look.enter.is_some() || look.motion.is_some() {
                ui.horizontal(|ui| {
                    Card::label(ui, "");
                    if ui
                        .button("▶ Показать")
                        .on_hover_text("Проиграть появление и анимации экрана сначала")
                        .clicked()
                    {
                        replay = true;
                    }
                });
            }
            ui.horizontal(|ui| {
                Card::label(ui, "Плавность");
                if let Some((v, done)) = Card::number(ui, look.transition, 0.0..=5.0, " с") {
                    card.edits.push((
                        if v <= 0.0 {
                            Edit::Remove("transition")
                        } else {
                            Edit::Set(
                                "transition",
                                transition_args(look.transition_mask, v, look.transition_ease),
                            )
                        },
                        done,
                    ));
                }
                card.chip(ui, "transition");
                if look.transition > 0.0
                    && let Some(new) =
                        ease_pick(ui, "ui-style-transition-ease", look.transition_ease)
                {
                    card.edits.push((
                        Edit::Set(
                            "transition",
                            transition_args(look.transition_mask, look.transition, new),
                        ),
                        true,
                    ));
                }
            })
            .response
            .on_hover_text("За сколько секунд вид блока перетекает в новый: наведение, нажатие");
            card.number_row(ui, "Поворот", "rotate", look.rotate, -360.0..=360.0, "°");
            ui.horizontal(|ui| {
                Card::label(ui, "Масштаб");
                if let Some((v, done)) = Card::number(ui, look.scale, 0.1..=10.0, "×") {
                    card.edits.push((
                        if (v - 1.0).abs() < 1e-3 {
                            Edit::Remove("scale")
                        } else {
                            Edit::Set("scale", num(v))
                        },
                        done,
                    ));
                }
                card.chip(ui, "scale");
            })
            .response
            .on_hover_text("Во сколько раз больше, вокруг середины; соседи не сдвигаются");
            ui.horizontal(|ui| {
                Card::label(ui, "Сдвиг");
                let x = Card::number(ui, look.offset[0], -2000.0..=2000.0, " x");
                let y = Card::number(ui, look.offset[1], -2000.0..=2000.0, " y");
                if x.is_some() || y.is_some() {
                    let done = [x, y].iter().flatten().all(|(_, d)| *d);
                    let x = x.map_or(look.offset[0], |v| v.0);
                    let y = y.map_or(look.offset[1], |v| v.0);
                    card.edits.push((
                        Edit::Set("offset", format!("x: {}, y: {}", num(x), num(y))),
                        done,
                    ));
                }
                card.chip(ui, "offset");
            })
            .response
            .on_hover_text("Сдвиг блока без перемены раскладки соседей");
        });

        if let Some(n) = &open.note {
            ui.label(RichText::new(n.as_str()).small().color(BAD));
        }
        if !table && block.is_none() && !src.is_empty() {
            ui.label(
                RichText::new("Блок не нашёлся в тексте файла: файл поменяли, он перечитается.")
                    .small()
                    .color(MUTED),
            );
        }
        ui.ctx()
            .data_mut(|d| d.remove::<bool>(egui::Id::unique(CARD_PART)));
        ui.add_space(GAP_L);
        let pos = el.pos;
        let mut edits = card.edits;
        if let Some(kind) = make_script
            && let Some(rel) = self.new_screen_script(kind)
        {
            edits.push((Edit::Head("script", Some(rel)), true));
        }
        if let Some((file, from, to)) = lang_font {
            let text = self.shelf.text(&file).unwrap_or_default();
            match super::langs::set_lang_font(&text, &from, to.as_deref())
                .and_then(|t| crate::editor::disk::write(&file, t).map_err(|e| e.to_string()))
            {
                Ok(()) => self.reload(),
                Err(e) => self
                    .said
                    .push((BAD, format!("шрифт языка не записан: {e}"))),
            }
        }
        if let Some((place, text)) = add_layer {
            self.run(vec![Op::Insert(place, text)]);
        }
        if replay && let Some(screen) = self.open.as_mut().and_then(|o| o.screen.as_mut()) {
            screen.restart_enter();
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

/// Шрифты для списка «Шрифт»: шрифты темы, потом файлы `ui/fonts`, где есть все буквы
/// `letters`; нынешний `now` — всегда. Второе — файлы без букв языка.
fn font_choices(
    theme: &[String],
    fonts: &[std::sync::Arc<reyvec_ui::fonts::ProjectFont>],
    letters: &str,
    now: &str,
) -> (Vec<String>, Vec<String>) {
    let mut names: Vec<String> = Vec::new();
    let add = |n: &str, names: &mut Vec<String>| {
        if !names.iter().any(|o| o.eq_ignore_ascii_case(n)) {
            names.push(n.to_owned());
        }
    };
    for t in theme {
        add(t, &mut names);
    }
    let mut unfit = Vec::new();
    for f in fonts {
        if f.name.eq_ignore_ascii_case(now) || reyvec_text::font_covers(&f.data, letters) {
            add(&f.name, &mut names);
        } else if !names.iter().any(|o| o.eq_ignore_ascii_case(&f.name)) {
            unfit.push(f.name.clone());
        }
    }
    add(now, &mut names);
    (names, unfit)
}

/// Готовые цвета для `{color=…}` в «Разметке».
const MARKUP_COLORS: &[&str] = &[
    "#F5A54A", "#E5484D", "#46A758", "#3E8EED", "#8E4EC6", "#FFD60A", "#FFFFFF", "#9BA1A6",
];

/// Цвет для `{color=…}` (проверки на ПК, А.4): раньше кружок без своего цвета
/// сбрасывался каждый кадр в прозрачный чёрный, и в текст уходил `#000000`. Теперь —
/// меню: готовые цвета щелчком и свой цвет, который помнится, с кнопкой «Применить».
fn markup_color(ui: &mut Ui) -> Option<String> {
    let id = egui::Id::unique("ui-markup-color");
    let mut out = None;
    let palette =
        crate::editor::icons::image(ui.ctx(), "palette", ACCENT).map(|i| i.alt_text("Цвет букв"));
    ui.menu_button(
        crate::editor::widgets::with_arrow(ui, palette.into_iter().collect::<egui::Atoms<'_>>()),
        |ui| {
            ui.label(RichText::new("Цвет выделенного").small().color(MUTED));
            ui.horizontal_wrapped(|ui| {
                for hex in MARKUP_COLORS {
                    let v = u32::from_str_radix(&hex[1..], 16).unwrap_or(0x808080);
                    let [_, r, g, b] = v.to_be_bytes();
                    let c = Color32::from_rgb(r, g, b);
                    let (rect, r) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::click());
                    ui.painter().rect_filled(rect, 4.0, c);
                    if r.on_hover_text(*hex).clicked() {
                        out = Some((*hex).to_owned());
                        ui.close();
                    }
                }
            });
            ui.separator();
            let mut c = ui
                .data(|d| d.get_temp::<Color32>(id))
                .unwrap_or(Color32::from_rgb(0xF5, 0xA5, 0x4A));
            ui.horizontal(|ui| {
                ui.label("Свой");
                if egui::color_picker::color_edit_button_srgba(
                    ui,
                    &mut c,
                    egui::color_picker::Alpha::OnlyBlend,
                )
                .changed()
                {
                    ui.data_mut(|d| d.insert_temp(id, c));
                }
                if ui.button("Применить").clicked() {
                    out = Some(reyvec_ui::edit::hex(c.to_srgba_unmultiplied()));
                    ui.close();
                }
            });
        },
    )
    .response
    .on_hover_text("Цвет: {color=#…}…{/color} вокруг выделенного в поле выше");
    out
}

/// Имя значка кнопки `Button(…, icon: "…")`: первый значок внутри неё.
fn button_icon(el: &Element) -> Option<String> {
    el.children.iter().find_map(|c| match &c.kind {
        Kind::Icon(spec) => Some(spec.name.clone()),
        _ => button_icon(c),
    })
}

/// Есть ли внутри кнопки надпись.
fn has_text(el: &Element) -> bool {
    el.children
        .iter()
        .any(|c| matches!(c.kind, Kind::Text(_)) || has_text(c))
}

/// Оборачивает буквы `pick` (номера букв, не байтов) текста тегом разметки (ТК.3);
/// без выделения — весь текст. Если выделенное уже ровно в этом теге — тег снимается.
fn wrap_in_tag(
    text: &str,
    pick: Option<std::ops::Range<usize>>,
    open: &str,
    close: &str,
) -> String {
    let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
    let (a, b) = match pick.filter(|r| r.start < r.end) {
        Some(r) => (byte(r.start), byte(r.end)),
        None => (0, text.len()),
    };
    let (before, inner, after) = (&text[..a], &text[a..b], &text[b..]);
    if let (Some(head), Some(tail)) = (before.strip_suffix(open), after.strip_prefix(close)) {
        return format!("{head}{inner}{tail}");
    }
    if let Some(bare) = inner.strip_prefix(open).and_then(|i| i.strip_suffix(close)) {
        return format!("{before}{bare}{after}");
    }
    format!("{before}{open}{inner}{close}{after}")
}

/// Вставляет `tag` в текст после буквы номер `at` (без места — в конец).
fn insert_at(text: &str, at: Option<usize>, tag: &str) -> String {
    let byte = at
        .and_then(|c| text.char_indices().nth(c).map(|(b, _)| b))
        .unwrap_or(text.len());
    format!("{}{tag}{}", &text[..byte], &text[byte..])
}

/// Значки для «+ Вставить» (ТК.5): частые из Lucide; любой другой пишется текстом.
/// Эффекты по буквам (ТК.7) в меню «Эффект ▾»: тег и надпись.
/// Ключ в данных egui: `true` — разделы панели сначала развёрнуты (так их видит робот
/// тестов), иначе свёрнуты.
pub(crate) const SECTIONS_OPEN: &str = "ui-card-sections-open";

/// Какие разделы показывает карточка, пока её рисуют (Роман, 2026-12-28): в «Анимации»
/// — только «Движение» (сразу открыт), в остальных режимах — всё, кроме него.
const CARD_PART: &str = "ui-card-part";
/// Раздел, который живёт в режиме «Анимация».
pub(super) const MOTION_SECTION: &str = "Движение";

/// Карточка в режиме «Анимация»: `Some(true)` — только «Движение», `Some(false)` — без
/// него, `None` — карточку сейчас не рисуют (другие панели показывают всё).
fn card_part(ctx: &egui::Context) -> Option<bool> {
    ctx.data(|d| d.get_temp::<bool>(egui::Id::unique(CARD_PART)))
}

const LETTER_FX: &[(&str, &str)] = &[
    ("wave", "Волна"),
    ("shake", "Дрожь"),
    ("fade", "Мерцание"),
    ("grow", "Пульс"),
    ("rainbow", "Радуга"),
];

const INLINE_ICONS: &[&str] = &[
    "star", "heart", "coins", "gem", "key", "sword", "shield", "zap", "clock", "map-pin",
];

/// Действия игрока для `{key=…}`: имя в файле и подпись.
pub(super) const INLINE_KEYS: &[(&str, &str)] = &[
    ("прыжок", "Прыжок"),
    ("рывок", "Рывок"),
    ("удар", "Удар"),
    ("взять", "Взять"),
    ("влево", "Влево"),
    ("вправо", "Вправо"),
    ("вверх", "Вверх"),
    ("вниз", "Вниз"),
];

/// Картинки для `{image=…}`: файлы `images/` рядом с экраном (и на уровень глубже),
/// путями от папки экрана.
fn inline_pictures(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let picture = |p: &std::path::Path| {
        p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "svg"))
    };
    let mut walk = vec![(dir.join("images"), "images".to_owned(), 0)];
    while let Some((d, rel, depth)) = walk.pop() {
        let Ok(read) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in read.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() && depth < 1 {
                walk.push((p, format!("{rel}/{name}"), depth + 1));
            } else if picture(&p) {
                out.push(format!("{rel}/{name}"));
            }
        }
    }
    out.sort();
    out
}

/// Свои эффекты букв (ТК.7б): имена файлов `fx/*.slang` рядом с экраном, в которых есть
/// функция `letter(` (живые фоны с `effect(` сюда не попадают).
fn letter_shaders(dir: &std::path::Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir.join("fx")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = read
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_stem()?.to_str()?.to_owned();
            let ok = p
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("slang"))
                && std::fs::read_to_string(&p).is_ok_and(|t| t.contains("letter("));
            ok.then_some(name)
        })
        .collect();
    out.sort();
    out
}

/// Строки и буквы (ТК.4) в разделе «Текст»: интервал, расстояние букв, отступ абзаца,
/// «не больше N строк», регистр и перенос.
fn text_lines_rows(ui: &mut Ui, l: &reyvec_ui::model::TextLines, card: &mut Card<'_>) {
    // Свёрнуто, пока всё как по умолчанию: раздел «Текст» и так длинный.
    let plain = *l == reyvec_ui::model::TextLines::default();
    crate::editor::widgets::fold(RichText::new("Строки и буквы").color(MUTED))
        .id_salt("ui-style-text-lines")
        .default_open(!plain)
        .show(ui, |ui| text_lines_body(ui, l, card));
}

fn text_lines_body(ui: &mut Ui, l: &reyvec_ui::model::TextLines, card: &mut Card<'_>) {
    card.number_row(ui, "Интервал", "line_height", l.line_height, 0.5..=4.0, "×");
    card.number_row(
        ui,
        "Буквы",
        "letter_spacing",
        l.letter_spacing,
        -20.0..=100.0,
        "",
    );
    card.number_row(ui, "Отступ", "indent", l.indent, 0.0..=1000.0, "");
    card.number_row(
        ui,
        "Строк",
        "max_lines",
        f32::from(l.max_lines),
        0.0..=100.0,
        "",
    );
    ui.horizontal(|ui| {
        Card::label(ui, "Регистр");
        use reyvec_text::Case;
        for (text, case, word, hint) in [
            ("Аа", Case::AsIs, "none", "Как написано"),
            ("АА", Case::Upper, "upper", "ЗАГЛАВНЫМИ (.text_case(upper))"),
            ("аа", Case::Lower, "lower", "строчными (.text_case(lower))"),
        ] {
            if Card::pick(ui, l.case == case, text, hint) {
                card.edits
                    .push((Edit::Set("text_case", word.to_owned()), true));
            }
        }
        card.chip(ui, "text_case");
    });
    ui.horizontal(|ui| {
        Card::label(ui, "Перенос");
        let names = [
            (reyvec_text::Break::Strict, "strict", "строго"),
            (reyvec_text::Break::Normal, "normal", "обычно"),
            (reyvec_text::Break::Loose, "loose", "свободно"),
            (reyvec_text::Break::Anywhere, "anywhere", "где угодно"),
        ];
        let now = names
            .iter()
            .find(|(b, ..)| *b == l.line_break)
            .map_or("строго", |n| n.2);
        crate::editor::widgets::combo("ui-style-break")
            .selected_text(now)
            .width(150.0)
            .show_ui(ui, |ui| {
                for (b, word, label) in names {
                    if ui.selectable_label(b == l.line_break, label).clicked() && b != l.line_break
                    {
                        card.edits
                            .push((Edit::Set("line_break", word.to_owned()), true));
                    }
                }
            })
            .response
            .on_hover_text(
                "Где можно переносить строку: «строго» — по словам, в японском и китайском по их правилам; «где угодно» — даже посреди слова",
            );
        card.chip(ui, "line_break");
    });
    // Вертикальный текст (ТК.9): столбцы сверху вниз, справа налево.
    ui.horizontal(|ui| {
        Card::label(ui, "Направление");
        let on = l.vertical.is_some();
        if Card::pick(ui, !on, "Строками", "Строки слева направо") && on {
            card.edits.push((Edit::Remove("vertical"), true));
        }
        if Card::pick(
            ui,
            on,
            "Столбцами",
            "Столбцы сверху вниз, справа налево, как в японских книгах (.vertical(true))",
        ) && !on
        {
            card.edits
                .push((Edit::Set("vertical", "true".to_owned()), true));
        }
        card.chip(ui, "vertical");
    });
    if let Some(column) = l.vertical {
        ui.horizontal(|ui| {
            Card::label(ui, "Столбец");
            if let Some((v, done)) = Card::number(ui, column, 0.0..=4000.0, "") {
                let word = if v <= 0.0 { "true".to_owned() } else { num(v) };
                card.edits.push((Edit::Set("vertical", word), done));
            }
        })
        .response
        .on_hover_text("Длина столбца в пикселях; 0 — столбец кончается только на переносе строки");
    }
}

/// Обводка, тень и свечение букв (ТК.2) в разделе «Текст». Меняется первая (самая
/// толстая) обводка, остальные из файла остаются как были.
fn text_fx_rows(ui: &mut Ui, fx: &reyvec_ui::model::TextFx, card: &mut Card<'_>) {
    let outlines: Vec<_> = fx.outlines.iter().flatten().copied().collect();
    ui.horizontal(|ui| {
        Card::label(ui, "Обводка");
        match outlines.first() {
            Some(&(c, w)) => {
                let a = Card::color_button(ui, Some(c));
                let n = Card::number(ui, w, 0.0..=20.0, "");
                if a.is_some() || n.is_some() {
                    let a = a.unwrap_or_else(|| hex_of(c));
                    let (n, done) = n.unwrap_or((w, false));
                    let mut args = format!("{a}, {}", num(n));
                    for (c, w) in &outlines[1..] {
                        args.push_str(&format!(", {}, {}", hex_of(*c), num(*w)));
                    }
                    card.edits.push((Edit::Set("text_outline", args), done));
                }
            }
            None => {
                if ui
                    .button("+ Обводка букв")
                    .on_hover_text("Контур вокруг каждой буквы: читается на любом фоне")
                    .clicked()
                {
                    card.edits
                        .push((Edit::Set("text_outline", "#000000, 2".to_owned()), true));
                }
            }
        }
        card.chip(ui, "text_outline");
    });
    ui.horizontal(|ui| {
        Card::label(ui, "Тень");
        match fx.shadow {
            Some(s) => {
                let c = Card::color_button(ui, Some(s.color));
                let x = Card::number(ui, s.offset[0], -40.0..=40.0, " x");
                let y = Card::number(ui, s.offset[1], -40.0..=40.0, " y");
                let b = Card::number(ui, s.blur, 0.0..=20.0, "");
                if c.is_some() || b.is_some() || x.is_some() || y.is_some() {
                    let done = [x, y, b].iter().flatten().all(|(_, d)| *d);
                    let c = c.unwrap_or_else(|| hex_of(s.color));
                    let x = x.map_or(s.offset[0], |v| v.0);
                    let y = y.map_or(s.offset[1], |v| v.0);
                    let b = b.map_or(s.blur, |v| v.0);
                    card.edits.push((
                        Edit::Set(
                            "text_shadow",
                            format!("{c}, {}, {}, {}", num(x), num(y), num(b)),
                        ),
                        done,
                    ));
                }
            }
            None => {
                if ui
                    .button("+ Тень букв")
                    .on_hover_text("Сдвинутая тёмная копия букв под ними")
                    .clicked()
                {
                    card.edits
                        .push((Edit::Set("text_shadow", "#000000AA, 2, 2".to_owned()), true));
                }
            }
        }
        card.chip(ui, "text_shadow");
    })
    .response
    .on_hover_text("Цвет, сдвиг и размытие тени букв");
    ui.horizontal(|ui| {
        Card::label(ui, "Свечение");
        match fx.glow {
            Some((c, size)) => {
                let a = Card::color_button(ui, Some(c));
                let n = Card::number(ui, size, 0.0..=20.0, "");
                if a.is_some() || n.is_some() {
                    let a = a.unwrap_or_else(|| hex_of(c));
                    let (n, done) = n.unwrap_or((size, false));
                    card.edits
                        .push((Edit::Set("text_glow", format!("{a}, {}", num(n))), done));
                }
            }
            None => {
                if ui
                    .button("+ Свечение букв")
                    .on_hover_text("Мягкий цветной ореол вокруг букв")
                    .clicked()
                {
                    card.edits
                        .push((Edit::Set("text_glow", "#F5A54A, 4".to_owned()), true));
                }
            }
        }
        card.chip(ui, "text_glow");
    });
    // Вид ссылок `{a=…}` (ТК.8): цвет и черта, по наследству от контейнера.
    ui.horizontal(|ui| {
        Card::label(ui, "Ссылки");
        if let Some(hex) = Card::color_button(ui, fx.link_color) {
            card.edits.push((Edit::Set("link_color", hex), true));
        }
        let mut line = !fx.link_plain;
        if ui
            .checkbox(&mut line, "черта")
            .on_hover_text("Черта под ссылками; без неё ссылку выделяет только цвет")
            .changed()
        {
            card.edits
                .push((Edit::Set("link_line", line.to_string()), true));
        }
        card.chip(ui, "link_color");
    })
    .response
    .on_hover_text("Цвет ссылок {a=…} в тексте и черта под ними");
}

/// Аргументы `.transition(…)`: названные свойства (если не все), секунды и плавность —
/// правка секунд или кривой не теряет остального.
fn transition_args(mask: u16, secs: f32, ease: reyvec_ease::Ease) -> String {
    let mut parts: Vec<String> = Vec::new();
    if mask != u16::MAX {
        for (bit, name) in reyvec_ui::model::ANIMATED.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                parts.push((*name).to_owned());
            }
        }
    }
    parts.push(num(secs));
    format!("{}{}", parts.join(", "), ease_tail(ease))
}

#[cfg(test)]
mod tests {
    use crate::editor::mouse_build::Bot;

    /// Правка секунд или кривой у `.transition` не теряет названных свойств и плавности.
    #[test]
    fn transition_args_keep_names_and_ease() {
        use reyvec_ease::Ease;
        assert_eq!(super::transition_args(u16::MAX, 0.2, Ease::OutCubic), "0.2");
        assert_eq!(
            super::transition_args(0b101, 0.3, Ease::OutBack),
            "background, opacity, 0.3, ease: out_back"
        );
    }

    /// И.13г: разделы «Стиль» — обводка, тень, свечение, градиент и место у родителя
    /// ставятся мышью, в файл пишется по модификатору, экран читает их без ошибок.
    #[test]
    fn style_sections_write_modifiers() {
        let dir = std::env::temp_dir().join(format!("reyvec-style-card-{}", std::process::id()));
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
        bot.click("Добавить прямоугольник");
        bot.settle();
        for b in ["+ Обводка", "+ Тень", "+ Свечение"] {
            bot.click(b);
            bot.settle();
        }
        bot.choose("цвет", "градиент");
        bot.settle();
        bot.click("Место: посередине");
        bot.settle();
        let src = read();
        for want in [
            ".border(#FFFFFF66, 2)",
            ".shadow(#00000080, 16, x: 0, y: 6)",
            ".glow(#F5A54A66, 12)",
            "gradient(",
            ".align(center)",
        ] {
            assert!(src.contains(want), "нет «{want}» в файле:\n{src}");
        }
        // Экран читает новый текст без ошибок: у блока тень и градиент.
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        let el = s.element(&[0]).expect("прямоугольник");
        assert!(el.look.shadow.is_some() && el.look.gradient.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.1: свой шрифт из `ui/fonts` выбирается списком «Шрифт»; размер пишется в тот же
    /// `.font(размер, "шрифт")` и шрифт не теряет.
    #[test]
    fn project_font_is_chosen_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-font-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/fonts")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let mono = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../engine-content/fonts/JetBrainsMono-Regular.ttf"
        );
        std::fs::copy(mono, dir.join("ui/fonts/Mono.ttf")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Текст");
        bot.settle();
        bot.choose("Inter", "Mono");
        bot.settle();
        assert!(read().contains(".font(\"Mono\")"), "{}", read());
        let field = bot.numbers_right_of("Размер", 0)[0].clone();
        bot.set_number(&field, 40.0);
        bot.settle();
        assert!(
            read().contains(".font(\"Mono\")") && read().contains(".text_size(40)"),
            "{}",
            read()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.4: строки и буквы текста мышью — «Строк» (не больше), регистр, перенос.
    #[test]
    fn text_lines_by_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-text-lines-{}", std::process::id()));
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("Строки и буквы");
        bot.settle();
        let field = bot.numbers_right_of("Строк", 0)[0].clone();
        bot.set_number(&field, 2.0);
        bot.settle();
        assert!(read().contains(".max_lines(2)"), "{}", read());
        bot.click("АА");
        bot.settle();
        assert!(read().contains(".text_case(upper)"), "{}", read());
        bot.choose("строго", "где угодно");
        bot.settle();
        assert!(read().contains(".line_break(anywhere)"), "{}", read());
        // ТК.9: столбцами и длина столбца.
        bot.click("Столбцами");
        bot.settle();
        assert!(read().contains(".vertical(true)"), "{}", read());
        let field = bot.numbers_right_of("Столбец", 0)[0].clone();
        bot.set_number(&field, 300.0);
        bot.settle();
        assert!(read().contains(".vertical(300)"), "{}", read());
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        let l = s.element(&[0]).expect("текст").text_lines;
        assert_eq!((l.max_lines, l.case), (2, reyvec_text::Case::Upper));
        assert_eq!(l.vertical, Some(300.0));
        bot.click("Строками");
        bot.settle();
        assert!(!read().contains(".vertical"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.3: кнопки разметки оборачивают выделенное (или весь текст) тегом, второй щелчок
    /// снимает тег; что получилось, экран читает без ошибок.
    #[test]
    fn markup_buttons_wrap_the_text() {
        assert_eq!(
            super::wrap_in_tag("Жми сюда", Some(4..8), "{b}", "{/b}"),
            "Жми {b}сюда{/b}"
        );
        assert_eq!(
            super::wrap_in_tag("Жми {b}сюда{/b}", Some(7..11), "{b}", "{/b}"),
            "Жми сюда"
        );
        assert_eq!(super::wrap_in_tag("Жми", None, "{i}", "{/i}"), "{i}Жми{/i}");
        assert_eq!(
            super::wrap_in_tag("{i}Жми{/i}", Some(0..0), "{i}", "{/i}"),
            "Жми"
        );

        let dir = std::env::temp_dir().join(format!("reyvec-markup-{}", std::process::id()));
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("Ж");
        bot.settle();
        assert!(read().contains("\"{b}"), "{}", read());
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert!(s.element(&[0]).is_some());
        bot.click("Ж");
        bot.settle();
        assert!(!read().contains("{b}"), "{}", read());
        // А.4: свой цвет из меню «Цвет букв» доходит до файла (раньше уходил #000000).
        bot.click("Цвет букв");
        bot.settle();
        bot.click("Применить");
        bot.settle();
        assert!(read().contains("{color=#F5A54A}"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.5: значок и клавиша действия вставляются в строку из «+ Вставить».
    #[test]
    fn inline_icon_and_key_by_mouse() {
        assert_eq!(super::insert_at("Жми", Some(1), "{x}"), "Ж{x}ми");
        assert_eq!(super::insert_at("Жми", None, "{x}"), "Жми{x}");
        let dir = std::env::temp_dir().join(format!("reyvec-inline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/images")).unwrap();
        std::fs::write(dir.join("ui/images/coin.png"), "").unwrap();
        assert_eq!(super::inline_pictures(&dir.join("ui")), ["images/coin.png"]);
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("+ Вставить");
        bot.click("Значок");
        bot.click("star");
        bot.settle();
        assert!(read().contains("{icon=star}\""), "{}", read());
        bot.click("+ Вставить");
        bot.click("Клавиша действия");
        bot.click("Прыжок");
        bot.settle();
        assert!(read().contains("{icon=star}{key=прыжок}\""), "{}", read());
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert!(s.element(&[0]).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Раунд 10: два прямоугольника выбраны — «+ Тень» ставит тень обоим, одним шагом
    /// «Отменить».
    #[test]
    fn panel_edit_goes_to_every_chosen_block() {
        let dir = std::env::temp_dir().join(format!("reyvec-many-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Rect().size(100, 100)\n    Text(\"Слово\")\n    Rect().size(50, 50)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Слово»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        let file = dir.join("ui/a.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        let before = read();
        // Оба прямоугольника и текст: правка — только прямоугольникам (вид главного).
        let rects: Vec<_> = bot
            .widgets
            .iter()
            .filter(|w| w.label.starts_with("Rect"))
            .map(|w| w.rect.center())
            .collect();
        assert_eq!(rects.len(), 2, "две строки Rect в дереве");
        bot.click_at(rects[0]);
        for at in [rects[1], bot.find("Text «Слово»").rect.center()] {
            bot.frame(vec![egui::Event::ModifiersChanged(
                egui::Modifiers::COMMAND,
            )]);
            for pressed in [true, false] {
                bot.frame(vec![
                    egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::COMMAND,
                    },
                ]);
            }
            bot.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            bot.settle();
        }
        bot.find("Выбрано блоков 2: Rect — оформление правится у всех сразу");
        bot.click("+ Тень");
        bot.settle();
        let after = read();
        assert_eq!(after.matches(".shadow(").count(), 2, "{after}");
        assert!(!after.contains("Слово\").shadow"), "{after}");
        bot.frame(vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        bot.settle();
        assert_eq!(read(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Раунд 10: раздел панели сворачивается щелчком по заголовку и остаётся свёрнутым
    /// у другого блока.
    #[test]
    fn panel_sections_fold_and_stay_folded() {
        let dir = std::env::temp_dir().join(format!("reyvec-fold-{}", std::process::id()));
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
        bot.click("Добавить прямоугольник");
        bot.settle();
        bot.find("+ Тень");
        bot.click("Эффекты");
        assert!(bot.all("+ Тень").is_empty(), "раздел свёрнут");
        // Другой блок: «Эффекты» так же свёрнуты.
        bot.click("Добавить прямоугольник");
        bot.settle();
        assert!(bot.all("+ Тень").is_empty(), "свёрнутое запомнилось");
        bot.click("Эффекты");
        bot.find("+ Тень");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Роман, 2026-12-13: разделы панели по умолчанию свёрнуты, видны заголовки.
    #[test]
    fn panel_sections_start_folded() {
        let dir = std::env::temp_dir().join(format!("reyvec-fold0-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.fold_sections_like_a_person();
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        bot.click("Добавить прямоугольник");
        bot.settle();
        bot.find("Эффекты");
        assert!(bot.all("+ Тень").is_empty(), "раздел свёрнут сразу");
        bot.click("Эффекты");
        bot.find("+ Тень");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Раунд 10: значок кнопки выбирается из списка «▾» с поиском, как в быстрой панели.
    #[test]
    fn button_icon_from_the_list() {
        let dir = std::env::temp_dir().join(format!("reyvec-icon-list-{}", std::process::id()));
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
        bot.add_block("Кнопка");
        bot.settle();
        bot.click("Выбрать значок");
        // Курсор уже в поиске: печатают сразу.
        bot.type_only("heart");
        // «heart» — и значение поля поиска: щёлкаем по кнопке-значку.
        let icon = bot
            .all("heart")
            .into_iter()
            .find(|w| w.role == egui::Role::Button && w.label == "heart")
            .expect("значок heart в сетке");
        bot.click_at(icon.rect.center());
        bot.settle();
        assert!(read().contains("icon: \"heart\""), "{}", read());
        // Зн.5: снова «▾» — без поиска базовые значки, категорий нет; корона в один щелчок.
        bot.click("Выбрать значок");
        bot.find("Базовые");
        assert!(bot.all("Игры").is_empty(), "категорий в маленьком окне нет");
        let crown = bot
            .all("crown")
            .into_iter()
            .find(|w| w.role == egui::Role::Button && w.label == "crown")
            .expect("корона среди базовых");
        bot.click_at(crown.rect.center());
        bot.settle();
        assert!(read().contains("icon: \"crown\""), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Зн.3, Зн.5: «Библиотека значков…» из окна выбора открывает панель внизу; там
    /// выбрать значок, настроить размер и цвет и «Вставить» — значок с ними у блока.
    #[test]
    fn icon_library_puts_the_icon_into_the_button() {
        let dir = std::env::temp_dir().join(format!("reyvec-icon-lib-{}", std::process::id()));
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
        bot.add_block("Кнопка");
        bot.settle();
        bot.click("Выбрать значок");
        bot.click("Библиотека значков…");
        bot.settle();
        assert!(bot.ui.icon_library().open, "панель библиотеки открыта");
        // Панель внизу окна, на всю ширину, невысокая.
        // Окно робота 1600×2400: панель у нижнего края.
        let search = bot.find("Поиск значка").rect;
        assert!(search.min.y > 1900.0, "поиск у нижнего края: {search:?}");
        bot.click("Поиск значка");
        bot.type_only("корона");
        let icon = bot
            .all("crown")
            .into_iter()
            .find(|w| w.role == egui::Role::Button && w.label == "crown")
            .expect("корона в сетке библиотеки");
        bot.click_at(icon.rect.center());
        bot.settle();
        assert_eq!(bot.ui.icon_library().chosen(), "crown");
        bot.click("Вставить");
        bot.settle();
        assert!(read().contains("icon: \"crown\""), "{}", read());
        // «В избранное» — значок на полке «★ Избранное».
        bot.click("В избранное");
        bot.settle();
        assert!(crate::editor::icon_pick::is_favourite("crown"));
        // Значку — с настройкой справа: размер, толщина, свой цвет.
        bot.add_block("Значок");
        bot.settle();
        bot.click("Толщина bold");
        {
            let look = bot.ui.icon_library_mut().look_mut();
            look.size = 40.0;
            look.color = Some([255, 0, 0]);
        }
        bot.click("Вставить");
        bot.settle();
        let t = read();
        assert!(
            t.contains("Icon(\"crown\")")
                && t.contains(".size(40)")
                && t.contains(".weight(bold)")
                && t.contains(".color(#FF0000)"),
            "{t}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Список «Шрифт»: шрифты темы первыми, файл без букв языка — в стороне, но
    /// нынешний шрифт есть всегда.
    #[test]
    fn font_list_keeps_fonts_of_the_language() {
        let data = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../engine-content/fonts/JetBrainsMono-Regular.ttf"
        ))
        .unwrap();
        let mono = std::sync::Arc::new(reyvec_ui::fonts::ProjectFont {
            name: "Mono".into(),
            families: vec!["JetBrains Mono".into()],
            data: std::sync::Arc::new(data),
        });
        let fonts = vec![mono];
        let theme = vec!["Inter".to_owned(), "Pixel".to_owned()];
        let (names, unfit) = super::font_choices(&theme, &fonts, "Helo", "Inter");
        assert_eq!(names, ["Inter", "Pixel", "Mono"]);
        assert!(unfit.is_empty());
        let (names, unfit) = super::font_choices(&theme, &fonts, "日本語", "Inter");
        assert_eq!(names, ["Inter", "Pixel"]);
        assert_eq!(unfit, ["Mono"]);
        let (names, _) = super::font_choices(&theme, &fonts, "日本語", "Mono");
        assert!(names.contains(&"Mono".to_owned()), "нынешний — всегда");
    }

    /// Тип текста: кнопки H1…C ставят `.look(h1)`, повторный щелчок снимает.
    #[test]
    fn text_type_buttons_set_the_look() {
        let dir = std::env::temp_dir().join(format!("reyvec-text-type-{}", std::process::id()));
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("Тип текста: Заголовок 1");
        bot.settle();
        assert!(read().contains(".look(h1)"), "{}", read());
        bot.click("Тип текста: Подпись");
        bot.settle();
        assert!(
            read().contains(".look(caption)") && !read().contains("h1"),
            "{}",
            read()
        );
        bot.click("Тип текста: Подпись");
        bot.settle();
        assert!(!read().contains(".look("), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.7: эффект по буквам ставится из «Эффект ▾» вокруг текста; в меню все эффекты
    /// разметки.
    #[test]
    fn letter_effect_by_mouse() {
        let tags: Vec<&str> = super::LETTER_FX.iter().map(|(t, _)| *t).collect();
        let all: Vec<&str> = reyvec_text::fx::ALL.iter().map(|k| k.tag()).collect();
        assert_eq!(tags, all);
        let dir = std::env::temp_dir().join(format!("reyvec-letter-fx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/fx")).unwrap();
        std::fs::write(
            dir.join("ui/fx/blesk.slang"),
            "float4 letter(float4 c, float2 p, float i, float t) { return c; }",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/fx/fon.slang"),
            "float4 effect(float2 uv, float2 s, float t) { return 1; }",
        )
        .unwrap();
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("Эффект");
        bot.click("Волна");
        bot.settle();
        assert!(read().contains("\"{wave}"), "{}", read());
        assert!(read().contains("{/wave}\""), "{}", read());
        // ТК.7б: свой эффект — файл с `letter`, живой фон в списке не нужен.
        bot.click("Эффект");
        assert!(!bot.all("Свой: blesk").is_empty());
        assert!(
            bot.all("Свой: fon").is_empty(),
            "живой фон — не эффект букв"
        );
        bot.click("Свой: blesk");
        bot.settle();
        assert!(read().contains("{fx=blesk}{wave}"), "{}", read());
        assert!(read().contains("{/wave}{/fx}"), "{}", read());
        // ТК.8: ссылка на экран — из «Ссылка ▾».
        bot.click("Ссылка");
        bot.click("Назад");
        bot.settle();
        assert!(read().contains("{a=back()}{fx=blesk}"), "{}", read());
        // Ссылки без черты — галочкой «черта» в разделе «Текст».
        bot.click("черта");
        bot.settle();
        assert!(read().contains(".link_line(false)"), "{}", read());
        // ТК.9: фуригана над всем текстом (ничего не выделено).
        bot.click("Фуригана");
        bot.settle();
        assert!(read().contains("{rb}"), "{}", read());
        assert!(read().contains("{/rb}{rt}чтение{/rt}"), "{}", read());
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert!(s.element(&[0]).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ТК.2: обводка, тень и свечение букв ставятся кнопками в разделе «Текст», толщина
    /// обводки меняется полем.
    #[test]
    fn text_outline_shadow_and_glow_by_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-text-fx-{}", std::process::id()));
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
        bot.add_block("Текст");
        bot.settle();
        bot.click("+ Обводка букв");
        bot.settle();
        assert!(read().contains(".text_outline(#000000, 2)"), "{}", read());
        let field = bot.numbers_right_of("Обводка", 0)[0].clone();
        bot.set_number(&field, 3.0);
        bot.settle();
        assert!(read().contains(".text_outline(#000000, 3)"), "{}", read());
        bot.click("+ Тень букв");
        bot.click("+ Свечение букв");
        bot.settle();
        assert!(
            read().contains(".text_shadow(#000000AA, 2, 2)"),
            "{}",
            read()
        );
        assert!(read().contains(".text_glow(#F5A54A, 4)"), "{}", read());
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        let fx = s.element(&[0]).expect("текст").text_fx;
        assert!(fx.outlines[0].is_some() && fx.shadow.is_some() && fx.glow.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СТ (разбор стилей): живой фон из `ui/fx/*.slang` выбирается мышью, как картинка.
    #[test]
    fn shader_fill_is_chosen_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-fx-fill-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/fx")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let fx = "float4 effect(float2 uv, float2 size, float time) { return float4(uv, 0, 1); }";
        std::fs::write(dir.join("ui/fx/a.slang"), fx).unwrap();
        std::fs::write(dir.join("ui/fx/b.slang"), fx).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить прямоугольник");
        bot.settle();
        bot.choose("цвет", "живой фон (шейдер)");
        bot.settle();
        assert!(read().contains(".background(shader(\"fx/"), "{}", read());
        let now = if read().contains("fx/a.slang") {
            "fx/a.slang"
        } else {
            "fx/b.slang"
        };
        let other = if now == "fx/a.slang" {
            "fx/b.slang"
        } else {
            "fx/a.slang"
        };
        bot.choose(now, other);
        bot.settle();
        assert!(
            read().contains(&format!(".background(shader(\"{other}\"))")),
            "{}",
            read()
        );
        // Пд.4: эффект с полки движка — по имени из его шапки, ползунки — из неё же.
        bot.choose(other, "Огонь (полка движка)");
        bot.settle();
        assert!(
            read().contains(".background(shader(\"engine:/fx/ogon.slang\"))"),
            "{}",
            read()
        );
        // «Высота» есть и у размера блока: ползунок огня — та, что ниже.
        let n = bot.all("Высота").len();
        let height = bot.numbers_right_of("Высота", n - 1);
        bot.set_number(&height[0], 1.2);
        bot.settle();
        assert!(
            read().contains(".background(shader(\"engine:/fx/ogon.slang\", height: 1.2))"),
            "{}",
            read()
        );
        bot.click("Как в эффекте");
        bot.settle();
        assert!(
            read().contains(".background(shader(\"engine:/fx/ogon.slang\"))"),
            "{}",
            read()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СП.2: толщина и строки текста, режим ширины, место сеткой 3×3 и «виден в игре»
    /// ставятся мышью, в файл — по модификатору, экран читает без ошибок.
    #[test]
    fn text_and_layout_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-sp2-{}", std::process::id()));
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
        bot.click("Добавить текст");
        bot.settle();
        for b in ["Жирный", "Строки по центру", "Место: сверху слева"]
        {
            bot.click(b);
            bot.settle();
        }
        // Нижний из двух списков «Авто» — высота.
        bot.choose("Авто", "Во всё");
        bot.settle();
        bot.click("виден");
        bot.settle();
        let src = read();
        for want in [
            ".weight(bold)",
            ".text_align(center)",
            ".align(top_left)",
            ".height(fill)",
            ".visible(false)",
        ] {
            assert!(src.contains(want), "нет «{want}» в файле:\n{src}");
        }
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        let el = s.element(&[0]).expect("текст");
        assert_eq!(el.weight, 700);
        assert!(!el.placement.visible);
        // Снова «Обычный» и «виден» убирают свои модификаторы, а не пишут новые.
        bot.click("Обычный");
        bot.settle();
        bot.click("виден");
        bot.settle();
        let src = read();
        assert!(
            !src.contains(".weight(") && !src.contains(".visible("),
            "{src}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// АН.1: готовые движения ставятся мышью — появление, отклик на наведение и
    /// нажатие, «Пульс»; экран читает их без ошибок, «▶ Показать» есть.
    #[test]
    fn ready_motions_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-an1-{}", std::process::id()));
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
        // «Движение» живёт в режиме «Анимация» (Роман, 2026-12-28), во «Виде» его нет.
        assert!(bot.all("подпрыгнуть при наведении").is_empty());
        bot.click("Анимация");
        bot.settle();
        // Из двух списков «Нет» нижний — «Внимание», он первым.
        bot.choose("Нет", "Пульс");
        bot.settle();
        bot.choose("Нет", "Выезд снизу");
        bot.settle();
        bot.click("подпрыгнуть при наведении");
        bot.settle();
        bot.click("сжаться при нажатии");
        bot.settle();
        bot.find("▶ Показать");
        bot.click("подсветка при наведении");
        bot.settle();
        // Вид кнопки из темы (СП.5) — снова в «Визуальном».
        bot.click("Визуальный");
        bot.settle();
        bot.choose("Как в теме", "Контур");
        bot.settle();
        bot.click("Анимация");
        bot.settle();
        let src = read();
        for want in [
            ".enter(bottom, 0.25)",
            ".hover { .offset(0, -4) }",
            ".pressed { .scale(0.96) }",
            ".animation(pulse, 1.2, repeat)",
            // `.transition` своя не нужна: у кнопки темы движка она уже есть.
            ".look(outlined)",
            ".state_layer(off)",
        ] {
            assert!(src.contains(want), "нет «{want}» в файле:\n{src}");
        }
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert!(s.element(&[0]).unwrap().look.motion.is_some());
        bot.click("подпрыгнуть при наведении");
        bot.settle();
        assert!(!read().contains(".hover"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Новый экран — прозрачный холст (Роман, 2026-12-09): строка «Холст» в дереве и
    /// щелчок по пустому холсту выбирают корень, справа — его свойства, отступ пишется
    /// в строку экрана; блок кладётся внутрь холста.
    #[test]
    fn new_screen_is_a_canvas_with_its_own_settings() {
        let dir = std::env::temp_dir().join(format!("reyvec-canvas-{}", std::process::id()));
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
        bot.settle();
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        assert!(
            read().contains("head {\n    theme(\"system:forge\")\n}"),
            "{}",
            read()
        );
        bot.click("Холст «Main»");
        bot.settle();
        bot.find("Холст");
        assert!(bot.all("Копия").is_empty(), "у холста нет копии");
        let field = bot.numbers_right_of("Отступ", 0)[0].clone();
        bot.set_number(&field, 32.0);
        bot.settle();
        assert!(
            read().contains("}.background(#00000000).padding(32)"),
            "{}",
            read()
        );
        // С выбранным холстом новый блок ложится в него.
        bot.click("Добавить прямоугольник");
        bot.settle();
        let (s, ..) = super::super::load(&dir.join("ui"), "new_screen.rui").expect("читается");
        assert_eq!(s.root().unwrap().children.len(), 1);
        // Строка «Холст» снова выбирает корень, после блока тоже.
        bot.click("Холст «Main»");
        bot.settle();
        assert_eq!(
            bot.ui.ui_screens().open.as_ref().unwrap().selected,
            Some(Vec::new())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
