//! Карточка «В игре» у предмета сцены 3D (Жн.27): сделать его «Местом» (подсказка,
//! надпись, разово, вещь) или врагом/NPC (как ходит, скорость, здоровье, удар,
//! лазает) и провести провода к другим предметам мышью, без правки текста. Правки — `space_edit::{add_role, set_role_field,
//! remove_role}`.

use super::super::*;
use crate::editor::ron_edit::{self, num};
use crate::editor::shape_edit::{quoted, read_num, read_string, read_word};
use crate::editor::space_edit::{self, Role};

/// Сигналы провода в 3D: слово в файле, подпись и поле предмета, которое его подаёт.
const SIGNALS: [(&str, &str, &str); 6] = [
    ("Pressed", "нажали", "button"),
    ("Released", "отпустили", "button"),
    ("Opened", "открылась", "door"),
    ("Closed", "закрылась", "door"),
    ("Used", "сделали действие", "spot"),
    ("Broken", "разбит", "npc"),
];

/// Что провод делает с целью (в 3D).
const ACTIONS: [(&str, &str); 8] = [
    ("Open", "открыть"),
    ("Close", "закрыть"),
    ("Toggle", "открыть или закрыть"),
    ("Show", "показать"),
    ("Hide", "спрятать"),
    ("Start", "пустить"),
    ("Stop", "остановить"),
    ("Signal", "сказать скрипту"),
];

/// Подпись слова из таблицы (нет в таблице — само слово).
fn label<'a>(table: &'a [(&'a str, &'a str)], word: &'a str) -> &'a str {
    table
        .iter()
        .find(|(w, _)| *w == word)
        .map_or(word, |(_, l)| l)
}

/// Как ходит враг: слово в файле и подпись.
const ACTS: [(&str, &str); 3] = [
    ("Follow", "идёт за героем"),
    ("Flee", "убегает"),
    ("Patrol", "обходит точки"),
];

pub(in crate::editor::ui) fn role_card(
    ui: &mut Ui,
    naming: &mut Option<(usize, String)>,
    text: &str,
    o: usize,
    send: &mut impl FnMut(Result<String, ron_edit::EditError>, bool),
) {
    let spot = space_edit::role(text, o, Role::Spot);
    let npc = space_edit::role(text, o, Role::Npc);
    card(ui, "В игре", |ui| {
        if spot.is_none()
            && npc.is_none()
            && space_edit::wires(text, o).is_empty()
            && !space_edit::has_field(text, o, "arena")
        {
            ui.label(
                RichText::new("Обычный предмет. Герой может с ним что-то делать или он ходит сам:")
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if spot.is_none()
                && ui
                    .button("+ Место действия")
                    .on_hover_text("Рядом с ним внизу «E — Осмотреть», E — надпись и сигнал Used")
                    .clicked()
            {
                send(space_edit::add_role(text, o, Role::Spot), true);
            }
            if npc.is_none()
                && ui
                    .button("+ Враг или NPC")
                    .on_hover_text("Ходит сам по сетке навигации: за героем, от него или по точкам")
                    .clicked()
            {
                send(space_edit::add_role(text, o, Role::Npc), true);
            }
            if space_edit::arena(text, o).is_none()
                && !space_edit::has_field(text, o, "arena")
                && ui
                    .button("+ Арена")
                    .on_hover_text(
                        "Коробка вокруг предмета: герой вошёл — встают двери, идут волны врагов, \
                         в конце видны награды",
                    )
                    .clicked()
            {
                send(space_edit::add_arena(text, o), true);
            }
        });
        if let Some(open) = spot {
            ui.add_space(GAP_S);
            header(ui, "Место действия (E)", || {
                send(space_edit::remove_role(text, o, Role::Spot), true)
            });
            for (sub, label, width) in [
                ("say", "Подсказка", 170.0),
                ("look", "Надпись", 170.0),
                ("item", "Вещь", 120.0),
            ] {
                let now = read_string(text, Some(open), sub).unwrap_or_default();
                ui.horizontal(|ui| {
                    prop(ui, label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let key = open * 8 + sub.len();
                        let mut buf = match naming {
                            Some((at, b)) if *at == key => b.clone(),
                            _ => now.clone(),
                        };
                        let r = ui.add(crate::editor::widgets::line(&mut buf).desired_width(width));
                        if r.has_focus() {
                            *naming = Some((key, buf.clone()));
                        }
                        if r.lost_focus() {
                            *naming = None;
                            if buf != now {
                                send(
                                    space_edit::set_role_field(
                                        text,
                                        o,
                                        Role::Spot,
                                        sub,
                                        &quoted(&buf),
                                    ),
                                    true,
                                );
                            }
                        }
                    });
                });
            }
            let mut once = read_word(text, Some(open), "once").as_deref() == Some("true");
            if ui
                .checkbox(&mut once, "только раз")
                .on_hover_text("После первого действия подсказка пропадает")
                .changed()
            {
                send(
                    space_edit::set_role_field(text, o, Role::Spot, "once", &once.to_string()),
                    true,
                );
            }
        }
        if let Some(a) = space_edit::arena(text, o) {
            arena_part(ui, text, o, a, send);
        }
        wires_part(ui, text, o, send);
        if let Some(open) = npc {
            ui.add_space(GAP_S);
            header(ui, "Враг или NPC", || {
                send(space_edit::remove_role(text, o, Role::Npc), true)
            });
            let act = read_word(text, Some(open), "act").unwrap_or_else(|| "Follow".into());
            ui.horizontal(|ui| {
                prop(ui, "Ходит");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let shown = ACTS
                        .iter()
                        .find(|(w, _)| *w == act)
                        .map_or(act.as_str(), |(_, l)| l);
                    crate::editor::widgets::combo("npc-act")
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (word, label) in ACTS {
                                if ui.selectable_label(act == word, label).clicked() {
                                    send(
                                        space_edit::set_role_field(text, o, Role::Npc, "act", word),
                                        true,
                                    );
                                }
                            }
                        });
                });
            });
            // Числа: поле, подпись, по умолчанию, шаг протяжки, шаг кнопок, целое ли.
            for (sub, label, default, speed, step, whole) in [
                ("speed", "Скорость, м/с", 1.4, 0.05, 0.1, false),
                ("sees", "Видит на, м", 8.0, 0.1, 0.5, false),
                ("health", "Здоровье", 0.0, 0.1, 1.0, true),
                ("damage", "Удар", 0.0, 0.1, 1.0, true),
                ("climb", "Лазает до, м", 0.0, 0.05, 0.1, false),
            ] {
                let v = read_num(text, Some(open), sub, default);
                ui.horizontal(|ui| {
                    prop(ui, label);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(FieldEdit::Value(x, commit)) =
                            step_field(ui, v, speed, step, 0.0, None)
                        {
                            let value = if whole {
                                format!("{}", x.round().max(0.0) as u32)
                            } else {
                                num(x.max(0.0))
                            };
                            send(
                                space_edit::set_role_field(text, o, Role::Npc, sub, &value),
                                commit,
                            );
                        }
                    });
                });
            }
        }
    });
}

