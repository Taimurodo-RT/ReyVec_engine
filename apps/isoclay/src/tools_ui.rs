//! Панель правки треугольной модели (С.9ж) и окно выбора картинки.

use std::path::PathBuf;

use egui::{Color32, DragValue, Key, Modifiers};
use glam::Vec3;
use reyvec_mesh_import::edit::{
    Collision, Figure, Lods, MAX_DETAIL, MAX_LODS, Normals, Pull, Texture,
};
use reyvec_mesh_import::folder::Item;
use reyvec_tool_theme::theme::{GAP_M, MUTED};
use reyvec_tool_theme::{icons, widgets};

use crate::import::{fits, words};
use crate::mesh::MeshView;
use crate::mesh_ui::{length, thousands};
use crate::tools::{Pivot, StandCut, Tools};
use crate::ui::{Action, Ui};

const ROW_ICON: f32 = 22.0;
/// Сторона картинки «кубом», когда её включают, метры.
const CUBE_TILE: f32 = 0.5;
/// Меньше доли треугольников ползунок не оставляет.
const KEEP_MIN: f32 = 0.01;

/// Для какого материала выбирают картинку.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureFor {
    pub key: Option<usize>,
    pub name: String,
    pub search: String,
}

fn note(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(egui::RichText::new(text).color(MUTED).small());
}

/// Отмена и повтор.
pub fn undo_keys(ctx: &egui::Context, t: &mut Tools) {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let key = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
    if key(shift, Key::Z) || key(Modifiers::COMMAND, Key::Y) {
        t.redo();
    } else if key(Modifiers::COMMAND, Key::Z) {
        t.undo();
    }
}

impl Ui {
    /// Правая панель: всё, что можно сделать с моделью.
    pub(crate) fn mesh_tools(
        &mut self,
        ui: &mut egui::Ui,
        m: &mut MeshView,
        out: &mut Vec<Action>,
    ) {
        let own = m.file.is_some();
        let (backup, triangles) = (m.has_backup(), m.triangle_count());
        let lod_triangles = m.lod_triangles.clone();
        let shown = m.real_bounds();
        let t = match &mut m.tools {
            Ok(t) => t,
            Err(e) => {
                widgets::card(ui, "tools-none", "Правка", |ui| {
                    ui.label(format!("Эта модель только для просмотра: {e}."));
                });
                return;
            }
        };
        widgets::card(ui, "tools-file", "Файл", |ui| {
            let (text, hint) = if own {
                ("Сохранить", "Ctrl+S: записать модель на место")
            } else {
                ("Сохранить .glb", "Ctrl+S: записать в проект новым файлом")
            };
            ui.horizontal(|ui| {
                let button = egui::Button::new(text);
                let r = ui.add_enabled(t.unwritten(), button);
                if r.on_hover_text(hint).clicked() {
                    out.push(Action::Save);
                }
                if own && backup {
                    let hint = "Показать модель, какой она была до правок. \
                                Файл изменится, только если потом сохранить";
                    if ui.button("Вернуть исходную").on_hover_text(hint).clicked() {
                        out.push(Action::Revert);
                    }
                }
            });
            if t.auto.keep < 1.0 {
                note(
                    ui,
                    format!(
                        "В файле {} треугольников, движок рисует до {}. Показана упрощённая \
                         модель; «Сохранить» запишет её",
                        thousands(t.base.triangles),
                        thousands(t.base.limit)
                    ),
                );
            }
        });
        widgets::card(ui, "tools-size", "Размер", |ui| size(ui, t));
        widgets::card(ui, "tools-turn", "Поворот", |ui| turn(ui, t));
        widgets::card(ui, "tools-pivot", "Точка опоры", |ui| {
            let all = [
                (Pivot::AsFile, "Как в файле"),
                (Pivot::Bottom, "Внизу по центру"),
                (Pivot::Center, "В центре модели"),
            ];
            for (p, name) in all {
                ui.radio_value(&mut t.edit.pivot, p, name);
            }
            note(
                ui,
                "За эту точку модель ставят в сцену. На подставке она отмечена тремя \
                 цветными линиями",
            );
        });
        widgets::card(ui, "tools-keep", "Упростить", |ui| {
            let mut percent = t.edit.keep * 100.0;
            let slider = egui::Slider::new(&mut percent, KEEP_MIN * 100.0..=100.0)
                .logarithmic(true)
                .fixed_decimals(0)
                .suffix(" %");
            if ui.add(slider).changed() {
                t.edit.keep = (percent / 100.0).clamp(KEEP_MIN, 1.0);
            }
            note(
                ui,
                format!(
                    "Треугольников: {} из {}. Сетку линиями включает W",
                    thousands(triangles),
                    thousands(t.base.triangles)
                ),
            );
        });
        widgets::card(ui, "tools-form", "Форма", |ui| form(ui, t, shown));
        widgets::card(ui, "tools-bend", "Изгиб", |ui| bend(ui, t));
        widgets::card(ui, "tools-pull", "Тянуть мышью", |ui| {
            pull(ui, t)
        });
        widgets::card(ui, "tools-brush", "Кисть материала", |ui| {
            crate::brush::card(ui, t)
        });
        widgets::card(ui, "tools-normals", "Сглаживание", |ui| {
            normals(ui, t)
        });
        widgets::card(
            ui,
            "tools-far",
            "Дальние версии и столкновения",
            |ui| far(ui, t, triangles, &lod_triangles),
        );
        let title = format!("Куски ({})", t.base.pieces.len());
        widgets::card(ui, "tools-pieces", &title, |ui| pieces(ui, t));
        self.materials(ui, t);
    }

