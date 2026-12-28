//! Режим «стройка» в окне уровня 3D (Кб.3): уровень из блоков рисуется мышью по клеткам.
//! Значок «кирпичи» под ручками включает режим: левая кнопка ставит выбранную метку
//! (стена, пол, лестница…) в клетку этажа, «комната» тянет прямоугольник — стены по
//! краю, пол внутри, ластик убирает. Детали встают по правилам набора сразу. Срез
//! прячет этажи выше выбранного. Вне режима уровень правится как раньше: предметы
//! ставятся где угодно, не по сетке.
//!
//! Буквы пишутся в файл сцены (`blocks` → `floors`), мазок — один шаг истории.

use egui::{Pos2, Response, RichText, Stroke, Ui};
use glam::Vec3;

use super::super::blocks_edit::{self, SceneKit};
use super::super::theme::*;
use super::terrain::tool_button;
use super::{Action, EditorUi, ShapeInfo, card};

/// Чем рисует стройка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BuildTool {
    /// Метка в каждую клетку под мышью.
    Brush,
    /// Прямоугольник: стены по краю, пол внутри (с Shift — весь одной меткой).
    Room,
    /// Убрать метку.
    Erase,
    /// Прямая по клеткам от начала мазка до мыши (Кб.7в, как у Red Blob Games).
    Line,
    /// Круг: середина — начало мазка, край — под мышью; кольцо, с Shift — сплошной.
    Circle,
}

impl BuildTool {
    /// Фигура тянется мышью и ложится целиком, когда кнопку отпустили.
    fn is_shape(self) -> bool {
        matches!(self, Self::Room | Self::Line | Self::Circle)
    }
}

/// Что помнит стройка между кадрами.
pub(crate) struct BuildUi {
    /// Режим «стройка» включён: левая кнопка рисует клетки.
    pub on: bool,
    pub tool: BuildTool,
    /// Какой блок сцены (номер в `blocks`).
    pub block: usize,
    /// Этаж, по которому рисуем.
    pub level: i32,
    /// Метка кисти — её буква.
    pub label: char,
    /// Срез: этажи выше выбранного спрятаны.
    pub slice: bool,
    /// Какой срез уже отдан окну (чтобы не слать каждый кадр).
    sent: Option<i32>,
    /// Мазок идёт.
    stroke: Option<BuildStroke>,
    /// Набор блока: имя файла и прочитанное (читается при смене файла и раз в 2 с).
    kit: Option<(String, std::time::Instant, Result<SceneKit, String>)>,
    /// Окно набора (Кб.4), если открыто.
    pub kit_window: Option<super::kit_window::KitWindow>,
    /// Стенд всех случаев (Кб.5), который окно набора хочет показать вместо уровня.
    pub cases: Option<String>,
    /// Какой стенд уже отдан окну.
    cases_sent: Option<String>,
    /// «Почему тут это?» о клетке `(x, этаж, z)` (Alt-щелчок): ответ считается каждый
    /// кадр, так что он видит закрепления и правки набора.
    pub why: Option<[i32; 3]>,
}

/// Мазок стройки: текст сцены с ним, откуда тянули, прошлая клетка, сколько клеток.
struct BuildStroke {
    text: String,
    start: [i32; 2],
    last: Option<[i32; 2]>,
    cells: usize,
    erase: bool,
}

/// Конец мазка комнаты: размер клетки, клетка под мышью, буквы стены и пола, Shift.
struct RoomEnd {
    cell_size: [f32; 3],
    end: Option<[i32; 2]>,
    wall: char,
    floor: char,
    shift: bool,
}

impl Default for BuildUi {
    fn default() -> Self {
        Self {
            on: false,
            tool: BuildTool::Brush,
            block: 0,
            level: 0,
            label: '#',
            slice: true,
            sent: None,
            stroke: None,
            kit: None,
            kit_window: None,
            cases: None,
            cases_sent: None,
            why: None,
        }
    }
}

/// Набор по умолчанию для новой сетки.
const DEFAULT_KIT: &str = "наборы/бетонный-склад.rkit";

/// Буква метки набора с именем `name`, иначе `or`.
fn label_char(kit: &SceneKit, name: &str, or: char) -> char {
    kit.labels
        .iter()
        .find(|l| l.name == name)
        .and_then(|l| l.char.chars().next())
        .unwrap_or(or)
}

/// Точка, где луч `o + d·t` пересекает высоту `y`.
fn plane_hit(o: Vec3, d: Vec3, y: f32, far: f32) -> Option<Vec3> {
    if d.y.abs() < 1e-6 {
        return None;
    }
    let t = (y - o.y) / d.y;
    (t > 0.0 && t < far).then(|| o + d * t)
}

