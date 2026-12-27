//! Окно набора (Кб.4): правила подстановки уровня из блоков правятся мышью. Слева —
//! правила по порядку (срабатывает первое подошедшее); правило, которое в открытом
//! уровне не сработало ни разу, серое: его перекрыло правило выше или такого случая в
//! уровне нет. Справа — выбранное правило: метка клетки, три сетки образца (этаж ниже,
//! этот этаж, этаж выше) — щелчок по клетке даёт выбор слова, повороты, детали с
//! поворотом и сдвигом, варианты с весами.
//!
//! Каждая правка сразу пишется в файл набора, и уровень перечитывается: детали
//! перестраиваются у тебя на глазах. «Отменить» в окне возвращает прошлый текст набора.

use std::path::PathBuf;

use egui::{RichText, Ui};
use reyvec_blocks::{Place, Rule, Turns, Variant};

use super::super::blocks_edit::{self, SceneKit};
use super::super::kit_edit::{self, Pattern};
use super::super::theme::*;
use super::super::widgets;
use super::{Action, EditorUi, ShapeInfo};

/// Что помнит окно набора.
pub(crate) struct KitWindow {
    /// Файл набора.
    pub path: PathBuf,
    /// Выбранное правило.
    pub rule: usize,
    /// Текст набора, как он сейчас на диске (или как его записали отсюда).
    text: String,
    /// Прошлые тексты для «Отменить».
    undo: Vec<String>,
    /// Когда сверялись с диском.
    read_at: std::time::Instant,
}

impl KitWindow {
    pub(crate) fn open(path: PathBuf) -> Result<Self, String> {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        Ok(Self {
            path,
            rule: 0,
            text,
            undo: Vec::new(),
            read_at: std::time::Instant::now(),
        })
    }
}

/// Правка, которую окно сделало в этом кадре.
pub(super) enum Edit {
    Field(&'static str, String),
    Move(bool),
    Copy,
    Remove,
    Add(String),
    Undo,
}

impl EditorUi {
    /// Окно набора, если открыто. Рисуется, пока включена стройка.
    pub(super) fn kit_window(&mut self, ctx: &egui::Context, shape: &ShapeInfo) {
        let Some(mut w) = self.world.build.kit_window.take() else {
            return;
        };
        // Файл поменяли в блокноте: берём его текст (не чаще раза в секунду).
        if w.read_at.elapsed() > std::time::Duration::from_secs(1) {
            w.read_at = std::time::Instant::now();
            if let Ok(t) = std::fs::read_to_string(&w.path)
                && t != w.text
            {
                w.text = t;
            }
        }
        let kit = blocks_edit::parse_kit(&w.text);
        // Сколько раз сработало каждое правило в открытом уровне (блоки с этим набором).
        let hits = kit.as_ref().ok().and_then(|k| hits(k, shape, &w.path));
        let check = kit
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|k| k.rules().map(|_| ()));
        let mut open = true;
        let mut edit: Option<Edit> = None;
        let title = match &kit {
            Ok(k) => format!("Набор «{}»", k.name),
            Err(_) => "Набор".to_owned(),
        };
        egui::Window::new(title)
            .id(egui::Id::unique("kit-window"))
            .open(&mut open)
            .default_pos(ctx.content_rect().left_top() + egui::vec2(380.0, 120.0))
            .default_size(egui::vec2(640.0, 520.0))
            .resizable(true)
            .collapsible(true)
            .show(ctx, |ui| {
                if let Err(e) = &check {
                    ui.label(RichText::new(format!("Набор с ошибкой: {e}")).color(BAD));
                }
                let Ok(kit) = &kit else { return };
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(210.0);
                        edit = edit.take().or(rule_list(ui, &mut w, kit, hits.as_deref()));
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        if let Some(r) = kit.rules.get(w.rule) {
                            edit = edit.take().or(rule_editor(ui, w.rule, r, kit));
                        }
                    });
                });
            });
        if let Some(e) = edit {
            self.kit_apply(&mut w, e);
        }
        if open {
            self.world.build.kit_window = Some(w);
        }
    }

    /// Правка окна — в текст набора, на диск, и уровень перечитывается.
    pub(super) fn kit_apply(&mut self, w: &mut KitWindow, e: Edit) {
        let t = &w.text;
        let r = w.rule;
        let done: Result<(String, usize), String> = match e {
            Edit::Field(name, value) => {
                kit_edit::set_rule_field(t, r, name, &value).map(|t| (t, r))
            }
            Edit::Move(up) => kit_edit::move_rule(t, r, up),
            Edit::Copy => kit_edit::copy_rule(t, r),
            Edit::Remove => kit_edit::remove_rule(t, r).map(|t| (t, r.saturating_sub(1))),
            Edit::Add(on) => kit_edit::add_rule(t, &on),
            Edit::Undo => match w.undo.pop() {
                Some(prev) => {
                    w.text = prev.clone();
                    self.kit_save(w);
                    return;
                }
                None => return,
            },
        };
        match done {
            Ok((text, rule)) => {
                w.undo.push(std::mem::replace(&mut w.text, text));
                w.rule = rule;
                self.kit_save(w);
            }
            Err(e) => tracing::warn!("Набор не изменён: {e}"),
        }
    }

    fn kit_save(&mut self, w: &mut KitWindow) {
        if let Err(e) = super::super::disk::write(&w.path, &w.text) {
            tracing::warn!("Набор не записан: {e}");
            return;
        }
        w.read_at = std::time::Instant::now();
        // Уровень перечитывается: сцена заново читает набор и ставит детали.
        self.actions
            .push(Action::ShapeSlice(self.world.build.slice_now()));
    }
}

