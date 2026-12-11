//! Карточки «Логики» в инспекторе: готовые детали (Л.2, [`pieces`]), провода (Л.3,
//! [`wires`]), скрипт (Л.5, [`scripts`]), свойства и метки предмета (Л.1).
//!
//! Свойства (`props`) — имя → да/нет, число, текст или цвет. Встроенные (`damage`,
//! `burns`, `grab`, `glow`, `hidden`) исполняет сам движок, остальные читают скрипты:
//! `me.props.razmah`, русское имя — `me.props["размах"]`. Метки (`tags`) — слова, по
//! которым предмет узнают скрипты (`me.tags`) и провода (`tag:`). Всё пишется в текст
//! файла сцены одной правкой поля, как остальной инспектор.

mod behaviours;
pub(crate) mod controls;
pub(crate) mod journal;
pub(crate) mod pages;
mod pieces;
pub(crate) mod problems;
pub(crate) mod scripts;
pub(crate) mod wires;

use std::collections::BTreeMap;

use egui::{Id, RichText, TextEdit, Ui, vec2};
use reyvec_scene::{NodeDesc, Prop};

use super::doc::{Change, Edit};
use super::ron_edit::{num, string};
use super::theme::*;
use super::ui::{Action, FieldEdit, card, num_field};

/// Встроенное свойство: имя в файле, название, подсказка, значение нового.
struct Builtin {
    name: &'static str,
    title: &'static str,
    hint: &'static str,
    new: Prop,
}

const BUILTINS: [Builtin; 5] = [
    Builtin {
        name: "damage",
        title: "Урон",
        hint: "Касание ранит героя на столько (0–100)",
        new: Prop::Number(1.0),
    },
    Builtin {
        name: "burns",
        title: "Горит",
        hint: "Ранит героя на 1 при касании и мерцает",
        new: Prop::Flag(true),
    },
    Builtin {
        name: "grab",
        title: "Можно взять",
        hint: "Выключено — герой не поднимет предмет руками",
        new: Prop::Flag(false),
    },
    Builtin {
        name: "glow",
        title: "Светится",
        hint: "SDF-объекты предмета светятся сами",
        new: Prop::Flag(true),
    },
    Builtin {
        name: "hidden",
        title: "Спрятан",
        hint: "В начале игры не виден и не твёрдый; провод «показать» откроет",
        new: Prop::Flag(true),
    },
];

fn builtin(name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.name == name)
}

/// Вид своего свойства в списке «вид».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PropKind {
    Flag,
    Number,
    Text,
    Color,
}

impl PropKind {
    const ALL: [PropKind; 4] = [
        PropKind::Flag,
        PropKind::Number,
        PropKind::Text,
        PropKind::Color,
    ];

    fn of(p: &Prop) -> Self {
        match p {
            Prop::Flag(_) => Self::Flag,
            Prop::Number(_) => Self::Number,
            Prop::Text(t) if is_color(t) => Self::Color,
            Prop::Text(_) => Self::Text,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Flag => "да/нет",
            Self::Number => "число",
            Self::Text => "текст",
            Self::Color => "цвет",
        }
    }

    /// Значение после смены вида: что можно, переносится.
    fn convert(self, p: &Prop) -> Prop {
        match (self, p) {
            (Self::Flag, Prop::Number(n)) => Prop::Flag(*n != 0.0),
            (Self::Flag, _) => Prop::Flag(false),
            (Self::Number, Prop::Flag(b)) => Prop::Number(f64::from(u8::from(*b))),
            (Self::Number, Prop::Text(t)) => Prop::Number(t.trim().parse().unwrap_or(0.0)),
            (Self::Number, Prop::Number(n)) => Prop::Number(*n),
            (Self::Text, Prop::Text(t)) if !is_color(t) => Prop::Text(t.clone()),
            (Self::Text, Prop::Number(n)) => Prop::Text(num(*n)),
            (Self::Text, _) => Prop::Text(String::new()),
            (Self::Color, Prop::Text(t)) if is_color(t) => Prop::Text(t.clone()),
            (Self::Color, _) => Prop::Text("#ffffff".into()),
        }
    }
}