    fn materials(&mut self, ui: &mut egui::Ui, t: &mut Tools) {
        let base = t.base.clone();
        let title = format!("Материалы ({})", base.materials.len());
        widgets::card(ui, "tools-materials", &title, |ui| {
            for m in &base.materials {
                let now = t.edit.materials.get(&m.index).cloned().unwrap_or_default();
                ui.push_id(m.index, |ui| {
                    ui.horizontal(|ui| {
                        let mut color = now.color.unwrap_or(m.color);
                        let r = ui.add_enabled_ui(!now.remove, |ui| {
                            egui::color_picker::color_edit_button_rgb(ui, &mut color)
                        });
                        if r.inner.changed() {
                            t.edit.material(m.index, |e| {
                                e.color = (color != m.color).then_some(color);
                            });
                        }
                        let (icon, hint) = if now.remove {
                            ("eye-off", "Вернуть убранное")
                        } else {
                            ("eye", "Убрать из модели всё с этим материалом")
                        };
                        if icons::button(ui, icon, ROW_ICON, hint, "", true).clicked() {
                            t.edit.material(m.index, |e| e.remove = !e.remove);
                        }
                        let mut name = egui::RichText::new(&m.name);
                        if now.remove {
                            name = name.strikethrough().color(MUTED);
                        }
                        ui.add(egui::Label::new(name).truncate());
                    });
                    if now.remove {
                        return;
                    }
                    ui.horizontal(|ui| {
                        let has = match &now.texture {
                            Texture::Keep => m.texture.is_some(),
                            Texture::None => false,
                            Texture::New(_) => true,
                        };
                        if ui.add(widgets::mini("Картинка…")).clicked() {
                            self.picture_for = Some(PictureFor {
                                key: m.index,
                                name: m.name.clone(),
                                search: String::new(),
                            });
                        }
                        if has && ui.add(widgets::mini("Без картинки")).clicked() {
                            t.edit.material(m.index, |e| {
                                // Своей картинки не было — «без» значит «как в файле».
                                e.texture = match m.texture {
                                    Some(_) => Texture::None,
                                    None => Texture::Keep,
                                };
                            });
                        }
                        let changed = now != Default::default();
                        if changed && ui.add(widgets::mini("Как было")).clicked() {
                            t.edit.materials.remove(&m.index);
                        }
                    });
                    ui.horizontal(|ui| {
                        // Как лечь картинке заново: «кубом» или развернуть по кускам.
                        let unwrapped = now.unwrap.is_some();
                        let cubed = now.cube.is_some() && !unwrapped;
                        let tile = now.unwrap.or(now.cube);
                        let mut on = cubed;
                        let hint = "Наложить картинку заново: каждая грань берёт её с ближайшей \
                                    стороны куба. Годится для повторяющихся картинок — доски, \
                                    камень, ткань — и для моделей без своей развёртки";
                        if ui.checkbox(&mut on, "Кубом").on_hover_text(hint).changed() {
                            t.edit.material(m.index, |e| {
                                e.cube = on.then_some(tile.unwrap_or(CUBE_TILE));
                                e.unwrap = None;
                            });
                        }
                        let mut on = unwrapped;
                        let hint = "Развернуть модель заново, как в Blender: поверхность \
                                    режется на куски по рёбрам, каждый ложится плоско, и \
                                    картинка не тянется даже на круглом. Швы — по краям \
                                    кусков, а не по сторонам куба";
                        if ui
                            .checkbox(&mut on, "Развернуть")
                            .on_hover_text(hint)
                            .changed()
                        {
                            t.edit.material(m.index, |e| {
                                e.unwrap = on.then_some(tile.unwrap_or(CUBE_TILE));
                                e.cube = None;
                            });
                        }
                        if let Some(mut tile) = tile {
                            let field = DragValue::new(&mut tile)
                                .speed(0.01)
                                .range(0.01..=100.0)
                                .max_decimals(2)
                                .suffix(" м");
                            let r = ui.add(field).on_hover_text("Сторона одной картинки");
                            if r.changed() {
                                t.edit.material(m.index, |e| {
                                    if unwrapped {
                                        e.unwrap = Some(tile);
                                    } else {
                                        e.cube = Some(tile);
                                    }
                                });
                            }
                        }
                    });
                    let picture = match (&now.texture, m.texture) {
                        (Texture::New(_), _) => "новая картинка".into(),
                        (Texture::Keep, Some([w, h])) => format!("картинка {w}×{h}"),
                        _ => "без картинки".to_string(),
                    };
                    note(ui, format!("{} треуг., {picture}", thousands(m.triangles)));
                    ui.add_space(GAP_M);
                });
            }
        });
    }