impl BuildUi {
    /// Срез, который сейчас у окна (его же шлют снова, чтобы уровень перечитался).
    pub(super) fn slice_now(&self) -> Option<i32> {
        self.sent
    }
}

impl EditorUi {
    /// Стройка включена (в уровне 3D).
    pub(super) fn building(&self, shape: &ShapeInfo) -> bool {
        self.world.build.on && shape.scene
    }

    /// Набор выбранного блока (из памяти, если файл тот же и прочитан недавно).
    fn build_kit(&mut self, shape: &ShapeInfo) -> Option<(reyvec_blocks::BlocksEntry, SceneKit)> {
        let entries = blocks_edit::entries(shape.text);
        let b = &mut self.world.build;
        if entries.is_empty() {
            return None;
        }
        b.block = b.block.min(entries.len() - 1);
        let entry = entries[b.block].clone();
        let fresh = b.kit.as_ref().is_some_and(|(name, at, _)| {
            *name == entry.kit && at.elapsed() < std::time::Duration::from_secs(2)
        });
        if !fresh {
            let k = blocks_edit::kit(Some(shape.root), &entry);
            b.kit = Some((entry.kit.clone(), std::time::Instant::now(), k));
        }
        match b.kit.as_ref().map(|(_, _, k)| k) {
            Some(Ok(k)) => Some((entry, k.clone())),
            _ => None,
        }
    }

    /// Значки стройки в столбике у края окна: кисть, комната, ластик, этаж выше и ниже.
    pub(super) fn build_tools(&mut self, ui: &mut Ui) {
        let b = &mut self.world.build;
        for (tool, icon, hint) in [
            (
                BuildTool::Brush,
                "paintbrush",
                "Кисть: метка в каждую клетку под мышью",
            ),
            (
                BuildTool::Room,
                "square",
                "Комната: тянуть прямоугольник — стены по краю, пол внутри. С Shift — весь \
                 одной меткой (ряд лестницы, настил)",
            ),
            (
                BuildTool::Line,
                "slash",
                "Линия: тянуть от клетки к клетке — метка по прямой (стена, ряд опор, дорожка). \
                 С Ctrl — стирает",
            ),
            (
                BuildTool::Circle,
                "circle",
                "Круг: щелчок в середину и тянуть до края — кольцо меткой, с Shift — сплошной \
                 круг (круглая башня, площадка, газон). С Ctrl — стирает",
            ),
            (
                BuildTool::Erase,
                "eraser",
                "Ластик: клетка пустеет (или Ctrl с кистью)",
            ),
        ] {
            if tool_button(ui, icon, b.tool == tool)
                .on_hover_text(hint)
                .clicked()
            {
                b.tool = tool;
            }
        }
        ui.add_space(GAP_S);
        if tool_button(ui, "chevron-up", false)
            .on_hover_text("Этаж выше (Page Up)")
            .clicked()
        {
            b.level += 1;
        }
        if tool_button(ui, "chevron-down", false)
            .on_hover_text("Этаж ниже (Page Down)")
            .clicked()
        {
            b.level -= 1;
        }
    }

