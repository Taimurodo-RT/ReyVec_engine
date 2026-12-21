//! Хозяин экрана (ЛЭ.2, план «Логика экранов»): экран `.rui` вместе с его скриптом
//! логики из `script("…")` в `head`. Один и тот же для игры и для «Симуляции» редактора.
//!
//! Экран только рисует данные и сообщает события (`UiScreen::take_events`); скрипт
//! отвечает обработчиками `ui.on_*` и пишет `screen.*`. Хозяин каждый кадр ([`ScreenHost::step`]):
//!
//! 1. отдаёт скрипту данные игры для `ui.get` (только чтение);
//! 2. зовёт обработчики событий по порядку; `ui.open`/`ui.back` из скрипта листает сам
//!    (их `Closed`/`Opened` идут в тот же кадр);
//! 3. при `Opened` сначала стирает `screen.*` экрана и скрипта, потом зовёт `on_open`
//!    (`on_close` прежнего экрана ещё видит его данные);
//! 4. будит уснувшие в `wait()` обработчики по своим часам (время кадра);
//! 5. пишет записи `screen.*` в экран и отдаёт игре остальные команды (`ui.close`,
//!    `game.*`) в том порядке, в каком скрипт их позвал.
//!
//! С миром игры хозяин не связан: игра кладёт `game.*` в экран, как раньше, и выполняет
//! команды у себя (у мира — через его очередь команд). Машина Luau заводится, только если
//! у экрана есть `script(…)`.

use std::path::{Path, PathBuf};

use reyvec_script::{
    Actor, CommandSink, ScreenCall, ScreenWrite, ScriptId, Scripts, Value, catalog, lock_screen,
};
use reyvec_ui::{ScreenEvent, UiScreen, syntax};

/// Сколько раз за кадр скрипт может сменить экран (`ui.open` из `on_open` другого…):
/// дальше события ждут следующего кадра, а не крутятся по кругу.
pub const MAX_ROUNDS: usize = 16;

/// Команда скрипта игре: полное имя (`game.spend`) и значения.
pub type Command = (String, Vec<Value>);

/// Экран и его скрипт.
pub struct ScreenHost {
    ui: UiScreen,
    logic: Option<ScreenLogic>,
    /// Папка проекта: от неё путь `script(…)`.
    root: PathBuf,
}

/// Скрипт экрана без самого экрана: для того, кто держит `UiScreen` у себя («Симуляция»
/// редактора). [`ScreenHost`] — экран и эта логика вместе.
pub struct ScreenLogic {
    logic: Logic,
    /// Часы, секунды: по ним просыпаются `wait()`.
    clock: f64,
}

struct Logic {
    scripts: Scripts,
    /// `None` — актёра не завести (память Luau): ошибки файла всё равно видны.
    actor: Option<Actor>,
    sink: CommandSink,
    /// Путь из `script(…)`, как написан в файле.
    path: String,
    id: ScriptId,
}

impl Logic {
    fn new(root: &Path, path: &str) -> Self {
        let mut scripts = Scripts::new();
        let sink = CommandSink::default();
        scripts.add_commands("ui", &catalog::names(catalog::UI), &sink);
        scripts.add_commands("game", &catalog::names(catalog::GAME), &sink);
        let id: ScriptId = scripts.load_screen(&root.join(path));
        let actor = scripts.actor(id);
        Self {
            scripts,
            actor,
            sink,
            path: path.to_owned(),
            id,
        }
    }
}

impl ScreenLogic {
    /// Скрипт из `script(…)` экрана `ui`, путь от папки проекта `root`. Нет строки
    /// `script(…)` — `None`.
    pub fn new(ui: &UiScreen, root: &Path) -> Option<Self> {
        ui.script().map(|p| Self {
            logic: Logic::new(root, p),
            clock: 0.0,
        })
    }

    /// Путь из `script(…)`, как написан в файле.
    pub fn path(&self) -> &str {
        &self.logic.path
    }

    /// Со следом узлов (Ил.3): скрипт из узлов `.rlogic` сообщает, какие узлы сработали
    /// ([`Self::take_node_hits`]). Для «Симуляции» редактора: в игре следа нет.
    pub fn with_node_trace(mut self) -> Self {
        self.logic.scripts.set_node_trace(true);
        // Файл пересобран: актёр — заново, на новой сборке.
        self.logic.actor = self.logic.scripts.actor(self.logic.id);
        self
    }

    /// Узлы, сработавшие с прошлого раза (при включённом следе), от старых к новым.
    pub fn take_node_hits(&self) -> Vec<reyvec_script::NodeHit> {
        self.logic.scripts.take_node_hits()
    }

