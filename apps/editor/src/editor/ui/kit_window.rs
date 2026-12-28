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
use reyvec_blocks::{Along, Every, Place, Rule, Turns, Variant, When};

use super::super::blocks_cases::{self, Case, Lesson, Why};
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
    /// Открыта страница «Все случаи» (Кб.5), а не правила.
    pub cases: bool,
    /// Метка стенда (номер в наборе) и показывать ли стенд в окне уровня.
    pub cases_label: usize,
    pub cases_show: bool,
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
            cases: false,
            cases_label: 0,
            cases_show: true,
        })
    }
}

/// Правка уровня из окна набора (Кб.6).
pub(super) enum LevelEdit {
    /// Закрепить в клетке деталь с поворотом (пустое имя — ничего) или снять (`None`).
    Pin([i32; 3], Option<(String, f32)>),
    /// Закреплённые клетки — в правила, закрепления снять.
    Teach(Vec<([i32; 3], Lesson)>),
}

/// Правка, которую окно сделало в этом кадре.
pub(super) enum Edit {
    Field(&'static str, String),
    Move(bool),
    Copy,
    Remove,
    Add(String),
    /// Новое правило по углам в конец (Кб.7в): угол, где метка одна.
    AddCorner(String),
    /// Новое правило в конец: метка и образец этого этажа (Кб.5, из случая).
    NewRule(String, Pattern),
    /// Уроки по примеру (Кб.6): правила в начало набора, по порядку.
    Teach(Vec<Lesson>),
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
        let block = self.world.build.block;
        let entry = blocks_edit::entries(shape.text).into_iter().nth(block);
        let why = match (self.world.build.why, &kit, &entry) {
            (Some(cell), Ok(k), Some(e)) => Some(blocks_cases::why(k, e, cell)),
            _ => None,
        };
        let lessons = match (&kit, &entry) {
            (Ok(k), Some(e)) => blocks_cases::lessons(k, e),
            _ => Vec::new(),
        };
        let mut close_why = false;
        // Правка уровня из окна: закрепить клетку, снять, научить.
        let mut level_edit: Option<LevelEdit> = None;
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
                if let Some(why) = &why {
                    let (e, l, close) = why_panel(ui, &mut w, kit, why);
                    edit = edit.take().or(e);
                    level_edit = level_edit.take().or(l);
                    close_why |= close;
                    ui.separator();
                }
                if !lessons.is_empty() {
                    ui.horizontal(|ui| {
                        if ui
                            .button(format!("Научить по примеру ({})", lessons.len()))
                            .on_hover_text(
                                "Каждая закреплённая клетка становится правилом в начале набора: \
                                 её метка, соседи по сторонам и закреплённая деталь. Закрепления \
                                 снимаются — детали остаются, теперь их ставит правило",
                            )
                            .clicked()
                        {
                            level_edit = Some(LevelEdit::Teach(lessons.clone()));
                        }
                        ui.label(
                            RichText::new("закреплённые клетки → правила")
                                .color(MUTED)
                                .size(FONT_SMALL),
                        );
                    });
                }
                ui.horizontal(|ui| {
                    if ui.selectable_label(!w.cases, "Правила").clicked() {
                        w.cases = false;
                    }
                    if ui
                        .selectable_label(w.cases, "Все случаи")
                        .on_hover_text(
                            "Стенд: метка со всеми сочетаниями соседей по сторонам. Красный \
                             куб — случай, для которого в наборе нет правила",
                        )
                        .clicked()
                    {
                        w.cases = true;
                    }
                });
                if w.cases {
                    edit = edit.take().or(cases_page(ui, &mut w, kit));
                    return;
                }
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
        if close_why {
            self.world.build.why = None;
        }
        // Стенд в окне уровня: сетка выбранного блока, но с этажом стенда.
        self.world.build.cases = match (&kit, w.cases && w.cases_show && open) {
            (Ok(k), true) => stand_level(k, &w, shape, self.world.build.block),
            _ => None,
        };
        if let Some(e) = edit {
            self.kit_apply(&mut w, e);
        }
        if let Some(l) = level_edit {
            self.level_apply(&mut w, shape, block, l);
        }
        if open {
            self.world.build.kit_window = Some(w);
        }
    }