/// Сколько раз сработало каждое правило набора `path` в блоках уровня.
fn hits(kit: &SceneKit, shape: &ShapeInfo, path: &std::path::Path) -> Option<Vec<usize>> {
    let rules = kit.rules().ok()?;
    let mut total = vec![0; kit.rules.len()];
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a.canonicalize()
            .ok()
            .zip(b.canonicalize().ok())
            .is_some_and(|(a, b)| a == b)
    };
    for e in blocks_edit::entries(shape.text) {
        if !same(&shape.root.join(&e.kit), path) {
            continue;
        }
        let grid = rules.grid(&e).ok()?;
        let layout = rules.layout(&grid, e.seed, &e.pinned).ok()?;
        for (t, h) in total.iter_mut().zip(layout.hits) {
            *t += h;
        }
    }
    Some(total)
}

/// Список правил: по порядку, несработавшие серые; кнопки порядка, копии, удаления.
fn rule_list(
    ui: &mut Ui,
    w: &mut KitWindow,
    kit: &SceneKit,
    hits: Option<&[usize]>,
) -> Option<Edit> {
    let mut edit = None;
    ui.label(
        RichText::new("Правила по порядку: срабатывает первое подошедшее")
            .color(MUTED)
            .size(FONT_SMALL),
    );
    egui::ScrollArea::vertical()
        .id_salt("kit-rules")
        .max_height(360.0)
        .show(ui, |ui| {
            for (i, r) in kit.rules.iter().enumerate() {
                let n = hits.and_then(|h| h.get(i).copied());
                let name = if r.name.is_empty() { &r.on } else { &r.name };
                let text = match n {
                    Some(n) => format!("{}. {name} · {n}", i + 1),
                    None => format!("{}. {name}", i + 1),
                };
                let color = if n == Some(0) { MUTED } else { TEXT };
                let resp = ui
                    .selectable_label(w.rule == i, RichText::new(text).color(color))
                    .on_hover_text(match n {
                        Some(0) => "В этом уровне не сработало ни разу: его перекрывает правило \
                                    выше или такого случая в уровне нет"
                            .to_owned(),
                        Some(n) => format!("Сработало в уровне {n} раз"),
                        None => "Уровень с этим набором не открыт".to_owned(),
                    });
                if resp.clicked() {
                    w.rule = i;
                }
            }
        });
    ui.horizontal_wrapped(|ui| {
        if widgets::mini_icon(ui, "chevron-up", w.rule > 0, "Выше: проверяется раньше").clicked()
        {
            edit = Some(Edit::Move(true));
        }
        if widgets::mini_icon(
            ui,
            "chevron-down",
            w.rule + 1 < kit.rules.len(),
            "Ниже: проверяется позже",
        )
        .clicked()
        {
            edit = Some(Edit::Move(false));
        }
        if widgets::mini_icon(ui, "copy", !kit.rules.is_empty(), "Копия правила под ним").clicked()
        {
            edit = Some(Edit::Copy);
        }
        if widgets::cross(ui, !kit.rules.is_empty(), "Убрать правило").clicked() {
            edit = Some(Edit::Remove);
        }
        if widgets::mini_icon(ui, "undo-2", !w.undo.is_empty(), "Отменить правку набора").clicked()
        {
            edit = Some(Edit::Undo);
        }
    });
    ui.menu_button("+ правило", |ui| {
        for l in &kit.labels {
            if ui.button(format!("для «{}»", l.name)).clicked() {
                edit = Some(Edit::Add(l.name.clone()));
                ui.close();
            }
        }
    });
    edit
}

