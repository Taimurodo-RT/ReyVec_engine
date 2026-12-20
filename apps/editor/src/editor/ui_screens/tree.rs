//! Дерево блоков экрана со значками вида, глазом и замком.

use super::*;
use crate::editor::menu;

/// Выбор и свёрнутые ветки дерева.
pub(super) struct TreeView<'a> {
    pub(super) selected: &'a mut Option<Vec<usize>>,
    /// Ещё выбранные (Shift+щелчок).
    pub(super) also: &'a mut Vec<Vec<usize>>,
    /// С чего начинается выбор подряд (Shift) и порядок строк (раунд 10).
    pub(super) anchor: &'a mut Option<Vec<usize>>,
    pub(super) order: &'a [Vec<usize>],
    pub(super) hovered: &'a Option<Vec<usize>>,
    pub(super) closed: &'a mut HashSet<Vec<usize>>,
    pub(super) hidden: &'a mut HashSet<Vec<usize>>,
    pub(super) locked: &'a mut HashSet<Vec<usize>>,
    pub(super) renaming: &'a mut Option<(Vec<usize>, String)>,
    pub(super) flash: &'a mut Option<Instant>,
    /// Что бросили на строку дерева.
    pub(super) ops: &'a mut Vec<Op>,
}

/// Куда на строке или блоке бросили: верх — перед, низ — после, середина столбца — внутрь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Zone {
    Before,
    Inside,
    After,
}

impl Zone {
    pub(super) fn place(self, el: &Element) -> Place {
        let (l, c) = (el.pos.line, el.pos.column);
        match self {
            Zone::Before => Place::Before(l, c),
            Zone::Inside => Place::Inside(l, c),
            Zone::After => Place::After(l, c),
        }
    }
}

pub(super) fn zone(rect: Rect, y: f32, container: bool) -> Zone {
    let f = (y - rect.top()) / rect.height().max(1.0);
    match (container, f) {
        (true, f) if f < 0.25 => Zone::Before,
        (true, f) if f > 0.75 => Zone::After,
        (true, _) => Zone::Inside,
        (false, f) if f < 0.5 => Zone::Before,
        _ => Zone::After,
    }
}

/// Подсветка, куда ляжет брошенный блок.
pub(super) fn mark(p: &egui::Painter, r: Rect, z: Zone) {
    let s = Stroke::new(2.0, ACCENT);
    match z {
        Zone::Before => {
            p.hline(r.x_range(), r.top(), s);
        }
        Zone::After => {
            p.hline(r.x_range(), r.bottom(), s);
        }
        Zone::Inside => {
            p.rect_stroke(r, 2, s, StrokeKind::Inside);
        }
    }
}

