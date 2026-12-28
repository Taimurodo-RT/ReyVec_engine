//! Окно модулей (Ил.11а): «Что добавим в уровень?».
//!
//! Самое дружелюбное окно редактора: его дело — помочь запустить уровень быстрее. Сверху —
//! чего уровню не хватает для игры (герой, финиш) с кнопкой «Поставить», ниже — готовые
//! куски по разделам: рычаг с дверью, плита с лампой, флажок, ящик. Каждый модуль —
//! обычные предметы сцены (кнопка, дверь, зона, провода `./имя` внутри), поставленный
//! модуль правится в инспекторе, как всё остальное. Внизу — «Играть».

use super::super::*;
use crate::editor::parts;

/// Готовый модуль: раздел, название, значок Lucide, что делает, текст предмета.
pub(crate) struct Module {
    pub(crate) group: &'static str,
    pub(crate) title: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) about: &'static str,
    /// Предмет сцены без места: `(name: …`.
    pub(crate) text: &'static str,
}

/// Чего уровню не хватает для игры.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Missing {
    Hero,
    Finish,
}

impl Missing {
    fn module(self) -> &'static Module {
        let title = match self {
            Missing::Hero => "Герой",
            Missing::Finish => "Финиш",
        };
        MODULES
            .iter()
            .find(|m| m.title == title)
            .expect("модуль из списка")
    }

    fn why(self) -> &'static str {
        match self {
            Missing::Hero => "Без героя играть некем",
            Missing::Finish => "Финиш показывает, куда идти и что уровень пройден",
        }
    }
}

/// Чего не хватает уровню `file`: героя и финиша.
pub(crate) fn missing(file: &SceneFile) -> Vec<Missing> {
    fn walk(nodes: &[NodeDesc], f: &mut impl FnMut(&NodeDesc)) {
        for n in nodes {
            f(n);
            walk(&n.children, f);
        }
    }
    let (mut hero, mut finish) = (false, false);
    walk(&file.nodes, &mut |n| {
        hero |= n.player.is_some();
        finish |= n.zone.is_some() && n.name.to_lowercase().contains("финиш");
    });
    let mut out = Vec::new();
    if !hero {
        out.push(Missing::Hero);
    }
    if !finish {
        out.push(Missing::Finish);
    }
    out
}

/// Разделы окна по порядку.
const GROUPS: [&str; 5] = [
    "Начало и цель",
    "Механизмы",
    "Препятствия и опоры",
    "Свет",
    "Кусочки уровня",
];

