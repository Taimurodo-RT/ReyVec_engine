//! Четыре вида уровня 3D (Ур.9, как 2×2 у Unreal): слева вверху — камера (её рисует
//! движок), остальные три — чертёж «сверху», «спереди» и «сбоку» без перспективы. Как и у
//! Unreal, плоские виды — каркас: коробки предметов, земля рельефом или профилем, места
//! растительности, где стоит камера и куда смотрит. Рисует их редактор (egui), видеокарта
//! считает только вид камеры, поэтому кадр не дорожает вчетверо.
//!
//! В плоском виде: щелчок выбирает предмет (Ctrl/Shift — добавить), левая по выбранному —
//! двигать в плоскости вида с привязкой сетки, правая или средняя — сдвинуть вид, колесо —
//! ближе или дальше.

use std::cell::RefCell;

use egui::{Color32, ColorImage, Pos2, Rect, Response, Sense, Stroke, TextureHandle, Ui};
use glam::Vec3;
use reyvec_space::HeightMap;

use super::super::shape_edit;
use super::super::theme::*;
use super::{Action, EditorUi, ShapeInfo};

/// Какой плоский вид.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plane {
    /// Сверху: вправо — x, вверх экрана — к −z.
    Top,
    /// Спереди (с +z): вправо — x, вверх — y.
    Front,
    /// Сбоку (с +x): вправо — −z, вверх — y.
    Side,
}

impl Plane {
    const ALL: [Plane; 3] = [Plane::Top, Plane::Front, Plane::Side];

    fn name(self) -> &'static str {
        match self {
            Plane::Top => "Сверху",
            Plane::Front => "Спереди",
            Plane::Side => "Сбоку",
        }
    }

    /// Точка мира на плоскости вида: (вправо, вверх).
    pub(crate) fn uv(self, p: Vec3) -> [f32; 2] {
        match self {
            Plane::Top => [p.x, -p.z],
            Plane::Front => [p.x, p.y],
            Plane::Side => [-p.z, p.y],
        }
    }

    /// Сдвиг на плоскости вида — сдвиг в мире (по глубине вида — ноль).
    pub(crate) fn world_delta(self, d: [f32; 2]) -> [f64; 3] {
        let [u, v] = d.map(f64::from);
        match self {
            Plane::Top => [u, 0.0, -v],
            Plane::Front => [u, v, 0.0],
            Plane::Side => [0.0, v, -u],
        }
    }
}

/// Один плоский вид: середина (на плоскости вида) и сколько метров видно по высоте.
#[derive(Clone, Copy, Debug)]
struct Pane {
    center: [f32; 2],
    height: f32,
}

impl Default for Pane {
    fn default() -> Self {
        Self {
            center: [0.0, 0.0],
            height: 40.0,
        }
    }
}

impl Pane {
    /// Пикселей на метр в прямоугольнике `rect`.
    fn scale(self, rect: Rect) -> f32 {
        rect.height() / self.height.max(0.01)
    }

    fn to_screen(self, rect: Rect, uv: [f32; 2]) -> Pos2 {
        let k = self.scale(rect);
        let c = rect.center();
        Pos2::new(
            c.x + (uv[0] - self.center[0]) * k,
            c.y - (uv[1] - self.center[1]) * k,
        )
    }

    fn to_uv(self, rect: Rect, p: Pos2) -> [f32; 2] {
        let k = self.scale(rect);
        let c = rect.center();
        [
            self.center[0] + (p.x - c.x) / k,
            self.center[1] - (p.y - c.y) / k,
        ]
    }
}

/// Тянут выбранные предметы в плоском виде.
struct Drag {
    plane: Plane,
    /// Откуда тянут (на плоскости вида).
    from: [f32; 2],
    /// Пути предметов и их `at` до сдвига.
    start: Vec<(Vec<usize>, [f64; 3])>,
    /// Текст до сдвига.
    text: String,
    /// Последний показанный текст.
    last: Option<String>,
}