pub(super) fn tree(
    ui: &mut Ui,
    el: &Element,
    path: &mut Vec<usize>,
    view: TreeView<'_>,
    s: &UiScreen,
) {
    // Блоки лежат на холсте: первый уровень сдвинут под строкой «Холст».
    let depth = path.len();
    let has_children = !el.children.is_empty();
    let closed = view.closed.contains(path.as_slice());
    let selected =
        view.selected.as_deref() == Some(path.as_slice()) || view.also.iter().any(|p| p == path);
    let lit = view.hovered.as_deref() == Some(path.as_slice());
    let hidden = view.hidden.contains(path.as_slice());
    let locked = view.locked.contains(path.as_slice());
    let name = title(el, s, path);
    let (rect, r) = ui.allocate_exact_size(
        vec2(ui.available_width(), ROW_HEIGHT),
        Sense::click_and_drag(),
    );
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() || lit {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let x = rect.left() + GAP_S + depth as f32 * INDENT;
    let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(INDENT, rect.height()));
    if has_children {
        chevron(p, arrow.center(), !closed);
    }
    let dim = hidden || !el.placement.visible;
    let icon_at = pos2(arrow.right() + 8.0, rect.center().y);
    paint_kind(
        p,
        icon_at,
        el,
        if selected {
            ACCENT
        } else if dim {
            MUTED.gamma_multiply(0.6)
        } else {
            TEXT_DIM
        },
    );
    // Справа глаз и замок: видны всегда, включённые — ярче.
    let lock_r = Rect::from_center_size(
        pos2(rect.right() - 12.0, rect.center().y),
        vec2(18.0, ROW_HEIGHT),
    );
    let eye_r = lock_r.translate(vec2(-20.0, 0.0));
    let text_r = Rect::from_min_max(
        pos2(icon_at.x + 12.0, rect.top()),
        pos2(eye_r.left() - GAP_S, rect.bottom()),
    );
    let editing = view
        .renaming
        .as_ref()
        .is_some_and(|(p, _)| p.as_slice() == path.as_slice());
    if editing {
        let mut done = None;
        if let Some((_, typed)) = view.renaming.as_mut() {
            let field = ui.put(
                text_r.shrink2(vec2(0.0, 2.0)),
                crate::editor::widgets::line(typed)
                    .id(egui::Id::unique(("ui-rename", path.clone())))
                    .hint_text("имя блока (.id)"),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() {
                let cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                done = Some((!cancel).then(|| typed.clone()));
            }
        }
        if let Some(name) = done {
            *view.renaming = None;
            if let Some(name) = name
                && Some(name.trim()) != el.id.as_deref()
                && !(name.trim().is_empty() && el.id.is_none())
            {
                view.ops.push(Op::Rename(path.clone(), name));
            }
        }
    } else {
        p.with_clip_rect(text_r).text(
            pos2(text_r.left(), rect.center().y),
            egui::Align2::LEFT_CENTER,
            &name,
            egui::FontId::proportional(FONT_BODY),
            if selected {
                Color32::WHITE
            } else if dim {
                MUTED
            } else {
                TEXT
            },
        );
    }
    let icon = |ui: &mut Ui, r: Rect, id: &str, on: bool| {
        let resp = ui.interact(r, ui.scope_id().with((id, path.clone())), Sense::click());
        let color = if resp.hovered() {
            Color32::WHITE
        } else if on {
            ACCENT
        } else if ui.rect_contains_pointer(rect) {
            MUTED
        } else {
            MUTED.gamma_multiply(0.35)
        };
        (resp, color)
    };
    let (resp, color) = icon(ui, lock_r, "lock", locked);
    resp.widget_info(|| {
        let what = if locked {
            "Открепить"
        } else {
            "Закрепить"
        };
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what}: {name}"))
    });
    paint_lock(ui.painter(), lock_r.center(), locked, color);
    if resp
        .on_hover_text(if locked {
            "Закреплён: на экране щелчком не выбирается. Щёлкните, чтобы открепить"
        } else {
            "Закрепить: на экране щелчком не выбирать и не тащить"
        })
        .clicked()
        && !view.locked.remove(path.as_slice())
    {
        view.locked.insert(path.clone());
    }
    let (resp, color) = icon(ui, eye_r, "eye", hidden);
    resp.widget_info(|| {
        let what = if hidden {
            "Показать"
        } else {
            "Спрятать"
        };
        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{what}: {name}"))
    });
    paint_eye(ui.painter(), eye_r.center(), !hidden, color);
    if resp
        .on_hover_text(if hidden {
            "Спрятан в редакторе (в игре виден). Щёлкните, чтобы показать"
        } else {
            "Спрятать в редакторе: в игре блок останется"
        })
        .clicked()
        && !view.hidden.remove(path.as_slice())
    {
        view.hidden.insert(path.clone());
    }
    if r.clicked() {
        let on_arrow = r.interact_pointer_pos().is_some_and(|p| arrow.contains(p));
        if on_arrow && has_children {
            if closed {
                view.closed.remove(path.as_slice());
            } else {
                view.closed.insert(path.clone());
            }
        } else {
            // Раунд 10: Ctrl — добавить или убрать, Shift — подряд от последнего щелчка.
            let how = crate::editor::select::how(ui);
            let mut list = chosen_list(view.selected, view.also);
            crate::editor::select::click(&mut list, view.anchor, path.clone(), how, view.order);
            set_chosen(view.selected, view.also, list);
        }
    }
    // Двойной щелчок — «Фокус»: лупа холста едет к блоку (Роман, 2026-12-06).
    // Переименовать — F2 или пункт меню.
    if r.clicked() && lens::double_click(ui.ctx(), path) {
        *view.selected = Some(path.clone());
        *view.flash = Some(Instant::now() + FLASH);
    }
    if menu::right_clicked(&r) {
        *view.selected = Some(path.clone());
    }
    let in_button = inside_button(s, path);
    menu::show(&r, |m| {
        if m.item("scan-search", "Фокус")
            .hint("Крупно посередине окна (или двойной щелчок)")
            .clicked()
        {
            *view.selected = Some(path.clone());
            *view.flash = Some(Instant::now() + FLASH);
        }
        if m.item("pencil", "Переименовать")
            .key("F2")
            .hint("Имя блока (.id): по нему игра узнаёт, какую кнопку нажали")
            .clicked()
        {
            *view.renaming = Some((path.clone(), el.id.clone().unwrap_or_default()));
        }
        // СЛ.3: перенести блок в слой экрана.
        let layers = super::layers_card::layers_of(s);
        if el.layer_name.is_none() && !in_button && !layers.is_empty() {
            m.sub("layers", "В слой", |m| {
                for (i, layer, (l, c)) in &layers {
                    if m.item("layers", layer)
                        .enabled(path.first() != Some(i))
                        .clicked()
                    {
                        view.ops.push(Op::Move(
                            path.clone(),
                            reyvec_ui::edit::Place::Inside(*l, *c),
                        ));
                    }
                }
            });
        }
        m.separator();
        let mut picked = None;
        super::view::look_items(m, !in_button, &mut picked);
        if let Some(cmd) = picked {
            m.ui()
                .data_mut(|d| d.insert_temp(super::view::canvas_cmd_id(), cmd));
        }
        m.separator();
        if m.item("trash", "Удалить")
            .enabled(!in_button)
            .danger()
            .hint("Надпись кнопки убирается вместе с кнопкой")
            .clicked()
        {
            view.ops.push(Op::Remove(path.clone()));
        }
    });
    if !in_button {
        r.dnd_set_drag_payload(Dragged::Block(path.clone()));
        let pointer = ui.ctx().pointer_latest_pos();
        if r.dnd_hover_payload::<Dragged>().is_some()
            && let Some(p) = pointer
        {
            let zone = zone(r.rect, p.y, is_container(el));
            mark(ui.painter(), r.rect, zone);
        }
        if let (Some(d), Some(p)) = (r.dnd_release_payload::<Dragged>(), pointer) {
            let place = zone(r.rect, p.y, is_container(el)).place(el);
            view.ops.push(op_for(&d, place));
        }
    }
    if has_children && !closed {
        for (i, child) in el.children.iter().enumerate() {
            path.push(i);
            tree(
                ui,
                child,
                path,
                TreeView {
                    selected: view.selected,
                    also: view.also,
                    anchor: view.anchor,
                    order: view.order,
                    hovered: view.hovered,
                    closed: view.closed,
                    hidden: view.hidden,
                    locked: view.locked,
                    renaming: view.renaming,
                    flash: view.flash,
                    ops: view.ops,
                },
                s,
            );
            path.pop();
        }
    }
}

