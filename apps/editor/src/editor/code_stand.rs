//! Стенд поведения (ЛК.8): скрипт работает сам по себе, без запуска уровня. Кнопки
//! «прошло время», «герой коснулся», «сигнал» зовут его, как движок, а справа видно, что
//! стало в `me` и о чём скрипт попросил движок («показать «шипы ловушки»»).
//! Предметы, о которых скрипт спрашивает `scene.*`, — с уровня, где поведение стоит.

use std::collections::HashMap;
use std::path::Path;

use egui::{RichText, Ui};
use reyvec_script::{
    Actor, ActorIn, ActorOut, HeroIn, PropValue, SceneCommand, ScriptEvent, Scripts, ViewItem,
};

use super::theme::*;

/// Шаг логики, как у движка.
const DT: f64 = 1.0 / 60.0;
/// Строк в записи стенда.
const KEEP: usize = 200;

pub(crate) struct Stand {
    scripts: Scripts,
    actor: Option<Actor>,
    /// Время стенда, секунды.
    pub(crate) time: f64,
    /// Герой рядом: касается предмета.
    near: bool,
    out: ActorOut,
    /// Что случилось: время и строка, свежие внизу.
    pub(crate) log: Vec<(f64, String)>,
    /// Имена предметов по номеру (для строк «показать «…»»).
    names: HashMap<u64, String>,
    /// Откуда предметы: уровень, где стоит поведение.
    pub(crate) level: Option<String>,
    signal: String,
}