/// Что помнят четыре вида.
#[derive(Default)]
pub(crate) struct OrthoUi {
    /// Четыре вида включены.
    pub on: bool,
    panes: [Pane; 3],
    /// Виды уже подогнаны под уровень (при первом показе).
    fitted: bool,
    drag: Option<Drag>,
    /// Рельеф земли сверху: картинка и по чему её узнать.
    relief: Option<(u64, TextureHandle)>,
}

/// Коробки предметов по порядку.
type Boxes = Vec<Option<(Vec3, Vec3)>>;

thread_local! {
    /// Коробки предметов уровня по тексту: текст меняется редко, а рисуется каждый кадр.
    static BOXES: RefCell<Option<(String, Boxes)>> = const { RefCell::new(None) };
}

/// Коробки предметов уровня (в мире) по порядку `objects`; бесконечные (пол-плоскость) —
/// `None`.
pub(crate) fn boxes(text: &str) -> Vec<Option<(Vec3, Vec3)>> {
    if let Some(b) = BOXES.with_borrow(|b| {
        b.as_ref()
            .filter(|(t, _)| t == text)
            .map(|(_, v)| v.clone())
    }) {
        return b;
    }
    let list = crate::editor::shapes::object_boxes(text);
    BOXES.with_borrow_mut(|b| *b = Some((text.to_owned(), list.clone())));
    list
}

/// Прямоугольники 2×2: камера, сверху, спереди, сбоку.
pub(crate) fn quarters(rect: Rect) -> [Rect; 4] {
    let gap = 2.0;
    let w = ((rect.width() - gap) * 0.5).floor();
    let h = ((rect.height() - gap) * 0.5).floor();
    let at = |i: f32, j: f32| {
        Rect::from_min_size(
            Pos2::new(rect.left() + i * (w + gap), rect.top() + j * (h + gap)),
            egui::vec2(w, h),
        )
    };
    [at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0)]
}