/// Цвет — текст `#rrggbb`.
fn is_color(t: &str) -> bool {
    t.len() == 7 && t.starts_with('#') && t[1..].chars().all(|c| c.is_ascii_hexdigit())
}

fn color_of(t: &str) -> [u8; 3] {
    let v = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).unwrap_or(255);
    [v(1), v(3), v(5)]
}

/// Значение свойства по правилам RON.
fn prop_text(p: &Prop) -> String {
    match p {
        Prop::Flag(b) => b.to_string(),
        Prop::Number(n) => num(*n),
        Prop::Text(t) => string(t),
    }
}

/// Поле `props` целиком; пусто — поле убрать.
/// Что из логики есть у предмета: первое слово детали или «скрипт» и число своих
/// проводов — для строки иерархии «Логики» (ЛК.3). `None` — логики нет.
pub(crate) fn badge(n: &NodeDesc) -> Option<String> {
    let piece = [
        (n.button.is_some(), "кнопка"),
        (n.door.is_some(), "дверь"),
        (n.timer.is_some(), "таймер"),
        (n.path.is_some(), "платформа"),
        (n.checkpoint.is_some(), "флажок"),
        (n.spawn.is_some(), "появление"),
        (n.counter.is_some(), "замок"),
        (n.zone.is_some(), "зона"),
        (n.talk.is_some(), "разговор"),
        (n.exit.is_some(), "выход"),
        (n.has_script(), "скрипт"),
    ]
    .into_iter()
    .find_map(|(on, word)| on.then_some(word));
    let wires = n.wires.len();
    match (piece, wires) {
        (None, 0) => None,
        (Some(p), 0) => Some(p.to_owned()),
        (None, w) => Some(format!("{w} →")),
        (Some(p), w) => Some(format!("{p} · {w} →")),
    }
}

/// Есть ли логика у предмета или у кого-то внутри него.
pub(crate) fn has_logic(n: &NodeDesc) -> bool {
    badge(n).is_some() || n.children.iter().any(has_logic)
}

pub(crate) fn props_text(props: &BTreeMap<String, Prop>) -> Option<String> {
    if props.is_empty() {
        return None;
    }
    let items: Vec<String> = props
        .iter()
        .map(|(k, v)| format!("{}: {}", string(k), prop_text(v)))
        .collect();
    Some(format!("{{{}}}", items.join(", ")))
}

/// Поле `tags` целиком; пусто — поле убрать.
pub(crate) fn tags_text(tags: &[String]) -> Option<String> {
    if tags.is_empty() {
        return None;
    }
    let items: Vec<String> = tags.iter().map(|t| string(t)).collect();
    Some(format!("[{}]", items.join(", ")))
}

/// Свободное имя для нового своего свойства: «svoystvo», «svoystvo2»…
fn free_name(props: &BTreeMap<String, Prop>) -> String {
    (1..)
        .map(|i| {
            if i == 1 {
                "svoystvo".to_string()
            } else {
                format!("svoystvo{i}")
            }
        })
        .find(|n| !props.contains_key(n))
        .unwrap_or_default()
}

/// Почему нельзя переименовать свойство в `new`; `None` — можно.
fn rename_problem(props: &BTreeMap<String, Prop>, old: &str, new: &str) -> Option<String> {
    let new = new.trim();
    if new.is_empty() {
        return Some("Пустое имя".into());
    }
    if new != old && props.contains_key(new) {
        return Some(format!("Свойство «{new}» уже есть"));
    }
    if builtin(new).is_some() {
        return Some(format!(
            "«{new}» — встроенное: добавь его из списка «+ Свойство»"
        ));
    }
    None
}