    /// Ошибки скрипта (по одной на файл): файл, экран или блок, текст.
    pub fn errors(&self) -> Vec<String> {
        self.logic.scripts.errors()
    }

    /// Проверка имён (ЛЭ.7): обработчики `ui.on_*` против экранов и блоков `.id(…)` `ui`.
    pub fn name_problems(&self, ui: &UiScreen) -> Vec<String> {
        let handlers = self.logic.scripts.screen_handlers(self.logic.id);
        ui.facts()
            .check_handlers(&handlers)
            .into_iter()
            .map(|m| format!("{}: {m}", self.logic.path))
            .collect()
    }

    /// Скрипт для проверок и подсказок (обработчики, функции).
    pub fn scripts(&self) -> &Scripts {
        &self.logic.scripts
    }

    /// Перечитывает файл скрипта, если он изменился. Возвращает, сколько перечитано.
    pub fn reload_changed(&mut self) -> usize {
        self.logic.scripts.reload_changed()
    }

    /// Шаг кадра для экрана `ui`: события экрана → обработчики, `wait()`, записи
    /// `screen.*`. Возвращает команды игре по порядку вызова (кроме `ui.open` и
    /// `ui.back`, их сделал экран).
    pub fn step(&mut self, ui: &mut UiScreen, dt: f64) -> Vec<Command> {
        self.clock += dt.max(0.0);
        let logic = &mut self.logic;
        let Some(actor) = logic.actor.take() else {
            ui.take_events();
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut shared = logic.scripts.screen_due(&actor, self.clock);
        if shared {
            share_game_data(ui, &logic.scripts);
        }
        // Смена экрана из обработчика даёт новые события: их — следующим кругом. Что не
        // успели за круги, остаётся в очереди экрана до следующего кадра.
        for _ in 0..MAX_ROUNDS {
            let events = ui.take_events();
            if events.is_empty() {
                break;
            }
            if !shared {
                share_game_data(ui, &logic.scripts);
                shared = true;
            }
            for ev in events {
                if let ScreenEvent::Opened { .. } = ev {
                    ui.clear_data("screen");
                    logic.scripts.screen_reset(&actor);
                }
                logic.scripts.screen_event(&actor, &call_of(ev), self.clock);
                apply(ui, logic, &mut out);
            }
        }
        logic.scripts.screen_wake(&actor, self.clock);
        apply(ui, logic, &mut out);
        logic.actor = Some(actor);
        // Свои `ui.on_key` забирают клавишу у навигации экрана (Вт.1).
        let keys: Vec<String> = logic
            .scripts
            .screen_handlers(logic.id)
            .into_iter()
            .filter(|(kind, key)| *kind == "key" && key != "*")
            .map(|(_, key)| key)
            .collect();
        ui.set_script_keys(keys);
        out
    }
}

impl ScreenHost {
    /// Экран `ui`; скрипт из его `script(…)` читается от папки проекта `root`.
    pub fn new(ui: UiScreen, root: &Path) -> Self {
        let logic = ScreenLogic::new(&ui, root);
        Self {
            ui,
            logic,
            root: root.to_path_buf(),
        }
    }

    pub fn ui(&self) -> &UiScreen {
        &self.ui
    }

    pub fn ui_mut(&mut self) -> &mut UiScreen {
        &mut self.ui
    }

    /// Есть ли у экрана скрипт.
    pub fn has_logic(&self) -> bool {
        self.logic.is_some()
    }

    /// Ошибки скрипта (по одной на файл): файл, экран или блок, текст.
    pub fn errors(&self) -> Vec<String> {
        self.logic
            .as_ref()
            .map(ScreenLogic::errors)
            .unwrap_or_default()
    }

    /// Проверка имён (ЛЭ.7): обработчики `ui.on_*` скрипта против экранов и блоков
    /// `.id(…)` файла. Строки «путь скрипта: что не так»; нет скрипта — пусто.
    pub fn name_problems(&self) -> Vec<String> {
        self.logic
            .as_ref()
            .map(|l| l.name_problems(&self.ui))
            .unwrap_or_default()
    }

    /// Скрипт экрана для проверок и подсказок (обработчики, функции).
    pub fn scripts(&self) -> Option<&Scripts> {
        self.logic.as_ref().map(ScreenLogic::scripts)
    }