/// Узнать карту высот по редким точкам: поменялась — рельеф перерисовать.
fn relief_key(map: &HeightMap, water: Option<f32>) -> u64 {
    let [x0, z0] = map.origin();
    let [sx, sz] = map.size();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: f32| {
        h ^= u64::from(v.to_bits());
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    mix(sx);
    mix(sz);
    mix(water.unwrap_or(-1e9));
    for j in 0..48 {
        for i in 0..48 {
            mix(map.height(
                x0 + sx * (i as f32 + 0.5) / 48.0,
                z0 + sz * (j as f32 + 0.5) / 48.0,
            ));
        }
    }
    h
}

/// Рельеф сверху: светлее — выше, с тенью от северо-запада, вода синим.
pub(crate) fn relief_image(map: &HeightMap, water: Option<f32>) -> ColorImage {
    let [x0, z0] = map.origin();
    let [sx, sz] = map.size();
    let n = 256usize;
    let (w, h) = if sx >= sz {
        (n, ((n as f32 * sz / sx).round() as usize).max(1))
    } else {
        (((n as f32 * sx / sz).round() as usize).max(1), n)
    };
    let mut heights = vec![0.0f32; w * h];
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for j in 0..h {
        for i in 0..w {
            let x = x0 + sx * (i as f32 + 0.5) / w as f32;
            let z = z0 + sz * (j as f32 + 0.5) / h as f32;
            let y = map.height(x, z);
            heights[j * w + i] = y;
            lo = lo.min(y);
            hi = hi.max(y);
        }
    }
    let span = (hi - lo).max(0.01);
    let cell = sx / w as f32;
    let mut pixels = Vec::with_capacity(w * h);
    for j in 0..h {
        for i in 0..w {
            let y = heights[j * w + i];
            let at = |di: isize, dj: isize| {
                let ii = (i as isize + di).clamp(0, w as isize - 1) as usize;
                let jj = (j as isize + dj).clamp(0, h as isize - 1) as usize;
                heights[jj * w + ii]
            };
            // Свет с северо-запада: склон к нему светлее.
            let slope = ((at(-1, -1) - at(1, 1)) / (cell * 2.8)).clamp(-1.0, 1.0);
            let t = (y - lo) / span;
            // Низ — трава, верх — камень; тень склона множит цвет.
            let shade = (0.75 + 0.6 * slope).clamp(0.35, 1.3);
            let grass = [86.0, 120.0, 72.0];
            let rock = [150.0, 146.0, 138.0];
            let c = [0, 1, 2].map(|k| {
                let v = grass[k] + (rock[k] - grass[k]) * t.powf(1.5);
                (v * shade).clamp(0.0, 255.0) as u8
            });
            let under = water.is_some_and(|wl| y < wl);
            pixels.push(if under {
                Color32::from_rgb(40, 80, 140)
            } else {
                Color32::from_rgb(c[0], c[1], c[2])
            });
        }
    }
    ColorImage {
        size: [w, h],
        pixels,
        source_size: egui::vec2(w as f32, h as f32),
    }
}

impl EditorUi {
    /// Четыре вида включены (только в уровне, не в игре).
    pub(super) fn four_views(&self, shape: &ShapeInfo, playing: bool) -> bool {
        self.world.ortho.on && shape.scene && !playing
    }

    /// Три плоских вида в прямоугольниках `rects` (сверху, спереди, сбоку).
    pub(super) fn ortho_views(&mut self, ui: &mut Ui, shape: &ShapeInfo, rects: [Rect; 3]) {
        let boxes = boxes(shape.text);
        if !self.world.ortho.fitted {
            self.fit_ortho(shape, &boxes);
        }
        for (k, plane) in Plane::ALL.into_iter().enumerate() {
            let rect = rects[k];
            let response = ui.interact(
                rect,
                ui.scope_id().with(("ortho", k)),
                Sense::click_and_drag(),
            );
            self.ortho_input(ui, shape, &boxes, plane, k, rect, &response);
            self.paint_ortho(ui, shape, &boxes, plane, k, rect, response.hovered());
        }
    }

    /// Подогнать виды под весь уровень: земля и предметы.
    fn fit_ortho(&mut self, shape: &ShapeInfo, boxes: &[Option<(Vec3, Vec3)>]) {
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for (a, b) in boxes.iter().flatten() {
            lo = lo.min(*a);
            hi = hi.max(*b);
        }
        if let Some(map) = shape.terrain {
            let [x0, z0] = map.origin();
            let [sx, sz] = map.size();
            lo = lo.min(Vec3::new(x0, lo.y.min(0.0), z0));
            hi = hi.max(Vec3::new(x0 + sx, hi.y.max(0.0), z0 + sz));
        }
        if lo.x > hi.x {
            lo = Vec3::splat(-10.0);
            hi = Vec3::splat(10.0);
        }
        let o = &mut self.world.ortho;
        for (k, plane) in Plane::ALL.into_iter().enumerate() {
            let a = plane.uv(lo);
            let b = plane.uv(hi);
            let (u0, u1) = (a[0].min(b[0]), a[0].max(b[0]));
            let (v0, v1) = (a[1].min(b[1]), a[1].max(b[1]));
            o.panes[k] = Pane {
                center: [(u0 + u1) * 0.5, (v0 + v1) * 0.5],
                // Окно шире, чем выше: берём запас по обеим сторонам.
                height: ((v1 - v0).max((u1 - u0) * 0.6) * 1.15).max(4.0),
            };
        }
        o.fitted = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn ortho_input(
        &mut self,
        ui: &Ui,
        shape: &ShapeInfo,
        boxes: &[Option<(Vec3, Vec3)>],
        plane: Plane,
        k: usize,
        rect: Rect,
        response: &Response,
    ) {
        let pane = self.world.ortho.panes[k];
        // Колесо — ближе или дальше к точке под мышью.
        if response.hovered() {
            let steps = ui.input(super::wheel_steps);
            if let (true, Some(p)) = (steps != 0.0, response.hover_pos()) {
                let before = pane.to_uv(rect, p);
                let pn = &mut self.world.ortho.panes[k];
                pn.height = (pn.height * 0.85f32.powf(steps)).clamp(0.5, 20_000.0);
                let after = pn.to_uv(rect, p);
                pn.center[0] += before[0] - after[0];
                pn.center[1] += before[1] - after[1];
            }
        }
        // Правая или средняя — сдвинуть вид.
        if response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle)
        {
            let d = response.drag_delta();
            let pn = &mut self.world.ortho.panes[k];
            let s = pn.scale(rect);
            pn.center[0] -= d.x / s;
            pn.center[1] += d.y / s;
        }
        let Some(p) = response.interact_pointer_pos().or(response.hover_pos()) else {
            return;
        };
        let uv = pane.to_uv(rect, p);
        // Щелчок — выбрать предмет под мышью (самый маленький из накрывших точку).
        if response.clicked_by(egui::PointerButton::Primary) {
            let hit = pick(boxes, plane, uv);
            let add = ui.input(|i| i.modifiers.shift || i.modifiers.command);
            match (hit, add) {
                (Some(i), true) => self.toggle_more(vec![i]),
                (Some(i), false) => {
                    self.world.shape_more.clear();
                    self.world.shape_selected = vec![i];
                }
                (None, false) => {
                    self.world.shape_more.clear();
                    self.world.shape_selected.clear();
                }
                (None, true) => {}
            }
        }
        // Левая по выбранному — двигать выбранные в плоскости вида.
        if response.drag_started_by(egui::PointerButton::Primary) {
            let start_uv = pane.to_uv(rect, response.interact_pointer_pos().unwrap_or(p));
            let chosen: Vec<Vec<usize>> = std::iter::once(&self.world.shape_selected)
                .chain(self.world.shape_more.iter())
                .filter(|s| s.len() == 1)
                .cloned()
                .collect();
            let grabbed = pick(boxes, plane, start_uv).map(|i| vec![i]);
            if grabbed.is_some_and(|g| chosen.contains(&g))
                && let Ok(root) = shape_edit::parse(shape.text)
            {
                let start = chosen
                    .iter()
                    .filter_map(|c| {
                        let part = root.at(c)?;
                        Some((
                            c.clone(),
                            shape_edit::read_vec3(shape.text, part.moved, "at", [0.0; 3]),
                        ))
                    })
                    .collect();
                self.world.ortho.drag = Some(Drag {
                    plane,
                    from: start_uv,
                    start,
                    text: shape.text.to_owned(),
                    last: None,
                });
            }
        }
        // Привязка сетки как у ручек (Ур.4): включённая действует, Ctrl — наоборот; шаг 0 —
        // свой у уровня, 25 см.
        let snap = self.world.snap;
        let on = snap.grid_on != ui.input(|i| i.modifiers.command);
        let step = if !on {
            0.0
        } else if snap.grid > 0.0 {
            snap.grid
        } else {
            0.25
        };
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(d) = self.world.ortho.drag.as_mut().filter(|d| d.plane == plane)
        {
            let delta = plane.world_delta([uv[0] - d.from[0], uv[1] - d.from[1]]);
            if let Some(text) = moved_text(&d.text, &d.start, delta, step)
                && d.last.as_deref() != Some(text.as_str())
            {
                d.last = Some(text.clone());
                self.actions.push(Action::ShapeText {
                    text,
                    commit: false,
                });
            }
        }
        let mine = self
            .world
            .ortho
            .drag
            .as_ref()
            .is_some_and(|d| d.plane == plane);
        if mine
            && response.drag_stopped()
            && let Some(d) = self.world.ortho.drag.take()
            && let Some(text) = d.last
        {
            self.actions.push(Action::ShapeText { text, commit: true });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_ortho(
        &mut self,
        ui: &Ui,
        shape: &ShapeInfo,
        boxes: &[Option<(Vec3, Vec3)>],
        plane: Plane,
        k: usize,
        rect: Rect,
        hovered: bool,
    ) {
        let pane = self.world.ortho.panes[k];
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0, Color32::from_rgb(24, 26, 30));
        // Сетка: шаг 1, 10, 100 м — какой не мельче 12 пикселей.
        let s = pane.scale(rect);
        let mut step = 1.0f32;
        while step * s < 12.0 {
            step *= 10.0;
        }
        let a = pane.to_uv(rect, rect.left_bottom());
        let b = pane.to_uv(rect, rect.right_top());
        for (big, color) in [(false, 34u8), (true, 48u8)] {
            let st = if big { step * 10.0 } else { step };
            let c = Color32::from_gray(color);
            let mut u = (a[0] / st).floor() * st;
            while u <= b[0] {
                let x = pane.to_screen(rect, [u, 0.0]).x;
                painter.vline(x, rect.y_range(), Stroke::new(1.0, c));
                u += st;
            }
            let mut v = (a[1] / st).floor() * st;
            while v <= b[1] {
                let y = pane.to_screen(rect, [0.0, v]).y;
                painter.hline(rect.x_range(), y, Stroke::new(1.0, c));
                v += st;
            }
        }
        // Земля: сверху — рельеф, спереди и сбоку — профиль (выше всего по глубине).
        let water = shape_edit::terrain_water(shape.text).map(|w| w as f32);
        if let Some(map) = shape.terrain {
            let [x0, z0] = map.origin();
            let [sx, sz] = map.size();
            if plane == Plane::Top {
                let key = relief_key(map, water);
                let o = &mut self.world.ortho;
                if o.relief.as_ref().is_none_or(|(k, _)| *k != key) {
                    let image = relief_image(map, water);
                    let tex =
                        ui.ctx()
                            .load_texture("ortho-relief", image, egui::TextureOptions::LINEAR);
                    o.relief = Some((key, tex));
                }
                if let Some((_, tex)) = &o.relief {
                    let p0 = pane.to_screen(rect, plane.uv(Vec3::new(x0, 0.0, z0)));
                    let p1 = pane.to_screen(rect, plane.uv(Vec3::new(x0 + sx, 0.0, z0 + sz)));
                    painter.image(
                        tex.id(),
                        Rect::from_two_pos(p0, p1),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            } else {
                let columns = (rect.width() as usize / 2).clamp(32, 512);
                let (u_lo, u_hi) = match plane {
                    Plane::Front => (x0, x0 + sx),
                    _ => (-(z0 + sz), -z0),
                };
                let ground = Color32::from_rgb(70, 92, 62);
                let base = pane.to_screen(rect, [0.0, -1e4]).y.min(rect.bottom());
                for c in 0..columns {
                    let u = u_lo + (u_hi - u_lo) * (c as f32 + 0.5) / columns as f32;
                    let mut top = f32::MIN;
                    for d in 0..48 {
                        let t = (d as f32 + 0.5) / 48.0;
                        let y = match plane {
                            Plane::Front => map.height(u, z0 + sz * t),
                            _ => map.height(x0 + sx * t, -u),
                        };
                        top = top.max(y);
                    }
                    let w = (u_hi - u_lo) / columns as f32;
                    let p0 = pane.to_screen(rect, [u - w * 0.5, top]);
                    let p1 = pane.to_screen(rect, [u + w * 0.5, top]);
                    painter.rect_filled(
                        Rect::from_min_max(Pos2::new(p0.x, p0.y), Pos2::new(p1.x + 0.5, base)),
                        0,
                        ground,
                    );
                }
                if let Some(wl) = water {
                    let y = pane.to_screen(rect, [0.0, wl]).y;
                    painter.hline(
                        rect.x_range(),
                        y,
                        Stroke::new(1.0, Color32::from_rgb(80, 130, 200)),
                    );
                }
            }
        }
        // Растительность: точки мест копий.
        let kinds = shape_edit::foliage_kinds(shape.text);
        let leaf = Color32::from_rgb(90, 170, 90);
        for kind in 0..kinds.len() {
            for it in shape_edit::foliage_items(shape.text, kind) {
                let p = pane.to_screen(rect, plane.uv(Vec3::new(it[0], it[1], it[2])));
                if rect.contains(p) {
                    painter.circle_filled(p, 1.8, leaf);
                }
            }
        }
        // Сплайны (Ур.12): кривая и точки.
        for s in shape_edit::splines(shape.text) {
            let line: Vec<Pos2> = super::spline::curve(&s, 0.5)
                .into_iter()
                .map(|p| pane.to_screen(rect, plane.uv(p)))
                .collect();
            painter.add(egui::Shape::line(line, Stroke::new(1.5, ACCENT)));
            for p in &s.points {
                painter.circle_filled(pane.to_screen(rect, plane.uv(Vec3::from(*p))), 2.5, ACCENT);
            }
        }
        // Части уровня (Ур.13): ромбик и имя файла.
        for p in shape_edit::level_parts(shape.text) {
            let at = Vec3::new(p.at[0] as f32, p.at[1] as f32, p.at[2] as f32);
            let c = pane.to_screen(rect, plane.uv(at));
            // Радиус подгрузки (Ур.13б) — кругом в виде сверху.
            if plane == Plane::Top && p.stream > 0.0 {
                let edge = pane.to_screen(rect, plane.uv(at + Vec3::X * p.stream as f32));
                painter.circle_stroke(c, (edge.x - c.x).abs(), Stroke::new(1.0, WARN));
            }
            if rect.contains(c) {
                super::level_parts::diamond(&painter, c);
                painter.text(
                    c + egui::vec2(8.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    super::level_parts::part_label(&p),
                    egui::FontId::proportional(FONT_SMALL),
                    TEXT,
                );
            }
        }
        // Предметы — коробки; выбранные — цветом выбора.
        let chosen = |i: usize| {
            self.world.shape_selected.first() == Some(&i) && self.world.shape_selected.len() == 1
                || self.world.shape_more.iter().any(|m| m.as_slice() == [i])
        };
        for (i, b) in boxes.iter().enumerate() {
            let Some((lo, hi)) = b else { continue };
            let p0 = pane.to_screen(rect, plane.uv(*lo));
            let p1 = pane.to_screen(rect, plane.uv(*hi));
            let r = Rect::from_two_pos(p0, p1);
            if !r.intersects(rect) {
                continue;
            }
            let hidden = shape.hidden.iter().any(|h| h.as_slice() == [i]);
            if hidden {
                continue;
            }
            if chosen(i) {
                painter.rect_filled(r, 0, ACCENT.gamma_multiply(0.18));
                painter.rect_stroke(r, 0, Stroke::new(1.5, ACCENT), egui::StrokeKind::Middle);
            } else {
                painter.rect_stroke(
                    r,
                    0,
                    Stroke::new(1.0, Color32::from_gray(170)),
                    egui::StrokeKind::Middle,
                );
            }
        }
        // Камера: где глаз и куда смотрит (угол обзора — две линии).
        let cam = shape.camera;
        let eye = pane.to_screen(rect, plane.uv(cam.eye));
        let f = cam.forward();
        let tip = pane.to_screen(rect, plane.uv(cam.eye + f * (pane.height * 0.12)));
        let dir = tip - eye;
        if dir.length() > 2.0 {
            let side = egui::vec2(-dir.y, dir.x) * 0.45;
            for q in [tip + side, tip - side] {
                painter.line_segment([eye, q], Stroke::new(1.0, WARN));
            }
        }
        painter.circle_filled(eye, 3.5, WARN);
        // Подпись вида и размер клетки.
        painter.text(
            rect.left_top() + egui::vec2(8.0, 6.0),
            egui::Align2::LEFT_TOP,
            format!("{} · клетка {} м", plane.name(), step),
            egui::FontId::proportional(FONT_SMALL),
            if hovered { TEXT } else { MUTED },
        );
    }
}

/// Предмет под точкой `uv` плоского вида: самый маленький из накрывших.
fn pick(boxes: &[Option<(Vec3, Vec3)>], plane: Plane, uv: [f32; 2]) -> Option<usize> {
    boxes
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let (lo, hi) = (*b)?;
            let a = plane.uv(lo);
            let c = plane.uv(hi);
            let (u0, u1) = (a[0].min(c[0]), a[0].max(c[0]));
            let (v0, v1) = (a[1].min(c[1]), a[1].max(c[1]));
            (uv[0] >= u0 && uv[0] <= u1 && uv[1] >= v0 && uv[1] <= v1)
                .then_some((i, (u1 - u0) * (v1 - v0)))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Текст со сдвигом предметов `start` на `delta` шагами `step` м (0 — без привязки).
pub(crate) fn moved_text(
    text: &str,
    start: &[(Vec<usize>, [f64; 3])],
    delta: [f64; 3],
    step: f64,
) -> Option<String> {
    let round = |v: f64| {
        if step > 0.0 {
            (v / step).round() * step
        } else {
            (v * 1000.0).round() / 1000.0
        }
    };
    // Шаг сетки — по сдвигу: предмет не прыгает к узлам, если стоял не на них.
    let d = delta.map(round);
    let mut out = text.to_owned();
    for (p, at) in start {
        let root = shape_edit::parse(&out).ok()?;
        let part = root.at(p)?;
        let to = [0, 1, 2].map(|i| ((at[i] + d[i]) * 1000.0).round() / 1000.0);
        out = shape_edit::set_moved(&out, part, "at", &shape_edit::triple(to)).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planes_map_the_world_like_unreal_views() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(Plane::Top.uv(p), [1.0, -3.0]);
        assert_eq!(Plane::Front.uv(p), [1.0, 2.0]);
        assert_eq!(Plane::Side.uv(p), [-3.0, 2.0]);
        // Сдвиг на плоскости и обратно в мир: та же точка на плоскости.
        for plane in Plane::ALL {
            let d = plane.world_delta([0.5, -1.5]);
            let q = p + Vec3::new(d[0] as f32, d[1] as f32, d[2] as f32);
            let (a, b) = (plane.uv(p), plane.uv(q));
            assert!((b[0] - a[0] - 0.5).abs() < 1e-6 && (b[1] - a[1] + 1.5).abs() < 1e-6);
        }
        let pane = Pane {
            center: [2.0, 1.0],
            height: 10.0,
        };
        let rect = Rect::from_min_size(Pos2::new(100.0, 50.0), egui::vec2(200.0, 100.0));
        let s = pane.to_screen(rect, [4.0, 3.0]);
        let back = pane.to_uv(rect, s);
        assert!((back[0] - 4.0).abs() < 1e-4 && (back[1] - 3.0).abs() < 1e-4);
        assert!(s.y < rect.center().y, "выше на плоскости — выше на экране");
    }

    #[test]
    fn boxes_pick_and_drag_objects_in_a_flat_view() {
        let text = "(\n    format: \"reyvec-space\",\n    version: 1,\n    materials: [(name: \"м\", color: (0.5, 0.5, 0.5))],\n    objects: [\n        (name: \"пол\", material: \"м\", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),\n        (name: \"дом\", material: \"м\", at: (0.0, 2.0, 0.0), shape: Box(size: (8.0, 4.0, 8.0))),\n        (name: \"ящик\", material: \"м\", at: (1.0, 0.5, 1.0), shape: Box(size: (1.0, 1.0, 1.0))),\n    ],\n)\n";
        let b = boxes(text);
        assert_eq!(b.len(), 3);
        assert!(b[0].is_none(), "у пола-плоскости коробки нет");
        let (lo, hi) = b[1].unwrap();
        assert!((lo - Vec3::new(-4.0, 0.0, -4.0)).length() < 1e-3, "{lo}");
        assert!((hi - Vec3::new(4.0, 4.0, 4.0)).length() < 1e-3, "{hi}");
        // Сверху в точке ящика оба накрывают — берётся меньший.
        assert_eq!(pick(&b, Plane::Top, [1.0, -1.0]), Some(2));
        assert_eq!(pick(&b, Plane::Top, [-3.0, 3.0]), Some(1));
        assert_eq!(pick(&b, Plane::Top, [10.0, 10.0]), None);
        // Сбоку тянем ящик вправо на 0,52 м: в мире это −z, с сеткой 0,05 — ровно −0,5.
        let start = vec![(vec![2], [1.0, 0.5, 1.0])];
        let moved = moved_text(text, &start, Plane::Side.world_delta([0.52, 0.0]), 0.25).unwrap();
        assert!(moved.contains("at: (1.0, 0.5, 0.5)"), "{moved}");
        reyvec_space::SpaceScene::parse(&moved).unwrap();
    }
}
