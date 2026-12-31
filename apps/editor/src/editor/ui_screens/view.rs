//! Середина вкладки: строка вкладок, окно экрана, рамка с ручками, плавающая панель.

use super::*;
use crate::editor::menu;

/// Рамка выбранного блока на окне просмотра: где окно, пикселей окна на точку egui,
/// пикселей экрана 1920×1080 на пиксель окна, прямоугольник блока до поворота, поворот и
/// угол `.rotate` блока.
pub(super) struct FrameView {
    pub(super) rect: Rect,
    pub(super) ppp: f32,
    pub(super) k: f32,
    pub(super) block: [f32; 4],
    pub(super) turn: reyvec_ui::Turn,
    pub(super) degrees: f32,
}

/// Ручка поворота — над серединой верхней стороны, точек egui.
pub(super) const TURN_REACH: f32 = 26.0;

/// Ручки рамки выбранного блока (И.11з): восемь квадратиков меняют ширину и высоту,
/// кружок над верхней стороной поворачивает. Пока тянут — видна новая рамка и правка
/// для показа (вторая в ответе); когда отпустили — правки для файла (первая) (`.width`, `.height` в пикселях экрана 1920×1080 или
/// `.rotate` в градусах; с Shift поворот шагами по 15°).
pub(super) fn frame_handles(
    ui: &mut Ui,
    painter: &egui::Painter,
    v: FrameView,
    grab: &mut Option<Grab>,
) -> (Option<Vec<Edit>>, Option<Vec<Edit>>) {
    let FrameView {
        rect,
        ppp,
        k,
        block: r,
        turn,
        degrees,
    } = v;
    let to_ui = |p: [f32; 2]| {
        let q = reyvec_ui::turn_point(turn, p);
        pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
    };
    let to_local = |p: egui::Pos2| {
        reyvec_ui::unturn_point(turn, [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp])
    };
    let mid = [(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5];
    let center = to_ui(mid);
    let at = |sx: i8, sy: i8| {
        [
            mid[0] + f32::from(sx) * (r[2] - r[0]) * 0.5,
            mid[1] + f32::from(sy) * (r[3] - r[1]) * 0.5,
        ]
    };
    // Кружок поворота: от середины верхней стороны наружу (вверх в повёрнутой рамке).
    let top = to_ui(at(0, -1));
    let up = (top - center).normalized();
    let up = if up.is_finite() && up.length() > 0.5 {
        up
    } else {
        vec2(0.0, -1.0)
    };
    let knob = top + up * TURN_REACH;
    painter.line_segment([top, knob], Stroke::new(1.0, ACCENT));
    let pointer = ui.ctx().pointer_latest_pos();
    let mut handles: Vec<(Handle, egui::Pos2)> = Vec::new();
    for sy in -1..=1_i8 {
        for sx in -1..=1_i8 {
            if sx != 0 || sy != 0 {
                handles.push((Handle::Side(sx, sy), to_ui(at(sx, sy))));
            }
        }
    }
    handles.push((Handle::Turn, knob));
    let mut out = None;
    let mut now = None;
    for (h, c) in handles {
        let hit = Rect::from_center_size(c, vec2(12.0, 12.0));
        let id = ui.scope_id().with(("ui-frame", format!("{h:?}")));
        let resp = ui.interact(hit, id, Sense::drag());
        let label = match h {
            Handle::Turn => "Повернуть".to_owned(),
            Handle::Side(sx, sy) => format!("Размер {sx} {sy}"),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
        let hot = resp.hovered() || resp.dragged();
        if hot {
            ui.ctx().set_cursor_icon(match h {
                Handle::Turn => egui::CursorIcon::Alias,
                Handle::Side(0, _) => egui::CursorIcon::ResizeVertical,
                Handle::Side(_, 0) => egui::CursorIcon::ResizeHorizontal,
                Handle::Side(x, y) if x == y => egui::CursorIcon::ResizeNwSe,
                Handle::Side(..) => egui::CursorIcon::ResizeNeSw,
            });
        }
        let fill = if hot { ACCENT } else { Color32::WHITE };
        match h {
            Handle::Turn => {
                painter.circle(c, 4.5, fill, Stroke::new(1.5, ACCENT));
            }
            Handle::Side(..) => {
                painter.rect(
                    Rect::from_center_size(c, vec2(7.0, 7.0)),
                    1,
                    fill,
                    Stroke::new(1.5, ACCENT),
                    StrokeKind::Middle,
                );
            }
        }
        if resp.drag_started()
            && let Some(p) = pointer
        {
            let d = p - center;
            *grab = Some(Grab {
                handle: h,
                rect: r,
                turn,
                degrees,
                from_angle: d.y.atan2(d.x),
            });
        }
        let Some(g) = grab.filter(|g| g.handle == h) else {
            continue;
        };
        let Some(p) = pointer else {
            continue;
        };
        // Новая рамка, пока тянут, и правки, когда отпустили.
        match h {
            Handle::Turn => {
                let d = p - center;
                let mut deg = g.degrees + (d.y.atan2(d.x) - g.from_angle).to_degrees();
                let step = if ui.input(|i| i.modifiers.shift) {
                    15.0
                } else {
                    1.0
                };
                deg = (deg / step).round() * step;
                let deg = (deg + 180.0).rem_euclid(360.0) - 180.0;
                let extra = reyvec_ui::turn_about(deg - g.degrees, mid);
                let pts = [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|q| {
                    let q = reyvec_ui::turn_point(g.turn, q);
                    let q = reyvec_ui::turn_point(extra, q);
                    pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
                });
                painter.add(egui::Shape::closed_line(
                    pts.to_vec(),
                    Stroke::new(1.5, SELECT),
                ));
                painter.text(
                    knob + up * 14.0,
                    egui::Align2::CENTER_CENTER,
                    format!("{deg:.0}°"),
                    egui::FontId::proportional(FONT_SMALL),
                    SELECT,
                );
                let edit = vec![if deg.abs() < 0.5 {
                    Edit::Remove("rotate")
                } else {
                    Edit::Set("rotate", reyvec_ui::edit::number(deg))
                }];
                if resp.drag_stopped() {
                    *grab = None;
                    out = Some(edit);
                } else {
                    now = Some(edit);
                }
            }
            Handle::Side(sx, sy) => {
                let lp = to_local(p);
                let mut nr = g.rect;
                match sx {
                    -1 => nr[0] = lp[0].min(nr[2] - 1.0),
                    1 => nr[2] = lp[0].max(nr[0] + 1.0),
                    _ => {}
                }
                match sy {
                    -1 => nr[1] = lp[1].min(nr[3] - 1.0),
                    1 => nr[3] = lp[1].max(nr[1] + 1.0),
                    _ => {}
                }
                let pts = [
                    [nr[0], nr[1]],
                    [nr[2], nr[1]],
                    [nr[2], nr[3]],
                    [nr[0], nr[3]],
                ]
                .map(to_ui);
                painter.add(egui::Shape::closed_line(
                    pts.to_vec(),
                    Stroke::new(1.5, SELECT),
                ));
                let (w, h) = (((nr[2] - nr[0]) * k).round(), ((nr[3] - nr[1]) * k).round());
                painter.text(
                    to_ui([(nr[0] + nr[2]) * 0.5, nr[3]]) + vec2(0.0, 14.0),
                    egui::Align2::CENTER_CENTER,
                    format!("{w:.0} × {h:.0}"),
                    egui::FontId::proportional(FONT_SMALL),
                    SELECT,
                );
                let edit = vec![Edit::Size((sx != 0).then_some(w), (sy != 0).then_some(h))];
                if resp.drag_stopped() {
                    *grab = None;
                    out = Some(edit);
                } else {
                    now = Some(edit);
                }
            }
        }
    }
    if grab.is_some() && !ui.input(|i| i.pointer.any_down()) {
        *grab = None;
    }
    (out, now)
}

/// Кнопка-значок плавающей панели: рисунок `draw` в середине, название при наведении.
pub(super) fn tool_button(
    ui: &mut Ui,
    name: &str,
    hint: &str,
    enabled: bool,
    draw: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    draw(ui.painter(), rect.center(), color);
    r.on_hover_text(format!("{name}\n{hint}"))
}

/// Самая большая рамка со сторонами `size`, которая влезает в `area`, по центру.
/// `None` — без рамки (по окну).
pub(super) fn fit(area: Rect, size: Option<[f32; 2]>) -> Option<Rect> {
    let [w, h] = size?;
    let k = (area.width() / w).min(area.height() / h).max(0.0);
    Some(Rect::from_center_size(area.center(), vec2(w * k, h * k)))
}

/// Части `area` вокруг `inner`: сверху, снизу, слева, справа.
pub(super) fn margins(area: Rect, inner: Rect) -> [Rect; 4] {
    [
        Rect::from_min_max(area.min, pos2(area.right(), inner.top())),
        Rect::from_min_max(pos2(area.left(), inner.bottom()), area.max),
        Rect::from_min_max(
            pos2(area.left(), inner.top()),
            pos2(inner.left(), inner.bottom()),
        ),
        Rect::from_min_max(
            pos2(inner.right(), inner.top()),
            pos2(area.right(), inner.bottom()),
        ),
    ]
}

/// Сторона значка режима в строке вкладок.
pub(super) const MODE_BUTTON: f32 = 28.0;
/// Ширина узкой вкладки (первые буквы имени) и поля широкой.
const NARROW_TAB: f32 = 34.0;
const TAB_PAD: f32 = 8.0;

/// Режимы: что, название и пояснение при наведении.
const MODES: [(Mode, &str, &str); 3] = [
    (
        Mode::Visual,
        "Визуальный",
        "Экран мышью: рамки, ручки, библиотека блоков",
    ),
    (
        Mode::Text,
        "Текстовый",
        "Файл .rui текстом, рядом — экран по этому тексту",
    ),
    (
        Mode::Motion,
        "Анимация",
        "Движение экрана: появление, отклик, плавность у блока и у всей темы",
    ),
];

/// Первые две буквы имени файла узкой вкладки: «demo.rui · Main» → «De».
pub(super) fn tab_letters(name: &str) -> String {
    let mut it = name.chars().filter(|c| c.is_alphanumeric());
    let first = it.next().map(|c| c.to_uppercase().collect::<String>());
    let second = it.next().map(|c| c.to_lowercase().collect::<String>());
    format!(
        "{}{}",
        first.unwrap_or_default(),
        second.unwrap_or_default()
    )
}

/// Кнопка-значок режима: выбранная подсвечена, название и пояснение — при наведении.
fn mode_button(
    ui: &mut Ui,
    on: bool,
    name: &str,
    hint: &str,
    enabled: bool,
    draw: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(MODE_BUTTON, MODE_BUTTON), sense);
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if enabled && r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if on {
        ACCENT
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    draw(p, rect.center(), color);
    r.on_hover_text(format!("{name}\n{hint}"))
}

/// Значки режимов (Lucide): стрелка мыши, скобки кода, хлопушка анимации.
fn paint_mode(p: &egui::Painter, c: egui::Pos2, m: Mode, col: Color32) {
    let name = match m {
        Mode::Visual => "mouse-pointer-2",
        Mode::Text => "code-xml",
        Mode::Motion => "clapperboard",
    };
    crate::editor::icons::paint(p, c, name, col);
}

impl UiScreens {
    /// Вкладки открытых файлов: щелчок — показать, «×» или средняя кнопка — закрыть.
    pub(super) fn file_tabs(&mut self, ui: &mut Ui, bar: Rect) {
        let now = self.open.as_ref().map(|o| o.id);
        let (mut pick, mut shut) = (None, None);
        let tabs = self.tab_list();
        // Справа в конце строки — шестерёнка «Настройки просмотра» (И.11н).
        let gear_rect = Rect::from_center_size(
            pos2(bar.right() - GAP_L - ICON * 0.5, bar.center().y),
            vec2(ICON + 6.0, ICON + 6.0),
        );
        // Перед ней — режимы значками (И.11о, И.14а).
        let modes_w = if self.mode == Mode::Text {
            4.0 * MODE_BUTTON + 3.0 * 2.0
        } else {
            3.0 * MODE_BUTTON + 2.0 * 2.0
        };
        let modes = Rect::from_min_max(
            pos2(gear_rect.left() - GAP_M - modes_w, bar.top()),
            pos2(gear_rect.left() - GAP_M, bar.bottom()),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(modes)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| self.mode_switch(ui),
        );
        let strip = Rect::from_min_max(bar.min, pos2(modes.left() - GAP_M, bar.max.y));
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip.shrink2(vec2(GAP_L, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                if tabs.is_empty() {
                    ui.label(
                        RichText::new("Файл экрана не открыт: «Открыть» или «Создать» слева")
                            .color(MUTED),
                    );
                    return;
                }
                // Вкладки не помещаются — все, кроме видимой, сужаются до первых букв
                // имени, как закреплённые вкладки браузера (И.14а); имя — при наведении.
                let font = egui::FontId::proportional(FONT_BODY);
                let items: Vec<(u64, String, String)> = tabs
                    .iter()
                    .map(|(id, path, screen)| {
                        let file = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        // У вкладки — и экран, который в ней виден.
                        let name = match screen {
                            Some(c) => format!("{file} · {c}"),
                            None => file,
                        };
                        (*id, name, path.display().to_string())
                    })
                    .collect();
                // Записан ли файл вкладки (набранный текст пишется через миг после
                // последней буквы; с ошибкой — не пишется).
                let states: Vec<Saved> = tabs.iter().map(|(_, p, _)| self.saved(p)).collect();
                let wide = |ui: &Ui, name: &str| {
                    ui.painter()
                        .layout_no_wrap(name.to_owned(), font.clone(), TEXT)
                        .size()
                        .x
                        + TAB_PAD * 2.0
                        + SMALL_ICON
                        + GAP_S
                };
                let full: f32 = items.iter().map(|(_, n, _)| wide(ui, n) + GAP_S).sum();
                let room = ui.available_width();
                let narrow = full > room;
                // Узкие вкладки сжимаются ещё, если их очень много; видимая берёт остаток и
                // обрезает имя — строка вкладок никогда не залезает на значки режимов.
                let others = items.len().saturating_sub(1).max(1) as f32;
                let narrow_w = ((room * 0.5) / others - GAP_S).clamp(18.0, NARROW_TAB);
                let active_room =
                    room - (items.len().saturating_sub(1)) as f32 * (narrow_w + GAP_S) - GAP_S;
                ui.spacing_mut().item_spacing.x = GAP_S;
                for ((id, name, path), saved) in items.iter().zip(&states) {
                    let on = now == Some(*id);
                    let short = narrow && !on;
                    let w = if short {
                        narrow_w
                    } else if narrow {
                        wide(ui, name).min(active_room.max(60.0))
                    } else {
                        wide(ui, name)
                    };
                    let (rect, r) =
                        ui.allocate_exact_size(vec2(w, BAR_HEIGHT - 8.0), Sense::click());
                    r.widget_info(|| {
                        egui::WidgetInfo::selected(egui::Role::Button, true, on, name)
                    });
                    let p = ui.painter();
                    if on {
                        p.rect_filled(rect, RADIUS_S, SELECT_BG);
                    } else if r.hovered() {
                        p.rect_filled(rect, RADIUS_S, HOVER);
                    }
                    let color = if on { Color32::WHITE } else { TEXT_DIM };
                    let label = if short {
                        tab_letters(name)
                    } else {
                        name.clone()
                    };
                    let text_at = if short {
                        rect.center()
                    } else {
                        pos2(rect.left() + TAB_PAD, rect.center().y)
                    };
                    let align = if short {
                        egui::Align2::CENTER_CENTER
                    } else {
                        egui::Align2::LEFT_CENTER
                    };
                    // Имя не заходит на крестик и соседние вкладки.
                    let text_clip = if short {
                        rect
                    } else {
                        Rect::from_min_max(
                            rect.min,
                            pos2(rect.right() - TAB_PAD - SMALL_ICON - GAP_S, rect.bottom()),
                        )
                    };
                    p.with_clip_rect(text_clip)
                        .text(text_at, align, label, font.clone(), color);
                    let r = r.on_hover_text(format!("{name}\n{path}\n{}", saved.note()));
                    // Не записано — точка: оранжевая, пока ждёт записи, красная — ошибка.
                    let dot = saved.color();
                    if short && let Some(c) = dot {
                        p.circle_filled(rect.right_top() + vec2(-4.0, 4.0), 3.0, c);
                    }
                    if r.clicked() {
                        pick = Some(*id);
                    }
                    if r.middle_clicked() {
                        shut = Some(*id);
                    }
                    // Крестик у широкой вкладки; узкую закрывает средняя кнопка мыши.
                    if !short {
                        let x = Rect::from_center_size(
                            pos2(rect.right() - TAB_PAD - SMALL_ICON * 0.5, rect.center().y),
                            vec2(SMALL_ICON, SMALL_ICON),
                        );
                        let over = ui.rect_contains_pointer(x);
                        let close = match dot {
                            // Вместо крестика — точка, пока мышь не над ней (как в
                            // редакторах кода): видно сразу, что файл не записан.
                            Some(c) if !over => {
                                let r = ui.allocate_rect(x, Sense::click());
                                ui.painter().circle_filled(x.center(), 4.0, c);
                                r
                            }
                            _ => ui.put(x, |ui: &mut Ui| {
                                named_icon(
                                    ui,
                                    "x",
                                    SMALL_ICON,
                                    "Закрыть вкладку",
                                    saved.note(),
                                    true,
                                )
                            }),
                        };
                        if close.clicked() {
                            shut = Some(*id);
                        }
                    }
                }
            },
        );
        let gear = ui.put(gear_rect, |ui: &mut Ui| {
            named_icon(
                ui,
                "settings",
                ICON,
                "Настройки просмотра",
                "Окно игры, тема, язык, что позади экрана",
                true,
            )
        });
        if gear.clicked() {
            self.settings_open = !self.settings_open;
        }
        // Своё «открыто», а не общее всплывающее окно egui: выпадающие списки внутри
        // (размер окна, язык) открывают своё и закрыли бы шестерёнку. Закрывает щелчок
        // по самому редактору, а не по окну шестерёнки или её спискам.
        let mut open = self.settings_open;
        let shown = egui::Popup::from_response(&gear)
            .open_bool(&mut open)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                ui.set_min_width(320.0);
                self.settings(ui);
            });
        if let Some(r) = shown
            && !gear.clicked()
            && ui.input(|i| i.pointer.any_click())
            && let Some(at) = ui.input(|i| i.pointer.interact_pos())
            && !r.response.rect.contains(at)
            && ui
                .ctx()
                .layer_id_at(at)
                .is_none_or(|l| l.order != egui::Order::Foreground)
        {
            open = false;
        }
        self.settings_open = open;
        if let Some(id) = shut {
            self.close(id);
        } else if let Some(id) = pick {
            self.activate(id);
        }
    }

    /// Записан ли файл вкладки `path`: незаписанный текст есть только в текстовом поле.
    pub(super) fn saved(&self, path: &std::path::Path) -> Saved {
        match self.text.as_ref().filter(|t| t.path == path) {
            Some(t) if t.dirty() && t.error.is_some() => Saved::Error,
            Some(t) if t.dirty() || t.disk.other.is_some() => Saved::Pending,
            _ => Saved::Yes,
        }
    }

    /// Слой для видеокарты: экран, разложенный под окно просмотра `size` (пиксели).
    pub(crate) fn layer(&mut self, size: [f32; 2]) -> Option<Layer<'_>> {
        self.feed_sample();
        let open = self.open.as_mut()?;
        let screen = match self.preview.as_mut() {
            Some((_, p)) => p,
            None => open.screen.as_mut()?,
        };
        let now = Instant::now();
        let dt = open
            .drawn
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        open.drawn = Some(now);
        open.settled = !screen.advance(dt);
        open.size = Some(size);
        // Значки и SVG под увеличение лупы — чёткие, а не растянутые (Роман, 2026-12-13).
        screen.set_detail(if self.live.is_some() {
            1.0
        } else {
            open.lens.detail()
        });
        // В симуляции экран как в игре: «глаз» редактора ничего не прячет.
        screen.set_editor_hidden(if self.live.is_some() {
            HashSet::new()
        } else {
            open.hidden.clone()
        });
        // СЛ.4: выбран блок в слое — остальные слои бледнее (в симуляции — как в игре).
        let focus = open
            .selected
            .as_ref()
            .and_then(|p| p.first().copied())
            .filter(|&i| {
                self.live.is_none()
                    && screen
                        .root()
                        .and_then(|r| r.children.get(i))
                        .is_some_and(|c| c.layer_name.is_some())
            });
        screen.set_focus_layer(focus);
        let (draw, atlas) = screen.draw_with_atlas(size);
        // Ключ атласа — отметка его пикселей, а не сборка экрана: после правки блока
        // буквы те же, и видеокарта не загружает атлас заново (это и был рывок при
        // вставке). У атласа другой вкладки или пробного экрана отметка своя.
        let key = atlas.stamp();
        // В симуляции экран как в игре — во всё окно; в правке — с лупой холста.
        if open.lens.is_plain() || self.live.is_some() {
            return Some((draw, atlas, key));
        }
        open.lens.apply(draw, open.ppp, &mut self.lensed);
        Some((&self.lensed, atlas, key))
    }

    /// Пока тянут ручку рамки, в окне — экран с этой правкой (файл не пишется): блок
    /// растёт и поворачивается вместе с мышью.
    pub(super) fn show_preview(&mut self, now: Option<(Vec<Edit>, reyvec_ui::Pos)>) {
        let Some(open) = self.open.as_mut() else {
            self.preview = None;
            return;
        };
        let Some((edits, pos)) = now else {
            self.preview = None;
            return;
        };
        let Ok(text) = edit_text(&open.src, &edits, pos) else {
            return;
        };
        if self.preview.as_ref().is_some_and(|(t, _)| *t == text) {
            return;
        }
        let last = self.preview.as_mut().map(|(_, s)| s);
        let Ok((mut screen, ..)) = load_like(
            &open.dir,
            &open.file,
            Some(&text),
            open.screen.as_ref(),
            last,
        ) else {
            return;
        };
        if let Some(old) = &open.screen {
            screen.show(old.current());
        }
        // Появление экрана уже отыграно: виден он сам, а не начало анимации.
        for _ in 0..30 {
            if !screen.advance(0.1) {
                break;
            }
        }
        self.preview = Some((text, screen));
    }

    /// Переключатель режимов в строке вкладок: «Визуальный», «Текстовый», «Анимация».
    pub(super) fn mode_switch(&mut self, ui: &mut Ui) {
        let mut pick = None;
        ui.spacing_mut().item_spacing.x = 2.0;
        for (m, name, hint) in MODES {
            let on = self.mode == m;
            if mode_button(ui, on, name, hint, true, |p, c, col| {
                paint_mode(p, c, m, col)
            })
            .clicked()
            {
                pick = Some(m);
            }
        }
        if self.mode == Mode::Text
            && named_icon(
                ui,
                "arrow-left-right",
                SMALL_ICON,
                "Поменять местами текст и экран",
                "",
                true,
            )
            .clicked()
        {
            self.text_right = !self.text_right;
        }
        if let Some(m) = pick {
            self.set_mode(m);
        }
    }

    /// Сменить режим. В текстовом открывается текст файла видимой вкладки.
    pub(crate) fn set_mode(&mut self, m: Mode) {
        if self.mode == m {
            return;
        }
        self.mode = m;
        self.live = None;
        if let Some(o) = self.open.as_mut() {
            o.refocus = 45;
            o.refocus_at = None;
        }
        if m == Mode::Text {
            let path = self.open.as_ref().map(Self::path_of);
            if let Some(p) = path
                && self.text.as_ref().is_none_or(|t| t.path != p)
            {
                self.text = RuiText::open(&p).ok();
            }
        }
    }

    /// Окно просмотра: экран рисует движок, здесь — выбор щелчком и обводка. `ppp` —
    /// пикселей на точку интерфейса.
    /// Панель под холстом (И.11з): быстро добавить текст, кнопку, столбец,
    /// строку, прямоугольник (внутрь выбранного или после него). Копия, удаление и
    /// выравнивание — в панели справа и в меню блока (Роман, 2026-12-28: здесь они
    /// повторяли её). «Отменить» — общая кнопка в верхней полосе окна.
    pub(super) fn toolbar(&mut self, ui: &mut Ui, area: Rect) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let selected = open.selected.clone();
        let target = default_place(screen, selected.as_deref());
        const ADD: [(&str, &str, &str); 5] = [
            ("Text", "Текст", "Добавить текст"),
            ("Button", "Кнопка", "Добавить кнопку"),
            ("Column", "Столбец", "Добавить столбец"),
            ("Row", "Строка", "Добавить строку"),
            ("Rect", "Прямоугольник", "Добавить прямоугольник"),
        ];
        // Посередине полосы; если слева мешают кнопки формы окна — сразу за ними.
        let from = if shapes_fit(area) {
            area.left() + GAP_L + SHAPES_WIDTH + GAP_L
        } else {
            area.left()
        };
        let left = (area.center().x - TOOLS_WIDTH * 0.5).max(from);
        let bar = Rect::from_min_size(pos2(left, area.center().y - 21.0), vec2(TOOLS_WIDTH, 42.0));
        let mut ops = Vec::new();
        let hint = "Внутрь выбранного столбца или после выбранного блока";
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(GAP_M, 6.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (shape, lib, name) in ADD {
                    let r = tool_button(ui, name, hint, target.is_some(), |p, c, col| {
                        paint_shape(p, c, shape, col)
                    });
                    if r.clicked()
                        && let Some(place) = target
                        && let Some(b) = LIBRARY.iter().find(|b| b.name == lib)
                    {
                        ops.push(Op::Insert(place, b.text.to_owned()));
                    }
                }
            },
        );
        self.run(ops);
    }

    pub(crate) fn view(&mut self, ui: &mut Ui, view: Rect, ppp: f32) {
        self.feed_sample();
        // Пункт меню холста, выбранный в прошлом кадре (КМ.5).
        let cmd = ui.data(|d| d.get_temp::<CanvasCmd>(canvas_cmd_id()));
        if let Some(cmd) = cmd {
            ui.data_mut(|d| d.remove::<CanvasCmd>(canvas_cmd_id()));
            match cmd {
                CanvasCmd::Duplicate => self.remove_or_copy_chosen(false),
                CanvasCmd::Remove => self.remove_or_copy_chosen(true),
                CanvasCmd::Copy => self.copy_chosen(ui.ctx(), false),
                CanvasCmd::Cut => self.copy_chosen(ui.ctx(), true),
                CanvasCmd::Paste => menu::send_cmd(ui.ctx(), menu::TextCmd::Paste),
                CanvasCmd::CopyLook => self.copy_look(),
                CanvasCmd::PasteLook => self.paste_look(),
                CanvasCmd::NewLayer => self.add_layer(),
            }
        }
        let response = ui.allocate_rect(view, Sense::click_and_drag());
        if self.live.is_some() {
            self.live_input(ui, view, ppp, &response);
            return;
        }
        let Some(open) = self.open.as_mut() else {
            hint(ui, view, "В папке ui/ проекта нет файлов .rui");
            return;
        };
        // Лупа (круг 6): дальше всё считается в окне, каким оно было бы при этом масштабе
        // (`rect`, `ppp`), а рисуется и обрезается по настоящему окну `view`.
        open.ppp = ppp;
        lens_input(ui, &response, view, open);
        let (rect, ppp) = open.lens.virtual_view(view, ppp);
        let to_px = |p: egui::Pos2| [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp];
        let to_rect = |r: [f32; 4]| {
            Rect::from_min_max(
                pos2(rect.left() + r[0] / ppp, rect.top() + r[1] / ppp),
                pos2(rect.left() + r[2] / ppp, rect.top() + r[3] / ppp),
            )
        };
        let Some(screen) = open.screen.as_ref() else {
            if let Some(e) = &open.error {
                hint(ui, rect, e);
            }
            return;
        };
        // Спрятанные и закреплённые блоки щелчок проходит насквозь: выбирается тот, в
        // ком они лежат.
        let (hidden, locked) = (&open.hidden, &open.locked);
        // Щелчок по надписи кнопки выбирает саму кнопку: у неё рамка и ручки.
        let pick = |p: egui::Pos2| {
            pick_through(screen, to_px(p), hidden, locked).map(|p| own_block(screen, p))
        };
        open.hovered = response.hover_pos().and_then(pick);
        let mut jump_to = None;
        if response.clicked() {
            // С Ctrl или Shift щелчок добавляет блок к выбранным или убирает его (И.13и,
            // раунд 10: правила общего выбора редактора; на холсте порядка нет).
            let hit = response.interact_pointer_pos().and_then(pick);
            let how = crate::editor::select::how(ui);
            if how != crate::editor::select::How::Only {
                if let Some(p) = hit {
                    let mut list = chosen_list(&open.selected, &open.also);
                    crate::editor::select::click(&mut list, &mut open.anchor, p, how, &[]);
                    set_chosen(&mut open.selected, &mut open.also, list);
                }
            } else {
                open.anchor = hit.clone();
                // Пустое место холста — сам холст (корень экрана): его свойства справа.
                let on_canvas = response
                    .interact_pointer_pos()
                    .zip(screen.block_rect(&[]))
                    .is_some_and(|(p, r)| to_rect(r).contains(p));
                open.selected = hit.or_else(|| on_canvas.then(Vec::new));
                open.also.clear();
            }
            // В текстовом режиме выбранный блок виден и в тексте (И.11о).
            jump_to = open
                .selected
                .as_ref()
                .and_then(|p| screen.element(p))
                .filter(|e| e.pos.file == 0)
                .map(|e| (Self::path_of(open), e.pos.line));
            if let Some(p) = &open.selected {
                // Ветки до выбранного блока раскрыты.
                for n in 1..p.len() {
                    open.closed.remove(&p[..n]);
                }
            }
        }
        // Правый щелчок (КМ.5): блок под мышью выбирается (если он не среди выбранных) и
        // открывается его меню; по пустому месту холста — меню холста.
        if menu::right_clicked(&response) {
            let hit = response.interact_pointer_pos().and_then(pick);
            let chosen = hit
                .as_ref()
                .is_some_and(|p| open.selected.as_ref() == Some(p) || open.also.contains(p));
            if !chosen {
                let on_canvas = response
                    .interact_pointer_pos()
                    .zip(screen.block_rect(&[]))
                    .is_some_and(|(p, r)| to_rect(r).contains(p));
                open.selected = hit.or_else(|| on_canvas.then(Vec::new));
                open.also.clear();
            }
        }
        let block = open
            .selected
            .as_ref()
            .filter(|p| !p.is_empty())
            .and_then(|p| screen.element(p))
            .map(|e| e.pos.file == 0);
        // «Новый слой» (проверка Г.3): только у экрана из своего файла.
        let root_own = screen.root().is_some_and(|r| r.pos.file == 0);
        let mut picked = None;
        let mut focus = false;
        menu::show(&response, |m| {
            if let Some(own) = block {
                if m.item("scan-search", "Фокус")
                    .hint("Крупно посередине окна (или двойной щелчок)")
                    .clicked()
                {
                    focus = true;
                }
                m.separator();
                if m.item("copy-plus", "Копия рядом").enabled(own).clicked() {
                    picked = Some(CanvasCmd::Duplicate);
                }
                if m.item("copy", "Копировать").key("Ctrl+C").clicked() {
                    picked = Some(CanvasCmd::Copy);
                }
                if m.item("scissors", "Вырезать")
                    .key("Ctrl+X")
                    .enabled(own)
                    .clicked()
                {
                    picked = Some(CanvasCmd::Cut);
                }
            }
            if m.item("clipboard-paste", "Вставить")
                .key("Ctrl+V")
                .hint("Внутрь выбранного столбца или после выбранного блока")
                .clicked()
            {
                picked = Some(CanvasCmd::Paste);
            }
            if root_own {
                m.separator();
                if m.item("layers", "Новый слой")
                    .hint("Слой поверх прежних: холст на всё окно (СЛ)")
                    .clicked()
                {
                    picked = Some(CanvasCmd::NewLayer);
                }
            }
            if let Some(own) = block {
                m.separator();
                look_items(m, own, &mut picked);
                m.separator();
                if m.item("trash", "Удалить")
                    .key("Delete")
                    .enabled(own)
                    .danger()
                    .hint("Блок со всем, что внутри (можно отменить)")
                    .clicked()
                {
                    picked = Some(CanvasCmd::Remove);
                }
            }
        });
        if focus {
            open.flash = Some(Instant::now() + FLASH);
        }
        if let Some(cmd) = picked {
            ui.data_mut(|d| d.insert_temp(canvas_cmd_id(), cmd));
            ui.ctx().request_repaint();
        }
        // Двойной щелчок по блоку — «Фокус» на нём (как двойной щелчок в дереве).
        if response.clicked()
            && let Some(p) = open.selected.as_ref()
            && lens::double_click(ui.ctx(), p)
        {
            open.flash = Some(Instant::now() + FLASH);
        }
        // «Фокус» (двойной щелчок здесь или в дереве, пункт меню дерева): лупа едет к
        // выбранному блоку.
        if open.flash.is_some() && open.flash != open.lens_for {
            open.lens_for = open.flash;
            if let Some(r) = open.selected.as_ref().and_then(|p| screen.block_rect(p)) {
                open.lens_to = Some(lens::Lens::focus(view, open.ppp, r));
                ui.ctx().request_repaint();
            }
        }
        // Режим сменили: окно холста другое (в «Текстовом» — половина), и приближенный
        // выбранный блок уехал бы с середины. Лупа как есть — экран и так виден весь.
        if open.refocus > 0 {
            open.refocus -= 1;
            ui.ctx().request_repaint();
            // Экран раскладывается под новое окно не сразу: пока режим свежий, лупа
            // едет за блоком каждый раз, когда его место поменялось.
            let now = open
                .selected
                .as_ref()
                .filter(|p| !p.is_empty())
                .and_then(|p| screen.block_rect(p))
                .filter(|_| !open.lens.is_plain() || open.lens_to.is_some());
            if let Some(r) = now
                && open.refocus_at != Some(r)
            {
                open.refocus_at = Some(r);
                let scale = open.lens_to.map_or(open.lens.scale, |l| l.scale);
                let base = lens::Lens {
                    scale,
                    pan: open.lens.pan,
                };
                open.lens_to = Some(base.center_on(view, open.ppp, r));
            }
        }
        // Рамка выбора (раунд 10): тянут по пустому месту — выбрать блоки внутри.
        let empty = |p: egui::Pos2| pick(p).is_none();
        if let Some(done) = open.marquee.update(&response, empty, &ui.painter_at(view)) {
            let a = to_px(done.min);
            let b = to_px(done.max);
            let hit = blocks_inside(screen, [a[0], a[1], b[0], b[1]], hidden, locked);
            let mut list = chosen_list(&open.selected, &open.also);
            crate::editor::select::add_all(&mut list, hit, crate::editor::select::how(ui));
            set_chosen(&mut open.selected, &mut open.also, list);
        }
        if open.marquee.active() {
            ui.ctx().request_repaint();
        }
        // Блок тащат с экрана; бросают на блок (внутрь столбца, перед или после) или на
        // пустое место (в конец экрана).
        // Блок — тот, где нажали, а не где мышь, когда сдвиг стал перетаскиванием.
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
                .and_then(pick)
                .map(|p| own_block(screen, p))
        {
            // Свободный блок (`.free`, круг 6) тащится куда угодно; с Ctrl — бросается
            // внутрь контейнера под мышью. Остальные — как раньше, в раскладку.
            match screen
                .element(&p)
                .filter(|e| e.pos.file == 0)
                .and_then(|e| e.placement.free)
            {
                Some(xy) => {
                    open.selected = Some(p.clone());
                    open.also.clear();
                    open.free_drag = Some((p, xy, egui::Vec2::ZERO));
                }
                None => response.dnd_set_drag_payload(Dragged::Block(p)),
            }
        }
        let pointer = ui.ctx().pointer_latest_pos();
        let drop_at = |p: egui::Pos2| -> Option<(Place, Rect, Zone)> {
            match screen.block_at(to_px(p)).map(|p| own_block(screen, p)) {
                Some(path) if !path.is_empty() => {
                    let el = screen.element(&path)?;
                    let r = to_rect(screen.block_rect(&path)?);
                    let z = zone(r, p.y, is_container(el));
                    Some((z.place(el), r, z))
                }
                _ => {
                    let root = screen.root()?;
                    Some((Zone::Inside.place(root), rect, Zone::Inside))
                }
            }
        };
        let mut ops = Vec::new();
        if response.dnd_hover_payload::<Dragged>().is_some()
            && let Some((_, r, z)) = pointer.and_then(drop_at)
        {
            mark(&ui.painter_at(view), r, z);
        }
        if let Some(d) = response.dnd_release_payload::<Dragged>()
            && let Some((place, ..)) = pointer.and_then(drop_at)
        {
            ops.push(op_for(&d, place));
        }
        let painter = ui.painter_at(view);
        // Углы рамки блока на окне редактора: с поворотом (И.11ж) рамка повёрнута.
        let corners = |r: [f32; 4], t: reyvec_ui::Turn| {
            [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]].map(|p| {
                let q = reyvec_ui::turn_point(t, p);
                pos2(rect.left() + q[0] / ppp, rect.top() + q[1] / ppp)
            })
        };
        let outline = |pts: [egui::Pos2; 4], stroke: Stroke| {
            painter.add(egui::Shape::closed_line(pts.to_vec(), stroke));
        };
        // Блок, который тащат по экрану (И.11м), едет за мышью полупрозрачной копией рамки:
        // видно, что и куда несут; место в раскладке — по синей черте.
        if let Some(d) = egui::DragAndDrop::payload::<Dragged>(ui.ctx())
            && let Dragged::Block(p) = d.as_ref()
            && let (Some(at), Some(from)) = (pointer, ui.input(|i| i.pointer.press_origin()))
            && view.contains(from)
            && let Some((r, t)) = screen.block_frame(p)
        {
            let shift = at - from;
            let pts = corners(r, t).map(|q| q + shift);
            painter.add(egui::Shape::convex_polygon(
                pts.to_vec(),
                SELECT.gamma_multiply(0.2),
                Stroke::new(1.5, SELECT),
            ));
        }
        if let Some((r, t)) = open.hovered.as_ref().and_then(|p| screen.block_frame(p))
            && open.hovered != open.selected
        {
            outline(corners(r, t), Stroke::new(1.0, SELECT.gamma_multiply(0.6)));
        }
        // Край холста пунктиром: холст прозрачный, а граница окна игры видна всегда.
        // Пустой холст подсказывает, как положить первый блок.
        if let Some(r) = screen.block_rect(&[]).map(to_rect) {
            let edge = Stroke::new(1.0, MUTED.gamma_multiply(0.7));
            let c = [
                r.left_top(),
                r.right_top(),
                r.right_bottom(),
                r.left_bottom(),
            ];
            for i in 0..4 {
                painter.extend(egui::Shape::dashed_line(
                    &[c[i], c[(i + 1) % 4]],
                    edge,
                    6.0,
                    4.0,
                ));
            }
            if screen.root().is_some_and(|e| e.children.is_empty()) {
                let font = egui::FontId::proportional(FONT_BODY);
                painter.text(
                    r.center() - vec2(0.0, 11.0),
                    egui::Align2::CENTER_CENTER,
                    "Пустой холст",
                    egui::FontId::proportional(FONT_HEADING),
                    TEXT_DIM,
                );
                painter.text(
                    r.center() + vec2(0.0, 12.0),
                    egui::Align2::CENTER_CENTER,
                    "Перетащите блок из «+» (Добавить блок) сюда или щёлкните его там",
                    font,
                    MUTED,
                );
            }
        }
        for p in &open.also {
            if let Some((r, t)) = screen.block_frame(p) {
                outline(corners(r, t), Stroke::new(2.0, ACCENT));
            }
        }
        let mut frame_edit: Option<(Vec<Edit>, reyvec_ui::Pos)> = None;
        let mut frame_now: Option<(Vec<Edit>, reyvec_ui::Pos)> = None;
        if let Some(path) = open.selected.clone()
            && let Some((r, t)) = screen.block_frame(&path)
        {
            outline(corners(r, t), Stroke::new(2.0, ACCENT));
            // «Фокус»: рамка мигает, пока не выйдет время.
            if let Some(until) = open.flash {
                let left = until
                    .saturating_duration_since(Instant::now())
                    .as_secs_f32();
                if left > 0.0 {
                    let pulse = (left * 10.0).sin().abs();
                    let grow = (3.0 + 3.0 * pulse) * ppp;
                    outline(
                        corners([r[0] - grow, r[1] - grow, r[2] + grow, r[3] + grow], t),
                        Stroke::new(2.0, SELECT.gamma_multiply(0.4 + 0.6 * pulse)),
                    );
                    ui.ctx().request_repaint();
                } else {
                    open.flash = None;
                }
            }
            // Ручки размера и поворота (И.11з): у своего блока этого файла, не у надписи
            // кнопки и не у закреплённого.
            let el = screen.element(&path);
            let can = el.is_some_and(|e| e.pos.file == 0)
                && !path.is_empty()
                && !inside_button(screen, &path)
                && !(1..=path.len()).any(|n| open.locked.contains(&path[..n]));
            if can && let Some(el) = el {
                let k = points_per_px(screen);
                let (done, now) = frame_handles(
                    ui,
                    &painter,
                    FrameView {
                        rect,
                        ppp,
                        k,
                        block: r,
                        turn: t,
                        degrees: el.look.rotate,
                    },
                    &mut open.grab,
                );
                frame_edit = done.map(|e| (e, el.pos));
                frame_now = now.map(|e| (e, el.pos));
            }
        }
        // Свободный блок едет за мышью (показом, файл пишется, когда отпустят); с Ctrl
        // синяя черта показывает, в какой контейнер он ляжет.
        if let Some((path, from, last)) = open.free_drag.clone()
            && let Some(el) = screen.element(&path)
            && let Some(block) = screen.block_rect(&path)
        {
            let k = points_per_px(screen);
            // В кадре, где отпустили, начала нажатия уже нет: тогда — прошлый сдвиг.
            let moved = ui
                .input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()))
                .map_or(last, |(a, b)| (b - a) * ppp);
            if let Some(d) = open.free_drag.as_mut() {
                d.2 = moved;
            }
            let xy = [from[0] + moved.x * k, from[1] + moved.y * k];
            let ctrl = ui.input(|i| i.modifiers.command);
            let target = pointer.filter(|_| ctrl).and_then(|p| {
                let t = screen.block_at(to_px(p)).map(|t| own_block(screen, t))?;
                if t.is_empty() || t.starts_with(&path) {
                    return None;
                }
                let tel = screen.element(&t)?;
                let r = to_rect(screen.block_rect(&t)?);
                let z = zone(r, p.y, is_container(tel));
                let parent = if z == Zone::Inside {
                    t.clone()
                } else {
                    t[..t.len() - 1].to_vec()
                };
                let pr = screen.block_rect(&parent)?;
                let at = [
                    (block[0] + moved.x - pr[0]) * k,
                    (block[1] + moved.y - pr[1]) * k,
                ];
                Some((z.place(tel), r, z, at))
            });
            if let Some((_, r, z, _)) = target {
                mark(&painter, r, z);
            }
            if response.drag_stopped() {
                open.free_drag = None;
                match target {
                    Some((place, _, _, at)) => ops.push(Op::MoveFree(path, place, at)),
                    None => {
                        frame_edit =
                            Some((vec![Edit::Set("free", free_args(xy[0], xy[1]))], el.pos));
                    }
                }
            } else if response.dragged() {
                frame_now = Some((vec![Edit::Set("free", free_args(xy[0], xy[1]))], el.pos));
            } else {
                open.free_drag = None;
            }
        }
        if let Some(e) = &open.error {
            let bar = Rect::from_min_size(view.min, vec2(view.width(), ERROR_BAR));
            painter.rect_filled(bar, 0, Color32::from_rgba_unmultiplied(60, 16, 16, 230));
            painter.text(
                bar.left_center() + vec2(GAP_L, 0.0),
                egui::Align2::LEFT_CENTER,
                e,
                egui::FontId::proportional(FONT_BODY),
                BAD,
            );
        }
        self.run(ops);
        if let Some((edits, pos)) = frame_edit {
            self.preview = None;
            self.apply_many(&edits, pos);
        }
        self.show_preview(frame_now);
        if let Some((path, line)) = jump_to
            && let Some(t) = self.text.as_mut().filter(|t| t.path == path)
        {
            t.go_line(line);
        }
        self.paint_gaps(ui, &ui.painter_at(view), rect, ppp);
        if self.mode == Mode::Visual {
            self.clipboard_keys(ui.ctx());
            // Кнопки сверху встают под полосу ошибки: поверх неё текст не прочитать.
            let mut free = view;
            if self.open.as_ref().is_some_and(|o| o.error.is_some()) {
                free.min.y += ERROR_BAR;
            }
            self.lens_badge(ui, free);
            let strip = self.tools;
            if let Some(strip) = strip {
                self.toolbar(ui, strip);
            }
            // Карточка быстрых настроек у выбранного блока (Роман, 2026-12-28).
            self.quick_card(ui, free);
            // Форма окна — слева в той же полосе; в узком окне — над холстом.
            match strip.filter(|s| shapes_fit(*s)) {
                Some(strip) => self.shape_bar(
                    ui,
                    Rect::from_center_size(strip.center(), vec2(strip.width(), 24.0 + 2.0 * GAP_L)),
                ),
                None => self.shape_bar(ui, free),
            }
        } else if self.mode == Mode::Motion {
            let mut free = view;
            if self.open.as_ref().is_some_and(|o| o.error.is_some()) {
                free.min.y += ERROR_BAR;
            }
            self.lens_badge(ui, free);
            if let Some(strip) = self.tools {
                self.motion_bar(ui, strip);
            }
        }
    }
}

