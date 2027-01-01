//! Сцена 3D в «Формах» (М.8б): новые предметы (из палитры и моделями из «Ассетов»),
//! лампы (кружки в окне, их тянут мышью) и материалы сцены. Правки — текстом файла
//! сцены (`space_edit`), как и у предметов. Камеры уровня (Кам.2): значок с рамкой
//! обзора в окне, его тянут мышью; у выбранной видна зона; «Поставить по виду» и
//! «Посмотреть через камеру».

use std::time::{Duration, Instant};

use egui::{Align, Color32, CursorIcon, Layout, Pos2, Rect, Response, RichText, Stroke, Ui, vec2};
use glam::Vec3;

use super::super::assets::AssetFile;
use super::super::ron_edit::{self, EditError};
use super::super::shape_edit::{self, Part};
use super::super::shapes;
use super::super::space_edit;
use super::super::space_sound;
use super::super::theme::*;
use super::{Action, EditorUi, FieldEdit, ShapeInfo, card, chip, prop, step_field, vec3_fields};

/// Сколько висит подсказка в окне.
const NOTE: Duration = Duration::from_secs(5);

/// Радиус кружка лампы в окне, точки.
const LAMP_DOT: f32 = 7.0;

/// Что помнит окно сцены 3D между кадрами.
#[derive(Default)]
pub(crate) struct SceneUi {
    /// Выбранная метка сцены: лампа, модель или герой (Ур.3).
    pub mark: Option<Mark>,
    drag: Option<LampDrag>,
    /// Подсказка в окне (например, почему модель не встала).
    pub(crate) note: Option<(String, Instant)>,
    /// Имя материала в поле правки (номер, текст).
    material_name: Option<(usize, String)>,
}

/// Метка в окне сцены 3D: то, что не деталь формы, но выбирается и тянется мышью.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mark {
    /// Лампа (номер в списке `lamps`).
    Lamp(usize),
    /// Модель из файла (номер в списке `meshes`, Ур.3).
    Mesh(usize),
    /// Герой: где он стоит в начале (Ур.3).
    Hero,
    /// Камера уровня (номер в списке `cameras`, Кам.2).
    Camera(usize),
    /// Зона акустики (номер в списке `sound_zones`, Пд.1): значок в её середине.
    SoundZone(usize),
    /// Эффект в мире (номер в списке `effects`, Пд.11): значок в его середине.
    Effect(usize),
    /// Окно с интерьером (номер в списке `interiors`, ФИ.2г): значок посреди стекла.
    Window(usize),
}

impl SceneUi {
    /// Номер выбранной лампы.
    pub(crate) fn lamp(&self) -> Option<usize> {
        match self.mark {
            Some(Mark::Lamp(i)) => Some(i),
            _ => None,
        }
    }
}

/// Ближе скольких метров от камеры у окна с интерьером рисуется значок.
const WINDOW_MARK_NEAR: f32 = 12.0;

/// Где метка в сцене (`None` — её нет или запись не читается; модель в руке — у камеры).
fn mark_at(text: &str, m: Mark) -> Option<Vec3> {
    match m {
        Mark::Lamp(i) => space_edit::lamps(text)
            .get(i)?
            .as_ref()
            .map(|l| Vec3::from(l.at)),
        Mark::Mesh(i) => space_edit::meshes(text)
            .get(i)?
            .as_ref()
            .filter(|m| !m.held)
            .map(|m| Vec3::from(m.at)),
        Mark::Hero => space_edit::hero_at(text).map(Vec3::from),
        Mark::Camera(i) => space_edit::cameras(text)
            .get(i)?
            .as_ref()
            .map(|c| Vec3::from(c.eye)),
        Mark::SoundZone(i) => space_sound::zones(text)
            .get(i)?
            .as_ref()
            .map(|z| Vec3::from(z.at)),
        Mark::Effect(i) => crate::editor::space_fx::effects(text)
            .get(i)?
            .as_ref()
            .map(|e| Vec3::from(e.at)),
        Mark::Window(i) => crate::editor::space_windows::windows(text)
            .get(i)?
            .as_ref()
            .map(|w| Vec3::from(w.at)),
    }
}