/// Текстовое поле, которое отдаёт новое значение, когда из него ушли (не по Esc).
/// Пока в нём пишут, набранное живёт в памяти egui, а не в файле.
fn commit_field(ui: &mut Ui, salt: Id, current: &str, width: f32, enabled: bool) -> Option<String> {
    let mut buf = ui
        .data(|d| d.get_temp::<String>(salt))
        .unwrap_or_else(|| current.to_string());
    // В сетке ширину поля держит только `add_sized`.
    let r = ui
        .add_enabled_ui(enabled, |ui| {
            ui.add_sized(
                [width, 22.0],
                TextEdit::singleline(&mut buf)
                    .id(salt.with("edit"))
                    .margin(PAD_FIELD),
            )
        })
        .inner;
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(salt, buf));
        return None;
    }
    ui.data_mut(|d| d.remove::<String>(salt));
    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
    (r.lost_focus() && !esc && buf != current).then_some(buf)
}

/// Диалоги сюжета проекта: папка `story/` рядом со сценой или выше (как ищет движок).
/// Перечитываются не чаще раза в 3 секунды.
fn dialogs(ui: &Ui, scene_dir: Option<&std::path::Path>) -> Vec<String> {
    let id = Id::unique("logic-dialogs");
    let now = ui.input(|i| i.time);
    let key = scene_dir.map(std::path::Path::to_path_buf);
    type Cached = (Option<std::path::PathBuf>, f64, Vec<String>);
    if let Some((k, at, list)) = ui.data(|d| d.get_temp::<Cached>(id))
        && k == key
        && now - at < 3.0
    {
        return list;
    }
    let list: Vec<String> = scene_dir
        .and_then(|d| {
            d.ancestors()
                .take(4)
                .map(|a| a.join("story"))
                .find(|s| s.join("vars.rvars").is_file() || s.join("dialogs").is_dir())
        })
        .map(|dir| {
            reyvec_story::Story::load_dir(&dir)
                .0
                .dialogs
                .into_keys()
                .collect()
        })
        .unwrap_or_default();
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (key, now, list.clone())));
    list
}

/// Папка проекта сцены: где лежит `project.ron`, иначе папка сцены (как ищет движок).
fn project_of(file: &reyvec_scene::SceneFile) -> Option<std::path::PathBuf> {
    let dir = file.dir.as_deref()?;
    reyvec_files::project::root_of(&dir.join("x")).or_else(|| Some(dir.to_owned()))
}

/// Уровни проекта (пути от его папки) и имена предметов уровня,
/// куда ведёт выход `node` (для карточки «Выход на уровень»). Список уровней — раз в 3 с.
fn levels(ui: &Ui, file: &reyvec_scene::SceneFile, node: &NodeDesc) -> pieces::Levels {
    let Some(root) = project_of(file) else {
        return pieces::Levels::default();
    };
    let id = Id::unique("logic-levels");
    let now = ui.input(|i| i.time);
    type Cached = (std::path::PathBuf, f64, Vec<String>);
    let all = match ui.data(|d| d.get_temp::<Cached>(id)) {
        Some((k, at, list)) if k == root && now - at < 3.0 => list,
        _ => {
            let list = level_files(&root);
            ui.data_mut(|d| d.insert_temp::<Cached>(id, (root.clone(), now, list.clone())));
            list
        }
    };
    let points = node
        .exit
        .as_ref()
        .map(|x| level_points(ui, &reyvec_files::path_of(Some(&root), &x.to)))
        .unwrap_or_default();
    pieces::Levels { list: all, points }
}

/// Файлы уровней 2D (`.rscene`) в папке проекта, до 4 папок вглубь, путями от неё;
/// вложенные проекты (папки со своим `project.ron`) пропускаются.
fn level_files(root: &std::path::Path) -> Vec<String> {
    fn walk(dir: &std::path::Path, root: &std::path::Path, depth: usize, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || matches!(name.as_str(), "target" | "dist" | "node_modules")
            {
                continue;
            }
            if p.is_dir() {
                // Папка со своим `project.ron` — другой проект (например, демо
                // `games/demo`): его уровни не наши.
                if depth < 4 && !p.join(reyvec_files::project::FILE).is_file() {
                    walk(&p, root, depth + 1, out);
                }
            } else if p
                .extension()
                .is_some_and(|x| x == reyvec_app::for_editor::ext::SCENE)
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out);
    out.sort();
    out
}