    /// Правка уровня из окна набора: шаг истории уровня; урок ещё и правит набор.
    pub(super) fn level_apply(
        &mut self,
        w: &mut KitWindow,
        shape: &ShapeInfo,
        block: usize,
        l: LevelEdit,
    ) {
        let (text, label) = match l {
            LevelEdit::Pin(cell, pin) => {
                let label = if pin.is_some() {
                    "закрепить клетку"
                } else {
                    "снять закрепление"
                };
                let pin = pin.as_ref().map(|(p, t)| (p.as_str(), *t));
                (blocks_edit::set_pin(shape.text, block, cell, pin), label)
            }
            LevelEdit::Teach(lessons) => {
                if !self.kit_apply(
                    w,
                    Edit::Teach(lessons.iter().map(|(_, l)| l.clone()).collect()),
                ) {
                    return;
                }
                let mut t = Ok(shape.text.to_owned());
                for (cell, _) in &lessons {
                    t = t.and_then(|t| blocks_edit::set_pin(&t, block, *cell, None));
                }
                (t, "научить по примеру")
            }
        };
        match text {
            Ok(text) => self.actions.push(Action::ShapeText { text, commit: true }),
            Err(e) => tracing::warn!("Уровень не изменён ({label}): {e}"),
        }
    }

    /// Правка окна — в текст набора, на диск, и уровень перечитывается. Ответ — вышло ли.
    pub(super) fn kit_apply(&mut self, w: &mut KitWindow, e: Edit) -> bool {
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
            Edit::AddCorner(on) => kit_edit::add_rule(t, &on).and_then(|(t, i)| {
                let c = vec!["_ _".to_owned(), format!("_ {on}")];
                let t = kit_edit::set_rule_field(&t, i, "corner", &kit_edit::corner_value(&c))?;
                let name = super::super::ron_edit::string(&format!("{on}: угол"));
                Ok((kit_edit::set_rule_field(&t, i, "name", &name)?, i))
            }),
            Edit::NewRule(on, near) => kit_edit::add_rule(t, &on).and_then(|(t, i)| {
                let t =
                    kit_edit::set_rule_field(&t, i, "near", &kit_edit::pattern_value(&near, true))?;
                let name = format!("{on}: {}", case_name(&near));
                let t = kit_edit::set_rule_field(
                    &t,
                    i,
                    "name",
                    &super::super::ron_edit::string(&name),
                )?;
                Ok((t, i))
            }),
            Edit::Teach(lessons) => {
                let mut t = Ok(t.clone());
                for (i, l) in lessons.iter().enumerate() {
                    t = t.and_then(|t| {
                        let (t, i) = kit_edit::add_rule_at(&t, i, &l.on)?;
                        let t = kit_edit::set_rule_field(
                            &t,
                            i,
                            "near",
                            &kit_edit::pattern_value(&l.near, true),
                        )?;
                        let t = kit_edit::set_rule_field(
                            &t,
                            i,
                            "place",
                            &kit_edit::place_value(&l.place),
                        )?;
                        kit_edit::set_rule_field(
                            &t,
                            i,
                            "name",
                            &super::super::ron_edit::string(&l.name),
                        )
                    });
                }
                t.map(|t| (t, 0))
            }
            Edit::Undo => match w.undo.pop() {
                Some(prev) => {
                    w.text = prev.clone();
                    self.kit_save(w);
                    return true;
                }
                None => return false,
            },
        };
        match done {
            Ok((text, rule)) => {
                w.undo.push(std::mem::replace(&mut w.text, text));
                w.rule = rule;
                self.kit_save(w);
                true
            }
            Err(e) => {
                tracing::warn!("Набор не изменён: {e}");
                false
            }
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
        ui.separator();
        for l in &kit.labels {
            if ui
                .button(format!("по углам для «{}»", l.name))
                .on_hover_text("Двойная сетка: деталь в угол клетки по четырём клеткам вокруг")
                .clicked()
            {
                edit = Some(Edit::AddCorner(l.name.clone()));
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
    if !r.corner.is_empty() {
        // Правило по углам (Кб.7в): четыре клетки вокруг угла, деталь — в угол.
        ui.label(
            RichText::new("По углам: четыре клетки вокруг угла, деталь встаёт в сам угол")
                .color(TEXT)
                .size(FONT_SMALL),
        );
        if let Some(c) = corner_grid(ui, index, &r.corner, &words) {
            edit = Some(Edit::Field("corner", kit_edit::corner_value(&c)));
        }
    } else {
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
    }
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
    let mut run = r.run;
    if ui
        .checkbox(&mut run, "Весь ряд одной деталью")
        .on_hover_text(
            "Прямой ряд таких клеток (вдоль x образца) получает детали один раз, длиной во \
             весь ряд: настил мостика одной плитой, поручень одним брусом. Стойки и прочее \
             повторяются в каждой клетке",
        )
        .changed()
    {
        edit = Some(Edit::Field("run", run.to_string()));
    }
    if let Some(w) = when_rows(ui, &r.when) {
        edit = Some(Edit::Field("when", kit_edit::when_value(&w)));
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

/// Короткое имя случая для нового правила: какие стороны заняты.
fn case_name(near: &Pattern) -> String {
    let sides = [
        (0, 1, "сзади"),
        (1, 2, "справа"),
        (2, 1, "спереди"),
        (1, 0, "слева"),
    ];
    let busy: Vec<&str> = sides
        .iter()
        .filter(|(z, x, _)| !matches!(near[*z][*x].as_str(), "_" | "*"))
        .map(|(_, _, n)| *n)
        .collect();
    if busy.is_empty() {
        "одна, без соседей".into()
    } else {
        format!("соседи {}", busy.join(", "))
    }
}

/// Текст уровня со стендом вместо этажей выбранного блока.
fn stand_level(kit: &SceneKit, w: &KitWindow, shape: &ShapeInfo, block: usize) -> Option<String> {
    let label = u16::try_from(w.cases_label.min(kit.labels.len().checked_sub(1)?)).ok()?;
    let chars: Vec<char> = kit
        .labels
        .iter()
        .map(|l| l.char.chars().next().unwrap_or('?'))
        .collect();
    let (grid, _) = blocks_cases::stand_grid(label);
    let rows = blocks_cases::stand_rows(&grid, &chars);
    blocks_edit::stand_text(shape.text, block, &rows).ok()
}

/// Страница «Все случаи»: метка, стенд в окне уровня, шестнадцать случаев.
fn cases_page(ui: &mut Ui, w: &mut KitWindow, kit: &SceneKit) -> Option<Edit> {
    let mut edit = None;
    let Ok(rules) = kit.rules() else {
        return None;
    };
    if kit.labels.is_empty() {
        return None;
    }
    w.cases_label = w.cases_label.min(kit.labels.len() - 1);
    let name = kit.labels[w.cases_label].name.clone();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Метка").color(MUTED));
        widgets::combo("kit-cases-label")
            .selected_text(&name)
            .show_ui(ui, |ui| {
                for (i, l) in kit.labels.iter().enumerate() {
                    if ui.selectable_label(i == w.cases_label, &l.name).clicked() {
                        w.cases_label = i;
                    }
                }
            });
        ui.checkbox(&mut w.cases_show, "Стенд в окне уровня")
            .on_hover_text(
                "Пока галочка стоит, окно показывает стенд вместо уровня: файл не меняется",
            );
    });
    let cases = match blocks_cases::cases(&rules, w.cases_label as u16) {
        Ok(c) => c,
        Err(e) => {
            ui.label(RichText::new(e).color(BAD));
            return None;
        }
    };
    let missing = cases.iter().filter(|c| c.missing()).count();
    ui.label(
        RichText::new(if missing == 0 {
            "Все 16 случаев закрыты правилами".to_owned()
        } else {
            format!("Нет правила для {missing} из 16 случаев: на стенде они красные")
        })
        .color(if missing == 0 { GOOD } else { BAD })
        .size(FONT_SMALL),
    );
    ui.label(
        RichText::new("Сосед сверху на картинке — сзади (−z). Здесь только соседи этого этажа")
            .color(MUTED)
            .size(FONT_SMALL),
    );
    egui::ScrollArea::vertical()
        .id_salt("kit-cases")
        .max_height(420.0)
        .show(ui, |ui| {
            egui::Grid::new("kit-cases-grid")
                .spacing(egui::vec2(10.0, 10.0))
                .show(ui, |ui| {
                    for (i, c) in cases.iter().enumerate() {
                        ui.vertical(|ui| {
                            ui.set_width(130.0);
                            mini_map(ui, c);
                            if let Some(e) = case_status(ui, w, kit, c, &name) {
                                edit = Some(e);
                            }
                        });
                        if i % 4 == 3 {
                            ui.end_row();
                        }
                    }
                });
        });
    edit
}

/// Картинка случая: клетка в середине, занятые стороны цветом метки.
fn mini_map(ui: &mut Ui, c: &Case) {
    let size = 14.0;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(size * 3.0, size * 3.0), egui::Sense::hover());
    let p = ui.painter();
    let busy = |x: usize, z: usize| match (x, z) {
        (1, 1) => true,
        (1, 0) => c.sides[0],
        (2, 1) => c.sides[1],
        (1, 2) => c.sides[2],
        (0, 1) => c.sides[3],
        _ => false,
    };
    for z in 0..3 {
        for x in 0..3 {
            let r = egui::Rect::from_min_size(
                rect.min + egui::vec2(x as f32 * size, z as f32 * size),
                egui::vec2(size - 2.0, size - 2.0),
            );
            let color = match (x, z, busy(x, z)) {
                (1, 1, _) if c.missing() => BAD,
                (_, _, true) => ACCENT,
                _ => PANEL,
            };
            p.rect_filled(r, 2.0, color);
        }
    }
}

/// Под картинкой случая: какое правило сработало или кнопка нового правила.
fn case_status(
    ui: &mut Ui,
    w: &mut KitWindow,
    kit: &SceneKit,
    c: &Case,
    label: &str,
) -> Option<Edit> {
    if c.missing() {
        ui.label(RichText::new("нет правила").color(BAD).size(FONT_SMALL));
        let resp = ui
            .add(widgets::mini("+ правило"))
            .on_hover_text("Новое правило для этого случая (в конец списка, детали — выбрать)");
        return resp
            .clicked()
            .then(|| Edit::NewRule(label.to_owned(), c.near(label)));
    }
    for &r in &c.rules {
        let name = kit
            .rules
            .get(r)
            .map_or("?", |r| if r.name.is_empty() { &r.on } else { &r.name });
        if ui
            .link(RichText::new(format!("{}. {name}", r + 1)).size(FONT_SMALL))
            .on_hover_text("Открыть правило")
            .clicked()
        {
            w.rule = r;
            w.cases = false;
        }
    }
    None
}

/// «Почему тут это?»: клетка, её соседи и правила, поставившие детали. Ответ — правка и
/// «закрыть».
fn why_panel(
    ui: &mut Ui,
    w: &mut KitWindow,
    kit: &SceneKit,
    why: &Result<Why, String>,
) -> (Option<Edit>, Option<LevelEdit>, bool) {
    let mut edit = None;
    let mut level = None;
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Почему тут это?").color(TEXT));
        if widgets::cross(ui, true, "Закрыть").clicked() {
            close = true;
        }
    });
    let why = match why {
        Ok(w) => w,
        Err(e) => {
            ui.label(RichText::new(e).color(BAD).size(FONT_SMALL));
            return (None, None, close);
        }
    };
    let [x, y, z] = why.cell;
    let label = why.label.as_deref().unwrap_or("пусто");
    ui.label(
        RichText::new(format!("Клетка {x}·{y}·{z}: «{label}»"))
            .color(TEXT_DIM)
            .size(FONT_SMALL),
    );
    ui.horizontal_top(|ui| {
        for (title, p) in [
            ("Этаж ниже", &why.below),
            ("Этот этаж", &why.near),
            ("Этаж выше", &why.above),
        ] {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).color(MUTED).size(FONT_SMALL));
                egui::Grid::new(("kit-why", title))
                    .spacing(egui::vec2(2.0, 2.0))
                    .show(ui, |ui| {
                        for row in p {
                            for word in row {
                                let short: String = word.chars().take(7).collect();
                                ui.add_enabled(
                                    false,
                                    egui::Button::new(RichText::new(short).size(FONT_SMALL))
                                        .min_size(egui::vec2(54.0, 22.0)),
                                );
                            }
                            ui.end_row();
                        }
                    });
            });
            ui.add_space(GAP_S);
        }
    });
    if let Some((piece, turn)) = &why.pin {
        let what = if piece.is_empty() {
            "ничего"
        } else {
            piece
        };
        ui.label(
            RichText::new(format!(
                "Закреплено вручную: {what}, поворот {turn}°. Правила эту клетку не трогают"
            ))
            .color(MUTED)
            .size(FONT_SMALL),
        );
    } else if why.missing() {
        ui.label(
            RichText::new("Ни одно правило не подошло: в уровне тут красный куб")
                .color(BAD)
                .size(FONT_SMALL),
        );
        if ui
            .add(widgets::mini("+ правило из этого случая"))
            .on_hover_text("Образец этого этажа — как у клетки сейчас; детали выбрать в правиле")
            .clicked()
        {
            edit = Some(Edit::NewRule(label.to_owned(), why.near.clone()));
        }
    } else if why.label.is_none() {
        ui.label(RichText::new("Клетка пустая").color(MUTED).size(FONT_SMALL));
    }
    if why.label.is_some() {
        level = pin_row(ui, kit, why);
    }
    if !why.corners.is_empty() && !why.placed.is_empty() {
        ui.label(
            RichText::new("Правила клетки:")
                .color(MUTED)
                .size(FONT_SMALL),
        );
    }
    for (title, list) in [("", &why.placed), ("По углам клетки:", &why.corners)] {
        if !title.is_empty() && !list.is_empty() {
            ui.label(RichText::new(title).color(MUTED).size(FONT_SMALL))
                .on_hover_text("Правила по углам ставят детали в углы клеток: тут — детали всех четырёх углов этой клетки");
        }
        for (r, pieces) in list {
            let name = kit
                .rules
                .get(*r)
                .map_or("?", |r| if r.name.is_empty() { &r.on } else { &r.name });
            ui.horizontal(|ui| {
                if ui
                    .link(RichText::new(format!("{}. {name}", r + 1)).size(FONT_SMALL))
                    .on_hover_text("Открыть правило")
                    .clicked()
                {
                    w.rule = *r;
                    w.cases = false;
                }
                ui.label(
                    RichText::new(format!("→ {}", pieces.join(", ")))
                        .color(TEXT_DIM)
                        .size(FONT_SMALL),
                );
            });
        }
    }
    (edit, level, close)
}