    /// Окно «Картинка»: картинки рабочей папки; любую другую можно перетащить.
    pub(crate) fn picture_window(&mut self, ctx: &egui::Context, out: &mut Vec<Action>) {
        let Some(pick) = &mut self.picture_for else {
            return;
        };
        let folder = self.work.as_ref().and_then(|w| w.folder.as_ref());
        let all: &[Item] = folder.map_or(&[], |f| &f.pictures);
        let mut open = true;
        let mut chosen: Option<PathBuf> = None;
        egui::Window::new(format!("Картинка для «{}»", pick.name))
            .id(egui::Id::unique("isoclay-picture"))
            .open(&mut open)
            .collapsible(false)
            .default_size([380.0, 420.0])
            .show(ctx, |ui| {
                ui.label("Перетащите сюда файл картинки или выберите из рабочей папки пака.");
                if all.is_empty() {
                    note(ui, "Рабочая папка не открыта или картинок в ней нет.");
                    return;
                }
                ui.add(
                    widgets::line(&mut pick.search)
                        .hint_text("Поиск по имени")
                        .desired_width(f32::INFINITY),
                );
                let words = words(&pick.search);
                let found: Vec<_> = all.iter().filter(|p| fits(&p.name, &words)).collect();
                let row = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row, found.len(), |ui, rows| {
                        for p in &found[rows] {
                            if ui.selectable_label(false, &p.name).clicked() {
                                chosen = Some(p.path.clone());
                            }
                        }
                    });
            });
        if let Some(file) = chosen {
            // Окно остаётся: картинки удобно перебирать, глядя на модель.
            out.push(Action::Paint(pick.key, file));
        }
        if !open {
            self.picture_for = None;
        }
    }

    /// Рабочая папка пака: модели, поиск, что изменено.
    pub(crate) fn work_window(
        &mut self,
        ctx: &egui::Context,
        shown: Option<&std::path::Path>,
        out: &mut Vec<Action>,
    ) {
        let Some(work) = &mut self.work else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!("Рабочая папка: {}", work.name))
            .id(egui::Id::unique("isoclay-work"))
            .open(&mut open)
            .default_pos(egui::pos2(292.0, 56.0))
            .default_size([330.0, 520.0])
            .show(ctx, |ui| {
                let Some(folder) = &work.folder else {
                    let (done, all) = work.done();
                    ui.label(format!("Перевожу модели пака: {done} из {all}"));
                    let part = done as f32 / all.max(1) as f32;
                    ui.add(egui::ProgressBar::new(part).show_percentage());
                    return;
                };
                let changed = folder.models.iter().filter(|m| m.changed).count();
                let total = folder.models.len();
                if !folder.skipped.is_empty() {
                    let list: Vec<String> = folder
                        .skipped
                        .iter()
                        .take(20)
                        .map(|(n, why)| format!("{n}: {why}"))
                        .collect();
                    let text = format!("Не перевелось: {}", folder.skipped.len());
                    ui.label(egui::RichText::new(text).color(MUTED).small())
                        .on_hover_text(list.join("\n"));
                }
                ui.add(
                    widgets::line(&mut work.search)
                        .hint_text("Поиск по имени")
                        .desired_width(f32::INFINITY),
                );
                let text = format!("Только изменённые ({changed})");
                ui.checkbox(&mut work.changed_only, text);
                let found = work.found();
                note(ui, format!("Моделей {} из {total}", found.len()));
                let row = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row, found.len(), |ui, rows| {
                        for m in &found[rows] {
                            let name = m.name.rsplit('/').next().unwrap_or(&m.name);
                            let name = if m.changed {
                                format!("{name}  • изменена")
                            } else {
                                name.to_string()
                            };
                            let r = ui.selectable_label(shown == Some(&*m.path), name);
                            if r.on_hover_text(&m.name).clicked() {
                                out.push(Action::Open(m.path.clone()));
                            }
                        }
                    });
            });
        if !open {
            self.work = None;
        }
    }
}