/// Строка «Холст» над деревом: корень экрана (путь `[]`). Щелчок — свойства холста
/// справа; брошенный сюда блок ложится в конец экрана.
pub(super) fn canvas_row(
    ui: &mut Ui,
    root: &Element,
    size: Option<[f32; 2]>,
    selected: &mut Option<Vec<usize>>,
    also: &mut Vec<Vec<usize>>,
    ops: &mut Vec<Op>,
) {
    let name = format!("Холст «{}»", root.type_name);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let on = selected.as_deref() == Some(&[][..]);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    // Значок: рамка пунктиром — граница окна игры.
    let c = pos2(rect.left() + GAP_S + INDENT * 0.5, rect.center().y);
    let icon = Rect::from_center_size(c, vec2(12.0, 9.0));
    let color = if on { ACCENT } else { TEXT_DIM };
    for (a, b) in [
        (icon.left_top(), icon.right_top()),
        (icon.right_top(), icon.right_bottom()),
        (icon.right_bottom(), icon.left_bottom()),
        (icon.left_bottom(), icon.left_top()),
    ] {
        p.extend(egui::Shape::dashed_line(
            &[a, b],
            Stroke::new(1.2, color),
            2.5,
            1.5,
        ));
    }
    let size_text = size.map_or("по окну".to_owned(), |[w, h]| {
        format!("{w:.0}×{h:.0}")
    });
    let right = p.text(
        pos2(rect.right() - GAP_S, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        &size_text,
        egui::FontId::proportional(FONT_SMALL),
        MUTED,
    );
    p.with_clip_rect(Rect::from_min_max(
        rect.min,
        pos2(right.left() - GAP_S, rect.bottom()),
    ))
    .text(
        pos2(c.x + INDENT * 0.5 + 6.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        &name,
        egui::FontId::proportional(FONT_BODY),
        if on { Color32::WHITE } else { TEXT },
    );
    let r = r.on_hover_text(
        "Корень экрана: прозрачный холст на всё окно игры. Щёлкните — его свойства справа \
         (фон, отступы, шрифт для всех блоков)",
    );
    if r.clicked() {
        *selected = Some(Vec::new());
        also.clear();
    }
    if r.dnd_hover_payload::<Dragged>().is_some() {
        mark(ui.painter(), r.rect, Zone::Inside);
    }
    if let Some(d) = r.dnd_release_payload::<Dragged>() {
        ops.push(op_for(&d, Zone::Inside.place(root)));
    }
}

/// Значок вида блока в строке дерева: столбец — полоски друг под другом, строка — рядом,
/// текст — «T», кнопка — плашка, и так далее.
pub(super) fn paint_kind(p: &egui::Painter, c: egui::Pos2, el: &Element, color: Color32) {
    // Значок показывает себя (И.14в2), если он из Lucide или Phosphor.
    if let Kind::Icon(spec) = &el.kind
        && (reyvec_icons::has(&spec.name)
            || reyvec_icons::phosphor::bare(&spec.name)
                .is_some_and(|n| reyvec_icons::phosphor::has(reyvec_files::engine_root(), n)))
    {
        crate::editor::icons::paint(p, c, &spec.name, color);
        return;
    }
    let shape = match el.type_name.as_str() {
        "Button" => "Button",
        "Rect" => "Rect",
        "Layer" => "Layer",
        "Image" | "Icon" => "Image",
        _ => match &el.kind {
            Kind::Column => "Column",
            Kind::Scroll => "Scroll",
            Kind::Row => "Row",
            Kind::Stack => "Stack",
            Kind::Grid { .. } => "Grid",
            Kind::Text(_) => "Text",
            Kind::Spacer => "Spacer",
            Kind::Bar => "Bar",
            Kind::Icon(_) => "Image",
        },
    };
    paint_shape(p, c, shape, color);
}

/// Значок вида блока по имени: `Button`, `Rect`, `Image`, `Column`, `Scroll`, `Row`,
/// `Stack`, `Grid`, `Text`, `Spacer`, `Bar` — из Lucide (И.14в).
pub(super) fn paint_shape(p: &egui::Painter, c: egui::Pos2, shape: &str, color: Color32) {
    let name = match shape {
        "Button" => "rectangle-horizontal",
        "Rect" => "square",
        "Layer" => "layers",
        "Image" => "image",
        "Column" => "rows-3",
        "Scroll" => "gallery-vertical-end",
        "Row" => "columns-3",
        "Stack" => "layers-2",
        "Grid" => "layout-grid",
        "Text" => "type",
        "Spacer" => "space",
        "Bar" => "battery-medium",
        _ => return,
    };
    crate::editor::icons::paint(p, c, name, color);
}

/// Строка блока: вид, классы и надпись — `Button.danger «Выйти»`.
pub(super) fn title(el: &Element, s: &UiScreen, path: &[usize]) -> String {
    // СЛ.2: слой зовётся своим именем.
    if let Some(name) = &el.layer_name {
        return format!("Слой «{name}»");
    }
    let classes: String = el.classes.iter().map(|c| format!(".{c}")).collect();
    let text = match &el.kind {
        Kind::Text(_) => s.text_inside(path),
        _ if el.interactive => s.text_inside(path),
        _ => None,
    };
    let mut t = format!("{}{classes}", el.type_name);
    if let Some(id) = &el.id {
        t.push_str(&format!(" #{id}"));
    }
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let short: String = text.chars().take(28).collect();
        let more = if text.chars().count() > 28 { "…" } else { "" };
        t.push_str(&format!(" «{short}{more}»"));
    }
    t
}