    /// Мышь в окне уровня, пока включена стройка. Ответ — мышь занята.
    pub(super) fn build_pointer(
        &mut self,
        ui: &Ui,
        response: &Response,
        shape: &ShapeInfo,
    ) -> bool {
        // Срез этажей окну: только пока стройка включена.
        let want =
            (self.building(shape) && self.world.build.slice).then_some(self.world.build.level);
        if want != self.world.build.sent {
            self.world.build.sent = want;
            self.actions.push(Action::ShapeSlice(want));
        }
        // Стенд всех случаев: только пока стройка и окно набора открыты.
        let cases = if self.building(shape) && self.world.build.kit_window.is_some() {
            self.world.build.cases.clone()
        } else {
            None
        };
        if cases != self.world.build.cases_sent {
            self.world.build.cases_sent.clone_from(&cases);
            self.actions.push(Action::ShapeCases(cases.clone()));
        }
        if !self.building(shape) {
            if self.world.build.stroke.is_some() {
                self.finish_build(None);
            }
            return false;
        }
        if response.hovered() && !ui.ctx().egui_wants_keyboard_input() {
            let (up, down) = ui.input(|i| {
                (
                    i.key_pressed(egui::Key::PageUp),
                    i.key_pressed(egui::Key::PageDown),
                )
            });
            self.world.build.level += i32::from(up) - i32::from(down);
        }
        let Some((entry, kit)) = self.build_kit(shape) else {
            return response.hovered();
        };
        let cell_size = kit.cell;
        let level = self.world.build.level;
        let y = entry.at[1] + level as f32 * cell_size[1];
        let spot = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos())
            .and_then(|p| {
                let (o, d) = self.scene_ray(ui, shape, p);
                plane_hit(o, d, y, shape.camera.far)
            })
            .map(|p| blocks_edit::cell_at(entry.at, cell_size, p.to_array()));
        // На стенде рисовать нечего: его клетки не из файла.
        if cases.is_some() {
            return response.hovered();
        }
        // Alt-щелчок: «Почему тут это?» — правило и соседи клетки.
        if ui.input(|i| i.modifiers.alt) {
            if response.clicked()
                && let Some(c) = spot
            {
                self.world.build.why = Some([c[0], level, c[1]]);
                if self.world.build.kit_window.is_none() {
                    match super::kit_window::KitWindow::open(shape.root.join(&entry.kit)) {
                        Ok(w) => self.world.build.kit_window = Some(w),
                        Err(e) => tracing::warn!("Набор не открыт: {e}"),
                    }
                }
            }
            return spot.is_some() || response.hovered();
        }
        let held = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let (shift, ctrl) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        let b = &self.world.build;
        let erase_now = b.tool == BuildTool::Erase
            || (ctrl
                && matches!(
                    b.tool,
                    BuildTool::Brush | BuildTool::Line | BuildTool::Circle
                ));
        // Рамка клеток под мышью (у комнаты — от начала мазка; у линии и круга — каждая
        // клетка будущей фигуры).
        if let Some(c) = spot {
            let color = if erase_now { BAD } else { GOOD };
            match (&b.stroke, b.tool) {
                (Some(st), BuildTool::Line | BuildTool::Circle) => {
                    for (cell, _) in shape_cells(b.tool, st.start, c, ' ', shift) {
                        self.cell_frame(ui, shape, entry.at, cell_size, y, cell, cell, color);
                    }
                }
                (Some(st), BuildTool::Room) => {
                    self.cell_frame(ui, shape, entry.at, cell_size, y, st.start, c, color);
                }
                _ => self.cell_frame(ui, shape, entry.at, cell_size, y, c, c, color),
            }
        }
        if !held {
            if self.world.build.stroke.is_some() {
                let wall = label_char(&kit, "стена", self.world.build.label);
                let floor = label_char(&kit, "пол", self.world.build.label);
                self.finish_build(Some(RoomEnd {
                    cell_size,
                    end: spot,
                    wall,
                    floor,
                    shift,
                }));
            }
            return spot.is_some() || response.hovered();
        }
        let Some(c) = spot else { return true };
        let block = self.world.build.block;
        let label = self.world.build.label;
        let tool = self.world.build.tool;
        let b = &mut self.world.build;
        let st = b.stroke.get_or_insert_with(|| BuildStroke {
            text: shape.text.to_owned(),
            start: c,
            last: None,
            cells: 0,
            erase: erase_now,
        });
        if tool.is_shape() || st.last == Some(c) {
            return true;
        }
        // Кисть и ластик: каждая новая клетка — сразу в текст (детали встают на глазах).
        // Сетка могла сдвинуться (клетка левее начала): номер клетки берём заново.
        st.last = Some(c);
        let ch = if st.erase { ' ' } else { label };
        let base = blocks_edit::entries(&st.text)
            .get(block)
            .map_or(entry.at, |e| e.at);
        let here = blocks_edit::cell_at(
            base,
            cell_size,
            [
                entry.at[0] + (c[0] as f32 + 0.5) * cell_size[0],
                0.0,
                entry.at[2] + (c[1] as f32 + 0.5) * cell_size[2],
            ],
        );
        match blocks_edit::set_cells(&st.text, block, level, &[(here, ch)], cell_size) {
            Ok(t) => {
                st.text.clone_from(&t);
                st.cells += 1;
                self.actions.push(Action::ShapeText {
                    text: t,
                    commit: false,
                });
            }
            Err(e) => tracing::warn!("Стройка: клетка не записана: {e}"),
        }
        true
    }

    /// Кнопку отпустили: комната ложится целиком, мазок — один шаг истории.
    fn finish_build(&mut self, room: Option<RoomEnd>) {
        let Some(mut st) = self.world.build.stroke.take() else {
            return;
        };
        let b = &self.world.build;
        if b.tool.is_shape()
            && let Some(RoomEnd {
                cell_size,
                end: Some(end),
                wall,
                floor,
                shift,
            }) = room
        {
            let ch = if st.erase { ' ' } else { b.label };
            let cells = match b.tool {
                BuildTool::Room if st.erase => blocks_edit::fill(st.start, end, ' '),
                BuildTool::Room if shift => blocks_edit::fill(st.start, end, b.label),
                BuildTool::Room => blocks_edit::room(st.start, end, wall, floor),
                _ => shape_cells(b.tool, st.start, end, ch, shift),
            };
            st.cells = cells.len();
            match blocks_edit::set_cells(&st.text, b.block, b.level, &cells, cell_size) {
                Ok(t) => st.text = t,
                Err(e) => {
                    tracing::warn!("Стройка: комната не записана: {e}");
                    return;
                }
            }
        }
        if st.cells == 0 {
            return;
        }
        let label = match (b.tool, st.erase) {
            (BuildTool::Room, _) => format!("стройка: комната, этаж {}", b.level),
            (BuildTool::Line, false) => format!("стройка: линия «{}», этаж {}", b.label, b.level),
            (BuildTool::Circle, false) => format!("стройка: круг «{}», этаж {}", b.label, b.level),
            (_, true) => format!("стройка: убрано клеток {}, этаж {}", st.cells, b.level),
            _ => format!("стройка: «{}» × {}, этаж {}", b.label, st.cells, b.level),
        };
        self.actions.push(Action::TerrainStroke {
            text: st.text,
            label,
        });
    }

    /// Рамка клеток от `a` до `b` на высоте `y`.
    #[allow(clippy::too_many_arguments)]
    fn cell_frame(
        &self,
        ui: &Ui,
        shape: &ShapeInfo,
        at: [f32; 3],
        cell: [f32; 3],
        y: f32,
        a: [i32; 2],
        b: [i32; 2],
        color: egui::Color32,
    ) {
        let screen = self.shape_screen(ui, shape);
        let aspect = screen.width() / screen.height().max(1.0);
        let shift = Vec3::from(shape.shift);
        let to_screen = |p: Vec3| {
            let n = shape.camera.project(p + shift, aspect)?;
            (n.z > 0.0 && n.z <= 1.0).then(|| {
                Pos2::new(
                    screen.left() + (n.x * 0.5 + 0.5) * screen.width(),
                    screen.top() + (0.5 - n.y * 0.5) * screen.height(),
                )
            })
        };
        let x0 = at[0] + a[0].min(b[0]) as f32 * cell[0];
        let x1 = at[0] + (a[0].max(b[0]) + 1) as f32 * cell[0];
        let z0 = at[2] + a[1].min(b[1]) as f32 * cell[2];
        let z1 = at[2] + (a[1].max(b[1]) + 1) as f32 * cell[2];
        let y = y + 0.03;
        let pts: Vec<Pos2> = [(x0, z0), (x1, z0), (x1, z1), (x0, z1), (x0, z0)]
            .iter()
            .filter_map(|&(x, z)| to_screen(Vec3::new(x, y, z)))
            .collect();
        if pts.len() == 5 {
            ui.painter_at(screen)
                .add(egui::Shape::line(pts, Stroke::new(2.0, color)));
        }
    }

    /// Карточка «Стройка» в инспекторе: блок, этаж, метки набора, срез.
    pub(super) fn build_card(&mut self, ui: &mut Ui, shape: &ShapeInfo) {
        let entries = blocks_edit::entries(shape.text);
        let kit = self.build_kit(shape);
        let kit_error = self
            .world
            .build
            .kit
            .as_ref()
            .and_then(|(_, _, k)| k.as_ref().err().cloned());
        let mut add: Option<Result<(String, usize), String>> = None;
        let mut switch: Option<Result<String, String>> = None;
        let mut open_kit: Option<std::path::PathBuf> = None;
        let b = &mut self.world.build;
        card(ui, "Стройка", |ui| {
            if entries.is_empty() {
                ui.label(
                    RichText::new(
                        "В уровне нет сетки блоков. Добавьте её: клетки рисуются по набору \
                         «бетонный склад», его можно сменить в файле (kit)",
                    )
                    .color(MUTED)
                    .size(FONT_SMALL),
                );
                if ui.button("+ Сетка блоков").clicked() {
                    add = Some(blocks_edit::add_block(shape.text, DEFAULT_KIT, [0.0; 3]));
                }
                return;
            }
            if entries.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    for (i, e) in entries.iter().enumerate() {
                        if ui
                            .selectable_label(b.block == i, format!("{} · {}", i + 1, e.kit))
                            .clicked()
                        {
                            b.block = i;
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Этаж {}", b.level))
                        .color(TEXT)
                        .size(FONT_CHIP),
                );
                if super::super::widgets::mini_icon(ui, "chevron-up", true, "Этаж выше (Page Up)")
                    .clicked()
                {
                    b.level += 1;
                }
                if super::super::widgets::mini_icon(
                    ui,
                    "chevron-down",
                    true,
                    "Этаж ниже (Page Down)",
                )
                .clicked()
                {
                    b.level -= 1;
                }
            });
            ui.checkbox(&mut b.slice, "Срез: этажи выше спрятаны")
                .on_hover_text("Только в окне: в файле и в игре этажи на месте");
            ui.add_space(GAP_S);
            match &kit {
                Some((e, k)) => {
                    // Кб.9: тот же уровень другим набором — одна строка `kit` в файле.
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Набор").color(MUTED).size(FONT_SMALL));
                        super::super::widgets::combo("build-kit")
                            .selected_text(&e.kit)
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                for f in blocks_edit::kit_files(shape.root) {
                                    if ui.selectable_label(f == e.kit, &f).clicked() && f != e.kit {
                                        switch =
                                            Some(blocks_edit::set_kit(shape.text, b.block, &f));
                                    }
                                }
                            })
                            .response
                            .on_hover_text(
                                "Наборы в папке уровня: метки те же, детали другого стиля. \
                                 Смена — одна строка kit в файле, Ctrl+Z возвращает",
                            );
                    });
                    if ui
                        .button("Правила набора…")
                        .on_hover_text(
                            "Окно правил: какая деталь встаёт в клетку, смотря по соседям. \
                             Правка сразу видна в уровне",
                        )
                        .clicked()
                    {
                        open_kit = Some(shape.root.join(&e.kit));
                    }
                    ui.label(
                        RichText::new(format!("Метки набора «{}»", k.name))
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for l in &k.labels {
                            let Some(c) = l.char.chars().next() else {
                                continue;
                            };
                            if ui
                                .selectable_label(b.label == c, format!("{c}  {}", l.name))
                                .on_hover_text("Этой меткой рисует кисть")
                                .clicked()
                            {
                                b.label = c;
                                if b.tool == BuildTool::Erase {
                                    b.tool = BuildTool::Brush;
                                }
                            }
                        }
                    });
                }
                None => {
                    ui.label(
                        RichText::new(format!(
                            "Набор не читается: {}",
                            kit_error.as_deref().unwrap_or("?")
                        ))
                        .color(BAD)
                        .size(FONT_SMALL),
                    );
                }
            }
            ui.add_space(GAP_S);
            ui.label(
                RichText::new(
                    "Левая — рисовать, Ctrl — убрать, «комната» — стены по краю и пол внутри. \
                     Детали ставят правила набора; клетка без правила — красный куб. Буквы \
                     пишутся в файл (blocks), Ctrl+Z отменяет мазок целиком",
                )
                .color(MUTED)
                .size(FONT_SMALL),
            );
        });
        match add {
            Some(Ok((text, i))) => {
                self.world.build.block = i;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Some(Err(e)) => tracing::warn!("Сетка блоков не добавлена: {e}"),
            None => {}
        }
        match switch {
            Some(Ok(text)) => {
                self.world.build.kit = None;
                self.world.build.kit_window = None;
                self.actions.push(Action::ShapeText { text, commit: true });
            }
            Some(Err(e)) => tracing::warn!("Набор не сменён: {e}"),
            None => {}
        }
        if let Some(path) = open_kit {
            match super::kit_window::KitWindow::open(path) {
                Ok(w) => self.world.build.kit_window = Some(w),
                Err(e) => tracing::warn!("Набор не открыт: {e}"),
            }
        }
        self.kit_window(ui.ctx(), shape);
    }
}

/// Клетки линии или круга от начала мазка `a` до клетки под мышью `b`.
fn shape_cells(
    tool: BuildTool,
    a: [i32; 2],
    b: [i32; 2],
    ch: char,
    shift: bool,
) -> Vec<([i32; 2], char)> {
    match tool {
        BuildTool::Circle => blocks_edit::circle(a, b, ch, shift),
        _ => blocks_edit::line(a, b, ch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plane_hit_finds_the_floor_height() {
        let p = plane_hit(
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(0.0, -1.0, 1.0).normalize(),
            3.0,
            100.0,
        )
        .unwrap();
        assert!((p.y - 3.0).abs() < 1e-4 && (p.z - 7.0).abs() < 1e-4, "{p}");
        assert!(plane_hit(Vec3::ZERO, Vec3::X, 3.0, 100.0).is_none());
        assert!(
            plane_hit(Vec3::ZERO, Vec3::NEG_Y, 3.0, 100.0).is_none(),
            "позади"
        );
    }
}