/// Закрепление клетки: деталь (или ничего), поворот, «снять», «научить».
fn pin_row(ui: &mut Ui, kit: &SceneKit, why: &Why) -> Option<LevelEdit> {
    let mut out = None;
    let cell = why.cell;
    let (now_piece, now_turn) = why.pin.clone().unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Закрепить").color(MUTED).size(FONT_SMALL));
        let shown = match &why.pin {
            Some((p, _)) if p.is_empty() => "ничего".to_owned(),
            Some((p, _)) => p.clone(),
            None => "как по правилам".to_owned(),
        };
        widgets::combo(("kit-pin", cell))
            .selected_text(shown)
            .width(150.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(why.pin.is_none(), "как по правилам")
                    .clicked()
                    && why.pin.is_some()
                {
                    out = Some(LevelEdit::Pin(cell, None));
                }
                if ui
                    .selectable_label(
                        why.pin.as_ref().is_some_and(|(p, _)| p.is_empty()),
                        "ничего",
                    )
                    .clicked()
                {
                    out = Some(LevelEdit::Pin(cell, Some((String::new(), 0.0))));
                }
                for p in &kit.pieces {
                    let on = why.pin.as_ref().is_some_and(|(n, _)| *n == p.name);
                    if ui.selectable_label(on, &p.name).clicked() && !on {
                        out = Some(LevelEdit::Pin(cell, Some((p.name.clone(), now_turn))));
                    }
                }
            })
            .response
            .on_hover_text(
                "Своя деталь в этой клетке вместо той, что ставят правила (pinned в файле уровня)",
            );
        if why.pin.is_some() {
            let mut turn = now_turn;
            if ui
                .add(
                    egui::DragValue::new(&mut turn)
                        .speed(90.0 / 8.0)
                        .suffix("°"),
                )
                .on_hover_text("Поворот закреплённой детали")
                .changed()
            {
                let turn = (turn / 15.0).round() * 15.0;
                out = Some(LevelEdit::Pin(cell, Some((now_piece.clone(), turn))));
            }
            if let Some(l) = why.lesson()
                && ui
                    .add(widgets::mini("Научить"))
                    .on_hover_text(
                        "Сделать из этой клетки правило: метка, соседи по сторонам, эта деталь. \
                         Правило встаёт в начало набора, закрепление снимается",
                    )
                    .clicked()
            {
                out = Some(LevelEdit::Teach(vec![(cell, l)]));
            }
        }
    });
    out
}

