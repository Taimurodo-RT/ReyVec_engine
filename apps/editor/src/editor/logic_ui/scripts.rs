//! Скрипты рядом со сценой (Л.5): карточка «Скрипт» у предмета, список скриптов проекта
//! слева и образцы новых скриптов.
//!
//! Скрипт предмета — путь к `.luau` от папки сцены (поле `script`, только у предметов
//! верхнего уровня). Список — все `.luau` в папке сцены и её подпапках. «Открыть» и
//! щелчок в списке открывают скрипт во вкладке «Текст скрипта» внизу «Логики».

use std::path::{Path, PathBuf};

use egui::{Id, RichText, Ui};
use reyvec_scene::{NodeDesc, SceneFile};

use super::super::doc::{Change, Edit};
use super::super::ron_edit::string;
use super::super::theme::*;
use super::super::ui::{Action, card};

/// Образец нового скрипта: название, подсказка, текст.
pub(crate) struct Template {
    pub(crate) title: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) text: &'static str,
}

pub(crate) const TEMPLATES: [Template; 3] = [
    Template {
        title: "Каждый кадр",
        hint: "update(me, hero, dt): предмет двигается или меняется сам",
        text: "-- Каждый кадр движок зовёт update.\n\
               -- me: x, y, time, hidden, props, tags; hero: x, y.\n\
               \n\
               function update(me, hero, dt)\n\
               \x20   -- Пример: покачиваться на месте.\n\
               \x20   me.home = me.home or me.y\n\
               \x20   me.y = me.home + 0.02 * math.sin(me.time * 3)\n\
               end\n",
    },
    Template {
        title: "Герой коснулся",
        hint: "on_touch(me, hero): нужна зона касания у предмета",
        text: "-- Герой коснулся предмета (нужна «Зона касания» в «Мире»).\n\
               \n\
               function update(me, hero, dt)\n\
               end\n\
               \n\
               function on_touch(me, hero)\n\
               \x20   if me.busy then\n\
               \x20       return\n\
               \x20   end\n\
               \x20   me.busy = true\n\
               \x20   scene.sound(\"metal\", me.x, me.y, 0.8)\n\
               \x20   wait(1.0)\n\
               \x20   me.busy = false\n\
               end\n",
    },
    Template {
        title: "Сигнал от провода",
        hint: "on_signal(me, name, from): провод с действием «сигнал скрипту»",
        text: "-- Провод с действием «сигнал скрипту» или scene.signal другого скрипта.\n\
               \n\
               function update(me, hero, dt)\n\
               end\n\
               \n\
               function on_signal(me, name, from)\n\
               \x20   me.hidden = not me.hidden\n\
               end\n",
    },
];

/// Папка, куда кладутся новые скрипты (от папки сцены).
const NEW_DIR: &str = "scripts";

/// Скрипты `.luau` в папке сцены и подпапках (до 3 уровней), пути от неё через `/`.
pub(crate) fn find_scripts(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<String>) {
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        for e in list.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 3 {
                    walk(root, &p, depth + 1, out);
                }
            } else if p.extension().is_some_and(|x| x == "luau")
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out);
    out.sort();
    out
}

/// Скрипты папки сцены, перечитываются раз в 2 с.
pub(crate) fn scripts(ui: &Ui, dir: Option<&Path>) -> Vec<String> {
    let id = Id::unique("logic-scripts");
    let now = ui.input(|i| i.time);
    let key = dir.map(Path::to_path_buf);
    type Cached = (Option<PathBuf>, f64, Vec<String>);
    if let Some((k, at, list)) = ui.data(|d| d.get_temp::<Cached>(id))
        && k == key
        && now - at < 2.0
    {
        return list;
    }
    let list = dir.map(find_scripts).unwrap_or_default();
    ui.data_mut(|d| d.insert_temp::<Cached>(id, (key, now, list.clone())));
    list
}

/// Забыть список: новый скрипт виден сразу.
fn forget(ui: &Ui) {
    ui.data_mut(|d| {
        d.remove_temp::<(Option<PathBuf>, f64, Vec<String>)>(Id::unique("logic-scripts"))
    });
}