fn size(ui: &mut egui::Ui, t: &mut Tools) {
    let now = t.size();
    let turned = now / t.edit.scale;
    ui.horizontal(|ui| {
        widgets::prop(ui, "Высота");
        let mut height = now.y;
        let field = DragValue::new(&mut height)
            .speed(f64::from(now.y.max(1e-4)) * 0.01)
            .range(1e-4..=1e4)
            .max_decimals(3)
            .suffix(" м");
        // У плоской модели высоты нет: её размер — только множителем.
        if ui.add_enabled(turned.y > 1e-6, field).changed() {
            t.edit.scale = height / turned.y;
        }
    });
    ui.horizontal(|ui| {
        widgets::prop(ui, "Множитель");
        let speed = f64::from(t.edit.scale) * 0.01;
        ui.add(
            DragValue::new(&mut t.edit.scale)
                .speed(speed)
                .range(1e-5..=1e5)
                .max_decimals(4)
                .prefix("×"),
        );
        for (text, k, hint) in [
            (
                "÷100",
                0.01,
                "Модель записана в сантиметрах, а прочлась в метрах",
            ),
            ("×100", 100.0, "Модель получилась в сто раз меньше нужного"),
        ] {
            if ui.add(widgets::mini(text)).on_hover_text(hint).clicked() {
                t.edit.scale = (t.edit.scale * k).clamp(1e-5, 1e5);
            }
        }
    });
    note(
        ui,
        format!("Ширина {}, глубина {}", length(now.x), length(now.z)),
    );
}

fn turn(ui: &mut egui::Ui, t: &mut Tools) {
    ui.horizontal(|ui| {
        widgets::prop(ui, "Шаг");
        for step in [90.0, 45.0, 15.0, 5.0] {
            ui.selectable_value(&mut t.step, step, format!("{step}°"));
        }
    });
    for (name, axis) in [
        ("Вокруг вертикали", Vec3::Y),
        ("Наклон вперёд", Vec3::X),
        ("Наклон вбок", Vec3::Z),
    ] {
        ui.horizontal(|ui| {
            for (icon, sign) in [("rotate-ccw", 1.0), ("rotate-cw", -1.0)] {
                if icons::button(ui, icon, ROW_ICON, name, "", true).clicked() {
                    t.turn(axis, t.step * sign);
                }
            }
            ui.label(name);
        });
    }
    ui.horizontal(|ui| {
        widgets::prop(ui, "Зеркало");
        for (k, name, hint) in [
            (0, "Ширина", "Отразить слева направо"),
            (1, "Высота", "Отразить сверху вниз"),
            (2, "Глубина", "Отразить спереди назад"),
        ] {
            ui.toggle_value(&mut t.edit.mirror[k], name)
                .on_hover_text(hint);
        }
    });
    let turned = t.edit.turn != glam::Quat::IDENTITY;
    if ui
        .add_enabled(turned, widgets::mini("Без поворота"))
        .clicked()
    {
        t.edit.turn = glam::Quat::IDENTITY;
    }
}

fn pull(ui: &mut egui::Ui, t: &mut Tools) {
    let hint = "Левой кнопкой взяться за модель и тянуть: место под кругом поедет за мышью. \
                Мимо модели левая кнопка, как обычно, вращает камеру";
    if ui
        .toggle_value(&mut t.pull_mode, "Тянуть левой кнопкой")
        .on_hover_text(hint)
        .changed()
        && t.pull_mode
    {
        t.brush.on = false;
    }
    ui.horizontal(|ui| {
        widgets::prop(ui, "Круг");
        let slider = egui::Slider::new(&mut t.pull_size, 0.02..=0.6)
            .logarithmic(true)
            .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
        ui.add(slider)
            .on_hover_text("Какая доля модели тянется за мышью");
    });
    if !t.edit.pulls.is_empty() {
        ui.horizontal(|ui| {
            note(ui, format!("Потянуто раз: {}", t.edit.pulls.len()));
            if ui.add(widgets::mini("Вернуть форму")).clicked() {
                t.edit.pulls.clear();
            }
        });
    }
    note(
        ui,
        "Тянется в плоскости экрана. Ctrl+Z отменяет по одному движению. Модель из крупных граней \
         тянется гранями: сначала «Выровнять сетку»",
    );
}