pub(crate) const MODULES: &[Module] = &[
    Module {
        group: "Начало и цель",
        title: "Герой",
        icon: "user-round",
        about: "Тот, кем играют: ходит, прыгает, бьёт (X)",
        text: r##"(name: "герой", depth: 3, shadow: true, player: (size: (0.14, 0.28), speed: 1.6, jump: 0.6, jump_time: 0.36, hp: 5), shapes: [Rect(at: (0.0, -0.02), size: (0.12, 0.2), corner: 0.04, color: "#3b5f8a"), Circle(at: (0.0, 0.09), r: 0.05, color: "#e8c9a0")])"##,
    },
    Module {
        group: "Начало и цель",
        title: "Финиш",
        icon: "trophy",
        about: "Зона: герой дошёл — зажигаются зелёные огни",
        text: r##"(name: "финиш", zone: (size: (0.8, 0.6)), wires: [(on: Entered, to: "./огни", do: Show)], children: [(name: "огни", at: (0.0, 0.2), depth: 2, props: { "glow": true, "hidden": true }, objects: [(parts: [Circle(at: (0.0, 0.0), r: 0.08)], color: "#90ff90", power: 2.0)], lights: [Point(at: (0.0, 0.0), color: "#90ff90", power: 1.0, reach: 2.0, size: 0.04)])])"##,
    },
    Module {
        group: "Начало и цель",
        title: "Флажок",
        icon: "flag",
        about: "Точка сохранения: герой коснулся — после падения появится здесь",
        text: r##"(name: "флажок", depth: 2, checkpoint: (size: (0.3, 0.8)), wires: [(on: Reached, to: "./огонь", do: Show)], shapes: [Rect(at: (0.0, -0.05), size: (0.02, 0.7), color: "#9aa0ac"), Rect(at: (0.07, 0.22), size: (0.14, 0.09), color: "#5a6070")], children: [(name: "огонь", at: (0.07, 0.22), depth: 0.1, props: { "hidden": true }, shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.09), color: "#50d070")])])"##,
    },
    Module {
        group: "Механизмы",
        title: "Рычаг и дверь",
        icon: "door-open",
        about: "Ударить рычаг (X) — дверь открывается, ещё раз — закрывается",
        text: r##"(name: "рычаг", depth: 2.2, button: (size: (0.12, 0.24), mode: Switch), wires: [(on: Pressed, to: "./дверь", do: Open), (on: Released, to: "./дверь", do: Close)], shapes: [Rect(at: (0.03, 0.02), size: (0.02, 0.2), angle: -25.0, corner: 0.01, color: "#9aa0ac"), Circle(at: (0.07, 0.1), r: 0.025, color: "#d9534f"), Rect(at: (0.0, -0.1), size: (0.12, 0.04), corner: 0.01, color: "#4a505c")], children: [(name: "дверь", at: (0.6, 0.19), depth: 2, door: (by: (0.0, 0.66), time: 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.62), color: "#6a7080", solid: true), Rect(at: (0.0, 0.0), size: (0.04, 0.5), color: "#8a90a0")])])"##,
    },
    Module {
        group: "Механизмы",
        title: "Рычаг",
        icon: "toggle-left",
        about: "Один рычаг: поставьте рядом с дверью или лампой — редактор предложит соединить",
        text: r##"(name: "рычаг", depth: 2.2, button: (size: (0.12, 0.24), mode: Switch), shapes: [Rect(at: (0.03, 0.02), size: (0.02, 0.2), angle: -25.0, corner: 0.01, color: "#9aa0ac"), Circle(at: (0.07, 0.1), r: 0.025, color: "#d9534f"), Rect(at: (0.0, -0.1), size: (0.12, 0.04), corner: 0.01, color: "#4a505c")])"##,
    },
    Module {
        group: "Механизмы",
        title: "Дверь",
        icon: "door-closed",
        about: "Одна дверь: откроется от рычага, плиты или зоны рядом",
        text: r##"(name: "дверь", depth: 2, door: (by: (0.0, 0.66), time: 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.62), color: "#6a7080", solid: true), Rect(at: (0.0, 0.0), size: (0.04, 0.5), color: "#8a90a0")])"##,
    },
    Module {
        group: "Механизмы",
        title: "Плита и дверь",
        icon: "square-arrow-down",
        about: "Пока на плите стоит герой или ящик — дверь открыта",
        text: r##"(name: "плита", depth: 2.2, button: (size: (0.3, 0.04)), wires: [(on: Pressed, to: "./дверь", do: Open), (on: Released, to: "./дверь", do: Close, after: 1.0)], shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.04), corner: 0.008, color: "#c8a040")], children: [(name: "дверь", at: (0.6, 0.31), depth: 2, door: (by: (0.0, 0.66), time: 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.62), color: "#6a7080", solid: true), Rect(at: (0.0, 0.0), size: (0.04, 0.5), color: "#8a90a0")])])"##,
    },
    Module {
        group: "Механизмы",
        title: "Плита и лампа",
        icon: "lamp",
        about: "Встал на плиту — лампа зажглась, сошёл — погасла",
        text: r##"(name: "плита с лампой", depth: 2.2, button: (size: (0.3, 0.04)), wires: [(on: Pressed, to: "./лампа", do: Show), (on: Released, to: "./лампа", do: Hide)], shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.04), corner: 0.008, color: "#c8a040")], children: [(name: "лампа", at: (0.0, 0.6), depth: 2, props: { "hidden": true }, lights: [Point(at: (0.0, 0.0), color: "#ffd9a0", power: 1.2, reach: 0.8, size: 0.02)], shapes: [Circle(at: (0.0, 0.0), r: 0.03, color: "#ffe8b0")])])"##,
    },
    Module {
        group: "Препятствия и опоры",
        title: "Ящик",
        icon: "box",
        about: "Падает и толкается; можно поставить на плиту",
        text: r##"(name: "ящик", depth: 2, body: (size: (0.14, 0.14), material: Wood), shapes: [Rect(at: (0.0, 0.0), size: (0.14, 0.14), corner: 0.01, color: "#c08a50")])"##,
    },
    Module {
        group: "Препятствия и опоры",
        title: "Платформа",
        icon: "minus",
        about: "Доска: держит сверху, снизу сквозь неё запрыгивают",
        text: r##"(name: "платформа", shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.025), color: "#6b4a2a", oneway: true)])"##,
    },
    Module {
        group: "Препятствия и опоры",
        title: "Стена",
        icon: "brick-wall",
        about: "Твёрдая преграда: через неё не пройти",
        text: r##"(name: "стена", shapes: [Rect(at: (0.0, 0.0), size: (0.05, 0.3), color: "#4a4e58", solid: true)])"##,
    },
    Module {
        group: "Свет",
        title: "Лампа",
        icon: "lightbulb",
        about: "Тёплый свет с тенями",
        text: r##"(name: "лампа", lights: [Point(at: (0.0, 0.0), color: "#ffd9a0", power: 1.2, reach: 0.8, size: 0.02)])"##,
    },
    Module {
        group: "Кусочки уровня",
        title: "Ловушка с шипами",
        icon: "triangle-exclamation-point",
        about: "Герой вошёл — через миг выскакивают шипы, потом прячутся",
        text: r##"(name: "ловушка", zone: (size: (0.6, 0.4)), wires: [(on: Entered, to: "./шипы", do: Show, after: 0.4), (on: Entered, to: "./шипы", do: Hide, after: 1.4)], shapes: [Rect(at: (0.0, -0.19), size: (0.6, 0.02), color: "#6a7080")], children: [(name: "шипы", at: (0.0, -0.15), depth: 2, props: { "damage": 1, "hidden": true }, shapes: [Rect(at: (0.0, 0.0), size: (0.5, 0.06), color: "#c0c4cc")])])"##,
    },
    Module {
        group: "Кусочки уровня",
        title: "Подъём на платформах",
        icon: "chevrons-up",
        about: "Три доски вверх, средняя ездит туда-сюда",
        text: r##"(name: "подъём", children: [(name: "ступень 1", shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.025), color: "#6b4a2a", oneway: true)]), (name: "ступень 2", at: (0.4, 0.3), path: (points: [(0.0, 0.0), (0.4, 0.0)], speed: 0.4, wait: 0.5), shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.025), color: "#8a5a32", oneway: true)]), (name: "ступень 3", at: (0.0, 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.3, 0.025), color: "#6b4a2a", oneway: true)])])"##,
    },
    Module {
        group: "Кусочки уровня",
        title: "Тайник за дверью",
        icon: "vault",
        about: "Ударить рычаг — дверь открывается и за ней загорается свет",
        text: r##"(name: "тайник", depth: 2.2, button: (size: (0.12, 0.24), mode: Switch), wires: [(on: Pressed, to: "./дверь", do: Open), (on: Pressed, to: "./свет", do: Show), (on: Released, to: "./дверь", do: Close)], shapes: [Rect(at: (0.03, 0.02), size: (0.02, 0.2), angle: -25.0, corner: 0.01, color: "#9aa0ac"), Circle(at: (0.07, 0.1), r: 0.025, color: "#d9534f"), Rect(at: (0.0, -0.1), size: (0.12, 0.04), corner: 0.01, color: "#4a505c")], children: [(name: "дверь", at: (0.5, 0.19), depth: 2, door: (by: (0.0, 0.66), time: 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.62), color: "#6a7080", solid: true), Rect(at: (0.0, 0.0), size: (0.04, 0.5), color: "#8a90a0")]), (name: "свет", at: (0.85, 0.1), depth: 2.5, props: { "hidden": true }, lights: [Point(at: (0.0, 0.0), color: "#ffd060", power: 1.4, reach: 0.7, size: 0.02)], shapes: [Circle(at: (0.0, 0.0), r: 0.05, color: "#ffd060")])])"##,
    },
];

