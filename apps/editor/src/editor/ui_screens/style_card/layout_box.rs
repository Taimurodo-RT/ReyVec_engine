//! «Раскладка» одной плотной карточкой (Ир.7, по наброску Романа): вид раскладки
//! значками, ширина и высота с режимом и замком пропорций, крупная сетка места рядом с
//! рамкой отступов по сторонам, промежуток с «Авто» (раздвинуть по краям).

use super::*;
use reyvec_ui::model::Justify;

/// Вид раскладки (Ир.7): слово блока, значок Lucide, подпись.
const KIND_PICKS: [(&str, &str, &str); 4] = [
    ("Stack", "layers", "Дети: друг на друге (Stack)"),
    ("Grid", "layout-grid", "Дети: сеткой (Grid)"),
    ("Column", "rows-3", "Дети: столбцом (Column)"),
    ("Row", "columns-3", "Дети: строкой (Row)"),
];

/// Стороны отступа в порядке `.padding(верх, право, низ, лево)`: подпись поля.
const SIDES: [&str; 4] = [
    "Отступ сверху",
    "Отступ справа",
    "Отступ снизу",
    "Отступ слева",
];

/// Ширина поля числа в рамке отступов.
const SIDE_W: f32 = 44.0;

/// `.padding(…)` кратко: одно число, «верх-низ, лево-право» или все четыре.
pub(super) fn sides_text(p: [f32; 4]) -> String {
    let [t, r, b, l] = p.map(num);
    if t == r && r == b && b == l {
        t
    } else if t == b && r == l {
        format!("{t}, {r}")
    } else {
        format!("{t}, {r}, {b}, {l}")
    }
}

/// Слово `Kind` блока, если его можно поменять на другой вид раскладки.
pub(super) fn layout_word(kind: &Kind) -> Option<&'static str> {
    match kind {
        Kind::Stack => Some("Stack"),
        Kind::Grid { .. } => Some("Grid"),
        Kind::Column => Some("Column"),
        Kind::Row => Some("Row"),
        _ => None,
    }
}