/// Выбранное правило: метка, образцы, повороты, детали и варианты.
fn rule_editor(ui: &mut Ui, index: usize, r: &Rule, kit: &SceneKit) -> Option<Edit> {
    let mut edit = None;
    let labels: Vec<String> = kit.labels.iter().map(|l| l.name.clone()).collect();
    let groups: Vec<String> = kit.groups.keys().cloned().collect();
    let pieces: Vec<String> = kit.pieces.iter().map(|p| p.name.clone()).collect();
    let words = kit_edit::words(&labels, &groups);
    ui.horizontal(|ui| {
        let mut name = r.name.clone();
        ui.label(RichText::new("Имя").color(MUTED));
        let resp = ui.add(widgets::line(&mut name).desired_width(200.0));
        if resp.lost_focus() && name != r.name {
            edit = Some(Edit::Field("name", super::super::ron_edit::string(&name)));
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Клетка").color(MUTED));
        widgets::combo(("kit-on", index))
            .selected_text(&r.on)
            .show_ui(ui, |ui| {
                for n in labels.iter().chain(&groups) {
                    if ui.selectable_label(*n == r.on, n).clicked() && *n != r.on {
                        edit = Some(Edit::Field("on", super::super::ron_edit::string(n)));
                    }
                }
            });
    });
    ui.add_space(GAP_S);
    ui.label(
        RichText::new(
            "Образец: щелчок по клетке — что там должно быть. Верхний ряд — «вперёд» (−z)",
        )
        .color(MUTED)
        .size(FONT_SMALL),
    );
    ui.horizontal_top(|ui| {
        for (field, title, rows, center) in [
            ("below", "Этаж ниже", &r.below, false),
            ("near", "Этот этаж", &r.near, true),
            ("above", "Этаж выше", &r.above, false),
        ] {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).color(TEXT).size(FONT_SMALL));
                let p = kit_edit::pattern(rows, center);
                if let Some(np) = pattern_grid(ui, (index, field), &p, center, &words) {
                    edit = Some(Edit::Field(field, kit_edit::pattern_value(&np, center)));
                }
            });
            ui.add_space(GAP_S);
        }
    });
    ui.add_space(GAP_S);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Повороты").color(MUTED));
        for (t, label, hint) in [
            (Turns::One, "один", "Только как нарисован"),
            (Turns::Four, "четыре", "Пробует четыре поворота образца"),
            (
                Turns::Mirror,
                "и зеркало",
                "Четыре поворота и они же в зеркале",
            ),
        ] {
            if ui
                .selectable_label(r.turns == t, label)
                .on_hover_text(hint)
                .clicked()
                && r.turns != t
            {
                edit = Some(Edit::Field("turns", kit_edit::turns_value(t).to_owned()));
            }
        }
    });
    let mut all = r.all_turns;
    if ui
        .checkbox(&mut all, "Во всех подошедших поворотах")
        .on_hover_text("Перила по каждому открытому краю, а не по одному")
        .changed()
    {
        edit = Some(Edit::Field("all_turns", all.to_string()));
    }
    let mut keep = r.keep_going;
    if ui
        .checkbox(&mut keep, "Проверять и следующие правила")
        .on_hover_text("Подошло — всё равно идти дальше: перила, а под ними ещё плита")
        .changed()
    {
        edit = Some(Edit::Field("keep_going", keep.to_string()));
    }
    ui.add_space(GAP_S);
    if r.variants.is_empty() {
        ui.label(RichText::new("Детали").color(TEXT).size(FONT_SMALL));
        if let Some(p) = place_rows(ui, (index, "place"), &r.place, &pieces) {
            edit = Some(Edit::Field("place", kit_edit::place_value(&p)));
        }
        if ui
            .add(widgets::mini("+ вариант"))
            .on_hover_text("Несколько вариантов с весами: выбирается один, по клетке и числу случайности уровня")
            .clicked()
        {
            let v = vec![
                Variant {
                    weight: 1.0,
                    place: r.place.clone(),
                },
                Variant {
                    weight: 1.0,
                    place: r.place.clone(),
                },
            ];
            // Сначала варианты, потом пустые детали: правка за раз одна — детали
            // остаются, движок берёт варианты.
            edit = Some(Edit::Field("variants", kit_edit::variants_value(&v)));
        }
    } else {
        let total: f32 = r.variants.iter().map(|v| v.weight.max(0.0)).sum();
        for (vi, v) in r.variants.iter().enumerate() {
            ui.horizontal(|ui| {
                let share = if total > 0.0 {
                    v.weight.max(0.0) / total * 100.0
                } else {
                    0.0
                };
                ui.label(
                    RichText::new(format!("Вариант {} · {share:.0} %", vi + 1))
                        .color(TEXT)
                        .size(FONT_SMALL),
                );
                let mut wgt = v.weight;
                if ui
                    .add(
                        egui::DragValue::new(&mut wgt)
                            .range(0.0..=100.0)
                            .speed(0.1)
                            .prefix("вес "),
                    )
                    .changed()
                {
                    let mut all = r.variants.clone();
                    all[vi].weight = wgt;
                    edit = Some(Edit::Field("variants", kit_edit::variants_value(&all)));
                }
                if widgets::cross(ui, true, "Убрать вариант").clicked() {
                    let mut all = r.variants.clone();
                    all.remove(vi);
                    edit = Some(Edit::Field("variants", kit_edit::variants_value(&all)));
                }
            });
            if let Some(p) = place_rows(ui, (index, vi), &v.place, &pieces) {
                let mut all = r.variants.clone();
                all[vi].place = p;
                edit = Some(Edit::Field("variants", kit_edit::variants_value(&all)));
            }
        }
        if ui.add(widgets::mini("+ вариант")).clicked() {
            let mut all = r.variants.clone();
            all.push(r.variants.last().cloned().unwrap_or(Variant {
                weight: 1.0,
                place: Vec::new(),
            }));
            edit = Some(Edit::Field("variants", kit_edit::variants_value(&all)));
        }
    }
    edit
}