/// Провода предмета (Жн.27): «когда … → кому: что», выбор из списков, крестик убирает.
fn wires_part(
    ui: &mut Ui,
    text: &str,
    o: usize,
    send: &mut impl FnMut(Result<String, ron_edit::EditError>, bool),
) {
    let wires = space_edit::wires(text, o);
    // Сигналы, которые этот предмет умеет подавать.
    let signals: Vec<(&str, &str)> = SIGNALS
        .iter()
        .filter(|(_, _, f)| space_edit::has_field(text, o, f))
        .map(|&(w, l, _)| (w, l))
        .collect();
    let on_label = |w: &str| {
        SIGNALS
            .iter()
            .find(|s| s.0 == w)
            .map_or(w.to_owned(), |s| s.1.to_owned())
    };
    let me = read_string(text, Some(o), "name").unwrap_or_default();
    let names: Vec<String> = space_edit::names(text)
        .into_iter()
        .filter(|n| *n != me)
        .collect();
    ui.add_space(GAP_S);
    ui.label(RichText::new("Провода").color(TEXT));
    for (i, w) in wires.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("когда").color(MUTED).size(FONT_SMALL));
            crate::editor::widgets::combo(("wire-on", o, i))
                .selected_text(on_label(&w.on))
                .show_ui(ui, |ui| {
                    for &(word, l) in &signals {
                        if ui.selectable_label(w.on == word, l).clicked() {
                            send(space_edit::set_wire(text, o, i, "on", word), true);
                        }
                    }
                });
            crate::editor::widgets::combo(("wire-to", o, i))
                .selected_text(&w.to)
                .show_ui(ui, |ui| {
                    for n in &names {
                        if ui.selectable_label(w.to == *n, n).clicked() {
                            send(space_edit::set_wire(text, o, i, "to", &quoted(n)), true);
                        }
                    }
                });
            crate::editor::widgets::combo(("wire-do", o, i))
                .selected_text(label(&ACTIONS, &w.act))
                .show_ui(ui, |ui| {
                    for (word, l) in ACTIONS {
                        if ui.selectable_label(w.act == word, l).clicked() {
                            send(space_edit::set_wire(text, o, i, "do", word), true);
                        }
                    }
                });
            if crate::editor::icons::button(ui, "x", 22.0, "Убрать", "Убрать провод", true)
                .clicked()
            {
                send(space_edit::remove_wire(text, o, i), true);
            }
        });
    }
    if signals.is_empty() {
        if wires.is_empty() {
            ui.label(
                RichText::new("Провод идёт от кнопки, двери, места действия или врага.")
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        }
        return;
    }
    if let Some(first) = names.first()
        && ui
            .button("+ Провод")
            .on_hover_text("Сигнал этого предмета делает что-то с другим: нажали — открыть")
            .clicked()
    {
        send(space_edit::add_wire(text, o, first, signals[0].0), true);
    }
}