/// Левая кнопка в режиме «тянуть»: взяться за модель и вести. `true` — мышь занята этим,
/// камеру не двигать.
pub fn pull_drag(
    m: &mut MeshView,
    resp: &egui::Response,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> bool {
    let (view_scale, shift) = (m.view_scale, m.at.shift);
    let aspect = rect.width() / rect.height().max(1.0);
    let ray = |pos: egui::Pos2| {
        let x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
        camera.ray([x, y], aspect)
    };
    let (lo, hi) = m.real_bounds();
    let hit = |m: &MeshView, pos| {
        let (o, d) = ray(pos);
        m.pick(o, d)
    };
    let pointer = resp.interact_pointer_pos().or(resp.hover_pos());
    let start = match (&m.tools, pointer) {
        (Ok(t), Some(pos)) if t.pull_mode && resp.drag_started_by(egui::PointerButton::Primary) => {
            hit(m, pos)
        }
        _ => None,
    };
    let Ok(t) = &mut m.tools else {
        return false;
    };
    if !t.pull_mode {
        t.dragging = None;
        return false;
    }
    if let Some(at) = start {
        let radius = (hi - lo).max_element() * t.pull_size;
        t.edit.pulls.push(Pull {
            at: (at - shift) / view_scale,
            radius,
            by: Vec3::ZERO,
        });
        t.dragging = Some(at);
        return true;
    }
    let Some(from) = t.dragging else {
        return false;
    };
    if resp.drag_stopped() || !resp.dragged() {
        t.dragging = None;
        return true;
    }
    if let Some(pos) = pointer {
        // Плоскость через точку, за которую взялись, лицом к камере.
        let (_, facing) = camera.ray([0.0, 0.0], aspect);
        let (o, d) = ray(pos);
        let along = d.dot(facing);
        if along.abs() > 1e-6 {
            let k = (from - o).dot(facing) / along;
            let to = o + d * k;
            if let Some(p) = t.edit.pulls.last_mut() {
                p.by = (to - from) / view_scale;
            }
        }
    }
    true
}

/// Круг «тянуть» под мышью и стрелка того, что тянут сейчас.
pub fn pull_marks(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
    hover: Option<egui::Pos2>,
) -> Vec<egui::Shape> {
    let Ok(t) = &m.tools else {
        return Vec::new();
    };
    if !t.pull_mode {
        return Vec::new();
    }
    let aspect = rect.width() / rect.height().max(1.0);
    let matrix = camera.view_proj(aspect);
    let screen = |p: Vec3| {
        let c = matrix * p.extend(1.0);
        (c.w > camera.near).then(|| {
            let at = egui::vec2((c.x / c.w + 1.0) * 0.5, (1.0 - c.y / c.w) * 0.5);
            rect.min + at * rect.size()
        })
    };
    let color = Color32::from_rgb(250, 200, 60);
    let mut out = Vec::new();
    let (lo, hi) = m.real_bounds();
    let radius = (hi - lo).max_element() * t.pull_size * m.view_scale;
    let centre = match (t.dragging, hover) {
        (Some(at), _) => Some(at),
        (None, Some(pos)) if rect.contains(pos) => {
            let x = (pos.x - rect.min.x) / rect.width() * 2.0 - 1.0;
            let y = 1.0 - (pos.y - rect.min.y) / rect.height() * 2.0;
            let (o, d) = camera.ray([x, y], aspect);
            m.pick(o, d)
        }
        _ => None,
    };
    let Some(c) = centre else {
        return out;
    };
    let (_, facing) = camera.ray([0.0, 0.0], aspect);
    let side = facing.any_orthonormal_vector();
    let up = facing.cross(side);
    let ring: Vec<egui::Pos2> = (0..=32)
        .filter_map(|k| {
            let a = k as f32 / 32.0 * std::f32::consts::TAU;
            screen(c + (side * a.cos() + up * a.sin()) * radius)
        })
        .collect();
    out.push(egui::Shape::line(ring, (1.5, color)));
    if let (Some(_), Some(p)) = (t.dragging, t.edit.pulls.last()) {
        let to = c + p.by * m.view_scale;
        if let (Some(a), Some(b)) = (screen(c), screen(to)) {
            out.push(egui::Shape::line_segment([a, b], (2.0, color)));
            out.push(egui::Shape::circle_filled(b, 3.5, color));
        }
    }
    out
}

fn bend(ui: &mut egui::Ui, t: &mut Tools) {
    let rows = [
        (
            "Скрутка",
            &mut t.edit.twist,
            -720.0..=720.0,
            "Повернуть верх вокруг вертикали",
        ),
        (
            "Изгиб",
            &mut t.edit.bend,
            -180.0..=180.0,
            "Согнуть модель вбок дугой",
        ),
    ];
    for (name, v, range, hint) in rows {
        ui.horizontal(|ui| {
            widgets::prop(ui, name);
            let slider = egui::Slider::new(v, range).fixed_decimals(0).suffix("°");
            ui.add(slider).on_hover_text(hint);
        });
    }
    ui.horizontal(|ui| {
        widgets::prop(ui, "Сужение");
        let slider = egui::Slider::new(&mut t.edit.taper, 0.05..=3.0)
            .logarithmic(true)
            .max_decimals(2)
            .prefix("×");
        ui.add(slider)
            .on_hover_text("Во сколько раз верх уже (меньше 1) или шире (больше 1) низа");
    });
    let any = (t.edit.twist, t.edit.bend, t.edit.taper) != (0.0, 0.0, 1.0);
    if any && ui.add(widgets::mini("Без изгиба")).clicked() {
        (t.edit.twist, t.edit.bend, t.edit.taper) = (0.0, 0.0, 1.0);
    }
    note(
        ui,
        "Вдоль высоты: низ на месте, к верху сильнее. Вершины те же, картинка едет вместе с ними. \
         Модель из крупных граней гнётся гранями: сначала «Выровнять сетку» в «Форме»",
    );
}

/// Новая фигура: доля размера модели.
const FIGURE_PART: f32 = 0.35;

fn form(ui: &mut egui::Ui, t: &mut Tools, (lo, hi): (Vec3, Vec3)) {
    let size = (hi - lo).max_element().max(1e-3);
    let hint = "Сетка строится заново: ровные треугольники, без дыр и наложений. Цвет и картинка \
                переносятся с прежней модели";
    ui.checkbox(&mut t.edit.remesh, "Выровнять сетку")
        .on_hover_text(hint);
    ui.horizontal(|ui| {
        widgets::prop(ui, "Толще");
        let field = DragValue::new(&mut t.edit.grow)
            .speed(f64::from(size) * 0.002)
            .range(-size * 0.25..=size * 0.25)
            .max_decimals(3)
            .suffix(" м");
        ui.add(field)
            .on_hover_text("Нарастить модель со всех сторон; меньше нуля — сделать тоньше");
        if t.edit.grow != 0.0 && ui.add(widgets::mini("0")).clicked() {
            t.edit.grow = 0.0;
        }
    });
    ui.horizontal(|ui| {
        widgets::prop(ui, "Фигура");
        for (figure, name, icon) in [
            (Figure::Box, "Куб", "box"),
            (Figure::Ball, "Шар", "circle"),
            (Figure::Cylinder, "Цилиндр", "cylinder"),
        ] {
            let hint = "Добавить фигуру: вырезать её из модели или прибавить к модели";
            if icons::button(ui, icon, ROW_ICON, name, hint, true).clicked() {
                t.edit.cuts.push(StandCut {
                    figure,
                    add: false,
                    center: Vec3::new((lo.x + hi.x) * 0.5, hi.y, (lo.z + hi.z) * 0.5),
                    size: Vec3::splat(size * FIGURE_PART),
                });
            }
        }
    });
    let mut gone = None;
    for (k, c) in t.edit.cuts.iter_mut().enumerate() {
        ui.push_id(("cut", k), |ui| {
            ui.horizontal(|ui| {
                let name = match c.figure {
                    Figure::Box => "Куб",
                    Figure::Ball => "Шар",
                    Figure::Cylinder => "Цилиндр",
                };
                ui.label(name);
                ui.selectable_value(&mut c.add, false, "Вырезать");
                ui.selectable_value(&mut c.add, true, "Прибавить");
                if icons::button(ui, "trash", ROW_ICON, "Убрать фигуру", "", true).clicked()
                {
                    gone = Some(k);
                }
            });
            let speed = f64::from(size) * 0.005;
            let rows = [
                ("Где", &mut c.center, f32::NEG_INFINITY),
                ("Размер", &mut c.size, size * 0.01),
            ];
            for (label, v, small) in rows {
                ui.horizontal(|ui| {
                    widgets::prop(ui, label);
                    for (axis, name) in [(0, "x"), (1, "y"), (2, "z")] {
                        let field = DragValue::new(&mut v[axis])
                            .speed(speed)
                            .range(small..=f32::INFINITY)
                            .max_decimals(3)
                            .prefix(format!("{name} "));
                        ui.add(field);
                    }
                });
            }
        });
    }
    if let Some(k) = gone {
        t.edit.cuts.remove(k);
    }
    if t.edit.reshaped() {
        ui.horizontal(|ui| {
            widgets::prop(ui, "Подробность");
            let slider = egui::Slider::new(&mut t.edit.detail, 32..=MAX_DETAIL).logarithmic(true);
            ui.add(slider).on_hover_text(
                "Сколько клеток вдоль самой длинной стороны: больше — точнее и дольше",
            );
        });
        note(
            ui,
            "Фигуры видны рамками: красная вырезает, зелёная прибавляет. Метры и оси подставки: \
             y — высота",
        );
    }
}

/// Рамки фигур «Формы».
pub fn cut_boxes(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> Vec<egui::Shape> {
    let Ok(t) = &m.tools else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in &t.edit.cuts {
        let color = if c.add {
            Color32::from_rgb(90, 210, 110)
        } else {
            Color32::from_rgb(235, 80, 80)
        };
        let half = c.size * 0.5;
        box_lines(
            m,
            camera,
            rect,
            (c.center - half, c.center + half),
            color,
            &mut out,
        );
    }
    out
}

/// Двенадцать рёбер коробки (настоящий размер) на подставке.
fn box_lines(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
    (lo, hi): (Vec3, Vec3),
    color: Color32,
    out: &mut Vec<egui::Shape>,
) {
    let matrix = camera.view_proj(rect.width() / rect.height().max(1.0));
    let screen = |p: Vec3| {
        let c = matrix * (p * m.view_scale + m.at.shift).extend(1.0);
        (c.w > camera.near).then(|| {
            let at = egui::vec2((c.x / c.w + 1.0) * 0.5, (1.0 - c.y / c.w) * 0.5);
            rect.min + at * rect.size()
        })
    };
    let corner = |k: usize| {
        Vec3::new(
            if k & 1 == 0 { lo.x } else { hi.x },
            if k & 2 == 0 { lo.y } else { hi.y },
            if k & 4 == 0 { lo.z } else { hi.z },
        )
    };
    for a in 0..8usize {
        for bit in [1, 2, 4] {
            if a & bit == 0
                && let (Some(p), Some(q)) = (screen(corner(a)), screen(corner(a | bit)))
            {
                out.push(egui::Shape::line_segment([p, q], (1.5, color)));
            }
        }
    }
}

/// Угол острого ребра, когда его выбирают впервые.
const EDGE_ANGLE: f32 = 40.0;

fn normals(ui: &mut egui::Ui, t: &mut Tools) {
    let all = [
        (Normals::Keep, "Как в файле"),
        (Normals::Angle(180.0), "Всё гладко"),
        (Normals::Angle(0.0), "Гранями, без сглаживания"),
    ];
    for (n, name) in all {
        ui.radio_value(&mut t.edit.normals, n, name);
    }
    let by_angle = matches!(t.edit.normals, Normals::Angle(a) if a > 0.0 && a < 180.0);
    if ui.radio(by_angle, "Рёбра по углу").clicked() && !by_angle {
        t.edit.normals = Normals::Angle(EDGE_ANGLE);
    }
    if let Normals::Angle(angle) = &mut t.edit.normals
        && by_angle
    {
        let slider = egui::Slider::new(angle, 1.0..=179.0)
            .fixed_decimals(0)
            .suffix("°");
        ui.add(slider);
    }
    note(
        ui,
        "Где грани сходятся под углом больше заданного, свет ломается ребром, а где меньше — \
         ложится гладко",
    );
}

fn pieces(ui: &mut egui::Ui, t: &mut Tools) {
    let base = t.base.clone();
    if base.pieces.len() < 2 {
        note(ui, "Модель — один цельный кусок");
        return;
    }
    ui.horizontal(|ui| {
        if !t.edit.hidden.is_empty() && ui.add(widgets::mini("Вернуть все")).clicked() {
            t.edit.hidden.clear();
        }
        if let Some(key) = t.picked {
            let hint = "Убрать все куски, кроме выбранного";
            if ui
                .add(widgets::mini("Только этот"))
                .on_hover_text(hint)
                .clicked()
            {
                t.edit.hidden = base
                    .pieces
                    .iter()
                    .map(|p| p.key)
                    .filter(|k| *k != key)
                    .collect();
            }
        }
    });
    let row = ROW_ICON + ui.spacing().item_spacing.y;
    egui::ScrollArea::vertical()
        .id_salt("tools-pieces-list")
        .max_height(row * 8.0)
        .auto_shrink([false, true])
        .show_rows(ui, row, base.pieces.len(), |ui, rows| {
            for p in &base.pieces[rows] {
                let gone = t.edit.hidden.contains(&p.key);
                ui.horizontal(|ui| {
                    let (icon, hint) = if gone {
                        ("eye-off", "Вернуть кусок")
                    } else {
                        ("eye", "Убрать кусок из модели")
                    };
                    if icons::button(ui, icon, ROW_ICON, hint, "", true).clicked() {
                        if gone {
                            t.edit.hidden.remove(&p.key);
                        } else {
                            t.edit.hidden.insert(p.key);
                        }
                    }
                    let copies = if p.uses > 1 {
                        format!(" ×{}", p.uses)
                    } else {
                        String::new()
                    };
                    let text = format!("{} · {}{copies}", p.mesh, thousands(p.triangles));
                    let mut text = egui::RichText::new(text);
                    if gone {
                        text = text.strikethrough().color(MUTED);
                    }
                    let picked = t.picked == Some(p.key);
                    let hint = if p.uses > 1 {
                        "Выбрать: кусок обведётся рамкой. Эта сетка стоит в модели несколько \
                         раз — кусок уберётся у всех копий"
                    } else {
                        "Выбрать: кусок обведётся рамкой"
                    };
                    let r = ui.add(egui::Button::selectable(picked, text).truncate());
                    if r.on_hover_text(hint).clicked() {
                        t.picked = (!picked).then_some(p.key);
                    }
                });
            }
        });
    note(
        ui,
        "Число — треугольники куска. Кусок — треугольники, связанные между собой",
    );
}

/// Сколько частей по умолчанию у «Разбить на части».
const PARTS: u32 = 8;

/// Дальние версии и формы столкновений (С.9п).
fn far(ui: &mut egui::Ui, t: &mut Tools, triangles: usize, lods: &[usize]) {
    let (file_lods, file_hulls) = t.base.far;
    ui.label("Дальние версии");
    let mut make = match t.edit.lods {
        Lods::Keep => None,
        Lods::Make(n) => Some(n),
    };
    let keep = if file_lods > 0 {
        format!("Как в файле ({file_lods})")
    } else {
        "Как в файле (нет)".to_string()
    };
    ui.radio_value(&mut make, None, keep);
    ui.horizontal(|ui| {
        let mut on = make.is_some_and(|n| n > 0);
        if ui.radio(on, "Построить").clicked() {
            on = true;
            make = Some(make.unwrap_or(0).max(2));
        }
        if on {
            let mut n = make.unwrap_or(2);
            ui.add(DragValue::new(&mut n).range(1..=MAX_LODS).suffix(" шт."));
            make = Some(n);
        }
    });
    ui.radio_value(&mut make, Some(0), "Без них");
    t.edit.lods = make.map_or(Lods::Keep, Lods::Make);
    if !lods.is_empty() {
        let list: Vec<String> = lods.iter().map(|n| thousands(*n)).collect();
        note(
            ui,
            format!(
                "Треугольников: {} вблизи, дальше {}. Отодвинь камеру колёсиком — модель на \
                 подставке сменится на дальнюю версию так же, как в игре",
                thousands(triangles),
                list.join(", ")
            ),
        );
    } else {
        note(
            ui,
            "Каждая следующая версия вдвое проще. Движок берёт её, когда модель издалека \
             маленькая: так много моделей не тормозят кадр",
        );
    }
    ui.add_space(GAP_M);
    ui.label("Столкновения");
    let keep = if file_hulls > 0 {
        format!("Как в файле ({file_hulls})")
    } else {
        "Как в файле (нет)".to_string()
    };
    let mut c = t.edit.collision;
    ui.radio_value(&mut c, Collision::Keep, keep);
    ui.radio_value(&mut c, Collision::None, "Нет: сквозь модель проходят");
    ui.radio_value(&mut c, Collision::Box, "Коробкой");
    ui.radio_value(&mut c, Collision::Hull, "Одной оболочкой");
    ui.horizontal(|ui| {
        let parts = matches!(c, Collision::Parts(_));
        if ui.radio(parts, "Выпуклыми частями").clicked() && !parts {
            c = Collision::Parts(PARTS);
        }
        if let Collision::Parts(n) = &mut c {
            ui.add(DragValue::new(n).range(2..=64).prefix("до "));
        }
    });
    t.edit.collision = c;
    ui.checkbox(&mut t.show_hulls, "Показать формы линиями");
    note(
        ui,
        "Формы столкновений — то, обо что в игре ударяются герой и предметы. Оболочка \
         обтягивает модель, как плёнка; частями — точнее для арок, полок и столов",
    );
}

/// Рёбра форм столкновений на подставке (С.9п).
pub fn hull_lines(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> Vec<egui::Shape> {
    let Ok(t) = &m.tools else {
        return Vec::new();
    };
    if !t.show_hulls {
        return Vec::new();
    }
    let matrix = camera.view_proj(rect.width() / rect.height().max(1.0));
    let screen = |p: Vec3| {
        let c = matrix * (p + m.at.shift).extend(1.0);
        (c.w > camera.near).then(|| {
            let at = egui::vec2((c.x / c.w + 1.0) * 0.5, (1.0 - c.y / c.w) * 0.5);
            rect.min + at * rect.size()
        })
    };
    let color = Color32::from_rgb(80, 200, 240);
    m.hull_edges
        .iter()
        .filter_map(|[a, b]| {
            Some(egui::Shape::line_segment(
                [screen(*a)?, screen(*b)?],
                (1.2, color),
            ))
        })
        .collect()
}

/// Рамка выбранного куска.
pub fn piece_box(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> Vec<egui::Shape> {
    let Ok(t) = &m.tools else {
        return Vec::new();
    };
    let Some((key, _, Ok((lo, hi)))) = &t.outline else {
        return Vec::new();
    };
    if t.picked != Some(*key) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let color = Color32::from_rgb(250, 200, 60);
    box_lines(m, camera, rect, (*lo, *hi), color, &mut out);
    out
}

/// Точка опоры тремя линиями: вправо красная, вверх зелёная, вперёд синяя.
pub fn pivot_lines(
    m: &MeshView,
    camera: &reyvec_sdf::Camera3D,
    rect: egui::Rect,
) -> Vec<egui::Shape> {
    let matrix = camera.view_proj(rect.width() / rect.height().max(1.0));
    let screen = |p: Vec3| {
        let c = matrix * p.extend(1.0);
        (c.w > camera.near).then(|| {
            let at = egui::vec2((c.x / c.w + 1.0) * 0.5, (1.0 - c.y / c.w) * 0.5);
            rect.min + at * rect.size()
        })
    };
    let long = m.at.radius * 0.35;
    let colors = [
        (Vec3::X, Color32::from_rgb(230, 80, 80)),
        (Vec3::Y, Color32::from_rgb(110, 210, 90)),
        (Vec3::Z, Color32::from_rgb(90, 140, 240)),
    ];
    let Some(from) = screen(m.at.shift) else {
        return Vec::new();
    };
    let mut out: Vec<egui::Shape> = colors
        .iter()
        .filter_map(|(axis, color)| {
            let to = screen(m.at.shift + *axis * long)?;
            Some(egui::Shape::line_segment([from, to], (2.0, *color)))
        })
        .collect();
    out.push(egui::Shape::circle_filled(from, 3.5, Color32::WHITE));
    out
}