impl Card<'_> {
    /// Вид раскладки четырьмя значками: щелчок меняет слово блока.
    pub(super) fn kind_row(&mut self, ui: &mut Ui, now: &str) {
        ui.horizontal(|ui| {
            Self::label(ui, "Дети");
            for (word, icon, label) in KIND_PICKS {
                if Self::pick_icon(ui, word == now, icon, label) {
                    self.edits.push((Edit::Kind(word), true));
                }
            }
        });
    }

    /// Ширина и высота (Ир.7): число, режим, а справа от ширины — замок пропорций.
    /// С замком новое число одной стороны меняет и другую в той же доле.
    pub(super) fn size_pair(&mut self, ui: &mut Ui, el: &Element, now: Option<[f32; 2]>) {
        let id = egui::Id::unique(("ui-size-lock", el.pos.line, el.pos.column));
        let locked = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        let px = |l: Len| match l {
            Len::Px(v) => Some(v),
            _ => None,
        };
        let have = [
            px(el.placement.width).or(now.map(|s| s[0])).unwrap_or(0.0),
            px(el.placement.height).or(now.map(|s| s[1])).unwrap_or(0.0),
        ];
        for (i, (label, name, len)) in [
            ("Ширина", "width", el.placement.width),
            ("Высота", "height", el.placement.height),
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                Self::label(ui, label);
                let mode = SizeMode::of(len);
                match (mode, len) {
                    (SizeMode::Own, Len::Px(v)) => {
                        if let Some((v, done)) = Self::number(ui, v, 0.0..=4000.0, "") {
                            let other = 1 - i;
                            let edit = if locked && have[i] > 0.0 && have[other] > 0.0 {
                                let o = (v * have[other] / have[i]).round();
                                if i == 0 {
                                    Edit::Size(Some(v), Some(o))
                                } else {
                                    Edit::Size(Some(o), Some(v))
                                }
                            } else {
                                Edit::Set(name, num(v))
                            };
                            self.edits.push((edit, done));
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
                            egui::Label::new(RichText::new(num(have[i].round())).color(MUTED)),
                        )
                        .on_hover_text("Сколько вышло сейчас");
                    }
                }
                crate::editor::widgets::combo(("ui-style-size", name))
                    .selected_text(mode.label())
                    .width(76.0)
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
                                        SizeMode::Own => Edit::Set(name, num(have[i].round())),
                                        SizeMode::Percent => Edit::Set(name, "50%".into()),
                                    },
                                    true,
                                ));
                            }
                        }
                    });
                self.chip(ui, name);
                if i == 0 {
                    let (icon, hint) = if locked {
                        ("lock", "Пропорции сохраняются: снять замок")
                    } else {
                        ("lock-open", "Сохранять пропорции ширины и высоты")
                    };
                    let r = named_icon(ui, icon, 20.0, hint, hint, true);
                    if locked {
                        ui.painter().rect_stroke(
                            r.rect,
                            RADIUS_S,
                            Stroke::new(1.0, ACCENT),
                            StrokeKind::Inside,
                        );
                    }
                    if r.on_hover_text(hint).clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(id, !locked));
                    }
                }
            });
        }
    }

    /// Крупная сетка места 3×3 с «Растянуть» слева и рамка отступов справа: число у
    /// каждой стороны, в середине — все стороны сразу.
    pub(super) fn place_and_padding(&mut self, ui: &mut Ui, place: &str, pad: [f32; 4]) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LABEL_W);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Место").color(TEXT_DIM));
                    self.chip(ui, "align");
                });
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for row in PLACE_GRID {
                    ui.horizontal(|ui| {
                        for (word, hint) in row {
                            let on = word == place;
                            let (rect, r) =
                                ui.allocate_exact_size(vec2(24.0, 18.0), Sense::click());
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
                            ui.painter().circle_filled(rect.center(), 3.0, fill);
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
                let stretch = place == "stretch";
                if ui
                    .add(
                        egui::Button::selectable(stretch, "Растянуть")
                            .min_size(vec2(3.0 * 24.0 + 6.0, 20.0)),
                    )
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
            });
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Отступ внутри").color(TEXT_DIM));
                    self.chip(ui, "padding");
                });
                let w = ui.available_width().min(3.0 * SIDE_W + 40.0);
                let (frame, _) = ui.allocate_exact_size(vec2(w, 86.0), Sense::hover());
                ui.painter().rect_stroke(
                    frame,
                    RADIUS_S,
                    Stroke::new(1.0, BORDER),
                    StrokeKind::Inside,
                );
                let c = frame.center();
                let field = |at: egui::Pos2| Rect::from_center_size(at, vec2(SIDE_W, 20.0));
                let inner = Rect::from_center_size(c, vec2(SIDE_W + 8.0, 26.0));
                ui.painter().rect_stroke(
                    inner,
                    RADIUS_S,
                    Stroke::new(1.0, MUTED.gamma_multiply(0.6)),
                    StrokeKind::Inside,
                );
                let dx = (w * 0.5 - SIDE_W * 0.5 - 4.0).max(SIDE_W);
                let places = [
                    pos2(c.x, frame.top() + 14.0),
                    pos2(c.x + dx, c.y),
                    pos2(c.x, frame.bottom() - 14.0),
                    pos2(c.x - dx, c.y),
                ];
                let mut new = None;
                for (i, at) in places.into_iter().enumerate() {
                    let mut v = pad[i];
                    let r = ui.put(
                        field(at),
                        egui::DragValue::new(&mut v).range(0.0..=400.0).speed(0.5),
                    );
                    let r = r.on_hover_text(SIDES[i]);
                    r.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::SpinButton, true, SIDES[i])
                    });
                    if r.changed() {
                        let mut p = pad;
                        p[i] = v;
                        new = Some((p, !r.dragged()));
                    }
                }
                // Середина: все стороны сразу (у разных — показано верхнее).
                let mut all = pad[0];
                let r = ui.put(
                    field(c),
                    egui::DragValue::new(&mut all).range(0.0..=400.0).speed(0.5),
                );
                let r = r.on_hover_text("Отступ со всех сторон");
                r.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Отступ со всех сторон")
                });
                if r.changed() {
                    new = Some(([all; 4], !r.dragged()));
                }
                if let Some((p, done)) = new {
                    self.edits.push((Edit::Set("padding", sides_text(p)), done));
                }
            });
        });
    }

    /// Промежуток между детьми и «Авто» (Ир.7): раздвинуть детей по краям, свободное
    /// место — поровну между ними (`justify: between` в скобках блока).
    pub(super) fn spacing_row(&mut self, ui: &mut Ui, spacing: f32, justify: Justify) {
        ui.horizontal(|ui| {
            Self::label(ui, "Промежуток");
            if let Some((v, done)) = Self::number(ui, spacing, 0.0..=400.0, "") {
                self.edits.push((Edit::Set("spacing", num(v)), done));
            }
            let auto = justify == Justify::Between;
            if ui
                .add(egui::Button::selectable(auto, "По краям").min_size(vec2(0.0, 22.0)))
                .on_hover_text(
                    "Раздвинуть детей по краям: свободное место поровну между ними \
                     (justify: between)",
                )
                .clicked()
            {
                self.edits.push((
                    Edit::Arg("justify", (!auto).then(|| "between".to_owned())),
                    true,
                ));
            }
            self.chip(ui, "spacing");
        });
    }
}