/// Условия правила по месту клетки (Кб.7): этажи, каждая N-я, край. Ответ — новые.
fn when_rows(ui: &mut Ui, w: &When) -> Option<When> {
    let mut out = w.clone();
    ui.add_space(GAP_S);
    ui.label(RichText::new("Условия").color(TEXT).size(FONT_SMALL));
    ui.horizontal(|ui| {
        let mut on = out.levels.is_some();
        if ui
            .checkbox(&mut on, "только этажи")
            .on_hover_text("Правило работает только на этих этажах (от и до)")
            .changed()
        {
            out.levels = on.then_some([0, 0]);
        }
        if let Some([a, b]) = out.levels.as_mut() {
            ui.add(egui::DragValue::new(a).range(-20..=40).prefix("от "));
            ui.add(egui::DragValue::new(b).range(-20..=40).prefix("до "));
            *b = (*b).max(*a);
        }
    });
    ui.horizontal(|ui| {
        let mut on = out.every.is_some();
        if ui
            .checkbox(&mut on, "каждая N-я клетка")
            .on_hover_text("Считая от начала сетки: опоры через каждые три клетки")
            .changed()
        {
            out.every = on.then_some(Every {
                n: 3,
                along: Along::X,
                offset: 0,
            });
        }
        if let Some(e) = out.every.as_mut() {
            ui.add(egui::DragValue::new(&mut e.n).range(1..=32).prefix("N "));
            for (a, label, hint) in [
                (Along::X, "по x", "Номер клетки вправо"),
                (Along::Z, "по z", "Номер клетки вперёд"),
                (Along::Both, "по обеим", "Узлы сетки с шагом N"),
            ] {
                if ui
                    .selectable_label(e.along == a, label)
                    .on_hover_text(hint)
                    .clicked()
                {
                    e.along = a;
                }
            }
            ui.add(
                egui::DragValue::new(&mut e.offset)
                    .range(0..=31)
                    .prefix("сдвиг "),
            )
            .on_hover_text("С какой клетки начинать счёт");
        }
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("край сетки").color(MUTED));
        for (v, label, hint) in [
            (None, "неважно", "Клетка где угодно"),
            (Some(true), "только край", "Крайний ряд или столбец сетки"),
            (Some(false), "только внутри", "Не на краю сетки"),
        ] {
            if ui
                .selectable_label(out.edge == v, label)
                .on_hover_text(hint)
                .clicked()
            {
                out.edge = v;
            }
        }
    });
    (out != *w).then_some(out)
}