impl EditorUi {
    /// Кнопка «Модули» в шапке иерархии.
    pub(in crate::editor::ui) fn modules_button(&mut self, ui: &mut Ui) {
        let text = RichText::new("Модули: что добавим в уровень?").color(ACCENT);
        if ui
            .add_sized([ui.available_width(), 26.0], egui::Button::new(text))
            .on_hover_text("Готовые куски уровня: герой, финиш, рычаг с дверью…")
            .clicked()
        {
            self.world.modules_open = !self.world.modules_open;
        }
    }

    /// Окно модулей, если открыто.
    pub(in crate::editor::ui) fn modules_window(&mut self, ctx: &egui::Context, info: &Info) {
        if !self.world.modules_open {
            return;
        }
        let Some(file) = info.scene else {
            return;
        };
        let at = match (info.view, self.viewport) {
            (Some(v), Some(r)) => v.to_scene(r.center()),
            (Some(v), None) => v.center,
            _ => [0.0, 0.0],
        };
        let at = at.map(|c| (c * 1000.0).round() / 1000.0);
        let need = missing(file);
        let own = own_parts(info.scene_path.and_then(std::path::Path::parent));
        let mut put_own: Option<OwnPart> = None;
        let mut open = true;
        let mut put: Option<&'static Module> = None;
        let mut play = false;
        egui::Window::new("Модули")
            .open(&mut open)
            .collapsible(false)
            .default_size([640.0, 760.0])
            .default_pos(ctx.content_rect().center() - vec2(320.0, 380.0))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Что добавим в уровень?")
                        .size(FONT_HEADING + 4.0)
                        .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new(
                        "Модуль встаёт туда, куда смотрит камера. Это обычные предметы: \
                         двигайте и правьте их, как всё остальное.",
                    )
                    .color(TEXT_DIM),
                );
                ui.add_space(GAP_M);
                if need.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Для игры всё есть: герой и финиш на месте.").color(GOOD),
                        );
                        if ui.button(RichText::new("Играть").strong()).clicked() {
                            play = true;
                        }
                    });
                } else {
                    ui.label(RichText::new("Уровню не хватает").strong().color(WARN));
                    for m in &need {
                        Frame::NONE
                            .fill(CARD)
                            .corner_radius(RADIUS_M)
                            .stroke(Stroke::new(1.0, WARN.gamma_multiply(0.6)))
                            .inner_margin(Margin::same(GAP_S as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if module_row(ui, m.module(), Some(m.why())) {
                                    put = Some(m.module());
                                }
                            });
                        ui.add_space(GAP_XS);
                    }
                }
                let fit = super::module_look::fits(file);
                if !fit.is_empty() {
                    ui.add_space(GAP_S);
                    ui.label(
                        RichText::new("Подходит к твоей сцене")
                            .strong()
                            .color(ACCENT),
                    );
                    for (m, why) in &fit {
                        Frame::NONE
                            .fill(CARD)
                            .corner_radius(RADIUS_M)
                            .stroke(Stroke::new(1.0, ACCENT.gamma_multiply(0.4)))
                            .inner_margin(Margin::same(GAP_S as i8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if module_row(ui, m, Some(why)) {
                                    put = Some(m);
                                }
                            });
                        ui.add_space(GAP_XS);
                    }
                }
                ui.add_space(GAP_M);
                egui::ScrollArea::vertical()
                    .id_salt("modules-list")
                    .max_height(ui.available_height() - 44.0)
                    .show(ui, |ui| {
                        if !own.is_empty() {
                            ui.label(RichText::new("Свои детали").small().color(MUTED));
                            for p in &own {
                                let about = format!("{} — деталь проекта", p.file);
                                if row(ui, &p.name, &about, "puzzle", p.node.as_ref()) {
                                    put_own = Some(p.clone());
                                }
                            }
                            ui.add_space(GAP_S);
                        }
                        for g in GROUPS {
                            ui.label(RichText::new(g).small().color(MUTED));
                            for m in MODULES.iter().filter(|m| m.group == g) {
                                if module_row(ui, m, None) {
                                    put = Some(m);
                                }
                            }
                            ui.add_space(GAP_S);
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Поставили — нажмите «Играть» и проверьте.")
                            .small()
                            .color(MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(
                                !need.contains(&Missing::Hero),
                                egui::Button::new(RichText::new("Играть").strong()),
                            )
                            .on_disabled_hover_text("Сначала поставьте героя")
                            .clicked()
                        {
                            play = true;
                        }
                    });
                });
            });
        if let Some(m) = put {
            self.actions.push(Action::Paste {
                after: super::level::top_of(self.world.selected.as_deref()),
                text: Some(parts::catalog_item(m.text, at)),
            });
        }
        if let Some(p) = put_own {
            self.actions.push(Action::Paste {
                after: super::level::top_of(self.world.selected.as_deref()),
                text: Some(format!(
                    "(part: {}, name: {}, at: {})",
                    crate::editor::ron_edit::string(&p.file),
                    crate::editor::ron_edit::string(&p.name),
                    crate::editor::ron_edit::pair(at)
                )),
            });
        }
        if play {
            self.actions.push(Action::Play);
            open = false;
        }
        self.world.modules_open = open;
    }
}

