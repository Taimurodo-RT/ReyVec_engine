//! Окно IsoClay, когда открыта треугольная модель (С.9а): слева — что в файле, посередине
//! подставка, справа правка модели целиком (`tools_ui`). Отдельные вершины правят в
//! Blender.

use egui::{Color32, Key, KeyboardShortcut, Modifiers, Sense};
use reyvec_tool_theme::theme::{
    BUTTON_HEIGHT, FONT_BRAND, GAP_L, GAP_M, LEFT_WIDTH, MUTED, RIGHT_WIDTH, SIDE_RANGE,
    STATUS_HEIGHT, TITLE_HEIGHT,
};
use reyvec_tool_theme::widgets;

use crate::mesh::MeshView;
use crate::tools_ui::{
    cut_boxes, hull_lines, piece_box, pivot_lines, pull_drag, pull_marks, undo_keys,
};
use crate::ui::{Action, Info, Ui, bar_icon, move_camera, status_tail};
use crate::view::Orbit;

/// Число с пробелами между тысячами: 16 384.
pub fn thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// Длина человеку: миллиметры, сантиметры или метры.
pub fn length(m: f32) -> String {
    match m {
        m if m < 0.01 => format!("{:.1} мм", m * 1000.0),
        m if m < 1.0 => format!("{:.1} см", m * 100.0),
        m => format!("{m:.2} м"),
    }
}

impl Ui {
    /// Весь интерфейс кадра с треугольной моделью.
    pub fn draw_mesh(
        &mut self,
        ui: &mut egui::Ui,
        m: &mut MeshView,
        orbit: &mut Orbit,
        info: &Info,
    ) -> Vec<Action> {
        let mut out = Vec::new();
        self.mesh_keys(ui.ctx(), m, &mut out);
        let outside = crate::import::is_outside(m, &self.roots);
        egui::Panel::top("isoclay-bar")
            .exact_size(TITLE_HEIGHT)
            .frame(widgets::bar_frame())
            .show(ui, |ui| self.mesh_bar(ui, m, &mut out));
        egui::Panel::bottom("isoclay-status")
            .exact_size(STATUS_HEIGHT)
            .frame(widgets::bar_frame())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format!("Треугольников {}", thousands(m.triangle_count())));
                    ui.separator();
                    let text = match &m.tools {
                        Err(_) => "только просмотр",
                        Ok(t) if t.busy() => "собираю модель…",
                        Ok(_) if m.dirty() => "есть несохранённые правки",
                        Ok(_) => "",
                    };
                    ui.label(egui::RichText::new(text).color(MUTED));
                    status_tail(ui, info);
                });
            });
        egui::Panel::left("isoclay-mesh")
            .default_size(LEFT_WIDTH)
            .size_range(SIDE_RANGE)
            .resizable(true)
            .frame(widgets::panel_frame())
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| facts(ui, m, outside, &mut out));
            });
        egui::Panel::right("isoclay-tools")
            .default_size(RIGHT_WIDTH)
            .size_range(SIDE_RANGE)
            .resizable(true)
            .frame(widgets::panel_frame())
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.mesh_tools(ui, m, &mut out));
            });
        egui::CentralPanel::no_frame().show(ui, |ui| {
            let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            self.viewport = Some(rect);
            if !crate::brush::drag(m, &resp, &orbit.camera(), rect)
                && !pull_drag(m, &resp, &orbit.camera(), rect)
            {
                move_camera(&resp, orbit);
            }
            if resp.hovered() {
                let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel != 0.0 {
                    orbit.zoom(wheel / 50.0);
                }
            }
            if m.wire {
                let lines = m.wire_mesh(&orbit.camera(), rect);
                ui.painter_at(rect).add(egui::Shape::Mesh(lines));
            }
            if m.tools.is_ok() {
                let lines = pivot_lines(m, &orbit.camera(), rect);
                ui.painter_at(rect).extend(lines);
                ui.painter_at(rect)
                    .extend(piece_box(m, &orbit.camera(), rect));
                ui.painter_at(rect)
                    .extend(cut_boxes(m, &orbit.camera(), rect));
                ui.painter_at(rect)
                    .extend(hull_lines(m, &orbit.camera(), rect));
                let hover = resp.hover_pos();
                ui.painter_at(rect)
                    .extend(pull_marks(m, &orbit.camera(), rect, hover));
                ui.painter_at(rect)
                    .extend(crate::brush::marks(m, &orbit.camera(), rect, hover));
            }
        });
        self.open_window(ui.ctx(), &mut out);
        self.work_window(ui.ctx(), m.file.as_deref(), &mut out);
        self.picture_window(ui.ctx(), &mut out);
        self.close_window(ui.ctx(), &m.title(), &mut out);
        out
    }

    fn mesh_keys(&mut self, ctx: &egui::Context, m: &mut MeshView, out: &mut Vec<Action>) {
        let key = |m: Modifiers, k: Key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)))
        };
        if key(Modifiers::COMMAND, Key::O) {
            self.show_open();
        }
        if key(Modifiers::COMMAND, Key::N) {
            out.push(Action::New);
        }
        if key(Modifiers::COMMAND, Key::S) && m.tools.as_ref().is_ok_and(|t| t.unwritten()) {
            out.push(Action::Save);
        }
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if let Ok(t) = &mut m.tools {
            undo_keys(ctx, t);
        }
        if key(Modifiers::NONE, Key::F) {
            out.push(Action::Fit);
        }
        if key(Modifiers::NONE, Key::W) {
            m.wire = !m.wire;
        }
        if m.clip.is_some() && key(Modifiers::NONE, Key::Space) {
            m.paused = !m.paused;
        }
    }

    fn mesh_bar(&mut self, ui: &mut egui::Ui, m: &mut MeshView, out: &mut Vec<Action>) {
        ui.horizontal_centered(|ui| {
            ui.label(egui::RichText::new("IsoClay").size(FONT_BRAND).strong());
            ui.add_space(GAP_L);
            if bar_icon(
                ui,
                "file-plus",
                "Новая",
                "Ctrl+N: модель с одним шаром",
                true,
            )
            .clicked()
            {
                out.push(Action::New);
            }
            if bar_icon(ui, "folder-open", "Открыть…", "Ctrl+O", true).clicked() {
                self.show_open();
            }
            if let Ok(t) = &mut m.tools {
                if bar_icon(ui, "save", "Сохранить", "Ctrl+S", t.unwritten()).clicked() {
                    out.push(Action::Save);
                }
                ui.separator();
                if bar_icon(ui, "undo-2", "Отменить", "Ctrl+Z", t.can_undo()).clicked() {
                    t.undo();
                }
                if bar_icon(ui, "redo-2", "Повторить", "Ctrl+Y", t.can_redo()).clicked() {
                    t.redo();
                }
            }
            ui.separator();
            if bar_icon(ui, "scan", "Вписать", "F: модель в середину окна", true).clicked()
            {
                out.push(Action::Fit);
            }
            let hint = "W: показать треугольники линиями";
            if widgets::toggle_icon(ui, "grid-3x3", BUTTON_HEIGHT, "Сетка", hint, m.wire).clicked()
            {
                m.wire = !m.wire;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = ui.label(m.title());
                if let Some(path) = m.source() {
                    name.on_hover_text(path.display().to_string());
                }
            });
        });
    }
}