/// Ширина кнопок панели инструментов: 13 кнопок, промежутки, две черты и поля.
const TOOLS_WIDTH: f32 = 5.0 * 30.0 + 4.0 * 2.0 + 2.0 * GAP_M + 4.0;
/// Ширина кнопок формы окна.
const SHAPES_WIDTH: f32 = 260.0;

/// Помещаются ли в полосу под холстом и инструменты, и кнопки формы окна.
fn shapes_fit(strip: Rect) -> bool {
    strip.width() >= SHAPES_WIDTH + TOOLS_WIDTH + 3.0 * GAP_L
}

/// Высота полосы ошибки над холстом.
const ERROR_BAR: f32 = 28.0;

/// Мышь и клавиши лупы холста: Ctrl+колесо — крупнее и мельче вокруг мыши, колесо —
/// сдвиг (с Shift — вбок), средняя кнопка тянет экран, Ctrl + «+» / «−» / «0» — шаг
/// крупнее, мельче, как было. Плавный переход «Фокуса» — тоже здесь.
fn lens_input(ui: &Ui, response: &egui::Response, view: Rect, open: &mut Open) {
    if let Some(to) = open.lens_to {
        if open.lens.ease_to(to) {
            open.lens_to = None;
        } else {
            ui.ctx().request_repaint();
        }
    }
    let typing = ui.ctx().egui_wants_keyboard_input();
    let hovered = response.hovered();
    // Ctrl + «+» и «−» без лупы увеличили бы весь редактор (так делает egui): над
    // холстом и пока экран увеличен они — лупа.
    let ours = !typing && (hovered || response.has_focus() || !open.lens.is_plain());
    let (zoom, scroll, shift, keys) = ui.ctx().input_mut(|i| {
        let mut keys = (false, false, false);
        if ours {
            keys = (
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Plus)
                    | i.consume_key(egui::Modifiers::COMMAND, egui::Key::Equals),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Minus),
                i.consume_key(egui::Modifiers::COMMAND, egui::Key::Num0),
            );
        }
        let scroll = if hovered {
            std::mem::take(&mut i.smooth_scroll_delta)
        } else {
            egui::Vec2::ZERO
        };
        (i.zoom_delta(), scroll, i.modifiers.shift, keys)
    });
    let mut moved = false;
    if hovered
        && zoom != 1.0
        && let Some(at) = response.hover_pos()
    {
        open.lens.zoom_at(view, at, zoom);
        moved = true;
    }
    if scroll != egui::Vec2::ZERO {
        // Колесо мыши двигает по вертикали; с Shift — по горизонтали.
        open.lens.pan += if shift && scroll.x == 0.0 {
            egui::vec2(scroll.y, 0.0)
        } else {
            scroll
        };
        moved = true;
    }
    if response.dragged_by(egui::PointerButton::Middle) {
        open.lens.pan += response.drag_delta();
        moved = true;
    }
    if keys.0 {
        open.lens.zoom_in(view);
        moved = true;
    }
    if keys.1 {
        open.lens.zoom_out(view);
        moved = true;
    }
    if keys.2 {
        open.lens = lens::Lens::default();
        moved = true;
    }
    if moved {
        // Сам двигает — плавный «Фокус» больше не тянет.
        open.lens_to = None;
    }
}