/// Окно с интерьером, в стекло которого попадает луч `o + d·t` раньше стены (`wall` —
/// расстояние до первой поверхности сцены; стекло стоит на стене, поэтому запас 10 см).
fn window_under(
    text: &str,
    root: &std::path::Path,
    o: Vec3,
    d: Vec3,
    wall: Option<f32>,
) -> Option<usize> {
    let windows = crate::editor::space_windows::windows(text);
    let mut best: Option<(f32, usize)> = None;
    for (i, w) in windows.iter().enumerate() {
        let Some(w) = w else { continue };
        let c = Vec3::from(w.at);
        let (right, up) = w.axes();
        let normal = right.cross(up);
        let denom = d.dot(normal);
        if denom.abs() < 1e-6 {
            continue;
        }
        let t = (c - o).dot(normal) / denom;
        if t <= 0.0 || wall.is_some_and(|wall| t > wall + 0.1) {
            continue;
        }
        let size = crate::editor::space_windows::room_cached(root, &w.room)
            .map_or([1.4, 1.6], |r| r.window.size);
        let q = o + d * t - c;
        if q.dot(right).abs() <= size[0] * 0.5
            && q.dot(up).abs() <= size[1] * 0.5
            && best.is_none_or(|(bt, _)| t < bt)
        {
            best = Some((t, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Поставить метку на место `at`.
fn move_mark(text: &str, m: Mark, at: [f64; 3]) -> Result<String, EditError> {
    match m {
        Mark::Lamp(i) => space_edit::move_lamp(text, i, at),
        Mark::Mesh(i) => space_edit::move_mesh(text, i, at),
        Mark::Hero => space_edit::move_hero(text, at),
        Mark::Camera(i) => space_edit::move_camera(text, i, at),
        Mark::SoundZone(i) => space_sound::move_zone(text, i, at),
        Mark::Effect(i) => crate::editor::space_fx::move_effect(text, i, at),
        Mark::Window(i) => crate::editor::space_windows::move_window(text, i, at),
    }
}

/// Рамка обзора камеры уровня в сцене: глаз и четыре угла кадра 16:9 на `depth` м
/// впереди (Кам.2). Так в окне видно, куда камера смотрит и что попадёт в кадр.
pub(crate) fn camera_frustum(c: &reyvec_space::Camera3Entry, depth: f32) -> (Vec3, [Vec3; 4]) {
    let eye = Vec3::from(c.eye);
    let view = reyvec_sdf::Camera3D::looking_at(eye, Vec3::from(c.look_at));
    let (f, r, u) = (view.forward(), view.right(), view.up());
    let h = (c.fov_y() * 0.5).tan() * depth;
    let w = h * 16.0 / 9.0;
    let mid = eye + f * depth;
    (
        eye,
        [
            mid - r * w + u * h,
            mid + r * w + u * h,
            mid + r * w - u * h,
            mid - r * w - u * h,
        ],
    )
}

/// Свойства монитора (заготовки уровня): какой экран он показывает, размер стекла и
/// подставка. Ответ — новый монитор и «окончательная ли правка» (`false` — число ещё
/// тянут мышью).
fn monitor_fields(
    ui: &mut Ui,
    scene_dir: &std::path::Path,
    m: &space_edit::Monitor,
) -> Option<(space_edit::Monitor, bool)> {
    let mut out = None;
    prop(ui, "Показывает экран");
    let now = if m.ui.is_empty() {
        "— выключен —".to_owned()
    } else {
        m.ui.clone()
    };
    crate::editor::widgets::combo("monitor-screen")
        .selected_text(now)
        .width(ui.available_width().min(220.0))
        .show_ui(ui, |ui| {
            // Список читается, только пока он открыт.
            let screens = space_edit::screens_for_scene(scene_dir);
            if ui
                .selectable_label(m.ui.is_empty(), "— выключен —")
                .clicked()
            {
                out = Some((
                    space_edit::Monitor {
                        ui: String::new(),
                        ..m.clone()
                    },
                    true,
                ));
            }
            for name in &screens {
                if ui.selectable_label(*name == m.ui, name.as_str()).clicked() {
                    out = Some((
                        space_edit::Monitor {
                            ui: name.clone(),
                            ..m.clone()
                        },
                        true,
                    ));
                }
            }
            if screens.is_empty() {
                ui.label(
                    RichText::new("В папке ui проекта нет экранов (.rui)")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            }
        });
    if !m.ui.is_empty() && !space_edit::screens_for_scene(scene_dir).contains(&m.ui) {
        ui.label(
            RichText::new(format!(
                "Экрана ui/{}.rui нет: монитор покажет тёмное стекло",
                m.ui
            ))
            .color(BAD)
            .size(FONT_SMALL),
        );
    }
    prop(ui, "Размер экрана, м");
    ui.horizontal(|ui| {
        for k in 0..2 {
            let v = f64::from(m.size[k]);
            if let Some(FieldEdit::Value(x, commit)) =
                super::num_field(ui, v, 0.005, None, if k == 0 { " ш" } else { " в" }, true)
            {
                let mut size = m.size;
                size[k] = (x as f32).clamp(0.05, 10.0);
                out = Some((space_edit::Monitor { size, ..m.clone() }, commit));
            }
        }
    });
    let mut stand = m.stand;
    if ui
        .checkbox(&mut stand, "На подставке")
        .on_hover_text("Без подставки монитор вешают на стену: его место — середина экрана")
        .changed()
    {
        out = Some((space_edit::Monitor { stand, ..m.clone() }, true));
    }
    let mut shared = m.shared;
    if ui
        .checkbox(&mut shared, "Общий с другими")
        .on_hover_text(
            "Без галочки у монитора свой экран: свои данные, прокрутка и нажатия. С галочкой \
             все такие мониторы с этим экраном показывают одно и то же",
        )
        .changed()
    {
        out = Some((
            space_edit::Monitor {
                shared,
                ..m.clone()
            },
            true,
        ));
    }
    out
}

/// Двенадцать рёбер коробки с серединой `at` и размерами `size`.
pub(super) fn box_edges(at: [f32; 3], size: [f32; 3]) -> Vec<(Vec3, Vec3)> {
    let c = Vec3::from(at);
    let h = Vec3::from(size) * 0.5;
    let p = |x: f32, y: f32, z: f32| c + Vec3::new(x * h.x, y * h.y, z * h.z);
    let mut out = Vec::new();
    for a in [-1.0, 1.0] {
        for b in [-1.0, 1.0] {
            out.push((p(-1.0, a, b), p(1.0, a, b)));
            out.push((p(a, -1.0, b), p(a, 1.0, b)));
            out.push((p(a, b, -1.0), p(a, b, 1.0)));
        }
    }
    out
}

/// Лампу (модель, героя) тянут мышью.
struct LampDrag {
    mark: Mark,
    text: String,
    at: Vec3,
    /// По вертикали (Shift в начале), иначе по полу.
    vertical: bool,
    /// Плоскость, по которой ходит лампа (нормаль): пол на её высоте, а если камера
    /// смотрит почти вдоль пола или тянут вверх — стена к камере.
    normal: Vec3,
    /// Точка плоскости под мышью в начале.
    grab: Vec3,
}

/// Точка, где луч встречает плоскость через `point` с нормалью `normal`.
fn plane_hit(o: Vec3, d: Vec3, point: Vec3, normal: Vec3) -> Option<Vec3> {
    let den = d.dot(normal);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (point - o).dot(normal) / den;
    (t > 0.0).then(|| o + d * t)
}

impl LampDrag {
    /// Начать тянуть лампу с места `at` лучом `o + d·t`.
    fn new(mark: Mark, text: String, at: Vec3, vertical: bool, o: Vec3, d: Vec3) -> Self {
        let mut wall = at - o;
        wall.y = 0.0;
        let wall = wall.try_normalize().unwrap_or(Vec3::Z);
        // Вдоль пола под малым углом точка на нём убегает далеко: тогда — по стене.
        let normal = if vertical || d.y.abs() < 0.2 {
            wall
        } else {
            Vec3::Y
        };
        let grab = plane_hit(o, d, at, normal).unwrap_or(at);
        Self {
            mark,
            text,
            at,
            vertical,
            normal,
            grab,
        }
    }

    fn at(&self, o: Vec3, d: Vec3) -> Option<Vec3> {
        let p = plane_hit(o, d, self.at, self.normal)?;
        let moved = self.at + (p - self.grab);
        Some(if self.vertical {
            Vec3::new(self.at.x, moved.y, self.at.z)
        } else {
            Vec3::new(moved.x, self.at.y, moved.z)
        })
    }
}

fn lamp_color(l: &reyvec_space::space_file::LampEntry) -> Color32 {
    let [r, g, b] = space_edit::srgb(&l.color);
    Color32::from_rgb(r, g, b)
}

impl EditorUi {
    /// Луч из точки экрана в координатах сцены.
    pub(super) fn scene_ray(&self, ui: &Ui, shape: &ShapeInfo, pos: Pos2) -> (Vec3, Vec3) {
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let x = (pos.x - screen.left()) / screen.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - screen.top()) / screen.height() * 2.0;
        let (o, d) = shape.camera.ray([x, y], aspect);
        (o - Vec3::from(shape.shift), d)
    }

    /// Куда в сцене попадает точка экрана: поверхность предмета, иначе пол, иначе три
    /// метра перед камерой.
    pub(super) fn scene_point(&self, ui: &Ui, shape: &ShapeInfo, pos: Pos2) -> Vec3 {
        let (o, d) = self.scene_ray(ui, shape, pos);
        let far = shape.camera.far;
        shapes::hit(shape.text, shape.hidden, o, d, far)
            .or_else(|| space_edit::on_floor(o, d, far))
            .unwrap_or(o + d * 3.0)
    }

    /// Подсказка в окне на несколько секунд.
    pub(super) fn scene_note(&mut self, text: impl Into<String>) {
        self.world.space.note = Some((text.into(), Instant::now()));
    }

    /// Правка сцены: в файл или подсказкой, почему нельзя.
    pub(super) fn scene_send(&mut self, r: Result<String, EditError>, commit: bool) {
        match r {
            Ok(text) => self.actions.push(Action::ShapeText { text, commit }),
            Err(e) => self.scene_note(e.0),
        }
    }

    /// Модель из «Ассетов» тащат в окно сцены: рамка, отпустили — новый предмет там, куда
    /// показывает мышь (на поверхность предмета или на пол).
    pub(super) fn scene_drop(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
        rect: Rect,
    ) {
        // Фб.4: модель тянут к точке крепления предмета — точки видны, ближайшая ловит.
        let target = self.socket_targets(ui, response, shape, rect);
        let is_model = |f: &AssetFile| {
            f.0.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(shapes::is_shape)
        };
        let ext = |f: &AssetFile| {
            f.0.extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default()
        };
        // Ур.7: модель glTF встаёт в сцену, скрипт ложится на предмет под мышью.
        let is_gltf = |f: &AssetFile| matches!(ext(f).as_str(), "glb" | "gltf");
        let is_script = |f: &AssetFile| ext(f) == "luau";
        // Ур.13: другой файл сцены 3D встаёт частью уровня.
        let is_level = |f: &AssetFile| ext(f) == "rspace";
        if response
            .dnd_hover_payload::<AssetFile>()
            .is_some_and(|f| is_model(&f) || is_gltf(&f) || is_script(&f) || is_level(&f))
        {
            ui.painter().rect_stroke(
                rect.shrink(1.0),
                0,
                Stroke::new(LINE_FOCUS, ACCENT),
                egui::StrokeKind::Inside,
            );
        }
        let Some(f) = response.dnd_release_payload::<AssetFile>() else {
            return;
        };
        let Some(pos) = response.hover_pos() else {
            return;
        };
        if is_level(&f) {
            let Some(file) = space_edit::relative(shape.root, &f.0) else {
                self.scene_note("Файл не из этого проекта: уровень его не найдёт");
                return;
            };
            let at = space_edit::rounded(self.scene_point(ui, shape, pos));
            match shape_edit::level_part_add(shape.text, &file, at) {
                Ok(text) => {
                    self.scene_note(format!("Часть {file} — в уровне"));
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(format!("Часть не встала: {}", e.0)),
            }
            return;
        }
        if is_gltf(&f) || is_script(&f) {
            let Some(file) = space_edit::relative(shape.root, &f.0) else {
                self.scene_note("Файл не из этого проекта: сцена его не найдёт");
                return;
            };
            if is_gltf(&f) {
                let at = space_edit::rounded(self.scene_point(ui, shape, pos));
                match space_edit::add_mesh(shape.text, &file, at) {
                    Ok((text, i)) => {
                        self.world.shape_selected.clear();
                        self.world.space.mark = Some(Mark::Mesh(i));
                        self.actions.push(Action::ShapeText { text, commit: true });
                    }
                    Err(e) => self.scene_note(format!("Модель не встала: {}", e.0)),
                }
                return;
            }
            let (o, d) = self.scene_ray(ui, shape, pos);
            let Some(p) = shapes::pick(shape.text, shape.hidden, o, d, shape.camera.far) else {
                self.scene_note("Скрипт кладут на предмет: отпустите его над предметом");
                return;
            };
            match space_edit::add_behaviour(shape.text, p[0], &file) {
                Ok(text) => {
                    self.world.shape_selected = vec![p[0]];
                    self.world.shape_more.clear();
                    self.scene_note(format!("Скрипт {file} — на предмете"));
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(format!("Скрипт не лёг: {}", e.0)),
            }
            return;
        }
        if !is_model(&f) {
            return;
        }
        let Some(model) = space_edit::model_for_scene(shape.root, &f.0) else {
            self.scene_note(format!(
                "Модель не встала: сцена берёт модели только из своей папки models ({})",
                shape.root.join("models").display()
            ));
            return;
        };
        if let Some(t) = target {
            match super::super::socket_edit::add_on_socket(shape.text, &model, &t.object, &t.socket)
            {
                Ok((text, i)) => {
                    self.world.shape_selected = vec![i];
                    self.world.space.mark = None;
                    self.scene_note(format!("Деталь — на точке «{}» у «{}»", t.socket, t.object));
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(format!("Деталь не встала на точку: {}", e.0)),
            }
            return;
        }
        let at = space_edit::rounded(self.scene_point(ui, shape, pos));
        match space_edit::add_model(shape.text, &model, at) {
            Ok((text, i)) => {
                self.world.shape_selected = vec![i];
                self.world.space.mark = None;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Err(e) => self.scene_note(format!("Модель не встала: {}", e.0)),
        }
    }

    /// Метки в окне: кружки ламп, значки моделей и героя. Ответ — где какая на экране.
    pub(super) fn lamp_dots(&self, ui: &Ui, shape: &ShapeInfo, rect: Rect) -> Vec<(Mark, Pos2)> {
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let painter = ui.painter_at(rect);
        let shift = Vec3::from(shape.shift);
        let to_screen = |at: Vec3| {
            let n = shape.camera.project(at + shift, aspect)?;
            (n.z > 0.0 && n.z <= 1.0).then(|| {
                Pos2::new(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                )
            })
        };
        let chosen =
            |m: Mark| self.world.space.mark == Some(m) && self.world.shape_selected.is_empty();
        let mut out = Vec::new();
        for (i, lamp) in space_edit::lamps(shape.text).iter().enumerate() {
            let Some(l) = lamp else { continue };
            let Some(p) = to_screen(Vec3::from(l.at)) else {
                continue;
            };
            let selected = chosen(Mark::Lamp(i));
            let ring = if selected { ACCENT } else { TEXT };
            // Лучики, кружок цвета лампы и обводка.
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let dir = vec2(a.cos(), a.sin());
                painter.line_segment(
                    [p + dir * (LAMP_DOT + 2.0), p + dir * (LAMP_DOT + 6.0)],
                    Stroke::new(1.5, ring),
                );
            }
            painter.circle_filled(p, LAMP_DOT, lamp_color(l));
            painter.circle_stroke(
                p,
                LAMP_DOT,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            out.push((Mark::Lamp(i), p));
        }
        // Камеры уровня (Кам.2): рамка обзора, у выбранной — линия взгляда и зона.
        for (i, cam) in space_edit::cameras(shape.text).iter().enumerate() {
            let Some(c) = cam else { continue };
            let selected = chosen(Mark::Camera(i));
            let color = if selected { ACCENT } else { TEXT_DIM };
            let line = |a: Vec3, b: Vec3, w: f32| {
                if let (Some(pa), Some(pb)) = (to_screen(a), to_screen(b)) {
                    painter.line_segment([pa, pb], Stroke::new(w, color));
                }
            };
            let (eye, corners) = camera_frustum(c, 0.8);
            for k in 0..4 {
                line(eye, corners[k], 1.0);
                line(corners[k], corners[(k + 1) % 4], 1.5);
            }
            if selected {
                line(eye, Vec3::from(c.look_at), 1.0);
                if let Some(z) = &c.zone {
                    for (a, b) in box_edges(z.at, z.size) {
                        line(a, b, 1.5);
                    }
                }
            }
            let Some(p) = to_screen(eye) else { continue };
            let ring = if selected { ACCENT } else { TEXT };
            painter.circle_filled(p, LAMP_DOT + 3.0, PANEL.gamma_multiply(0.85));
            painter.circle_stroke(
                p,
                LAMP_DOT + 3.0,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            crate::editor::icons::paint_sized(&painter, p, 12.0, "video", ring);
            out.push((Mark::Camera(i), p));
        }
        // Зоны звука (Пд.1): коробка тонкой линией, у выбранной — ярче; значок в середине.
        for (i, zone) in space_sound::zones(shape.text).iter().enumerate() {
            let Some(z) = zone else { continue };
            let selected = chosen(Mark::SoundZone(i));
            let color = if selected {
                ACCENT
            } else {
                TEXT_DIM.gamma_multiply(0.6)
            };
            for (a, b) in box_edges(z.at, z.size) {
                if let (Some(pa), Some(pb)) = (to_screen(a), to_screen(b)) {
                    painter.line_segment(
                        [pa, pb],
                        Stroke::new(if selected { 1.5 } else { 1.0 }, color),
                    );
                }
            }
            let Some(p) = to_screen(Vec3::from(z.at)) else {
                continue;
            };
            let ring = if selected { ACCENT } else { TEXT };
            painter.circle_filled(p, LAMP_DOT + 3.0, PANEL.gamma_multiply(0.85));
            painter.circle_stroke(
                p,
                LAMP_DOT + 3.0,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            crate::editor::icons::paint_sized(&painter, p, 12.0, "volume-2", ring);
            out.push((Mark::SoundZone(i), p));
        }
        // Эффекты в мире (Пд.11): плоская рамка размера эффекта, значок искр в середине.
        for (i, fx) in crate::editor::space_fx::effects(shape.text)
            .iter()
            .enumerate()
        {
            let Some(e) = fx else { continue };
            let selected = chosen(Mark::Effect(i));
            let color = if selected {
                ACCENT
            } else {
                TEXT_DIM.gamma_multiply(0.6)
            };
            // Рамка — как прямоугольник эффекта в кадре: «как поставлен» — по повороту,
            // остальные — лицом к окну.
            let c = Vec3::from(e.at);
            let (right, up) = match e.face {
                reyvec_space::effects::EffectFace::Fixed => {
                    let m = reyvec_sdf::shape3d::rotation(e.turn);
                    (m * Vec3::X, m * Vec3::Y)
                }
                _ => {
                    let to_eye = shape.camera.eye - Vec3::from(shape.shift) - c;
                    let look = Vec3::new(to_eye.x, 0.0, to_eye.z)
                        .try_normalize()
                        .unwrap_or(Vec3::Z);
                    (Vec3::Y.cross(look), Vec3::Y)
                }
            };
            let (r, u) = (right * e.size[0] * 0.5, up * e.size[1] * 0.5);
            let corners = [c - r - u, c + r - u, c + r + u, c - r + u];
            for k in 0..4 {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                if let (Some(pa), Some(pb)) = (to_screen(a), to_screen(b)) {
                    painter.line_segment(
                        [pa, pb],
                        Stroke::new(if selected { 1.5 } else { 1.0 }, color),
                    );
                }
            }
            let Some(p) = to_screen(Vec3::from(e.at)) else {
                continue;
            };
            let ring = if selected { ACCENT } else { TEXT };
            painter.circle_filled(p, LAMP_DOT + 3.0, PANEL.gamma_multiply(0.85));
            painter.circle_stroke(
                p,
                LAMP_DOT + 3.0,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            crate::editor::icons::paint_sized(&painter, p, 12.0, "sparkles", ring);
            out.push((Mark::Effect(i), p));
        }
        // Окна с интерьером (ФИ.2г): рамка стекла по размеру проёма комнаты, значок в
        // середине.
        let eye = shape.camera.eye - Vec3::from(shape.shift);
        for (i, win) in crate::editor::space_windows::windows(shape.text)
            .iter()
            .enumerate()
        {
            let Some(w) = win else { continue };
            let selected = chosen(Mark::Window(i));
            let color = if selected {
                ACCENT
            } else {
                TEXT_DIM.gamma_multiply(0.6)
            };
            let c = Vec3::from(w.at);
            let (right, up) = w.axes();
            // Стекло спиной к камере (с тыльной стороны дома) не рисуется: иначе сетка
            // рамок сквозь стену.
            if !selected && (eye - c).dot(right.cross(up)) <= 0.0 {
                continue;
            }
            let size = crate::editor::space_windows::room_cached(shape.root, &w.room)
                .map_or([1.4, 1.6], |r| r.window.size);
            let (r, u) = (right * size[0] * 0.5, up * size[1] * 0.5);
            let corners = [c - r - u, c + r - u, c + r + u, c - r + u];
            for k in 0..4 {
                let (a, b) = (corners[k], corners[(k + 1) % 4]);
                if let (Some(pa), Some(pb)) = (to_screen(a), to_screen(b)) {
                    painter.line_segment(
                        [pa, pb],
                        Stroke::new(if selected { 1.5 } else { 1.0 }, color),
                    );
                }
            }
            // Окон на фасаде сотни: значок только у выбранного и у ближних к камере,
            // остальные выбираются в иерархии или подходом ближе.
            let near = (c - eye).length() < WINDOW_MARK_NEAR;
            let Some(p) = to_screen(c).filter(|_| selected || near) else {
                continue;
            };
            let ring = if selected { ACCENT } else { TEXT };
            painter.circle_filled(p, LAMP_DOT + 3.0, PANEL.gamma_multiply(0.85));
            painter.circle_stroke(
                p,
                LAMP_DOT + 3.0,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            crate::editor::icons::paint_sized(&painter, p, 12.0, "app-window", ring);
            out.push((Mark::Window(i), p));
        }
        // Модели из файлов и герой (Ур.3): значок в кружке у ног.
        let count = space_edit::meshes(shape.text).len();
        let others = (0..count)
            .map(Mark::Mesh)
            .chain(std::iter::once(Mark::Hero));
        for m in others {
            let Some(p) = mark_at(shape.text, m).and_then(to_screen) else {
                continue;
            };
            let selected = chosen(m);
            let ring = if selected { ACCENT } else { TEXT };
            painter.circle_filled(p, LAMP_DOT + 3.0, PANEL.gamma_multiply(0.85));
            painter.circle_stroke(
                p,
                LAMP_DOT + 3.0,
                Stroke::new(if selected { 2.5 } else { 1.5 }, ring),
            );
            let monitor = match m {
                Mark::Mesh(i) => space_edit::meshes(shape.text)
                    .get(i)
                    .and_then(|e| e.as_ref())
                    .is_some_and(|e| space_edit::Monitor::of(&e.mesh).is_some()),
                _ => false,
            };
            let icon = match m {
                Mark::Hero => "person",
                _ if monitor => "monitor",
                _ => "box",
            };
            crate::editor::icons::paint_sized(&painter, p, 12.0, icon, ring);
            out.push((m, p));
        }
        out
    }

    /// Мышь у ламп: щелчок выбирает лампу, левая тянет её по полу (с Shift — вверх и
    /// вниз). `true` — мышь занята лампой, деталям её не отдавать.
    pub(super) fn lamp_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
        dots: &[(Mark, Pos2)],
    ) -> bool {
        if let Some(drag) = &self.world.space.drag {
            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(pos) = response.interact_pointer_pos() {
                    let (o, d) = self.scene_ray(ui, shape, pos);
                    if let Some(at) = drag.at(o, d) {
                        let r = move_mark(&drag.text, drag.mark, space_edit::rounded(at));
                        self.scene_send(r, false);
                    }
                }
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            } else {
                self.world.space.drag = None;
                self.actions.push(Action::EndEdit);
            }
            return true;
        }
        let hover = response.hover_pos();
        let under = |p: Option<Pos2>| {
            let p = p?;
            dots.iter()
                .filter(|(_, d)| d.distance(p) <= LAMP_DOT + 5.0)
                .min_by(|a, b| a.1.distance(p).total_cmp(&b.1.distance(p)))
                .map(|(i, _)| *i)
        };
        if under(hover).is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        // Тянуть начинают, сдвинув мышь: лампа — та, где кнопку нажали.
        let pressed = ui.input(|i| i.pointer.press_origin());
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(m) = under(pressed)
            && let Some(at) = mark_at(shape.text, m)
            && let Some(pos) = pressed
        {
            let vertical = ui.input(|i| i.modifiers.shift);
            let (o, d) = self.scene_ray(ui, shape, pos);
            let drag = LampDrag::new(m, shape.text.to_owned(), at, vertical, o, d);
            self.world.space.mark = Some(m);
            self.world.shape_selected.clear();
            self.world.space.drag = Some(drag);
            return true;
        }
        if response.clicked_by(egui::PointerButton::Primary)
            && let Some(m) = under(response.interact_pointer_pos())
        {
            self.world.space.mark = Some(m);
            self.world.shape_selected.clear();
            return true;
        }
        // Щелчок по стеклу окна с интерьером выбирает окно, а не стену за ним (значки
        // есть только у ближних окон).
        if response.clicked_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            let (o, d) = self.scene_ray(ui, shape, pos);
            let wall = shapes::hit(shape.text, shape.hidden, o, d, shape.camera.far)
                .map(|p| (p - o).length());
            if let Some(i) = window_under(shape.text, shape.root, o, d, wall) {
                self.world.space.mark = Some(Mark::Window(i));
                self.world.shape_selected.clear();
                return true;
            }
        }
        false
    }

    /// Подсказка в углу окна сцены, пока не устарела.
    pub(super) fn scene_note_chip(&mut self, painter: &egui::Painter, at: Pos2) {
        if let Some((text, when)) = &self.world.space.note {
            if when.elapsed() > NOTE {
                self.world.space.note = None;
            } else {
                chip(painter, at, text, ACCENT);
            }
        }
    }

    /// Модели, герой и лампы строками под предметами в иерархии (Ур.3: в иерархии всё,
    /// что есть в сцене, как в Unreal).
    pub(super) fn lamp_rows(&mut self, ui: &mut Ui, text: &str, query: &str) {
        let meshes = space_edit::meshes(text);
        let lamps = space_edit::lamps(text);
        let hero = space_edit::hero_at(text).is_some();
        let mut rows: Vec<(Mark, String, &str)> = Vec::new();
        for (i, m) in meshes.iter().enumerate() {
            let name = m
                .as_ref()
                .map(|m| m.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Модель {}", i + 1));
            rows.push((
                Mark::Mesh(i),
                name,
                "Выбрать модель (её значок в окне тянут мышью)",
            ));
        }
        if hero {
            rows.push((
                Mark::Hero,
                "Герой".into(),
                "Где герой стоит в начале (значок тянут мышью)",
            ));
        }
        for i in 0..lamps.len() {
            rows.push((
                Mark::Lamp(i),
                format!("Лампа {}", i + 1),
                "Выбрать лампу (её кружок в окне тянут мышью)",
            ));
        }
        for (i, c) in space_edit::cameras(text).iter().enumerate() {
            let name = c
                .as_ref()
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| format!("Камера {}", i + 1));
            rows.push((
                Mark::Camera(i),
                name,
                "Выбрать камеру уровня (её значок в окне тянут мышью)",
            ));
        }
        for (i, z) in space_sound::zones(text).iter().enumerate() {
            rows.push((
                Mark::SoundZone(i),
                space_sound::zone_label(i, z.as_ref()),
                "Выбрать зону звука (её значок в окне тянут мышью)",
            ));
        }
        for (i, e) in crate::editor::space_fx::effects(text).iter().enumerate() {
            rows.push((
                Mark::Effect(i),
                crate::editor::space_fx::effect_label(i, e.as_ref()),
                "Выбрать эффект (его значок в окне тянут мышью)",
            ));
        }
        for (i, w) in crate::editor::space_windows::windows(text)
            .iter()
            .enumerate()
        {
            rows.push((
                Mark::Window(i),
                crate::editor::space_windows::window_label(i, w.as_ref()),
                "Выбрать окно с интерьером (его значок в окне тянут мышью)",
            ));
        }
        rows.retain(|(_, name, _)| name.to_lowercase().contains(query));
        if rows.is_empty() {
            return;
        }
        ui.add_space(GAP_M);
        let mut last = None;
        for (m, name, hint) in rows {
            let group = match m {
                Mark::Mesh(_) => "Модели",
                Mark::Hero => "Герой",
                Mark::Lamp(_) => "Лампы",
                Mark::Camera(_) => "Камеры",
                Mark::SoundZone(_) => "Звук",
                Mark::Effect(_) => "Эффекты",
                Mark::Window(_) => "Окна с интерьером",
            };
            if last != Some(group) {
                ui.label(RichText::new(group).color(MUTED).size(FONT_SMALL));
                last = Some(group);
            }
            let on = self.world.space.mark == Some(m) && self.world.shape_selected.is_empty();
            if ui
                .selectable_label(on, format!("    {name}"))
                .on_hover_text(hint)
                .clicked()
            {
                self.world.space.mark = Some(m);
                self.world.shape_selected.clear();
            }
        }
    }

    /// Инспектор всей сцены: новый предмет, материалы, лампы.
    pub(super) fn scene_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, root: &Part) {
        if self.world.shape_selected.is_empty()
            && let Some(i) = self.world.space.lamp()
            && i < space_edit::lamps(shape.text).len()
        {
            self.lamp_inspector(ui, shape, i);
            return;
        }
        if self.world.shape_selected.is_empty()
            && let Some(Mark::Camera(i)) = self.world.space.mark
            && i < space_edit::cameras(shape.text).len()
        {
            self.camera_inspector(ui, shape, i);
            return;
        }
        if self.world.shape_selected.is_empty()
            && let Some(Mark::SoundZone(i)) = self.world.space.mark
            && i < space_sound::zones(shape.text).len()
        {
            self.sound_zone_inspector(ui, shape, i);
            return;
        }
        if self.world.shape_selected.is_empty()
            && let Some(Mark::Effect(i)) = self.world.space.mark
            && i < crate::editor::space_fx::effects(shape.text).len()
        {
            self.effect_inspector(ui, shape, i);
            return;
        }
        if self.world.shape_selected.is_empty()
            && let Some(Mark::Window(i)) = self.world.space.mark
            && i < crate::editor::space_windows::windows(shape.text).len()
        {
            self.window_inspector(ui, shape, i);
            return;
        }
        if self.world.shape_selected.is_empty()
            && let Some(m @ (Mark::Mesh(_) | Mark::Hero)) = self.world.space.mark
            && mark_at(shape.text, m).is_some()
        {
            self.mark_inspector(ui, shape, m);
            return;
        }
        ui.label(RichText::new("Сцена 3D").size(FONT_TITLE).color(TEXT));
        ui.label(
            RichText::new(format!(
                "Предметов: {}. Выберите предмет щелчком в окне или в иерархии.",
                root.children.len()
            ))
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        // Части уровня (Ур.13): другие файлы сцены целиком.
        self.parts_card(ui, shape);
        let mut new = None;
        let mut monitor = false;
        card(ui, "Новый предмет", |ui| {
            ui.label(
                RichText::new(
                    "Модель — перетащите её файл из «Ассетов» в окно: встанет, куда показывает \
                     мышь. Простая форма — кнопкой: встанет на пол посреди окна.",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            ui.horizontal_wrapped(|ui| {
                for kind in shape_edit::PALETTE {
                    if ui
                        .button(format!("+ {}", shape_edit::label(kind)))
                        .clicked()
                    {
                        new = Some(kind);
                    }
                }
                if ui
                    .button("+ Монитор")
                    .on_hover_text(
                        "Монитор с экраном интерфейса: встанет на пол посреди окна. Какой экран \
                         он показывает — в его свойствах.",
                    )
                    .clicked()
                {
                    monitor = true;
                }
            });
        });
        if monitor && let Some(rect) = self.viewport {
            let at = space_edit::rounded(self.scene_point(ui, shape, rect.center()));
            let screens = space_edit::screens_for_scene(shape.root);
            // Первый экран — главное меню, если оно есть: сразу видно, что монитор живой.
            let first = ["main", "menu", "demo"]
                .iter()
                .find(|n| screens.iter().any(|s| s == *n))
                .map(|n| (*n).to_owned())
                .or_else(|| screens.first().cloned())
                .unwrap_or_default();
            match space_edit::add_monitor(shape.text, &first, at) {
                Ok((text, i)) => {
                    self.world.shape_selected.clear();
                    self.world.space.mark = Some(Mark::Mesh(i));
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(format!("Монитор не встал: {}", e.0)),
            }
        }
        if let Some(kind) = new
            && let Some(rect) = self.viewport
        {
            let p = self.scene_point(ui, shape, rect.center());
            // Простая форма 20 см — серединой на 10 см выше точки, чтобы стоять на полу.
            let at = space_edit::rounded(p + Vec3::Y * 0.1);
            let shape_text = shape_edit::part_shape(kind, 0.2);
            match space_edit::add_object(shape.text, shape_edit::label(kind), &shape_text, at) {
                Ok((text, i)) => {
                    self.world.shape_selected = vec![i];
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(e.0),
            }
        }
        self.materials_card(ui, shape.text);
        let lamps = space_edit::lamps(shape.text);
        let mut add = false;
        let mut pick = None;
        card(ui, "Лампы", |ui| {
            for (i, l) in lamps.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
                    let c = l.as_ref().map_or(MUTED, lamp_color);
                    ui.painter().circle_filled(rect.center(), 5.0, c);
                    if ui.link(format!("Лампа {}", i + 1)).clicked() {
                        pick = Some(i);
                    }
                    if let Some(l) = l {
                        ui.label(
                            RichText::new(format!("сила {}, на {} м", l.power, l.range))
                                .color(MUTED)
                                .size(FONT_SMALL),
                        );
                    }
                });
            }
            if ui
                .button("+ Лампа")
                .on_hover_text("Новая лампа над серединой окна, в 1,5 м от пола")
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = pick {
            self.world.space.mark = Some(Mark::Lamp(i));
        }
        if add && let Some(rect) = self.viewport {
            let mut p = self.scene_point(ui, shape, rect.center());
            p.y = p.y.max(0.0) + 1.5;
            let r = space_edit::add_lamp(shape.text, space_edit::rounded(p));
            if r.is_ok() {
                self.world.space.mark = Some(Mark::Lamp(lamps.len()));
            }
            self.scene_send(r, true);
        }
        self.cameras_card(ui, shape);
        self.sound_card(ui, shape);
        self.effects_card(ui, shape);
        self.windows_card(ui, shape);
    }

    /// Камера окна редактора в координатах сцены: глаз и точка в 5 м впереди.
    pub(super) fn view_in_scene(shape: &ShapeInfo) -> ([f64; 3], [f64; 3]) {
        let shift = Vec3::from(shape.shift);
        let eye = shape.camera.eye - shift;
        let look = eye + shape.camera.forward() * 5.0;
        (space_edit::rounded(eye), space_edit::rounded(look))
    }

    /// Карточка «Камеры» (Кам.2): камеры уровня строками и новая — по виду окна.
    fn cameras_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let cams = space_edit::cameras(shape.text);
        let mut add = false;
        let mut pick = None;
        card(ui, "Камеры", |ui| {
            ui.label(
                RichText::new(
                    "Камера уровня показывает кадр, пока герой в её зоне или пока скрипт \
                     включил её: scene.camera(\"имя\").",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
            for (i, c) in cams.iter().enumerate() {
                ui.horizontal(|ui| {
                    let name = c.as_ref().map_or_else(
                        || format!("Камера {} (не читается)", i + 1),
                        |c| c.name.clone(),
                    );
                    if ui.link(name).clicked() {
                        pick = Some(i);
                    }
                    if let Some(c) = c {
                        let mut what = Vec::new();
                        if c.zone.is_some() {
                            what.push("зона");
                        }
                        if c.follow {
                            what.push("следит");
                        }
                        if !what.is_empty() {
                            ui.label(RichText::new(what.join(", ")).color(MUTED).size(FONT_SMALL));
                        }
                    }
                });
            }
            if ui
                .button("+ Камера по виду")
                .on_hover_text("Новая камера уровня там, где сейчас камера окна, и смотрит туда же")
                .clicked()
            {
                add = true;
            }
        });
        if let Some(i) = pick {
            self.world.space.mark = Some(Mark::Camera(i));
            self.world.shape_selected.clear();
        }
        if add {
            let (eye, look) = Self::view_in_scene(shape);
            match space_edit::add_camera(shape.text, eye, look) {
                Ok((text, i)) => {
                    self.world.space.mark = Some(Mark::Camera(i));
                    self.world.shape_selected.clear();
                    self.actions.push(Action::ShapeText { text, commit: true });
                }
                Err(e) => self.scene_note(e.0),
            }
        }
    }

    /// Инспектор камеры уровня (Кам.2): имя, место и взгляд, угол обзора, переход,
    /// «следить за героем», зона; по виду окна, посмотреть через неё, убрать.
    fn camera_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, i: usize) {
        let text = shape.text;
        let Some(Some(c)) = space_edit::cameras(text).get(i).cloned() else {
            ui.label(RichText::new("Камера не читается: правьте файл").color(BAD));
            return;
        };
        ui.label(RichText::new(c.name.clone()).size(FONT_TITLE).color(TEXT));
        ui.label(
            RichText::new(
                "Камера уровня. Значок в окне тянут мышью по полу, с Shift — вверх и вниз; \
                 камера смотрит в ту же сторону.",
            )
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        let mut look_through = false;
        card(ui, "Камера", |ui| {
            ui.horizontal(|ui| {
                prop(ui, "Имя");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut name = c.name.clone();
                    let r = ui.text_edit_singleline(&mut name);
                    if r.changed() && !name.trim().is_empty() {
                        out.push((
                            space_edit::set_camera(text, i, "name", &shape_edit::quoted(&name)),
                            false,
                        ));
                    }
                    if r.lost_focus() {
                        end = true;
                    }
                });
            });
            prop(ui, "Где стоит, м");
            match vec3_fields(ui, c.eye.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => out.push((
                    space_edit::set_camera(text, i, "eye", &shape_edit::triple(x)),
                    commit,
                )),
                Some((None, true)) => end = true,
                _ => {}
            }
            prop(ui, "Куда смотрит, м");
            match vec3_fields(ui, c.look_at.map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => out.push((
                    space_edit::set_camera(text, i, "look_at", &shape_edit::triple(x)),
                    commit,
                )),
                Some((None, true)) => end = true,
                _ => {}
            }
            for (field, name, v, speed, step, lo, hi) in [
                (
                    "fov",
                    "Угол обзора, ° (0 — как у игры)",
                    c.fov,
                    0.2,
                    5.0,
                    0.0,
                    120.0,
                ),
                ("blend", "Переход, с", c.blend, 0.01, 0.1, 0.0, 10.0),
            ] {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match step_field(
                        ui,
                        f64::from(v),
                        speed,
                        step,
                        lo,
                        None,
                    ) {
                        Some(FieldEdit::Value(x, commit)) => {
                            let x = x.min(hi);
                            // Угол меньше 10° движок не берёт: такой — как у игры.
                            let x = if field == "fov" && x > 0.0 && x < 10.0 {
                                10.0
                            } else {
                                x
                            };
                            out.push((
                                space_edit::set_camera(text, i, field, &ron_edit::num(x)),
                                commit,
                            ));
                        }
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    });
                });
            }
            let mut follow = c.follow;
            if ui
                .checkbox(&mut follow, "Следить за героем")
                .on_hover_text("Камера стоит на месте, но поворачивается за героем")
                .changed()
            {
                out.push((
                    space_edit::set_camera(
                        text,
                        i,
                        "follow",
                        if follow { "true" } else { "false" },
                    ),
                    true,
                ));
            }
        });
        card(ui, "Зона", |ui| match c.zone {
            Some(z) => {
                ui.label(
                    RichText::new("Пока ноги героя в этой коробке, кадр показывает камера.")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
                prop(ui, "Середина, м");
                match vec3_fields(ui, z.at.map(f64::from), 0.005, 0.1) {
                    Some((Some((x, commit)), _)) => out.push((
                        space_edit::set_camera_zone(text, i, Some((x, z.size.map(f64::from)))),
                        commit,
                    )),
                    Some((None, true)) => end = true,
                    _ => {}
                }
                prop(ui, "Размеры, м");
                match vec3_fields(ui, z.size.map(f64::from), 0.005, 0.1) {
                    Some((Some((x, commit)), _)) => out.push((
                        space_edit::set_camera_zone(
                            text,
                            i,
                            Some((z.at.map(f64::from), x.map(|v| v.max(0.1)))),
                        ),
                        commit,
                    )),
                    Some((None, true)) => end = true,
                    _ => {}
                }
                if ui.button("Убрать зону").clicked() {
                    out.push((space_edit::set_camera_zone(text, i, None), true));
                }
            }
            None => {
                ui.label(
                    RichText::new("Без зоны камеру включает только скрипт.")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
                if ui
                    .button("+ Зона")
                    .on_hover_text("Коробка 4 × 3 × 4 м там, куда смотрит камера")
                    .clicked()
                {
                    let at = [c.look_at[0], c.look_at[1].max(1.5), c.look_at[2]].map(f64::from);
                    out.push((
                        space_edit::set_camera_zone(text, i, Some((at, [4.0, 3.0, 4.0]))),
                        true,
                    ));
                }
            }
        });
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Посмотреть через камеру")
                .on_hover_text("Камера окна встаёт на место этой камеры")
                .clicked()
            {
                look_through = true;
            }
            if ui
                .button("Поставить по виду")
                .on_hover_text("Камера встаёт туда, где сейчас камера окна, и смотрит туда же")
                .clicked()
            {
                let (eye, look) = Self::view_in_scene(shape);
                let t = space_edit::set_camera(text, i, "eye", &shape_edit::triple(eye)).and_then(
                    |t| space_edit::set_camera(&t, i, "look_at", &shape_edit::triple(look)),
                );
                out.push((t, true));
            }
        });
        if look_through {
            let shift = Vec3::from(shape.shift);
            self.actions
                .push(Action::ShapeCamera(super::ShapeCam::LookFrom(
                    Vec3::from(c.eye) + shift,
                    Vec3::from(c.look_at) + shift,
                )));
        }
        if ui
            .button(RichText::new("Убрать камеру").color(BAD))
            .on_hover_text("Убрать камеру из уровня (Delete, Ctrl+Z вернёт)")
            .clicked()
        {
            out.push((space_edit::remove_camera(text, i), true));
            self.world.space.mark = None;
        }
        if ui.button("← Вся сцена").clicked() {
            self.world.space.mark = None;
        }
        if let Some((r, commit)) = out.pop() {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }

    /// Карточка «Материалы»: имя, цвет, свечение, сетка; новый и убрать.
    fn materials_card(&mut self, ui: &mut Ui, text: &str) {
        let all = space_edit::materials(text);
        let naming = &mut self.world.space.material_name;
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        let mut add = false;
        card(ui, "Материалы", |ui| {
            for (i, m) in all.iter().enumerate() {
                let Some(m) = m else {
                    ui.label(RichText::new("Материал не читается: правьте файл").color(BAD));
                    continue;
                };
                ui.horizontal(|ui| {
                    let mut c = space_edit::srgb(&m.color);
                    let r = egui::color_picker::color_edit_button_srgb(ui, &mut c);
                    if r.changed() {
                        out.push((
                            space_edit::set_material(text, i, "color", &space_edit::hex(c)),
                            false,
                        ));
                    }
                    let mut buf = match naming {
                        Some((at, b)) if *at == i => b.clone(),
                        _ => m.name.clone(),
                    };
                    let r = ui.add(crate::editor::widgets::line(&mut buf).desired_width(110.0));
                    if r.has_focus() {
                        *naming = Some((i, buf.clone()));
                    }
                    if r.lost_focus() {
                        *naming = None;
                        if buf != m.name {
                            out.push((space_edit::rename_material(text, i, &buf), true));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let uses = space_edit::uses_of(text, &m.name);
                        let hint = if uses == 0 {
                            "Убрать материал".to_owned()
                        } else {
                            format!("Им покрашено предметов: {uses}. Сначала смените им материал")
                        };
                        if crate::editor::icons::button(
                            ui,
                            "x",
                            22.0,
                            "Убрать материал",
                            &hint,
                            uses == 0,
                        )
                        .clicked()
                        {
                            out.push((space_edit::remove_material(text, i), true));
                        }
                        let mut grid = m.grid;
                        if ui
                            .checkbox(&mut grid, "сетка")
                            .on_hover_text("Сетка по материалу (как у пола)")
                            .changed()
                        {
                            out.push((space_edit::set_grid(text, i, grid), true));
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    prop(ui, "Свечение");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match step_field(
                        ui,
                        f64::from(m.glow),
                        0.02,
                        0.5,
                        0.0,
                        None,
                    ) {
                        Some(FieldEdit::Value(x, commit)) => {
                            out.push((space_edit::set_glow(text, i, x), commit));
                        }
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    });
                });
                // Сплошной материал Matsynth (решение 0028): дерево, кирпич, бетон…
                let solid = m.solid.as_ref();
                ui.horizontal(|ui| {
                    ui.add_space(26.0);
                    prop(ui, "Сплошной");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let now = solid.map_or("нет", |s| s.matter.as_str());
                        ui.menu_button(RichText::new(now).size(FONT_SMALL), |ui| {
                            ui.set_max_height(320.0);
                            egui::ScrollArea::vertical().show(ui, |ui| {
                                if ui.selectable_label(solid.is_none(), "нет").clicked() {
                                    out.push((space_edit::set_solid_matter(text, i, ""), true));
                                    ui.close();
                                }
                                for name in reyvec_sdf::solid_material::matter_names() {
                                    if ui.selectable_label(now == name, name).clicked() {
                                        out.push((
                                            space_edit::set_solid_kind(text, i, name, false),
                                            true,
                                        ));
                                        ui.close();
                                    }
                                }
                                // Почвы (Мт.5): земля слоями — дёрн, верхний слой, порода.
                                ui.separator();
                                ui.label(RichText::new("Почвы").color(MUTED).size(FONT_SMALL));
                                for name in reyvec_sdf::solid_material::earth_names() {
                                    let label = format!("{name} — {}", earth_label(name));
                                    if ui.selectable_label(now == name, label).clicked() {
                                        out.push((
                                            space_edit::set_solid_kind(text, i, name, true),
                                            true,
                                        ));
                                        ui.close();
                                    }
                                }
                            });
                        })
                        .response
                        .on_hover_text(
                            "Материал из Matsynth: цвет считается внутри предмета (срез \
                             доски, кирпич). Виден, когда на панели включены «Материалы \
                             Matsynth»; иначе — простой цвет слева",
                        );
                    });
                });
                if let Some(sm) = solid {
                    let earth = sm.source == reyvec_sdf::solid_material::SolidSource::Earth;
                    if earth {
                        ui.label(
                            RichText::new(
                                "Почва: слои по глубине под нетронутой землёй сцены. Ставится \
                                 слоем земли (layers / кисть «Покраска»)",
                            )
                            .color(MUTED)
                            .size(FONT_SMALL),
                        );
                    }
                    let first = if earth {
                        ("cover", "Покров", sm.cover)
                    } else {
                        ("burn", "Огонь", sm.burn)
                    };
                    for (field, name, v) in
                        [first, ("wet", "Вода", sm.wet), ("wear", "Износ", sm.wear)]
                    {
                        ui.horizontal(|ui| {
                            ui.add_space(40.0);
                            prop(ui, name);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match step_field(ui, f64::from(v), 0.01, 0.1, 0.0, None) {
                                    Some(FieldEdit::Value(x, commit)) => out.push((
                                        space_edit::set_solid(
                                            text,
                                            i,
                                            field,
                                            &ron_edit::num(x.clamp(0.0, 1.0)),
                                        ),
                                        commit,
                                    )),
                                    Some(FieldEdit::End) => end = true,
                                    None => {}
                                }
                            });
                        });
                    }
                }
            }
            if ui.button("+ Материал").clicked() {
                add = true;
            }
        });
        // Цвет в палитре правят протяжкой: конец правки — когда кнопку мыши отпустили.
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if add {
            out.push((space_edit::add_material(text).map(|(t, _)| t), true));
        }
        if let Some((r, commit)) = out.pop() {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }

    /// Инспектор лампы: место, цвет, сила, дальность; убрать.
    fn lamp_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, i: usize) {
        let text = shape.text;
        let Some(Some(l)) = space_edit::lamps(text).get(i).cloned() else {
            ui.label(RichText::new("Лампа не читается: правьте файл").color(BAD));
            return;
        };
        ui.label(
            RichText::new(format!("Лампа {}", i + 1))
                .size(FONT_TITLE)
                .color(TEXT),
        );
        ui.label(
            RichText::new("Кружок лампы в окне тянут мышью по полу, с Shift — вверх и вниз.")
                .color(MUTED)
                .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        card(ui, "Лампа", |ui| {
            prop(ui, "Положение, м");
            let at = l.at.map(f64::from);
            match vec3_fields(ui, at, 0.005, 0.1) {
                Some((Some((x, commit)), _)) => {
                    out.push((space_edit::move_lamp(text, i, x), commit))
                }
                Some((None, true)) => end = true,
                _ => {}
            }
            ui.horizontal(|ui| {
                prop(ui, "Цвет");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut c = space_edit::srgb(&l.color);
                    if egui::color_picker::color_edit_button_srgb(ui, &mut c).changed() {
                        out.push((
                            space_edit::set_lamp(text, i, "color", &space_edit::hex(c)),
                            false,
                        ));
                    }
                });
            });
            for (field, name, v, speed, step) in [
                ("power", "Сила", l.power, 0.02, 0.5),
                ("range", "Светит на, м", l.range, 0.02, 0.5),
            ] {
                ui.horizontal(|ui| {
                    prop(ui, name);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| match step_field(
                        ui,
                        f64::from(v),
                        speed,
                        step,
                        0.0,
                        None,
                    ) {
                        Some(FieldEdit::Value(x, commit)) => out.push((
                            space_edit::set_lamp(text, i, field, &ron_edit::num(x.max(0.0))),
                            commit,
                        )),
                        Some(FieldEdit::End) => end = true,
                        None => {}
                    });
                });
            }
        });
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if ui
            .button(RichText::new("Убрать лампу").color(BAD))
            .on_hover_text("Убрать лампу из сцены (Delete, Ctrl+Z вернёт)")
            .clicked()
        {
            out.push((space_edit::remove_lamp(text, i), true));
            self.world.space.mark = None;
        }
        if ui.button("← Вся сцена").clicked() {
            self.world.space.mark = None;
        }
        if let Some((r, commit)) = out.pop() {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }

    /// Инспектор модели из файла или героя (Ур.3): место, поворот модели, убрать.
    fn mark_inspector(&mut self, ui: &mut Ui, shape: &ShapeInfo, m: Mark) {
        let text = shape.text;
        let mesh = match m {
            Mark::Mesh(i) => space_edit::meshes(text).get(i).cloned().flatten(),
            _ => None,
        };
        let title = match (&m, &mesh) {
            (Mark::Hero, _) => "Герой".to_owned(),
            (_, Some(e)) if !e.name.is_empty() => e.name.clone(),
            (Mark::Mesh(i), _) => format!("Модель {}", i + 1),
            _ => String::new(),
        };
        ui.label(RichText::new(title).size(FONT_TITLE).color(TEXT));
        let monitor = mesh.as_ref().and_then(|e| space_edit::Monitor::of(&e.mesh));
        ui.label(
            RichText::new(match m {
                Mark::Hero => "Где герой стоит в начале игры. Значок в окне тянут мышью.",
                _ if monitor.is_some() => {
                    "Монитор с экраном интерфейса. Значок у подставки тянут мышью по полу, \
                     с Shift — вверх."
                }
                _ => "Модель из файла. Значок у её ног тянут мышью по полу, с Shift — вверх.",
            })
            .color(MUTED)
            .size(FONT_SMALL),
        );
        ui.add_space(GAP_M);
        let Some(at) = mark_at(text, m) else { return };
        let mut out: Vec<(Result<String, EditError>, bool)> = Vec::new();
        let mut end = false;
        card(ui, "Место", |ui| {
            prop(ui, "Положение, м");
            match vec3_fields(ui, at.to_array().map(f64::from), 0.005, 0.1) {
                Some((Some((x, commit)), _)) => out.push((move_mark(text, m, x), commit)),
                Some((None, true)) => end = true,
                _ => {}
            }
            if let (Mark::Mesh(i), Some(e)) = (m, &mesh) {
                prop(ui, "Поворот, °");
                match vec3_fields(ui, e.turn.map(f64::from), 0.5, 15.0) {
                    Some((Some((x, commit)), _)) => out.push((
                        space_edit::set_mesh(text, i, "turn", &shape_edit::triple(x)),
                        commit,
                    )),
                    Some((None, true)) => end = true,
                    _ => {}
                }
            }
        });
        if let (Mark::Mesh(i), Some(mon)) = (m, &monitor) {
            card(ui, "Экран", |ui| {
                if let Some((x, commit)) = monitor_fields(ui, shape.root, mon) {
                    let r = space_edit::set_mesh(text, i, "mesh", &space_edit::monitor_text(&x));
                    out.push((r, commit));
                }
            });
        }
        if let Some(reyvec_sdf::mesh3d::Mesh3::Model { file, .. }) = mesh.as_ref().map(|e| &e.mesh)
        {
            model_looks_card(ui, shape.root, file);
        }
        if ui.input(|i| i.pointer.any_released()) && !out.iter().any(|(_, c)| *c) {
            end = true;
        }
        if let Mark::Mesh(i) = m
            && ui
                .button(RichText::new("Убрать модель").color(BAD))
                .on_hover_text("Убрать модель из сцены (Delete, Ctrl+Z вернёт)")
                .clicked()
        {
            out.push((space_edit::remove_mesh(text, i), true));
            self.world.space.mark = None;
        }
        if let Some((r, commit)) = out.pop() {
            self.scene_send(r, commit);
        }
        if end {
            self.actions.push(Action::EndEdit);
        }
    }

    /// Delete при выбранной лампе или модели: убрать её. `true` — клавиша ушла метке.
    pub(super) fn lamp_delete(&mut self, text: &str) -> bool {
        if !self.world.shape_selected.is_empty() {
            return false;
        }
        let r = match self.world.space.mark {
            Some(Mark::Lamp(i)) => space_edit::remove_lamp(text, i),
            Some(Mark::Mesh(i)) => space_edit::remove_mesh(text, i),
            Some(Mark::Camera(i)) => space_edit::remove_camera(text, i),
            Some(Mark::SoundZone(i)) => space_sound::remove_zone(text, i),
            Some(Mark::Effect(i)) => crate::editor::space_fx::remove_effect(text, i),
            Some(Mark::Window(i)) => crate::editor::space_windows::remove_window(text, i),
            _ => return false,
        };
        self.world.space.mark = None;
        self.scene_send(r, true);
        true
    }
}

/// Материалы модели glTF (Пд.9): что движок взял из файла — прозрачность, рельеф, металл,
/// свечение — и чего не взял. Только показ.
fn model_looks_card(ui: &mut Ui, root: &std::path::Path, file: &str) {
    let looks = crate::editor::model_look::gltf_looks(root, file);
    card(ui, "Материалы файла", |ui| {
        if let Some(e) = &looks.error {
            ui.label(RichText::new(e).color(BAD).size(FONT_SMALL));
            return;
        }
        for m in &looks.materials {
            ui.horizontal(|ui| {
                let c = m
                    .color
                    .map(|x| (x.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                let (r, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(r, 2, Color32::from_rgb(c[0], c[1], c[2]));
                let name = if m.name.is_empty() {
                    "без имени"
                } else {
                    &m.name
                };
                ui.label(RichText::new(name).color(TEXT));
            });
            ui.label(RichText::new(m.summary()).color(MUTED).size(FONT_SMALL));
        }
        for n in &looks.notes {
            ui.label(
                RichText::new(format!("Не взято: {n}"))
                    .color(WARN)
                    .size(FONT_SMALL),
            );
        }
        ui.label(
            RichText::new("Меняются в программе, где сделана модель (Blender…).")
                .color(MUTED)
                .size(FONT_SMALL),
        );
    });
}

/// Подпись почвы по-русски (Мт.5).
fn earth_label(name: &str) -> &'static str {
    match name {
        "forest" => "лесная",
        "loam" => "суглинок",
        "garden" => "садовая",
        "clay" => "глина",
        "sandy" => "песчаная",
        "chalk" => "меловая",
        _ => "почва",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Кам.2: рамка обзора камеры — впереди по взгляду, шире, чем выше (16:9), и тем
    /// шире, чем больше угол обзора.
    #[test]
    fn camera_frame_points_where_it_looks() {
        let mut c = reyvec_space::Camera3Entry {
            name: "к".into(),
            eye: [0.0, 1.0, 5.0],
            look_at: [0.0, 1.0, 0.0],
            ..Default::default()
        };
        let (eye, k) = camera_frustum(&c, 1.0);
        assert_eq!(eye, Vec3::new(0.0, 1.0, 5.0));
        for p in k {
            assert!((p.z - 4.0).abs() < 1e-4, "{p:?}");
        }
        let w = (k[1] - k[0]).length();
        let h = (k[1] - k[2]).length();
        assert!((w / h - 16.0 / 9.0).abs() < 1e-3);
        c.fov = 90.0;
        let (_, wide) = camera_frustum(&c, 1.0);
        assert!((wide[1] - wide[0]).length() > w);
        assert_eq!(box_edges([0.0; 3], [1.0; 3]).len(), 12);
    }

    #[test]
    fn lamp_moves_along_the_floor_or_up() {
        let lamp = Vec3::new(0.0, 2.0, 0.0);
        let eye = Vec3::new(0.0, 4.0, 4.0);
        let ray = |to: Vec3| (to - eye).normalize();
        // Сверху под углом — по полу на высоте лампы.
        let d = LampDrag::new(Mark::Lamp(0), String::new(), lamp, false, eye, ray(lamp));
        assert_eq!(d.normal, Vec3::Y);
        let at = d.at(eye, ray(Vec3::new(1.0, 2.0, 0.0))).unwrap();
        assert!((at - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-4, "{at}");
        // С Shift — только вверх и вниз.
        let d = LampDrag::new(Mark::Lamp(0), String::new(), lamp, true, eye, ray(lamp));
        let at = d.at(eye, ray(Vec3::new(0.3, 3.0, 0.0))).unwrap();
        assert!((at - Vec3::new(0.0, 3.0, 0.0)).length() < 1e-4, "{at}");
        // Камера смотрит вдоль пола — лампа ходит вбок по стене к камере, высота та же.
        let eye = Vec3::new(0.0, 2.0, 4.0);
        let ray = |to: Vec3| (to - eye).normalize();
        let d = LampDrag::new(Mark::Lamp(0), String::new(), lamp, false, eye, ray(lamp));
        let at = d.at(eye, ray(Vec3::new(0.5, 2.2, 0.0))).unwrap();
        assert!((at - Vec3::new(0.5, 2.0, 0.0)).length() < 1e-4, "{at}");
    }
}

#[cfg(test)]
mod window_pick_tests {
    use super::*;

    /// Щелчок по стеклу выбирает окно; стекло за стеной (дальше поверхности) — нет.
    #[test]
    fn click_on_glass_picks_the_window() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/3d");
        let text = r#"(format: "reyvec-space", version: 1, interiors: [
            (room: "rooms/kvartira-gostinaya.rspace", at: (0, 1.7, 0)),
            (room: "rooms/kvartira-gostinaya.rspace", at: (3, 1.7, 0), turn: 180)])"#;
        let eye = Vec3::new(0.2, 1.8, 5.0);
        let to = |p: Vec3| (p - eye).normalize();
        assert_eq!(
            window_under(text, &root, eye, to(Vec3::new(0.0, 1.7, 0.0)), None),
            Some(0)
        );
        // Мимо стекла (окно 1,4 м шириной).
        assert_eq!(
            window_under(text, &root, eye, to(Vec3::new(1.2, 1.7, 0.0)), None),
            None
        );
        // Стена ближе стекла: окно не выбирается.
        assert_eq!(
            window_under(text, &root, eye, to(Vec3::new(0.0, 1.7, 0.0)), Some(2.0)),
            None
        );
        // Второе окно повёрнуто спиной, но плоскость та же: щелчок тоже попадает.
        assert_eq!(
            window_under(text, &root, eye, to(Vec3::new(3.0, 1.7, 0.0)), None),
            Some(1)
        );
    }
}
