//! Поведение блока мышью (СВ.2): что блок делает сам — нажимается, переключает да/нет,
//! выбирает значение, тянется как ползунок, раскрывает, берёт фокус; тащится,
//! принимает брошенное, идёт за точкой мира.

use super::args_card::{Typing, arg, num_arg, quoted, typed, unquoted};
use super::sample::{Found, Sort};
use super::style_card::Card;
use super::*;

/// Что блок делает: модификатор, подпись, подсказка, значения по умолчанию.
const DOES: [(&str, &str, &str); 7] = [
    ("", "Ничего", "Просто блок: не нажимается и не берёт фокус"),
    (
        "press",
        "Нажимается",
        "Как кнопка: действия — в фигурных скобках блока (вкладка «Поведение»)",
    ),
    (
        "toggle",
        "Переключает да/нет",
        "Щелчок меняет да на нет в данных игры",
    ),
    (
        "choose",
        "Выбирает значение",
        "Щелчок ставит значение в данные игры: пункт из группы",
    ),
    (
        "slide",
        "Тянется, как ползунок",
        "Мышью, стрелками и стиком меняет число в данных игры",
    ),
    (
        "expand",
        "Раскрывает",
        "Заголовок: щелчок открывает и закрывает тело (тело — «В игре: виден, когда…»)",
    ),
    (
        "focusable",
        "Берёт фокус",
        "Только фокус с клавиатуры и геймпада, без нажатия",
    ),
];

/// За стеной: слово `behind:` и подпись.
const BEHIND: [(&str, &str); 3] = [
    ("hide", "пропадает"),
    ("dim", "бледнеет"),
    ("show", "виден"),
];

/// Звуки проекта для `.sound(…)` (Вз.6): файлы `.ogg`, `.wav`, `.mp3`, `.flac` в папке
/// проекта (родитель ближайшей `ui` над папкой экрана `dir`), пути от проекта.
pub(super) fn sound_choices(dir: Option<&std::path::Path>) -> Vec<String> {
    let Some(dir) = dir else {
        return Vec::new();
    };
    let project = dir
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "ui"))
        .and_then(std::path::Path::parent)
        .or_else(|| dir.parent());
    let Some(project) = project else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut stack = vec![(project.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if depth < 5 && !name.starts_with('.') && name != "target" {
                    stack.push((p, depth + 1));
                }
            } else if p.extension().is_some_and(|x| {
                ["ogg", "wav", "mp3", "flac"]
                    .iter()
                    .any(|e| x.eq_ignore_ascii_case(e))
            }) && let Ok(rel) = p.strip_prefix(project)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    out.sort();
    out
}

/// Список звуков: «Без звука» и файлы проекта. Ответ — что выбрали: `Some(None)` — убрать,
/// `Some(Some(путь))` — поставить.
pub(super) fn sound_combo(
    ui: &mut Ui,
    id: &str,
    now: Option<&str>,
    choices: &[String],
    hint: &str,
) -> Option<Option<String>> {
    let mut out = None;
    let shown = now.map_or("Без звука".to_owned(), |n| {
        n.rsplit('/').next().unwrap_or(n).to_owned()
    });
    crate::editor::widgets::combo(id)
        .selected_text(shown)
        .width(150.0)
        .height(320.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(now.is_none(), "Без звука").clicked() && now.is_some() {
                out = Some(None);
            }
            for c in choices {
                if ui
                    .selectable_label(now == Some(c.as_str()), c.as_str())
                    .clicked()
                    && now != Some(c.as_str())
                {
                    out = Some(Some(c.clone()));
                }
            }
        })
        .response
        .on_hover_text(hint);
    if choices.is_empty() {
        ui.label(RichText::new("в проекте нет звуков").small().color(MUTED));
    }
    out
}

/// Свой модификатор блока по имени: текст в его скобках (последний, если их несколько).
pub(super) fn own_mod<'m>(mods: &'m [(String, String)], name: &str) -> Option<&'m str> {
    mods.iter()
        .rev()
        .find(|(n, _)| n == name)
        .map(|(_, a)| a.as_str())
}

/// Первый путь данных этого вида, который экран читает, или запасной.
fn path_like(found: &Found, want: Sort, spare: &str) -> String {
    found
        .values
        .iter()
        .find(|(_, s)| *s == want)
        .map_or_else(|| spare.to_owned(), |(p, _)| p.clone())
}

/// Значение для файла: число, да/нет, путь данных и `tr(…)` — как есть, иначе строка.
fn value_text(t: &str) -> String {
    let plain = t.parse::<f64>().is_ok()
        || t == "true"
        || t == "false"
        || t.starts_with('"')
        || t.starts_with("tr(")
        || reyvec_ui::data::is_path(t)
        || (t.contains('.') && !t.contains(' '));
    if plain { t.to_owned() } else { quoted(t) }
}