/// Арена (Жн.17 в 3D): размеры коробки, волны врагов, двери, награды — галочками в
/// списках имён сцены; правка пишет арену целиком.
fn arena_part(
    ui: &mut Ui,
    text: &str,
    o: usize,
    a: reyvec_space::space_file::Arena3Entry,
    send: &mut impl FnMut(Result<String, ron_edit::EditError>, bool),
) {
    ui.add_space(GAP_S);
    header(ui, "Арена", || {
        send(space_edit::remove_arena(text, o), true)
    });
    let me = read_string(text, Some(o), "name").unwrap_or_default();
    let names: Vec<String> = space_edit::names(text)
        .into_iter()
        .filter(|n| *n != me)
        .collect();
    let enemies = space_edit::enemy_names(text);
    for (axis, label) in ["Ширина, м", "Высота, м", "Глубина, м"]
        .into_iter()
        .enumerate()
    {
        ui.horizontal(|ui| {
            prop(ui, label);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(FieldEdit::Value(x, commit)) =
                    step_field(ui, f64::from(a.size[axis]), 0.05, 0.5, 0.5, None)
                {
                    let mut b = a.clone();
                    b.size[axis] = x.max(0.5) as f32;
                    send(space_edit::set_arena(text, o, &b), commit);
                }
            });
        });
    }
    // Выбор имён галочками: что сейчас выбрано и откуда выбирать.
    let pick_names = |ui: &mut Ui, id: (&str, usize), now: &[String], from: &[String]| {
        let shown = if now.is_empty() {
            "никого".to_owned()
        } else {
            now.join(", ")
        };
        let mut out = None;
        crate::editor::widgets::combo((id.0, o, id.1))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for n in from {
                    let mut on = now.contains(n);
                    if ui.checkbox(&mut on, n.as_str()).changed() {
                        let mut next: Vec<String> = now.to_vec();
                        if on {
                            next.push(n.clone());
                        } else {
                            next.retain(|x| x != n);
                        }
                        out = Some(next);
                    }
                }
            });
        out
    };
    let mut changed: Option<reyvec_space::space_file::Arena3Entry> = None;
    for (w, wave) in a.waves.iter().enumerate() {
        ui.horizontal(|ui| {
            prop(ui, &format!("Волна {}", w + 1));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if crate::editor::icons::button(ui, "x", 22.0, "Убрать", "Убрать волну", true)
                    .clicked()
                {
                    let mut b = a.clone();
                    b.waves.remove(w);
                    changed = Some(b);
                }
                if let Some(next) = pick_names(ui, ("arena-wave", w), wave, &enemies) {
                    let mut b = a.clone();
                    b.waves[w] = next;
                    changed = Some(b);
                }
            });
        });
    }
    if ui
        .button("+ Волна")
        .on_hover_text("Выходит, когда разбиты все враги прошлой волны")
        .clicked()
    {
        let mut b = a.clone();
        b.waves.push(Vec::new());
        changed = Some(b);
    }
    for (k, label, now) in [(0, "Двери", &a.doors), (1, "Награды", &a.reward)] {
        ui.horizontal(|ui| {
            prop(ui, label);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(next) = pick_names(ui, ("arena-list", k), now, &names) {
                    let mut b = a.clone();
                    if k == 0 {
                        b.doors = next;
                    } else {
                        b.reward = next;
                    }
                    changed = Some(b);
                }
            });
        });
    }
    let mut pick = a.pick;
    if ui
        .checkbox(&mut pick, "награда одна на выбор")
        .on_hover_text("Награды — места действия: E у одной, остальные пропадают")
        .changed()
    {
        let mut b = a.clone();
        b.pick = pick;
        changed = Some(b);
    }
    if enemies.is_empty() {
        ui.label(
            RichText::new("В сцене нет врагов: сделайте предмет врагом, чтобы поставить в волну.")
                .color(MUTED)
                .size(FONT_SMALL),
        );
    }
    if let Some(b) = changed {
        send(space_edit::set_arena(text, o, &b), true);
    }
}

/// Заголовок роли с крестиком «убрать».
fn header(ui: &mut Ui, title: &str, remove: impl FnOnce()) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).color(TEXT));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if crate::editor::icons::button(ui, "x", 22.0, "Убрать", "Убрать роль", true).clicked()
            {
                remove();
            }
        });
    });
}