/// Образец угла 2 × 2 (Кб.7в): щелчок по клетке — меню слов. Ответ — новые две строки.
fn corner_grid(
    ui: &mut Ui,
    index: usize,
    rows: &[String],
    words: &[String],
) -> Option<Vec<String>> {
    let mut cells: Vec<Vec<String>> = (0..2)
        .map(|z| {
            let w: Vec<&str> = rows
                .get(z)
                .map(|r| r.split_whitespace().collect())
                .unwrap_or_default();
            (0..2)
                .map(|x| w.get(x).map_or("*", |s| s).to_owned())
                .collect()
        })
        .collect();
    let mut changed = false;
    egui::Grid::new(("kit-corner", index))
        .spacing(egui::vec2(2.0, 2.0))
        .show(ui, |ui| {
            for row in cells.iter_mut() {
                for w in row.iter_mut() {
                    let short: String = w.chars().take(7).collect();
                    let b = egui::Button::new(RichText::new(short).size(FONT_SMALL))
                        .min_size(egui::vec2(72.0, 32.0));
                    egui::containers::menu::MenuButton::from_button(b)
                        .ui(ui, |ui| {
                            for c in words {
                                let label = format!("{c}  — {}", kit_edit::word_hint(c));
                                if ui.selectable_label(c == w, label).clicked() {
                                    *w = c.clone();
                                    changed = true;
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
    changed.then(|| cells.iter().map(|r| r.join(" ")).collect())
}