/// Свободное имя нового скрипта по имени предмета: `scripts/<имя>.luau`, `<имя>2`…
pub(crate) fn new_script_name(dir: &Path, node: &str) -> String {
    // Имя файла латиницей: так его без сюрпризов понимают git, архивы и любые системы.
    let mut base = String::new();
    for c in node.to_lowercase().chars() {
        match latin(c) {
            Some(l) => base.push_str(l),
            None if c.is_ascii_alphanumeric() => base.push(c),
            None if !base.ends_with('-') => base.push('-'),
            None => {}
        }
    }
    let base = base.trim_matches('-').to_owned();
    let base = if base.is_empty() {
        "skript".to_owned()
    } else {
        base
    };
    (1..)
        .map(|i| match i {
            1 => format!("{NEW_DIR}/{base}.luau"),
            i => format!("{NEW_DIR}/{base}{i}.luau"),
        })
        .find(|rel| !dir.join(rel).exists())
        .unwrap_or_default()
}

/// Русская буква латиницей (как в `kuznec.luau`).
fn latin(c: char) -> Option<&'static str> {
    const ABC: [(char, &str); 33] = [
        ('а', "a"),
        ('б', "b"),
        ('в', "v"),
        ('г', "g"),
        ('д', "d"),
        ('е', "e"),
        ('ё', "e"),
        ('ж', "zh"),
        ('з', "z"),
        ('и', "i"),
        ('й', "y"),
        ('к', "k"),
        ('л', "l"),
        ('м', "m"),
        ('н', "n"),
        ('о', "o"),
        ('п', "p"),
        ('р', "r"),
        ('с', "s"),
        ('т', "t"),
        ('у', "u"),
        ('ф', "f"),
        ('х', "h"),
        ('ц', "c"),
        ('ч', "ch"),
        ('ш', "sh"),
        ('щ', "sch"),
        ('ъ', ""),
        ('ы', "y"),
        ('ь', ""),
        ('э', "e"),
        ('ю', "yu"),
        ('я', "ya"),
    ];
    ABC.iter().find(|(r, _)| *r == c).map(|(_, l)| *l)
}

/// Создать скрипт `rel` (от `dir`) из образца. Существующий файл не трогается.
pub(crate) fn create_script(dir: &Path, rel: &str, t: &Template) -> Result<PathBuf, String> {
    let path = dir.join(rel);
    if path.exists() {
        return Err(format!("{rel} уже есть"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("папка для {rel}: {e}"))?;
    }
    crate::editor::disk::write(&path, t.text).map_err(|e| format!("{rel} не записан: {e}"))?;
    Ok(path)
}

/// Карточка «Скрипт» выбранного предмета.
pub(crate) fn script_card(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    file: &SceneFile,
    editing: bool,
    actions: &mut Vec<Action>,
) {
    let Some(dir) = file.dir.as_deref() else {
        return;
    };
    // Старая запись `script` правится как была; новая — список `behaviours` из одного
    // поведения (ЛА.2). Несколько поведений или параметры здесь не правятся: их
    // карточка — следующий шаг.
    let old_style = node.script.is_some();
    let set = |value: Option<String>| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: if old_style {
                Change::Field {
                    field: "script",
                    value,
                }
            } else {
                Change::Field {
                    field: "behaviours",
                    value: value.map(|v| format!("[(file: {v})]")),
                }
            },
        },
        commit: true,
    };
    card(ui, "Скрипт", |ui| {
        if path.len() != 1 {
            ui.label(
                RichText::new("Скрипт бывает только у предмета верхнего уровня.")
                    .small()
                    .color(MUTED),
            );
            return;
        }
        let list = scripts(ui, Some(dir));
        let current = node.first_script();
        let many =
            node.behaviours.len() > 1 || node.behaviours.iter().any(|b| !b.params.is_empty());
        let editing = editing && !many;
        if many {
            let files: Vec<&str> = node.behaviours.iter().map(|b| b.file.as_str()).collect();
            ui.label(
                RichText::new(format!(
                    "Поведения: {}. Их и параметры правьте пока в файле сцены.",
                    files.join(", ")
                ))
                .small()
                .color(MUTED),
            );
        }
        ui.horizontal(|ui| {
            let mut pick = current.map(str::to_owned);
            ui.add_enabled_ui(editing, |ui| {
                egui::ComboBox::from_id_salt(("logic-script", path))
                    .selected_text(current.unwrap_or("нет"))
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut pick, None, "нет");
                        for s in &list {
                            ui.selectable_value(&mut pick, Some(s.clone()), s.as_str());
                        }
                    });
            });
            if pick.as_deref() != current && !ui.ctx().will_discard() {
                actions.push(set(pick.as_deref().map(string)));
            }
            if let Some(s) = current
                && ui
                    .button("Открыть")
                    .on_hover_text("Текст скрипта внизу, во вкладке «Текст скрипта»")
                    .clicked()
            {
                actions.push(Action::OpenScript(dir.join(s)));
            }
        });
        if let Some(s) = current
            && !dir.join(s).is_file()
        {
            ui.label(
                RichText::new(format!("Файла {s} нет рядом со сценой"))
                    .small()
                    .color(BAD),
            );
        }
        if current.is_none() {
            ui.label(
                RichText::new(
                    "Скрипт решает, что делает предмет: двигается, отвечает на касание и провода.",
                )
                .small()
                .color(MUTED),
            );
        }
        ui.add_enabled_ui(editing, |ui| {
            ui.menu_button(
                RichText::new("+ Новый скрипт").color(ACCENT),
                |ui| {
                    ui.set_min_width(240.0);
                    let rel = new_script_name(dir, &node.name);
                    ui.label(RichText::new(format!("Файл: {rel}")).small().color(MUTED));
                    for t in &TEMPLATES {
                        if ui.button(t.title).on_hover_text(t.hint).clicked() {
                            if !ui.ctx().will_discard() {
                                match create_script(dir, &rel, t) {
                                    Ok(p) => {
                                        forget(ui);
                                        actions.push(set(Some(string(&rel))));
                                        actions.push(Action::OpenScript(p));
                                    }
                                    Err(e) => actions.push(Action::Log(e)),
                                }
                            }
                            ui.close();
                        }
                    }
                },
            );
        });
    });
}