/// Предметы сцены для `scene.*`: имя, метки, есть ли дверь.
pub(crate) fn items_of(scene: &Path) -> Vec<ViewItem> {
    let Ok(text) = std::fs::read_to_string(scene) else {
        return Vec::new();
    };
    let Ok(file) = reyvec_scene::SceneFile::parse_in(&text, scene.parent()) else {
        return Vec::new();
    };
    fn walk(nodes: &[reyvec_scene::NodeDesc], out: &mut Vec<ViewItem>) {
        for n in nodes {
            if !n.name.is_empty() {
                out.push(ViewItem {
                    id: out.len() as u64 + 2,
                    name: n.name.clone(),
                    tags: n.tags.clone(),
                    at: [n.at.0, n.at.1],
                    door: n.door.is_some(),
                    scripted: n.has_script(),
                    ..Default::default()
                });
            }
            walk(&n.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&file.nodes, &mut out);
    out
}

fn value(v: &PropValue) -> String {
    match v {
        PropValue::Flag(b) => if *b { "да" } else { "нет" }.to_owned(),
        PropValue::Number(n) => {
            let s = format!("{n:.3}");
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        }
        PropValue::Text(t) => format!("«{t}»"),
    }
}

impl Stand {
    /// Стенд для скрипта `path`; `holder` — имя предмета и предметы его уровня, если
    /// поведение где-то стоит.
    pub(crate) fn new(path: &Path, holder: Option<(String, String, Vec<ViewItem>)>) -> Self {
        let mut scripts = Scripts::new();
        let id = scripts.load(path);
        let actor = scripts.actor(id);
        let (level, me_name, items) = match holder {
            Some((level, name, items)) => (Some(level), name, items),
            None => (None, "стенд".to_owned(), Vec::new()),
        };
        let mut names: HashMap<u64, String> =
            items.iter().map(|i| (i.id, i.name.clone())).collect();
        names.insert(1, me_name.clone());
        if let Ok(mut v) = scripts.view().lock() {
            v.set_items(items);
            // Отклики и файлы звука — как у движка (`scene.sound`, `scene.burst`).
            v.cues = reyvec_scene::Cue::NAMES.iter().map(|(n, _)| *n).collect();
            v.sound_files = reyvec_app::for_editor::SOUND_EXTENSIONS;
        }
        if let Some(a) = &actor {
            scripts.set_actor_name(a, &me_name, 1);
        }
        let mut s = Self {
            scripts,
            actor,
            time: 0.0,
            near: false,
            out: ActorOut::default(),
            log: Vec::new(),
            names,
            level,
            signal: "Pressed".to_owned(),
        };
        if s.actor.is_none() {
            s.say("скрипт не загрузился");
        }
        // Первый шаг без времени: движок кладёт в `me` своё (место, `alive`…) до любого
        // события, иначе `me.x` в обработчике пустое.
        s.wait(0.0);
        s.time = 0.0;
        s
    }

    fn say(&mut self, text: impl Into<String>) {
        self.log.push((self.time, text.into()));
        if self.log.len() > KEEP {
            let extra = self.log.len() - KEEP;
            self.log.drain(..extra);
        }
    }

    fn name(&self, id: u64) -> String {
        self.names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("№{id}"))
    }

    fn hero(&self) -> HeroIn {
        HeroIn {
            x: if self.near { 0.0 } else { 3.0 },
            ..Default::default()
        }
    }

    /// Команды скрипта движку — строками.
    fn take_commands(&mut self) {
        let list = match self.scripts.view().lock() {
            Ok(mut v) => v.take_commands(),
            Err(_) => return,
        };
        for c in list {
            let line = match c {
                SceneCommand::Show { id, shown } => {
                    let verb = if shown {
                        "показать"
                    } else {
                        "спрятать"
                    };
                    format!("{verb} «{}»", self.name(id))
                }
                SceneCommand::Door { id, open } => {
                    let verb = match open {
                        Some(true) => "открыть",
                        Some(false) => "закрыть",
                        None => "переключить",
                    };
                    format!("дверь «{}»: {verb}", self.name(id))
                }
                SceneCommand::Set { id, key, value: v } => format!(
                    "«{}».{key} = {}",
                    self.name(id),
                    v.as_ref().map_or("ничего".to_owned(), value)
                ),
                SceneCommand::Signal { id, name, .. } => {
                    format!("сигнал «{name}» → «{}»", self.name(id))
                }
                SceneCommand::Push { id, vel } => {
                    format!(
                        "толкнуть «{}» ({:.1}, {:.1})",
                        self.name(id),
                        vel[0],
                        vel[1]
                    )
                }
                SceneCommand::Cue {
                    cue, sound, burst, ..
                } => match (sound, burst) {
                    (true, true) => format!("звук и частицы «{cue}»"),
                    (true, false) => format!("звук «{cue}»"),
                    _ => format!("частицы «{cue}»"),
                },
                SceneCommand::Travel { level, point } => {
                    format!("перейти на «{level}» {point}")
                }
                SceneCommand::Shake { power, time } => format!("тряска {power} на {time} с"),
                other => format!("{other:?}"),
            };
            self.say(format!("→ {line}"));
        }
    }

    fn check_error(&mut self) {
        let err = self
            .actor
            .as_ref()
            .and_then(|a| self.scripts.error_of(a))
            .map(str::to_owned);
        if let Some(e) = err
            && self
                .log
                .last()
                .is_none_or(|(_, l)| *l != format!("ошибка: {e}"))
        {
            self.say(format!("ошибка: {e}"));
        }
    }

    /// Прошло `seconds` времени: `update` каждый шаг, проснулись подождавшие.
    pub(crate) fn wait(&mut self, seconds: f64) {
        let Some(actor) = self.actor.take() else {
            return;
        };
        // Без времени — один шаг на месте (первый шаг стенда).
        let (steps, dt) = match (seconds / DT).round() as usize {
            0 => (1, 0.0),
            n => (n, DT),
        };
        for _ in 0..steps {
            self.time += dt;
            let input = ActorIn {
                time: self.time,
                touching: self.near,
                alive: true,
                hp: 1,
                ..Default::default()
            };
            let out = self.scripts.run(&actor, &input, &self.hero(), dt);
            if out.hidden != self.out.hidden {
                self.say(if out.hidden {
                    "спрятался"
                } else {
                    "показался"
                });
            }
            if out.collected && !self.out.collected {
                self.say("подобран");
            }
            if out.jump && !self.out.jump {
                self.say("прыжок");
            }
            self.out = out;
            self.take_commands();
        }
        self.actor = Some(actor);
        self.check_error();
    }

    /// Событие, как от движка: коснулся, вошёл, вышел, сигнал.
    pub(crate) fn event(&mut self, event: ScriptEvent) {
        let Some(actor) = self.actor.take() else {
            return;
        };
        match &event {
            ScriptEvent::Touch => {
                self.near = true;
                self.say("герой коснулся");
            }
            ScriptEvent::Enter => {
                self.near = true;
                self.say("герой вошёл в зону");
            }
            ScriptEvent::Leave => {
                self.near = false;
                self.say("герой вышел из зоны");
            }
            ScriptEvent::Signal { name, .. } => self.say(format!("сигнал «{name}»")),
        }
        let hero = self.hero();
        self.scripts.event(&actor, &event, &hero, self.time);
        self.actor = Some(actor);
        self.take_commands();
        self.check_error();
    }

    /// Поля `me` скрипта сейчас.
    pub(crate) fn me(&self) -> Vec<(String, String)> {
        self.actor
            .as_ref()
            .map(|a| {
                self.scripts
                    .state(a)
                    .into_iter()
                    .map(|(k, v)| (k, value(&v)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Ответ — `true`: «Заново» (собрать стенд с начала).
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> bool {
        let mut again = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{:.2} с", self.time))
                    .monospace()
                    .color(TEXT),
            );
            for (text, s) in [("+ шаг", DT), ("+ 0.5 с", 0.5), ("+ 1 с", 1.0)] {
                if ui
                    .button(text)
                    .on_hover_text("Прошло время: update каждый шаг")
                    .clicked()
                {
                    self.wait(s);
                }
            }
            ui.separator();
            if ui.button("Герой коснулся").clicked() {
                self.event(ScriptEvent::Touch);
            }
            if ui.button("Вошёл").clicked() {
                self.event(ScriptEvent::Enter);
            }
            if ui.button("Вышел").clicked() {
                self.event(ScriptEvent::Leave);
            }
            ui.separator();
            ui.add(crate::editor::widgets::line(&mut self.signal).desired_width(90.0));
            if ui.button("Сигнал").clicked() {
                let name = self.signal.trim().to_owned();
                self.event(ScriptEvent::Signal {
                    name,
                    from: "стенд".to_owned(),
                });
            }
            ui.separator();
            if ui
                .button("Заново")
                .on_hover_text("Начать с начала с текущим текстом файла")
                .clicked()
            {
                again = true;
            }
        });
        let level = match &self.level {
            Some(l) => format!("Предметы для scene.* — с уровня {l}"),
            None => "Поведение ни на одном уровне: scene.* не найдёт предметов".to_owned(),
        };
        ui.label(RichText::new(level).small().color(MUTED));
        ui.add_space(GAP_S);
        ui.columns(2, |cols| {
            cols[0].label(RichText::new("Что было").color(TEXT).strong());
            egui::ScrollArea::vertical()
                .id_salt("stand-log")
                .stick_to_bottom(true)
                .auto_shrink(false)
                .show(&mut cols[0], |ui| {
                    if self.log.is_empty() {
                        ui.label(
                            RichText::new("Нажмите кнопку сверху — сюда пойдёт, что сделал скрипт")
                                .small()
                                .color(MUTED),
                        );
                    }
                    for (t, line) in &self.log {
                        let color = if line.starts_with("ошибка") {
                            BAD
                        } else if line.starts_with('→') {
                            SELECT
                        } else {
                            TEXT_DIM
                        };
                        ui.label(RichText::new(format!("{t:>6.2}  {line}")).color(color));
                    }
                });
            cols[1].label(RichText::new("me сейчас").color(TEXT).strong());
            egui::ScrollArea::vertical()
                .id_salt("stand-me")
                .auto_shrink(false)
                .show(&mut cols[1], |ui| {
                    let me = self.me();
                    if me.is_empty() {
                        ui.label(RichText::new("своих полей пока нет").small().color(MUTED));
                    }
                    for (k, v) in me {
                        ui.label(
                            RichText::new(format!("me.{k} = {v}"))
                                .monospace()
                                .color(ACCENT),
                        );
                    }
                });
        });
        again
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// Ловушка на стенде: коснулся — через «Задержку» шипы показались, через «Держать»
    /// спрятались; me.busy видно.
    #[test]
    fn trap_runs_on_the_stand() {
        let scene = root().join("scenes/logic-room.rscene");
        let items = items_of(&scene);
        assert!(items.iter().any(|i| i.name == "шипы ловушки"), "{items:?}");
        let mut s = Stand::new(
            &root().join("scenes/scripts/trap.luau"),
            Some(("logic-room".into(), "ловушка".into(), items)),
        );
        s.event(ScriptEvent::Touch);
        assert!(
            s.me().iter().any(|(k, v)| k == "busy" && v == "да"),
            "{:?}",
            s.me()
        );
        s.wait(1.0);
        let lines: Vec<&str> = s.log.iter().map(|(_, l)| l.as_str()).collect();
        assert!(lines.contains(&"→ показать «шипы ловушки»"), "{lines:?}");
        s.wait(1.5);
        let lines: Vec<&str> = s.log.iter().map(|(_, l)| l.as_str()).collect();
        assert!(lines.contains(&"→ спрятать «шипы ловушки»"), "{lines:?}");
        assert!(s.me().iter().any(|(k, v)| k == "busy" && v == "нет"));
        assert!(!lines.iter().any(|l| l.starts_with("ошибка")), "{lines:?}");
    }

    #[test]
    fn unknown_thing_is_an_error_line() {
        let dir = std::env::temp_dir().join(format!("reyvec-stand-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s.luau");
        std::fs::write(&f, "function update(me, hero, dt)\nend\nfunction on_touch(me, hero)\n  scene.show(\"нет такого\")\nend\n")
            .unwrap();
        let mut s = Stand::new(&f, None);
        s.event(ScriptEvent::Touch);
        assert!(
            s.log
                .iter()
                .any(|(_, l)| l.starts_with("ошибка") && l.contains("нет такого")),
            "{:?}",
            s.log
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