/// Формы окна игры для кнопок над холстом (Ад.2): название, подсказка и номер в
/// [`super::FRAMES`].
const SHAPES: [(&str, &str, usize); 4] = [
    (
        "Широкое",
        "Окно 21:9 — 2560×1080: window.wide, .when(wide)",
        4,
    ),
    ("Обычное", "Окно 16:9 — 1920×1080", 1),
    (
        "Узкое",
        "Окно 4:3 — 1024×768: window.narrow, .when(narrow)",
        3,
    ),
    (
        "Стоя",
        "Телефон стоя — 1080×2340: window.portrait и narrow",
        6,
    ),
];

impl UiScreens {
    /// Кнопки формы окна в левом верхнем углу холста (Ад.2): тот же выбор, что
    /// «Окно игры» в настройках просмотра, — посмотреть, как экран перестраивается.
    fn shape_bar(&mut self, ui: &mut Ui, view: Rect) {
        let at = Rect::from_min_size(
            pos2(view.left() + GAP_L, view.top() + GAP_L),
            vec2(320.0, 24.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at));
        // Подложка: под кнопками бывает верхняя полоса игры, и надписи сливались.
        let back = egui::Frame::NONE
            .fill(PANEL.gamma_multiply(0.9))
            .corner_radius(RADIUS_S);
        back.show(&mut child, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (name, hint, index) in SHAPES {
                    let on = self.custom_frame.is_none() && self.frame == index;
                    let r = ui
                        .selectable_label(on, RichText::new(name).size(FONT_SMALL))
                        .on_hover_text(hint);
                    if r.clicked() {
                        self.custom_frame = None;
                        self.frame = if on { 0 } else { index };
                    }
                }
            });
        });
    }

    /// Значок лупы в правом верхнем углу окна, пока экран не «как есть»: сколько
    /// процентов; щелчок — вернуть во всё окно.
    fn lens_badge(&mut self, ui: &mut Ui, view: Rect) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if open.lens.is_plain() && open.lens_to.is_none() {
            return;
        }
        let text = format!("{:.0}%", open.lens.scale * 100.0);
        let size = vec2(64.0, 24.0);
        let at = Rect::from_min_size(
            pos2(view.right() - size.x - GAP_L, view.top() + GAP_L),
            size,
        );
        let r = ui
            .put(
                at,
                egui::Button::new(RichText::new(text).size(FONT_SMALL)).corner_radius(6),
            )
            .on_hover_text(
                "Лупа: Ctrl+колесо — крупнее/мельче, колесо и средняя кнопка — сдвиг. \
                 Щелчок или Ctrl+0 — экран во всё окно",
            );
        if r.clicked() {
            open.lens_to = Some(lens::Lens::default());
            open.lens_for = open.flash;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ошибка экрана — полосой сверху холста: кнопки формы окна встают под неё.
    #[test]
    fn tools_do_not_cover_the_screen_or_the_error() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-shape-error-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Text(\"Раз\")\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.select_ui("Text «Раз»");
        bot.click("Раз");
        bot.type_text("А{zap}");
        let error = bot.widgets.iter().find(|w| w.value.contains("{zap}"));
        assert!(error.is_some(), "ошибка видна слева над деревом");
        let canvas = bot.ui.viewport().expect("холст");
        let error = Rect::from_min_size(canvas.min, vec2(canvas.width(), ERROR_BAR));
        let shape = bot.find("Обычное").rect;
        assert!(!error.intersects(shape), "{error:?} {shape:?}");
        // Инструменты — под холстом: низ экрана игры ничем не закрыт.
        let tool = bot.find("Добавить кнопку").rect;
        assert!(tool.top() >= canvas.bottom(), "{canvas:?} {tool:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Ад.2: кнопки формы окна над холстом — экран перестраивается по `window.narrow`.
    #[test]
    fn shape_buttons_rebuild_the_screen() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-shape-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    if window.narrow { Text(\"Узко\") } else { Text(\"Просторно\") }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.click("Обычное");
        bot.settle();
        let shown = |bot: &Bot| {
            bot.ui
                .ui_screens()
                .shown_value("window.narrow")
                .map(|v| format!("{v:?}"))
        };
        assert_eq!(shown(&bot).as_deref(), Some("Name(\"false\")"));
        bot.click("Узкое");
        bot.settle();
        assert_eq!(shown(&bot).as_deref(), Some("Name(\"true\")"));
        bot.click("Широкое");
        bot.settle();
        assert_eq!(
            bot.ui
                .ui_screens()
                .shown_value("window.wide")
                .map(|v| format!("{v:?}"))
                .as_deref(),
            Some("Name(\"true\")")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Лупа мышью (круг 6): двойной щелчок в дереве — блок крупно посередине окна,
    /// щелчок по увеличенному экрану выбирает тот блок, что под мышью, видеокарта
    /// получает увеличенный рисунок, Ctrl+0 — как было, Ctrl+колесо — крупнее.
    #[test]
    fn lens_focus_click_and_zoom_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        use egui::{Event, Modifiers, PointerButton};
        let dir = std::env::temp_dir().join(format!("reyvec-lens-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Column {\n        Text(\"Один\")\n        Text(\"Два\")\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Два»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        // Двойной щелчок по строке дерева.
        let row = bot
            .all("Text «Два»")
            .into_iter()
            .next()
            .expect("строка дерева")
            .rect
            .center();
        bot.frame(vec![Event::PointerMoved(row)]);
        for _ in 0..2 {
            for pressed in [true, false] {
                bot.frame(vec![Event::PointerButton {
                    pos: row,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
        }
        for _ in 0..60 {
            bot.frame(vec![]);
        }
        let view = bot.ui.viewport().expect("окно просмотра");
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(open.selected, Some(vec![0, 1]));
        assert!(
            open.lens.scale > 1.5,
            "{:?} flash {:?} for {:?} to {:?}",
            open.lens,
            open.flash,
            open.lens_for,
            open.lens_to
        );
        assert!(open.lens_to.is_none(), "лупа доехала");
        let screen = open.screen.as_ref().unwrap();
        let block = screen.block_rect(&[0, 1]).unwrap();
        let (r, ppp) = open.lens.virtual_view(view, open.ppp);
        let mid = pos2(
            r.min.x + (block[0] + block[2]) * 0.5 / ppp,
            r.min.y + (block[1] + block[3]) * 0.5 / ppp,
        );
        assert!(
            (mid - view.center()).length() < 1.0,
            "{mid:?} {:?}",
            view.center()
        );
        // Смена режима (Роман, 2026-12-28): окно холста другое, а приближенный блок
        // снова посередине — в «Текстовом», «Анимации» и обратно в «Визуальном».
        for mode in ["Текстовый", "Анимация", "Визуальный"] {
            bot.click(mode);
            for _ in 0..60 {
                bot.frame(vec![]);
            }
            let view = bot.ui.viewport().expect("окно просмотра");
            let open = bot.ui.ui_screens().open.as_ref().unwrap();
            let screen = open.screen.as_ref().unwrap();
            let block = screen.block_rect(&[0, 1]).unwrap();
            let (r, ppp) = open.lens.virtual_view(view, open.ppp);
            let mid = pos2(
                r.min.x + (block[0] + block[2]) * 0.5 / ppp,
                r.min.y + (block[1] + block[3]) * 0.5 / ppp,
            );
            assert!(
                (mid - view.center()).length() < 1.5,
                "{mode}: {mid:?} {:?} {:?} {:?} {}",
                view.center(),
                open.lens,
                open.selected,
                open.refocus
            );
        }
        let view = bot.ui.viewport().expect("окно просмотра");
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        let screen = open.screen.as_ref().unwrap();
        let block = screen.block_rect(&[0, 1]).unwrap();
        // Видеокарте — увеличенный рисунок: прямоугольники крупнее, чем без лупы.
        let scale = open.lens.scale;
        let size = [view.width(), view.height()];
        let lensed: Vec<[f32; 4]> = bot
            .ui
            .ui_layer(size)
            .unwrap()
            .0
            .quads
            .iter()
            .map(|q| q.rect)
            .collect();
        bot.ui.ui_screens_mut().open.as_mut().unwrap().lens = lens::Lens::default();
        let plain: Vec<[f32; 4]> = bot
            .ui
            .ui_layer(size)
            .unwrap()
            .0
            .quads
            .iter()
            .map(|q| q.rect)
            .collect();
        assert_eq!(lensed.len(), plain.len());
        let w = |r: &[f32; 4]| r[2] - r[0];
        assert!((w(&lensed[0]) - w(&plain[0]) * scale).abs() < 0.01);
        bot.ui.ui_screens_mut().open.as_mut().unwrap().lens = lens::Lens::focus(view, 1.0, block);
        // Щелчок посередине увеличенного экрана выбирает «Два», а не «Один».
        bot.select_ui("Text «Один»");
        bot.click_at(view.center());
        assert_eq!(
            bot.ui.ui_screens().open.as_ref().unwrap().selected,
            Some(vec![0, 1])
        );
        // Ctrl+0 — экран во всё окно.
        bot.frame(vec![Event::PointerMoved(view.center())]);
        bot.frame(vec![Event::Key {
            key: egui::Key::Num0,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        assert!(bot.ui.ui_screens().open.as_ref().unwrap().lens.is_plain());
        // Без выбора: карточка быстрых настроек выбранного блока лежит над холстом.
        bot.ui.ui_screens_mut().open.as_mut().unwrap().selected = None;
        bot.settle();
        // Ctrl+колесо над окном — вдвое крупнее, точка под мышью на месте.
        let at = view.center() + vec2(40.0, 20.0);
        bot.frame(vec![Event::PointerMoved(at)]);
        bot.frame(vec![Event::Zoom(2.0)]);
        let lens = bot.ui.ui_screens().open.as_ref().unwrap().lens;
        assert!((lens.scale - 2.0).abs() < 1e-3, "{lens:?}");
        let (r, _) = lens.virtual_view(view, 1.0);
        assert!(((at - r.min) / 2.0 - (at - view.min)).length() < 1e-2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn narrow_tab_letters() {
        assert_eq!(tab_letters("demo.rui · Main"), "De");
        assert_eq!(tab_letters("пауза.rui"), "Па");
        assert_eq!(tab_letters("_x"), "X");
    }

    /// И.14а: режимы — значки; когда вкладок много, они узкие, а видимая широкая.
    #[test]
    fn mode_icons_and_narrow_tabs_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-tabs-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        for i in 0..4 {
            std::fs::write(
                dir.join(format!(
                    "ui/a_very_long_screen_file_name_for_the_tab_strip_{i:02}.rui"
                )),
                format!("screen VeryLongScreenNameForTheTab{i} {{\n    Text(\"{i}\")\n}}\n"),
            )
            .unwrap();
        }
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        for i in 0..4 {
            bot.click("Открыть");
            bot.click(&format!("VeryLongScreenNameForTheTab{i}"));
        }
        let first = bot.find(
            "a_very_long_screen_file_name_for_the_tab_strip_00.rui · VeryLongScreenNameForTheTab0",
        );
        let last = bot.find(
            "a_very_long_screen_file_name_for_the_tab_strip_03.rui · VeryLongScreenNameForTheTab3",
        );
        assert!(
            (first.rect.width() - NARROW_TAB).abs() < 0.5,
            "{:?}",
            first.rect
        );
        assert!(last.rect.width() > NARROW_TAB * 3.0, "{:?}", last.rect);
        // Щелчок по узкой вкладке открывает её файл, и она становится широкой.
        bot.click(
            "a_very_long_screen_file_name_for_the_tab_strip_00.rui · VeryLongScreenNameForTheTab0",
        );
        assert!(
            bot.find("a_very_long_screen_file_name_for_the_tab_strip_00.rui · VeryLongScreenNameForTheTab0")
                .rect
                .width()
                > NARROW_TAB * 3.0
        );
        bot.click("Текстовый");
        assert_eq!(bot.ui.ui_screens().mode, Mode::Text);
        // В текстовом режиме места меньше, но вкладки не залезают на значки режимов.
        let modes_left = bot.find("Визуальный").rect.left();
        for i in 0..4 {
            let tab = bot.find(&format!(
                "a_very_long_screen_file_name_for_the_tab_strip_{i:02}.rui · VeryLongScreenNameForTheTab{i}"
            ));
            assert!(tab.rect.right() < modes_left, "{i}: {:?}", tab.rect);
        }
        bot.click("Визуальный");
        assert_eq!(bot.ui.ui_screens().mode, Mode::Visual);
        bot.click("Анимация");
        assert_eq!(bot.ui.ui_screens().mode, Mode::Motion);
        assert!(bot.find("▶ Проиграть экран").rect.width() > 0.0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Записан ли файл вкладки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Saved {
    Yes,
    /// Набранное ещё не записано (запишется через миг или ждёт ответа на плашке).
    Pending,
    /// Не записано: в тексте ошибка.
    Error,
}

impl Saved {
    fn note(self) -> &'static str {
        match self {
            Saved::Yes => "Записано: правки пишутся в файл сразу",
            Saved::Pending => "Не записано: набранное ещё не в файле",
            Saved::Error => "Не записано: в тексте ошибка, файл остался прежним",
        }
    }

    fn color(self) -> Option<Color32> {
        match self {
            Saved::Yes => None,
            Saved::Pending => Some(ACCENT),
            Saved::Error => Some(BAD),
        }
    }
}

/// Пункт меню правой кнопки по холсту экрана (КМ.5): выполняется в следующем кадре,
/// когда экран не занят рисованием.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CanvasCmd {
    Duplicate,
    Copy,
    Cut,
    Paste,
    Remove,
    /// Оформление блока в буфер (раунд 10).
    CopyLook,
    /// Оформление из буфера — выбранным (раунд 10).
    PasteLook,
    /// Новый слой в конец экрана (проверка Г.3): то же, что «+ Слой» на панели.
    NewLayer,
}

/// «Копировать оформление» и «Вставить оформление» (раунд 10) — в меню холста и дерева.
pub(super) fn look_items(m: &mut menu::Menu<'_>, own: bool, picked: &mut Option<CanvasCmd>) {
    if m.item("paintbrush", "Копировать оформление")
        .key("Ctrl+Alt+C")
        .hint("Цвета, размеры, отступы, шрифт, состояния — без текста и данных")
        .clicked()
    {
        *picked = Some(CanvasCmd::CopyLook);
    }
    if m.item("paint-bucket", "Вставить оформление")
        .key("Ctrl+Alt+V")
        .enabled(own)
        .hint("Скопированное оформление — всем выбранным блокам")
        .clicked()
    {
        *picked = Some(CanvasCmd::PasteLook);
    }
}

pub(super) fn canvas_cmd_id() -> egui::Id {
    egui::Id::unique("ui-canvas-menu-cmd")
}