/// Вкладка «Скрипты» слева: скрипты папки сцены и предметы, у которых они стоят.
/// Щелчок по скрипту открывает его, по предмету — выбирает предмет.
pub(crate) fn scripts_list(
    ui: &mut Ui,
    file: Option<&SceneFile>,
    open: Option<&Path>,
    actions: &mut Vec<Action>,
    select: &mut Option<Vec<usize>>,
) {
    let Some(file) = file else {
        ui.label(RichText::new("Откройте уровень.").color(MUTED));
        return;
    };
    let Some(dir) = file.dir.as_deref() else {
        ui.label(RichText::new("Сцена ещё не сохранена в файл.").color(MUTED));
        return;
    };
    let list = scripts(ui, Some(dir));
    if list.is_empty() {
        ui.label(
            RichText::new(
                "Рядом со сценой нет скриптов .luau. Новый — в карточке «Скрипт» у предмета.",
            )
            .color(MUTED),
        );
        return;
    }
    for s in &list {
        let path = dir.join(s);
        let users: Vec<(usize, &str)> = file
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                n.behaviour_list()
                    .unwrap_or_default()
                    .iter()
                    .any(|b| b.file == *s)
            })
            .map(|(i, n)| (i, n.name.as_str()))
            .collect();
        let is_open = open == Some(path.as_path());
        let text = RichText::new(s).color(if is_open { ACCENT } else { TEXT });
        if ui
            .selectable_label(is_open, text)
            .on_hover_text("Открыть в «Тексте скрипта»")
            .clicked()
        {
            actions.push(Action::OpenScript(path));
        }
        ui.indent(("script-users", s), |ui| {
            if users.is_empty() {
                ui.label(
                    RichText::new("не стоит ни у кого в этой сцене")
                        .small()
                        .color(MUTED),
                );
            }
            for (i, name) in users {
                if ui
                    .small_button(RichText::new(name).color(TEXT_DIM))
                    .on_hover_text("Выбрать предмет")
                    .clicked()
                {
                    *select = Some(vec![i]);
                }
            }
        });
        ui.add_space(GAP_S);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_scripts_get_free_names_and_template_text() {
        let dir = std::env::temp_dir().join(format!("reyvec-l5-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rel = new_script_name(&dir, "Ящик у плиты");
        assert_eq!(rel, "scripts/yaschik-u-plity.luau");
        let p = create_script(&dir, &rel, &TEMPLATES[1]).unwrap();
        assert!(std::fs::read_to_string(&p).unwrap().contains("on_touch"));
        assert_eq!(
            new_script_name(&dir, "Ящик у плиты"),
            "scripts/yaschik-u-plity2.luau"
        );
        assert!(
            create_script(&dir, &rel, &TEMPLATES[0]).is_err(),
            "чужой файл цел"
        );
        assert_eq!(find_scripts(&dir), vec![rel]);
        assert_eq!(new_script_name(&dir, "!!"), "scripts/skript.luau");
        assert_eq!(new_script_name(&dir, "Шар 2"), "scripts/shar-2.luau");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn templates_compile() {
        for t in &TEMPLATES {
            let lua = mlua::Lua::new();
            let problem = super::super::super::luau_text::check(&lua, t.title, t.text);
            assert!(
                problem.is_none(),
                "{}: {:?}",
                t.title,
                problem.map(|p| p.text)
            );
        }
    }
}