/// Что в файле: размер, треугольники, анимации, материалы.
fn facts(ui: &mut egui::Ui, m: &mut MeshView, outside: bool, out: &mut Vec<Action>) {
    let notes = m.origin.as_ref().is_some_and(|o| !o.notes.is_empty());
    if outside || notes || m.saved.is_some() {
        let title = match m.origin {
            Some(_) => "Перевод в .glb",
            None => "Модель не в проекте",
        };
        widgets::card(ui, "mesh-import", title, |ui| {
            let hint = "Записать в проект: дальше модель можно ставить в сцену";
            if outside
                && ui
                    .button("Скопировать в проект")
                    .on_hover_text(hint)
                    .clicked()
            {
                out.push(Action::ToProject);
            }
            if let Some(path) = &m.saved {
                ui.label(format!("Сохранено: {}", path.display()));
            }
            for note in m.origin.iter().flat_map(|o| &o.notes) {
                ui.label(
                    egui::RichText::new(format!("• {note}"))
                        .color(MUTED)
                        .small(),
                );
            }
        });
        ui.add_space(GAP_M);
    }
    widgets::card(ui, "mesh-file", "Модель", |ui| {
        let row = |ui: &mut egui::Ui, name: &str, value: String| {
            ui.horizontal(|ui| {
                widgets::prop(ui, name);
                ui.label(value);
            });
        };
        row(ui, "Ширина", length(m.size.x));
        row(ui, "Высота", length(m.size.y));
        row(ui, "Глубина", length(m.size.z));
        row(ui, "Треугольников", thousands(m.triangle_count()));
        if m.view_scale != 1.0 {
            let text = if m.view_scale < 1.0 {
                "Модель огромная: на подставке она уменьшена, чтобы поместиться"
            } else {
                "Модель крошечная: на подставке она увеличена, чтобы её разглядеть"
            };
            ui.label(egui::RichText::new(text).color(MUTED).small());
        }
    });
    if !m.clips.is_empty() {
        ui.add_space(GAP_M);
        widgets::card(ui, "mesh-clips", "Анимации", |ui| {
            let mut pick = m.clip;
            ui.selectable_value(&mut pick, None, "Без анимации");
            for (i, (name, seconds)) in m.clips.iter().enumerate() {
                ui.selectable_value(&mut pick, Some(i), format!("{name}  ({seconds:.1} с)"));
            }
            m.play(pick);
            if let Some((_, seconds)) = m.clip.and_then(|c| m.clips.get(c)) {
                ui.horizontal(|ui| {
                    let (icon, label) = if m.paused {
                        ("play", "Продолжить")
                    } else {
                        ("pause", "Пауза")
                    };
                    if bar_icon(ui, icon, label, "Пробел", true).clicked() {
                        m.paused = !m.paused;
                    }
                    let slider =
                        egui::Slider::new(&mut m.clock, 0.0..=seconds.max(0.001)).show_value(false);
                    if ui.add(slider).dragged() {
                        m.paused = true;
                    }
                });
            }
        });
    }
    if m.tools.is_ok() {
        // Материалы — в панели правки справа.
        return;
    }
    ui.add_space(GAP_M);
    let title = format!("Материалы ({})", m.materials.len());
    widgets::card(ui, "mesh-materials", &title, |ui| {
        for p in &m.materials {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(14.0), Sense::hover());
                let [r, g, b] = p.color;
                let color = Color32::from(egui::Rgba::from_rgb(r, g, b));
                ui.painter().rect_filled(rect, 3.0, color);
                ui.label(&p.name);
            });
            let texture = p.texture.map_or("без текстуры".into(), |[w, h]| {
                format!("текстура {w}×{h}")
            });
            let text = format!("{} треуг., {texture}", thousands(p.triangles));
            ui.label(egui::RichText::new(text).color(MUTED).small());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::tests::repo;

    #[test]
    fn numbers_read_well() {
        assert_eq!(thousands(16384), "16 384");
        assert_eq!(thousands(999), "999");
        assert_eq!(length(1.8), "1.80 м");
        assert_eq!(length(0.25), "25.0 см");
    }

    /// Панели рисуются, W включает сетку, пробел ставит анимацию на паузу.
    #[test]
    fn mesh_panels_draw_and_keys_work() {
        let ctx = egui::Context::default();
        let mut state = Ui::default();
        let mut m = MeshView::open(&repo("games/demo/modeli/strazh.glb")).unwrap();
        let mut orbit = Orbit::fit(m.at.center, m.at.radius);
        m.play(Some(0));
        let info = Info {
            gpu_ms: Some(1.0),
            space_error: None,
            message: None,
        };
        let mut frame = |m: &mut MeshView, key: Option<Key>| {
            let events = key.map_or_else(Vec::new, |key| {
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                assert!(state.draw_mesh(ui, m, &mut orbit, &info).is_empty());
            });
            out.textures_delta.clear();
        };
        frame(&mut m, None);
        frame(&mut m, Some(Key::W));
        frame(&mut m, Some(Key::Space));
        assert!(m.wire && m.paused);
        let view = state.viewport.unwrap();
        let lines = m.wire_mesh(&orbit.camera(), view);
        assert!(lines.vertices.len() > 100, "сетка видна");
    }

    /// Окно пака и карточка перевода рисуются; щелчок по модели просит её показать.
    #[test]
    fn pack_window_picks_a_model() {
        let dir = crate::import::tests::dir("ui-pack");
        let path = dir.join("a.obj");
        std::fs::write(&path, crate::import::tests::OBJ).unwrap();
        let ctx = egui::Context::default();
        let mut state = Ui::default();
        state.pack = Some(crate::import::tests::packed(&dir));
        let mut m = crate::import::open_file(&path).unwrap();
        let mut orbit = Orbit::fit(m.at.center, m.at.radius);
        let info = Info {
            gpu_ms: None,
            space_error: None,
            message: None,
        };
        let mut picked = Vec::new();
        // Щёлкаем сверху вниз по окну, пока не попадём в строку.
        for step in 0..140 {
            let pos = egui::pos2(325.0, 120.0 + step as f32 * 4.0);
            for pressed in [true, false] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    picked.extend(state.draw_mesh(ui, &mut m, &mut orbit, &info));
                });
                out.textures_delta.clear();
            }
        }
        assert!(picked.contains(&Action::Packed(0)), "{picked:?}");
        assert!(picked.contains(&Action::Packed(1)), "{picked:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