/// Имена предметов уровня (верхний уровень и вложенные), раз в 3 с на файл.
fn level_points(ui: &Ui, path: &std::path::Path) -> Vec<String> {
    let id = Id::unique(("logic-level-points", path));
    let now = ui.input(|i| i.time);
    type Cached = (f64, Vec<String>);
    if let Some((at, list)) = ui.data(|d| d.get_temp::<Cached>(id))
        && now - at < 3.0
    {
        return list;
    }
    let list: Vec<String> = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| reyvec_scene::SceneFile::parse_in(&t, path.parent()).ok())
        .map(|f| {
            wires::all_nodes(&f)
                .into_iter()
                .map(|(_, n)| n.name.clone())
                .filter(|n| !n.is_empty())
                .collect()
        })
        .unwrap_or_default();
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (now, list.clone())));
    list
}

/// Карточки «Свойства» и «Метки» выбранного предмета.
pub(crate) fn logic_cards(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    file: &reyvec_scene::SceneFile,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let field = |field: &'static str, value: Option<String>, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: Change::Field { field, value },
        },
        commit,
    };
    let dialogs = dialogs(ui, file.dir.as_deref());
    let levels = levels(ui, file, node);
    pieces::pieces_cards(ui, path, node, editing, &dialogs, &levels, actions);
    wires::wires_card(ui, path, node, file, editing, actions);
    behaviours::behaviours_card(ui, path, node, file, editing, actions);
    let salt = Id::unique(("logic-props", path));
    card(ui, "Свойства", |ui| {
        // Новые свойства из этого кадра: одна правка на всё поле.
        let mut next: Option<(BTreeMap<String, Prop>, bool)> = None;
        let mut problem: Option<String> = ui.data(|d| d.get_temp(salt.with("problem")));
        if node.props.is_empty() {
            ui.label(
                RichText::new(
                    "Нет свойств. Встроенные (урон, горит…) исполняет движок, свои читают скрипты.",
                )
                .small()
                .color(MUTED),
            );
        }
        egui::Grid::new(salt.with("grid"))
            .num_columns(4)
            .spacing(vec2(6.0, 6.0))
            .show(ui, |ui| {
                for (name, value) in &node.props {
                    let row = salt.with(name);
                    let known = builtin(name);
                    // Имя: у встроенного — название, у своего — поле.
                    match known {
                        Some(b) => {
                            ui.label(RichText::new(b.title).color(TEXT))
                                .on_hover_text(format!("{} (в файле: {})", b.hint, b.name));
                        }
                        None => {
                            if let Some(new) =
                                commit_field(ui, row.with("name"), name, 96.0, editing)
                            {
                                match rename_problem(&node.props, name, &new) {
                                    Some(p) => problem = Some(p),
                                    None if new.trim() != name => {
                                        let mut p = node.props.clone();
                                        let v = p.remove(name).unwrap_or(Prop::Flag(false));
                                        p.insert(new.trim().to_string(), v);
                                        next = Some((p, true));
                                        problem = None;
                                    }
                                    None => {}
                                }
                            }
                        }
                    }
                    // Значение по виду.
                    let set = |v: Prop, commit: bool| {
                        let mut p = node.props.clone();
                        p.insert(name.clone(), v);
                        (p, commit)
                    };
                    match value {
                        Prop::Flag(b) => {
                            let mut on = *b;
                            if ui
                                .add_enabled(editing, egui::Checkbox::without_text(&mut on))
                                .changed()
                            {
                                next = Some(set(Prop::Flag(on), true));
                            }
                        }
                        Prop::Number(n) => {
                            let damage = name == "damage";
                            match num_field(
                                ui,
                                *n,
                                if damage { 0.1 } else { 0.01 },
                                None,
                                "",
                                editing,
                            ) {
                                Some(FieldEdit::Value(v, commit)) => {
                                    let v = if damage { v.clamp(0.0, 100.0) } else { v };
                                    next = Some(set(Prop::Number(v), commit));
                                }
                                Some(FieldEdit::End) => actions.push(Action::EndEdit),
                                None => {}
                            }
                        }
                        Prop::Text(t) if is_color(t) => {
                            let mut c = color_of(t);
                            let r = ui.add_enabled_ui(editing, |ui| {
                                egui::color_picker::color_edit_button_srgb(ui, &mut c)
                            });
                            if r.inner.changed() && c != color_of(t) {
                                let hex = format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
                                next = Some(set(Prop::Text(hex), true));
                            }
                        }
                        Prop::Text(t) => {
                            if let Some(new) = commit_field(ui, row.with("text"), t, 110.0, editing)
                            {
                                next = Some(set(Prop::Text(new), true));
                            }
                        }
                    }
                    // Вид (только у своих) и «×».
                    ui.horizontal(|ui| {
                        if known.is_none() {
                            let kind = PropKind::of(value);
                            ui.add_enabled_ui(editing, |ui| {
                                egui::ComboBox::from_id_salt(row.with("kind"))
                                    .selected_text(kind.title())
                                    .width(64.0)
                                    .show_ui(ui, |ui| {
                                        for k in PropKind::ALL {
                                            if ui.selectable_label(k == kind, k.title()).clicked()
                                                && k != kind
                                            {
                                                next = Some(set(k.convert(value), true));
                                            }
                                        }
                                    });
                            });
                        }
                        if ui
                            .add_enabled(editing, egui::Button::new("×").small())
                            .on_hover_text("Убрать свойство")
                            .clicked()
                        {
                            let mut p = node.props.clone();
                            p.remove(name);
                            next = Some((p, true));
                        }
                    });
                    ui.end_row();
                }
            });
        if let Some(p) = &problem {
            ui.label(RichText::new(p).small().color(BAD));
        }
        ui.add_enabled_ui(editing, |ui| {
            ui.menu_button("+ Свойство", |ui| {
                for b in BUILTINS.iter().filter(|b| !node.props.contains_key(b.name)) {
                    if ui.button(b.title).on_hover_text(b.hint).clicked() {
                        let mut p = node.props.clone();
                        p.insert(b.name.into(), b.new.clone());
                        next = Some((p, true));
                    }
                }
                ui.separator();
                if ui
                    .button("Своё свойство")
                    .on_hover_text("Его читает скрипт: me.props.имя")
                    .clicked()
                {
                    let mut p = node.props.clone();
                    p.insert(free_name(&node.props), Prop::Number(0.0));
                    next = Some((p, true));
                }
            });
        });
        if node.props.keys().any(|k| builtin(k).is_none()) {
            ui.label(
                RichText::new("Скрипт читает: me.props.имя, русское имя — me.props[\"имя\"]")
                    .small()
                    .color(MUTED),
            );
        }
        if !ui.ctx().will_discard() {
            ui.data_mut(|d| match &problem {
                Some(p) => {
                    d.insert_temp(salt.with("problem"), p.clone());
                }
                None => {
                    d.remove::<String>(salt.with("problem"));
                }
            });
            if let Some((p, commit)) = next {
                actions.push(field("props", props_text(&p), commit));
            }
        }
    });

    let salt = Id::unique(("logic-tags", path));
    card(ui, "Метки", |ui| {
        let mut next: Option<Vec<String>> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (i, t) in node.tags.iter().enumerate() {
                egui::Frame::NONE
                    .fill(RAISED)
                    .corner_radius(10)
                    .inner_margin(egui::Margin::symmetric(8, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
                            ui.label(RichText::new(t).color(TEXT));
                            let x = ui.add_enabled(
                                editing,
                                egui::Label::new(RichText::new("×").color(MUTED))
                                    .sense(egui::Sense::click()),
                            );
                            if x.on_hover_text("Убрать метку").clicked() {
                                let mut tags = node.tags.clone();
                                tags.remove(i);
                                next = Some(tags);
                            }
                        });
                    });
            }
        });
        let mut buf: String = ui.data(|d| d.get_temp(salt)).unwrap_or_default();
        let r = ui.add_enabled(
            editing,
            TextEdit::singleline(&mut buf)
                .id(salt.with("new"))
                .hint_text("новая метка, Enter")
                .margin(PAD_FIELD)
                .desired_width(f32::INFINITY),
        );
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let word = buf.trim().to_string();
        let dup = !word.is_empty() && node.tags.contains(&word);
        if dup {
            ui.label(
                RichText::new(format!("Метка «{word}» уже есть"))
                    .small()
                    .color(BAD),
            );
        }
        if enter && !word.is_empty() && !dup {
            let mut tags = node.tags.clone();
            tags.push(word);
            next = Some(tags);
            buf.clear();
        }
        ui.label(
            RichText::new("По меткам предмет узнают скрипты (me.tags) и провода (tag)")
                .small()
                .color(MUTED),
        );
        if !ui.ctx().will_discard() {
            ui.data_mut(|d| d.insert_temp(salt, buf));
            if let Some(tags) = next {
                actions.push(field("tags", tags_text(&tags), true));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_name_piece_and_wires() {
        let file = reyvec_scene::SceneFile::parse(
            r#"(format: "reyvec-scene", version: 1, nodes: [
                (name: "стена", shapes: []),
                (name: "плита", shapes: [], button: (size: (0.24, 0.04)), wires: [(on: Pressed, to: "дверь", do: Open)]),
                (name: "дверь", shapes: [], door: (by: (0.0, 0.62), time: 0.5)),
                (name: "ящик", shapes: [], children: [(name: "створка", shapes: [], door: (by: (0.0, 0.62), time: 0.5))]),
            ])"#,
        )
        .unwrap();
        let b: Vec<_> = file.nodes.iter().map(badge).collect();
        assert_eq!(b[0], None);
        assert_eq!(b[1].as_deref(), Some("кнопка · 1 →"));
        assert_eq!(b[2].as_deref(), Some("дверь"));
        assert_eq!(b[3], None);
        assert!(!has_logic(&file.nodes[0]));
        assert!(has_logic(&file.nodes[3]), "логика внутри");
    }
    use reyvec_scene::SceneFile;

    fn scene_with(props: &str) -> String {
        format!("(format: \"reyvec-scene\", version: 1, nodes: [(name: \"ящик\", {props})])")
    }

    #[test]
    fn props_and_tags_round_trip_through_scene_file() {
        let mut p = BTreeMap::new();
        p.insert("damage".to_string(), Prop::Number(5.0));
        p.insert("размах".to_string(), Prop::Number(2.5));
        p.insert("burns".to_string(), Prop::Flag(true));
        p.insert("цвет".to_string(), Prop::Text("#ff8800".into()));
        p.insert("кличка".to_string(), Prop::Text("Мурка \"кот\"".into()));
        let tags = vec!["дверь".to_string(), "железо".to_string()];
        let text = scene_with(&format!(
            "props: {}, tags: {}",
            props_text(&p).unwrap(),
            tags_text(&tags).unwrap()
        ));
        let file = SceneFile::parse(&text).expect("файл читается");
        assert_eq!(file.nodes[0].props, p);
        assert_eq!(file.nodes[0].tags, tags);
        assert_eq!(props_text(&BTreeMap::new()), None);
        assert_eq!(tags_text(&[]), None);
    }

    #[test]
    fn kinds_convert_and_names_checked() {
        assert_eq!(PropKind::of(&Prop::Text("#00ff00".into())), PropKind::Color);
        assert_eq!(PropKind::of(&Prop::Text("#00ff0".into())), PropKind::Text);
        assert_eq!(
            PropKind::Number.convert(&Prop::Text("2.5".into())),
            Prop::Number(2.5)
        );
        assert_eq!(PropKind::Flag.convert(&Prop::Number(3.0)), Prop::Flag(true));
        assert_eq!(
            PropKind::Color.convert(&Prop::Number(3.0)),
            Prop::Text("#ffffff".into())
        );
        let mut p = BTreeMap::new();
        assert_eq!(free_name(&p), "svoystvo");
        p.insert("svoystvo".into(), Prop::Flag(true));
        assert_eq!(free_name(&p), "svoystvo2");
        assert!(rename_problem(&p, "svoystvo", "svoystvo").is_none());
        assert!(rename_problem(&p, "x", "svoystvo").is_some());
        assert!(rename_problem(&p, "svoystvo", "damage").is_some());
        assert!(rename_problem(&p, "svoystvo", "  ").is_some());
    }
}