/// Деталь проекта (`parts/*.rpart` рядом со сценой, Ил.10): ставится строкой `part`.
#[derive(Clone, Debug)]
struct OwnPart {
    /// Путь от папки сцены: `parts/рычаг.rpart`.
    file: String,
    name: String,
    node: Option<NodeDesc>,
}

/// Детали из папки `parts` рядом со сценой `dir`, по имени файла. Читаются не чаще
/// раза в секунду (окно открыто — список живой).
fn own_parts(dir: Option<&std::path::Path>) -> Vec<OwnPart> {
    type Cache = (std::path::PathBuf, std::time::Instant, Vec<OwnPart>);
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    let Some(dir) = dir else { return Vec::new() };
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((d, at, list)) = cache.as_ref()
        && d == dir
        && at.elapsed() < std::time::Duration::from_secs(1)
    {
        return list.clone();
    }
    let folder = dir.join(crate::editor::part_fold::PARTS);
    let mut list: Vec<OwnPart> = std::fs::read_dir(&folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rpart"))
        .map(|p| {
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let node = std::fs::read_to_string(&p).ok().and_then(|t| {
                let t = format!("(format: \"reyvec-scene\", version: 1, nodes: [\n{t}\n])");
                SceneFile::parse(&t).ok()?.nodes.into_iter().next()
            });
            let name = node
                .as_ref()
                .map(|n| n.name.trim().to_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| stem.clone());
            OwnPart {
                file: format!("{}/{stem}.rpart", crate::editor::part_fold::PARTS),
                name,
                node,
            }
        })
        .collect();
    list.sort_by(|a, b| a.file.cmp(&b.file));
    *cache = Some((dir.to_path_buf(), std::time::Instant::now(), list.clone()));
    list
}

/// Строка модуля: значок, название, что делает, «Поставить». `true` — нажали.
fn module_row(ui: &mut Ui, m: &Module, why: Option<&str>) -> bool {
    let node = super::module_look::node_of(m);
    row(ui, m.title, why.unwrap_or(m.about), m.icon, node.as_ref())
}

/// Строка: превью предмета `node` (или значок), название, что делает, «Поставить».
pub(in crate::editor::ui) fn row(
    ui: &mut Ui,
    title: &str,
    about: &str,
    icon: &str,
    node: Option<&NodeDesc>,
) -> bool {
    let mut put = false;
    // Под мышью превью оживает (Ил.11б): время с начала наведения.
    let hover_id = ui.scope_id().with(("module-hover", title));
    let since: Option<f64> = ui.data(|d| d.get_temp(hover_id));
    let now = ui.input(|i| i.time);
    let row = ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(64.0, 40.0), Sense::hover());
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
        match node {
            Some(n) => {
                let t = since.map_or(0.0, |s| (now - s).max(0.01));
                super::module_look::preview(ui.painter(), rect, n, t);
            }
            None => crate::editor::icons::paint(ui.painter(), rect.center(), icon, ACCENT),
        }
        crate::editor::icons::paint(
            ui.painter(),
            rect.left_top() + vec2(9.0, 9.0),
            icon,
            ACCENT.gamma_multiply(0.8),
        );
        ui.vertical(|ui| {
            ui.label(RichText::new(title).strong().color(Color32::WHITE));
            ui.label(RichText::new(about).small().color(TEXT_DIM));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            put = ui.button("Поставить").clicked();
        });
    });
    let hovered = row.response.contains_pointer();
    match (hovered, since) {
        (true, None) => {
            ui.data_mut(|d| d.insert_temp(hover_id, now));
        }
        (false, Some(_)) => ui.data_mut(|d| d.remove::<f64>(hover_id)),
        _ => {}
    }
    if hovered {
        ui.ctx().request_repaint();
    }
    put
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(nodes: &str) -> String {
        format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [(name: \"пол\", solids: [(at: \
             (0.0, -0.88), size: (8.0, 0.2))]), {nodes}])"
        )
    }

    /// Каждый модуль читается как предмет и оживает в мире: провода `./имя` находят цели.
    #[test]
    fn every_module_builds_a_world() {
        for m in MODULES {
            let item = parts::catalog_item(m.text, [0.5, -0.5]);
            let text = scene(&item);
            let f = SceneFile::parse(&text).unwrap_or_else(|e| panic!("{}: {e}", m.title));
            reyvec_scene::SceneWorld::new(
                &f,
                &mut reyvec_vector::ShapeLibrary::new(0.001),
                &mut reyvec_scene::ShapeCache::new(),
            )
            .unwrap_or_else(|e| panic!("{}: {e}", m.title));
            assert!(GROUPS.contains(&m.group), "{}", m.title);
            assert!(
                reyvec_icons::svg(m.icon, 2.0, "#FFFFFF").is_some(),
                "значок {} у {}",
                m.icon,
                m.title
            );
        }
    }

    /// Детали проекта из `parts` рядом со сценой видны в окне с именем и превью.
    #[test]
    fn own_parts_come_from_the_parts_folder() {
        let dir = std::env::temp_dir().join(format!("reyvec-own-parts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        std::fs::write(
            dir.join("parts").join("лифт.rpart"),
            "// своя\n(name: \"лифт\", shapes: [Rect(at: (0.0, 0.0), size: (0.4, 0.06), color: \"#888888\")])\n",
        )
        .unwrap();
        std::fs::write(dir.join("parts").join("заметка.txt"), "не деталь").unwrap();
        let list = own_parts(Some(&dir));
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].file, "parts/лифт.rpart");
        assert_eq!(list[0].name, "лифт");
        assert!(list[0].node.as_ref().is_some_and(|n| n.shapes.len() == 1));
        assert!(own_parts(None).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_level_without_hero_and_finish_asks_for_them() {
        let empty = SceneFile::parse(&scene("(name: \"ящик\")")).unwrap();
        assert_eq!(missing(&empty), [Missing::Hero, Missing::Finish]);
        let hero = parts::catalog_item(Missing::Hero.module().text, [0.0, 0.0]);
        let finish = parts::catalog_item(Missing::Finish.module().text, [1.0, 0.0]);
        let full = SceneFile::parse(&scene(&format!("{hero}, {finish}"))).unwrap();
        assert!(missing(&full).is_empty());
    }
}