    /// Новая сборка того же файла (правка в редакторе, перечитанный файл): данные
    /// `screen.*` переходят в новый экран, скрипт остаётся, если путь `script(…)` тот же.
    pub fn replace_ui(&mut self, mut ui: UiScreen) {
        for path in self.ui.data().paths().filter(|p| p.starts_with("screen.")) {
            match self.ui.data().get(path) {
                Some(syntax::Value::Number(n)) => ui.set_number(path, f64::from(*n)),
                Some(syntax::Value::Text(t)) => ui.set_text(path, t),
                Some(syntax::Value::Name(n)) => ui.set_flag(path, n == "true"),
                _ => {}
            }
        }
        let same = self.logic.as_ref().map(ScreenLogic::path) == ui.script();
        if !same {
            self.logic = ScreenLogic::new(&ui, &self.root);
        }
        self.ui = ui;
    }

    /// Перечитывает файл скрипта, если он изменился. Возвращает, сколько перечитано.
    pub fn reload_changed(&mut self) -> usize {
        self.logic.as_mut().map_or(0, ScreenLogic::reload_changed)
    }

    /// Шаг кадра: события экрана → обработчики, `wait()`, записи `screen.*`. Возвращает
    /// команды игре по порядку вызова (кроме `ui.open` и `ui.back`, их хозяин сделал).
    pub fn step(&mut self, dt: f64) -> Vec<Command> {
        match self.logic.as_mut() {
            Some(l) => l.step(&mut self.ui, dt),
            None => {
                // Без скрипта события некому слушать: очередь не копится.
                self.ui.take_events();
                Vec::new()
            }
        }
    }
}

/// Данные игры (всё, кроме `screen.*`) — скрипту для `ui.get`.
fn share_game_data(ui: &UiScreen, scripts: &Scripts) {
    let data = ui.data();
    let mut shared = lock_screen(scripts.screen_data());
    shared.game.clear();
    for path in data.paths().filter(|p| !p.starts_with("screen.")) {
        if let Some(v) = data.get(path).and_then(to_script) {
            shared.game.insert(path.to_owned(), v);
        }
    }
}

/// Записи скрипта — в экран, команды — игре (`ui.open`/`ui.back` — экрану).
fn apply(ui: &mut UiScreen, logic: &mut Logic, out: &mut Vec<Command>) {
    let writes = std::mem::take(&mut lock_screen(logic.scripts.screen_data()).writes);
    for w in writes {
        match w {
            ScreenWrite::Clear(path) => ui.clear_data(&path),
            ScreenWrite::Set(path, Value::Bool(b)) => ui.set_flag(&path, b),
            ScreenWrite::Set(path, Value::Int(i)) => ui.set_number(&path, i as f64),
            ScreenWrite::Set(path, Value::Float(f)) => ui.set_number(&path, f),
            ScreenWrite::Set(path, Value::Text(t)) => ui.set_text(&path, &t),
        }
    }
    let commands = std::mem::take(&mut *logic.sink.lock().unwrap_or_else(|e| e.into_inner()));
    for (name, args) in commands {
        match (name.as_str(), args.first()) {
            ("ui.open", Some(Value::Text(to))) => {
                ui.open(to);
            }
            ("ui.back", _) => {
                ui.back();
            }
            _ => out.push((name, args)),
        }
    }
}

/// Событие экрана → вызов обработчика.
fn call_of(ev: ScreenEvent) -> ScreenCall {
    let (kind, key, row, value) = match ev {
        ScreenEvent::Opened { screen } => ("open", screen, None, None),
        ScreenEvent::Closed { screen } => ("close", screen, None, None),
        ScreenEvent::Click { id, row } => ("click", id, row, None),
        ScreenEvent::Change { id, row, value } => ("change", id, row, to_script(&value)),
        ScreenEvent::Submit { id, row, text } => ("submit", id, row, Some(Value::Text(text))),
        ScreenEvent::Drop { id, row, what } => ("drop", id, row, to_script(&what)),
        ScreenEvent::Hover { id, row } => ("hover", id, row, None),
        ScreenEvent::Leave { id, row } => ("leave", id, row, None),
        ScreenEvent::Hold { id, row } => ("hold", id, row, None),
        ScreenEvent::Key { key } => {
            let name = Value::Text(key.clone());
            ("key", key, None, Some(name))
        }
    };
    ScreenCall {
        kind,
        key,
        row,
        value,
    }
}

/// Значение экрана → значение скрипта: числа, строки, да/нет.
fn to_script(v: &syntax::Value) -> Option<Value> {
    Some(match v {
        syntax::Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e9 => Value::Int(*n as i64),
        syntax::Value::Number(n) => Value::Float(f64::from(*n)),
        syntax::Value::Text(t) => Value::Text(t.clone()),
        syntax::Value::Name(n) if n == "true" => Value::Bool(true),
        syntax::Value::Name(n) if n == "false" => Value::Bool(false),
        syntax::Value::Name(n) => Value::Text(n.clone()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