impl Card<'_> {
    /// Строка «Что делает» (вкладка «Поведение»): нажимается, переключает, выбирает, тянется,
    /// раскрывает, берёт фокус; у связанных — путь данных и пределы. `mods` — свои
    /// модификаторы блока (без состояний) и текст в их скобках.
    pub(super) fn does_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        kind: &str,
        mods: &[(String, String)],
        found: &Found,
    ) {
        let get = |name: &str| own_mod(mods, name);
        let control = matches!(kind, "Slider" | "Toggle" | "TextField");
        {
            if !control {
                let now = DOES
                    .iter()
                    .position(|(m, _, _)| !m.is_empty() && get(m).is_some())
                    .unwrap_or(0);
                ui.horizontal(|ui| {
                    Card::label(ui, "Что делает");
                    crate::editor::widgets::combo("ui-behaviour")
                        .selected_text(DOES[now].1)
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            for (i, (m, label, hint)) in DOES.iter().enumerate() {
                                if ui
                                    .selectable_label(i == now, *label)
                                    .on_hover_text(*hint)
                                    .clicked()
                                    && i != now
                                {
                                    if now > 0 {
                                        self.edits.push((Edit::Remove(DOES[now].0), true));
                                    }
                                    let args = match *m {
                                        "" => continue,
                                        "toggle" => format!(
                                            "${}",
                                            path_like(found, Sort::Flag, "game.ui.on")
                                        ),
                                        "choose" => "$settings.choice, \"a\"".to_owned(),
                                        "slide" => format!(
                                            "${}, from: 0, to: 1",
                                            path_like(found, Sort::Number, "settings.value")
                                        ),
                                        "expand" => "$game.ui.open".to_owned(),
                                        _ => String::new(),
                                    };
                                    self.edits.push((Edit::Set(m, args), true));
                                }
                            }
                        })
                        .response
                        .on_hover_text(DOES[now].2);
                });
                let name = DOES[now].0;
                if matches!(name, "toggle" | "choose" | "slide" | "expand")
                    && let Some(text) = get(name)
                {
                    self.bound_rows(ui, typing, path, name, text, found);
                }
            }
        }
    }

    /// Мышь (вкладка «Поведение»): тащится, принимает брошенное. `id` — имя блока
    /// (нужно, чтобы бросали в него для скрипта).
    pub(super) fn mouse_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
        id: Option<&str>,
    ) {
        let get = |name: &str| own_mod(mods, name);
        {
            // Перетаскивание (И.8в).
            let drag = get("drag");
            ui.horizontal(|ui| {
                Card::label(ui, "Мышью");
                let mut on = drag.is_some();
                if ui
                    .checkbox(&mut on, "тащится")
                    .on_hover_text("Блок берут мышью и бросают на место, которое принимает")
                    .changed()
                {
                    self.edits.push((
                        if on {
                            Edit::Set("drag", "1".into())
                        } else {
                            Edit::Remove("drag")
                        },
                        true,
                    ));
                }
                if let Some(now) = drag
                    && let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "drag",
                        now,
                        "item.index",
                        "Что несут",
                        130.0,
                    )
                    && !t.is_empty()
                {
                    self.edits.push((Edit::Set("drag", value_text(&t)), true));
                }
            });
            // Вз.5: куда можно тащить.
            if drag.is_some() {
                let limit = get("drag_limit").unwrap_or_default();
                let words: Vec<&str> = limit.split(',').map(str::trim).collect();
                let axis = ["x", "y"].into_iter().find(|w| words.contains(w));
                let mut parent = words.contains(&"parent");
                let mut new_axis = axis;
                ui.horizontal(|ui| {
                    Card::label(ui, "");
                    crate::editor::widgets::combo("ui-drag-axis")
                        .selected_text(match axis {
                            Some("x") => "только вбок",
                            Some("y") => "только вверх-вниз",
                            _ => "куда угодно",
                        })
                        .show_ui(ui, |ui| {
                            for (w, label) in [
                                (None, "куда угодно"),
                                (Some("x"), "только вбок"),
                                (Some("y"), "только вверх-вниз"),
                            ] {
                                ui.selectable_value(&mut new_axis, w, label);
                            }
                        })
                        .response
                        .on_hover_text("По какой оси тащится блок");
                });
                let mut changed = new_axis != axis;
                ui.horizontal(|ui| {
                    Card::label(ui, "");
                    changed |= ui
                        .checkbox(&mut parent, "не выходит из родителя")
                        .on_hover_text("Блок можно тащить только внутри того, в ком он лежит")
                        .changed();
                });
                if changed {
                    let mut out: Vec<&str> = new_axis.into_iter().collect();
                    if parent {
                        out.push("parent");
                    }
                    self.edits.push((
                        if out.is_empty() {
                            Edit::Remove("drag_limit")
                        } else {
                            Edit::Set("drag_limit", out.join(", "))
                        },
                        true,
                    ));
                }
            }
            let drop = get("drop");
            ui.horizontal(|ui| {
                Card::label(ui, "");
                let mut on = drop.is_some();
                let r = ui.add_enabled(
                    id.is_some() || on,
                    egui::Checkbox::new(&mut on, "принимает брошенное"),
                );
                let r = if id.is_some() {
                    r.on_hover_text(
                        "Сюда бросают то, что тащится; что делать — скрипт экрана, ui.on_drop",
                    )
                } else {
                    r.on_disabled_hover_text("Сначала дайте блоку имя: дерево → Переименовать")
                };
                if r.changed() {
                    self.edits.push((
                        if on {
                            Edit::Set("drop", String::new())
                        } else {
                            Edit::Remove("drop")
                        },
                        true,
                    ));
                }
                if let Some(text) = drop {
                    let args = reyvec_ui::edit::split_args(text);
                    let f = arg(&args, None).unwrap_or_default().to_owned();
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "drop",
                        &f,
                        "своя функция",
                        "Функция брошенного",
                        110.0,
                    ) {
                        let value = args.get(1).map_or("0", |(_, v)| v.as_str());
                        self.edits.push((
                            Edit::Set(
                                "drop",
                                if t.is_empty() {
                                    String::new()
                                } else {
                                    format!("{t}, {value}")
                                },
                            ),
                            true,
                        ));
                    }
                }
            });
        }
    }

    /// Клавиша (вкладка «Поведение», Вз.3): действие игры, клавиша которого нажимает блок,
    /// пока экран виден (`.hotkey("прыжок")`).
    pub(super) fn hotkey_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        let now = own_mod(mods, "hotkey").map(unquoted);
        ui.horizontal(|ui| {
            Card::label(ui, "Клавиша");
            let shown = match now.as_deref() {
                None => "Нет".to_owned(),
                Some(n) => super::style_card::INLINE_KEYS
                    .iter()
                    .find(|(k, _)| *k == n)
                    .map_or_else(|| n.to_owned(), |(_, l)| (*l).to_owned()),
            };
            crate::editor::widgets::combo("ui-hotkey")
                .selected_text(shown)
                .width(120.0)
                .show_ui(ui, |ui| {
                    if ui.selectable_label(now.is_none(), "Нет").clicked() && now.is_some() {
                        self.edits.push((Edit::Remove("hotkey"), true));
                    }
                    for (name, label) in super::style_card::INLINE_KEYS {
                        if ui
                            .selectable_label(now.as_deref() == Some(name), *label)
                            .clicked()
                            && now.as_deref() != Some(name)
                        {
                            self.edits.push((Edit::Set("hotkey", quoted(name)), true));
                        }
                    }
                })
                .response
                .on_hover_text("Клавиша этого действия игры нажимает блок, пока экран виден");
            if let Some(n) = &now
                && let Some(t) = typed(
                    ui,
                    typing,
                    path,
                    "hotkey",
                    n,
                    "пауза, своё действие",
                    "Действие клавиши",
                    110.0,
                )
            {
                self.edits.push((
                    if t.is_empty() {
                        Edit::Remove("hotkey")
                    } else {
                        Edit::Set("hotkey", quoted(&t))
                    },
                    true,
                ));
            }
        });
    }

    /// Подсказка (вкладка «Поведение», Вз.3б): пузырь с текстом, когда мышь задержалась
    /// над блоком (`.tip("…")`).
    pub(super) fn tip_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        let now = own_mod(mods, "tip").map(unquoted).unwrap_or_default();
        ui.horizontal(|ui| {
            Card::label(ui, "Подсказка");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "tip",
                &now,
                "Сохранить игру",
                "Текст подсказки",
                190.0,
            ) {
                self.edits.push((
                    if t.trim().is_empty() {
                        Edit::Remove("tip")
                    } else {
                        Edit::Set("tip", quoted(&t))
                    },
                    true,
                ));
            }
        });
    }

    /// «Озвучка» (вкладка «Поведение», ТК.10): что голос скажет про блок (`.alt("…")`)
    /// и читать ли блок самому, когда его слова меняются (`.announce()`).
    pub(super) fn speech_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        let now = own_mod(mods, "alt").map(unquoted).unwrap_or_default();
        ui.horizontal(|ui| {
            Card::label(ui, "Сказать");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "alt",
                &now,
                "как написано",
                "Что скажет голос",
                190.0,
            ) {
                self.edits.push((
                    if t.trim().is_empty() {
                        Edit::Remove("alt")
                    } else {
                        Edit::Set("alt", quoted(&t))
                    },
                    true,
                ));
            }
        })
        .response
        .on_hover_text(
            "Что голос скажет вместо слов блока — для значков и картинок, где слов нет. Можно с данными: Здоровье \\(game.hero.hp). Пусто — читаются слова блока",
        );
        ui.horizontal(|ui| {
            Card::label(ui, "");
            let mut on = own_mod(mods, "announce").is_some();
            if ui
                .checkbox(&mut on, "читать, когда слова меняются")
                .on_hover_text(
                    "Голос сам читает блок каждый раз, когда его слова меняются — как реплику диалога. Иначе — только когда на блок навели мышь или перешли клавишами",
                )
                .changed()
            {
                self.edits.push((
                    if on {
                        Edit::Set("announce", String::new())
                    } else {
                        Edit::Remove("announce")
                    },
                    true,
                ));
            }
        });
    }

    /// «Нажатие» (Вз.4): повтор при зажатии, нажатие после удержания, двойной щелчок.
    /// «Звук» (Вз.6): звук нажатия `.sound(…)`.
    pub(super) fn sound_rows(
        &mut self,
        ui: &mut Ui,
        mods: &[(String, String)],
        choices: &[String],
    ) {
        let now = own_mod(mods, "sound").map(unquoted);
        ui.horizontal(|ui| {
            Card::label(ui, "При нажатии");
            if let Some(pick) = sound_combo(
                ui,
                "ui-press-sound",
                now.as_deref(),
                choices,
                "Звук, когда блок нажимают: файл из папки проекта",
            ) {
                self.edits.push((
                    match pick {
                        Some(p) => Edit::Set("sound", quoted(&p)),
                        None => Edit::Remove("sound"),
                    },
                    true,
                ));
            }
        });
        ui.label(
            RichText::new("Звук при наведении и других состояниях — во вкладке «Состояния».")
                .small()
                .color(MUTED),
        );
    }

    pub(super) fn press_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        for (name, label, hint) in [
            (
                "repeat",
                "повторять, пока держат",
                "Зажатая кнопка нажимается снова каждые 0,1 с — как «+» у счётчика",
            ),
            (
                "hold",
                "нажимать после удержания",
                "Нажатие засчитывается, только если кнопку держали 0,8 с — «держите, чтобы пропустить»",
            ),
        ] {
            let now = own_mod(mods, name);
            ui.horizontal(|ui| {
                Card::label(ui, "");
                let mut on = now.is_some();
                if ui.checkbox(&mut on, label).on_hover_text(hint).changed() {
                    self.edits.push((
                        if on {
                            Edit::Set(name, String::new())
                        } else {
                            Edit::Remove(name)
                        },
                        true,
                    ));
                }
            });
        }
        let now = own_mod(mods, "double").unwrap_or_default();
        ui.horizontal(|ui| {
            Card::label(ui, "Два щелчка");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "double",
                now,
                "open, Map",
                "Двойной щелчок",
                150.0,
            ) {
                self.edits.push((
                    if t.trim().is_empty() {
                        Edit::Remove("double")
                    } else {
                        Edit::Set("double", t.trim().to_owned())
                    },
                    true,
                ));
            }
        });
        ui.label(
            RichText::new(
                "Два щелчка: функция скрипта или команда и её значения — use_item, item.index",
            )
            .small()
            .color(MUTED),
        );
    }

    /// «Над точкой» (вкладка «Вид» → «Раскладка»): блок идёт за точкой мира — плашка над
    /// врагом, пузырь над говорящим (И.9).
    pub(super) fn follow_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        mods: &[(String, String)],
    ) {
        {
            let follow = own_mod(mods, "follow");
            ui.horizontal(|ui| {
                Card::label(ui, "Над точкой");
                let args = follow.map(reyvec_ui::edit::split_args).unwrap_or_default();
                let now = arg(&args, None).unwrap_or_default().to_owned();
                if let Some(t) = typed(
                    ui,
                    typing,
                    path,
                    "follow",
                    &now,
                    "game.boss, story.say",
                    "Точка мира",
                    150.0,
                ) {
                    let behind = arg(&args, Some("behind"));
                    self.edits.push((
                        if t.is_empty() {
                            Edit::Remove("follow")
                        } else {
                            Edit::Set(
                                "follow",
                                match behind {
                                    Some(b) => format!("{t}, behind: {b}"),
                                    None => t,
                                },
                            )
                        },
                        true,
                    ));
                }
                if follow.is_some() {
                    let behind = arg(&args, Some("behind")).unwrap_or("hide");
                    crate::editor::widgets::combo("ui-follow-behind")
                        .selected_text(
                            BEHIND
                                .iter()
                                .find(|(w, _)| *w == behind)
                                .map_or(behind, |(_, l)| l),
                        )
                        .width(90.0)
                        .show_ui(ui, |ui| {
                            for (w, l) in BEHIND {
                                if ui
                                    .selectable_label(w == behind, l)
                                    .on_hover_text("Что с блоком, когда точка за стеной")
                                    .clicked()
                                    && w != behind
                                {
                                    self.edits.push((
                                        Edit::Set(
                                            "follow",
                                            if w == "hide" {
                                                now.clone()
                                            } else {
                                                format!("{now}, behind: {w}")
                                            },
                                        ),
                                        true,
                                    ));
                                }
                            }
                        });
                }
            });
        }
    }

    /// Связь поведения: путь данных и, у выбора, значение; у «тянется» — пределы.
    fn bound_rows(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        name: &'static str,
        text: &str,
        found: &Found,
    ) {
        let args = reyvec_ui::edit::split_args(text);
        let bind = arg(&args, None)
            .map(|v| v.trim_start_matches('$').to_owned())
            .unwrap_or_default();
        let rest: Vec<String> = args
            .iter()
            .skip(1)
            .map(|(k, v)| match k {
                Some(k) => format!("{k}: {v}"),
                None => v.clone(),
            })
            .collect();
        let join = |first: String, rest: &[String]| {
            std::iter::once(first)
                .chain(rest.iter().cloned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let want = match name {
            "slide" => Sort::Number,
            "choose" => Sort::Text,
            _ => Sort::Flag,
        };
        ui.horizontal(|ui| {
            Card::label(ui, "Данные");
            if let Some(t) = typed(
                ui,
                typing,
                path,
                "beh_path",
                &bind,
                "game.ui.open",
                "Данные поведения",
                170.0,
            ) {
                let t = t.trim_start_matches('$').to_owned();
                if reyvec_ui::data::is_path(&t) {
                    self.edits
                        .push((Edit::Set(name, join(format!("${t}"), &rest)), true));
                }
            }
            let same: Vec<&str> = found
                .values
                .iter()
                .filter(|(p, s)| *s == want && *p != bind)
                .map(|(p, _)| p.as_str())
                .collect();
            if !same.is_empty() {
                ui.menu_button(
                    crate::editor::widgets::arrow(ui, "Данные экрана"),
                    |ui| {
                        for p in same {
                            if ui.button(p).clicked() {
                                self.edits
                                    .push((Edit::Set(name, join(format!("${p}"), &rest)), true));
                                ui.close();
                            }
                        }
                    },
                );
            }
        });
        match name {
            "choose" => {
                ui.horizontal(|ui| {
                    Card::label(ui, "Значение");
                    let now = args.get(1).map(|(_, v)| unquoted(v)).unwrap_or_default();
                    if let Some(t) = typed(
                        ui,
                        typing,
                        path,
                        "beh_value",
                        &now,
                        "easy",
                        "Значение выбора",
                        130.0,
                    ) && !t.is_empty()
                    {
                        self.edits.push((
                            Edit::Set(name, format!("${bind}, {}", value_text(&t))),
                            true,
                        ));
                    }
                });
            }
            "slide" => {
                let mut nums = [
                    num_arg(&args, "from").unwrap_or(0.0),
                    num_arg(&args, "to").unwrap_or(1.0),
                    num_arg(&args, "step").unwrap_or(0.0),
                ];
                for (i, label) in ["От", "До", "Шаг"].into_iter().enumerate() {
                    ui.horizontal(|ui| {
                        Card::label(ui, label);
                        let range = if i == 2 { 0.0..=1.0e5 } else { -1.0e6..=1.0e6 };
                        if let Some((v, done)) = Card::number(ui, nums[i], range, "") {
                            nums[i] = v;
                            let num = reyvec_ui::edit::number;
                            let mut text =
                                format!("${bind}, from: {}, to: {}", num(nums[0]), num(nums[1]));
                            if nums[2] > 0.0 {
                                text.push_str(&format!(", step: {}", num(nums[2])));
                            }
                            self.edits.push((Edit::Set(name, text), done));
                        }
                    });
                }
            }
            _ => {}
        }
    }
}