/// Сетка образца 3 × 3: в клетке слово, щелчок — меню слов. Ответ — новый образец.
fn pattern_grid(
    ui: &mut Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    p: &Pattern,
    center: bool,
    words: &[String],
) -> Option<Pattern> {
    let mut out = None;
    egui::Grid::new(("kit-grid", id))
        .spacing(egui::vec2(2.0, 2.0))
        .show(ui, |ui| {
            for z in 0..3 {
                for x in 0..3 {
                    let w = &p[z][x];
                    let short: String = w.chars().take(7).collect();
                    let fill = match w.as_str() {
                        "*" => None,
                        "_" => Some(PANEL),
                        w if w.starts_with('!') => Some(BAD.gamma_multiply(0.25)),
                        _ => Some(ACCENT.gamma_multiply(0.25)),
                    };
                    if center && z == 1 && x == 1 {
                        ui.add_enabled(
                            false,
                            egui::Button::new("@").min_size(egui::vec2(58.0, 26.0)),
                        )
                        .on_disabled_hover_text("Сама клетка");
                        continue;
                    }
                    let mut b = egui::Button::new(RichText::new(short).size(FONT_SMALL))
                        .min_size(egui::vec2(58.0, 26.0));
                    if let Some(f) = fill {
                        b = b.fill(f);
                    }
                    egui::containers::menu::MenuButton::from_button(b)
                        .ui(ui, |ui| {
                            for c in words {
                                let label = format!("{c}  — {}", kit_edit::word_hint(c));
                                if ui.selectable_label(c == w, label).clicked() {
                                    let mut np = p.clone();
                                    np[z][x] = c.clone();
                                    out = Some(np);
                                    ui.close();
                                }
                            }
                        })
                        .0
                        .on_hover_text(kit_edit::word_hint(w));
                }
                ui.end_row();
            }
        });
    out
}

/// Детали: строка на деталь — какая, поворот, сдвиг; крестик и «+ деталь».
fn place_rows(
    ui: &mut Ui,
    id: impl std::hash::Hash + Copy + std::fmt::Debug,
    place: &[Place],
    pieces: &[String],
) -> Option<Vec<Place>> {
    let mut out = None;
    for (i, p) in place.iter().enumerate() {
        ui.horizontal(|ui| {
            widgets::combo(("kit-piece", id, i))
                .selected_text(&p.piece)
                .width(150.0)
                .show_ui(ui, |ui| {
                    for n in pieces {
                        if ui.selectable_label(*n == p.piece, n).clicked() && *n != p.piece {
                            let mut all = place.to_vec();
                            all[i].piece = n.clone();
                            out = Some(all);
                        }
                    }
                });
            let mut turn = p.turn;
            if ui
                .add(
                    egui::DragValue::new(&mut turn)
                        .speed(90.0 / 8.0)
                        .suffix("°"),
                )
                .on_hover_text("Поворот вокруг вертикали (90° — четверть оборота)")
                .changed()
            {
                let mut all = place.to_vec();
                all[i].turn = (turn / 15.0).round() * 15.0;
                out = Some(all);
            }
            for (k, axis) in ["x", "y", "z"].iter().enumerate() {
                let mut v = p.at[k];
                if ui
                    .add(
                        egui::DragValue::new(&mut v)
                            .speed(0.05)
                            .prefix(format!("{axis} ")),
                    )
                    .on_hover_text("Сдвиг от середины низа клетки, м")
                    .changed()
                {
                    let mut all = place.to_vec();
                    all[i].at[k] = (v * 100.0).round() / 100.0;
                    out = Some(all);
                }
            }
            if widgets::cross(ui, true, "Убрать деталь").clicked() {
                let mut all = place.to_vec();
                all.remove(i);
                out = Some(all);
            }
        });
    }
    ui.menu_button("+ деталь", |ui| {
        for n in pieces {
            if ui.button(n).clicked() {
                let mut all = place.to_vec();
                all.push(Place {
                    piece: n.clone(),
                    at: [0.0; 3],
                    turn: 0.0,
                });
                out = Some(all);
                ui.close();
            }
        }
    });
    out
}
