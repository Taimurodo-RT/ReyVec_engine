//! «Симуляция» экрана: ввод достаётся экрану, реакции — в консоль.

use super::*;
use reyvec_app::for_editor::catalog;

/// Клавиша редактора — клавиша экрана в симуляции (как в игре).
pub(super) fn live_key(key: egui::Key, shift: bool) -> Option<UiKey> {
    use egui::Key as K;
    Some(match key {
        K::Tab if shift => UiKey::Prev,
        K::Tab | K::ArrowDown => UiKey::Next,
        K::ArrowUp => UiKey::Prev,
        K::ArrowLeft => UiKey::Left,
        K::ArrowRight => UiKey::Right,
        K::Enter | K::Space => UiKey::Activate,
        K::Backspace => UiKey::Backspace,
        K::Delete => UiKey::Delete,
        K::Home => UiKey::Home,
        K::End => UiKey::End,
        _ => return None,
    })
}

/// Имя клавиши для `ui.on_key` (Вт.1), как в игре: по месту на клавиатуре.
pub(super) fn key_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key as K;
    Some(match key {
        K::ArrowUp => "up",
        K::ArrowDown => "down",
        K::ArrowLeft => "left",
        K::ArrowRight => "right",
        K::Space => "space",
        K::Enter => "enter",
        K::Escape => "escape",
        K::Tab => "tab",
        K::Backspace => "backspace",
        K::Delete => "delete",
        K::Home => "home",
        K::End => "end",
        K::PageUp => "page_up",
        K::PageDown => "page_down",
        K::Insert => "insert",
        K::Minus => "minus",
        K::Plus => "plus",
        K::Equals => "equals",
        K::Comma => "comma",
        K::Period => "period",
        K::Slash => "slash",
        K::F1 => "f1",
        K::F2 => "f2",
        K::F3 => "f3",
        K::F4 => "f4",
        K::F5 => "f5",
        K::F6 => "f6",
        K::F7 => "f7",
        K::F8 => "f8",
        K::F9 => "f9",
        K::F10 => "f10",
        K::F11 => "f11",
        K::F12 => "f12",
        K::Num0 => "0",
        K::Num1 => "1",
        K::Num2 => "2",
        K::Num3 => "3",
        K::Num4 => "4",
        K::Num5 => "5",
        K::Num6 => "6",
        K::Num7 => "7",
        K::Num8 => "8",
        K::Num9 => "9",
        K::A => "a",
        K::B => "b",
        K::C => "c",
        K::D => "d",
        K::E => "e",
        K::F => "f",
        K::G => "g",
        K::H => "h",
        K::I => "i",
        K::J => "j",
        K::K => "k",
        K::L => "l",
        K::M => "m",
        K::N => "n",
        K::O => "o",
        K::P => "p",
        K::Q => "q",
        K::R => "r",
        K::S => "s",
        K::T => "t",
        K::U => "u",
        K::V => "v",
        K::W => "w",
        K::X => "x",
        K::Y => "y",
        K::Z => "z",
        _ => return None,
    })
}

/// Значение действия, как его пишут в файле: `3`, `"текст"`, `Settings`.
pub(super) fn value_text(v: &reyvec_ui::syntax::Value) -> String {
    use reyvec_ui::syntax::Value;
    match v {
        Value::Number(n) => reyvec_ui::edit::number(*n),
        Value::Percent(n) => format!("{}%", reyvec_ui::edit::number(*n)),
        Value::Text(t) => format!("\"{t}\""),
        Value::Name(n) => n.clone(),
        other => format!("{other:?}"),
    }
}

/// Один ли это файл (пути могут быть записаны по-разному).
fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Скрипт ли это экрана: в нём есть обработчики `ui.on_click("…", …)`. Такой работает
/// только через строку `script("…")` своего экрана, набором функций он не читается.
fn is_screen_script(text: &str) -> bool {
    text.lines().any(|l| {
        let code = l.split("--").next().unwrap_or(l);
        reyvec_script::SCREEN_HANDLERS
            .iter()
            .any(|kind| code.contains(&format!("ui.on_{kind}(")))
    })
}

/// Привязан ли скрипт `script` к одному из экранов его папки.
fn has_screen(script: &Path) -> bool {
    let (Some(dir), Some(name)) = (script.parent(), script.file_name()) else {
        return false;
    };
    let name = name.to_string_lossy();
    let ends = [format!("/{name}\""), format!("\"{name}\"")];
    std::fs::read_dir(dir).is_ok_and(|list| {
        list.flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "rui"))
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .any(|text| ends.iter().any(|e| text.contains(e)))
    })
}

/// Скрипты `.luau` рядом с экраном на время «Симуляции» (И.13в): функции кнопок
/// выполняются по-настоящему, их команды `ui.*` и `game.*` складываются в `sink`.
pub(crate) struct LiveScripts {
    scripts: reyvec_script::Scripts,
    sink: reyvec_script::CommandSink,
}

impl LiveScripts {
    /// Все скрипты `.luau` папки экрана; ошибки скриптов — строки для «Консоли».
    pub(super) fn load(dir: &Path, skip: Option<&Path>) -> (Self, Vec<(Color32, String)>) {
        let mut scripts = reyvec_script::Scripts::new();
        let sink = reyvec_script::CommandSink::default();
        // Команды экрана — как у игры, из каталога возможностей движка.
        scripts.add_commands("ui", &catalog::names(catalog::UI), &sink);
        scripts.add_commands("game", &catalog::names(catalog::GAME), &sink);
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|r| {
                r.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().is_some_and(|x| x == "luau"))
                    .filter(|p| skip.is_none_or(|s| !same_file(p, s)))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        let mut said = Vec::new();
        for f in &files {
            if !std::fs::read_to_string(f).is_ok_and(|t| is_screen_script(&t)) {
                scripts.load_module(f);
            } else if !has_screen(f) {
                let name = f.file_name().unwrap_or_default().to_string_lossy();
                said.push((
                    WARN,
                    format!(
                        "«{name}» — скрипт экрана, но ни к одному экрану не привязан, поэтому \
                         не работает. Выбрать его: свойства экрана, поле «Скрипт»"
                    ),
                ));
            }
        }
        said.extend(
            scripts
                .errors()
                .into_iter()
                .map(|e| (BAD, format!("скрипт не читается: {e}"))),
        );
        (Self { scripts, sink }, said)
    }

    /// Команды, которые сложили функции: `ui.open` и `ui.back` меняют экран, `game.*`
    /// изображают игру на примере данных, остальное — как у кнопки.
    fn drain(&mut self, screen: &mut UiScreen) -> Vec<(Color32, String)> {
        let got = match self.sink.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(_) => return Vec::new(),
        };
        let mut out = Vec::new();
        for (full, args) in got {
            let texts: Vec<String> = args.iter().map(script_text).collect();
            let first = texts.first().cloned().unwrap_or_default();
            let line = match full.as_str() {
                "ui.open" => {
                    if screen.open(&first) {
                        (ACCENT, format!("→ переход на экран «{first}»"))
                    } else {
                        (
                            BAD,
                            format!("ui.open(\"{first}\"): такого экрана в файле нет"),
                        )
                    }
                }
                "ui.back" => {
                    if screen.back() {
                        (ACCENT, format!("← назад, на экран «{}»", screen.current()))
                    } else {
                        (TEXT_DIM, "ui.back(): назад некуда".to_owned())
                    }
                }
                "game.respawn" => {
                    let max = number(screen, "game.hero.hp_max");
                    if let Some(max) = max {
                        screen.set_number("game.hero.hp", max);
                    }
                    (
                        WARN,
                        "game.respawn(): в игре герой вернётся в начало уровня с полным \
                         здоровьем; здесь — полное здоровье в примере"
                            .to_owned(),
                    )
                }
                "game.heal" => {
                    let n = match args.first() {
                        Some(ScriptValue::Int(i)) => *i as f64,
                        Some(ScriptValue::Float(f)) => *f,
                        _ => 0.0,
                    };
                    let max = number(screen, "game.hero.hp_max").unwrap_or(1000.0);
                    let hp = n.clamp(1.0, max.max(1.0));
                    screen.set_number("game.hero.hp", hp);
                    (WARN, format!("game.heal({first}): здоровье героя {hp}"))
                }
                other => {
                    let name = other.strip_prefix("ui.").unwrap_or(other);
                    command(screen, name, &texts)
                        .unwrap_or((TEXT_DIM, format!("{other}({})", texts.join(", "))))
                }
            };
            out.push(line);
        }
        out
    }
}

/// Число из данных экрана.
fn number(screen: &UiScreen, path: &str) -> Option<f64> {
    match screen.data().get(path)? {
        reyvec_ui::syntax::Value::Number(n) => Some(f64::from(*n)),
        _ => None,
    }
}

/// Значение разметки — значение для Luau (как у игры).
fn to_script(v: &reyvec_ui::syntax::Value) -> ScriptValue {
    use reyvec_ui::syntax::Value;
    match v {
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => ScriptValue::Int(*n as i64),
        Value::Number(n) | Value::Percent(n) => ScriptValue::Float(f64::from(*n)),
        Value::Name(n) if n == "true" => ScriptValue::Bool(true),
        Value::Name(n) if n == "false" => ScriptValue::Bool(false),
        Value::Text(t) | Value::Name(t) => ScriptValue::Text(t.clone()),
        other => ScriptValue::Text(other.kind().to_owned()),
    }
}

fn script_text(v: &ScriptValue) -> String {
    match v {
        ScriptValue::Bool(b) => b.to_string(),
        ScriptValue::Int(i) => i.to_string(),
        ScriptValue::Float(f) => f.to_string(),
        ScriptValue::Text(t) => t.clone(),
    }
}

use reyvec_story::Value as ScriptValue;

/// Команда движка, кроме `open` и `back`: что она сделала бы в игре, а язык и тема
/// переключаются здесь же. `None` — не команда.
fn command(screen: &mut UiScreen, name: &str, args: &[String]) -> Option<(Color32, String)> {
    Some(match name {
        "close" => (
            WARN,
            "close(): в игре интерфейс спрячется, игра пойдёт дальше".to_owned(),
        ),
        "quit" => (WARN, "quit(): в игре здесь игра закроется".to_owned()),
        "next_lang" => {
            let langs: Vec<String> = screen.languages().map(|(c, _)| c.to_owned()).collect();
            let now = langs.iter().position(|l| l == screen.lang());
            match now.and_then(|i| langs.get((i + 1) % langs.len())).cloned() {
                Some(next) if langs.len() > 1 => {
                    let _ = screen.set_lang(&next);
                    (TEXT, format!("язык: {next}"))
                }
                _ => (TEXT_DIM, "next_lang(): у экрана один язык".to_owned()),
            }
        }
        "next_theme" => {
            let themes: Vec<String> = screen.themes().into_iter().map(str::to_owned).collect();
            let now = screen
                .theme()
                .and_then(|t| themes.iter().position(|x| x == t));
            let next = now.map_or(0, |i| i + 1) % themes.len().max(1);
            match themes.get(next).cloned() {
                Some(t) => {
                    let _ = screen.set_theme(&t);
                    (TEXT, format!("тема: {t}"))
                }
                None => (TEXT_DIM, "next_theme(): тем нет".to_owned()),
            }
        }
        "log" => (TEXT, format!("консоль: {}", args.join(" "))),
        _ => return None,
    })
}

/// Команды скрипта экрана (`ui.close`, `ui.log`, `game.*`…) — строки «Консоли»: что
/// сделала бы игра; язык и тема переключаются здесь же.
fn host_said(
    screen: &mut UiScreen,
    commands: Vec<reyvec_screen::Command>,
) -> Vec<(Color32, String)> {
    commands
        .into_iter()
        .map(|(full, args)| {
            let texts: Vec<String> = args.iter().map(script_text).collect();
            let name = full.strip_prefix("ui.").unwrap_or(&full);
            command(screen, name, &texts)
                .unwrap_or((TEXT_DIM, format!("{full}({})", texts.join(", "))))
        })
        .collect()
}

/// Что сделало нажатие (И.11к, И.13в) — строки «Консоли». `open` и `back` экран уже
/// сделал сам, язык и тема переключаются здесь же; функции скриптов рядом с экраном
/// выполняются (`scripts`), а их команды `ui.*` и `game.*` делаются или изображаются.
pub(super) fn react(
    screen: &mut UiScreen,
    a: &UiAction,
    dir: &Path,
    scripts: Option<&mut LiveScripts>,
) -> Vec<(Color32, String)> {
    let args: Vec<String> = a.args.iter().map(value_text).collect();
    let first = args.first().cloned().unwrap_or_default();
    match a.name.as_str() {
        "open" => return vec![(ACCENT, format!("→ переход на экран «{first}»"))],
        "back" => return vec![(ACCENT, format!("← назад, на экран «{}»", screen.current()))],
        name => {
            if let Some(line) = command(screen, name, &args) {
                return vec![line];
            }
        }
    }
    let name = a.name.as_str();
    let call = format!("{name}({})", args.join(", "));
    let file = script_with(dir, name);
    match (scripts, file) {
        (Some(s), Some(file)) if s.scripts.has_function(name) => {
            let mut out = vec![(ACCENT, format!("{call}: функция из {file}"))];
            let values: Vec<ScriptValue> = a.args.iter().map(to_script).collect();
            if let Err(e) = s.scripts.call(name, &values) {
                out.push((BAD, format!("{call}: ошибка: {e}")));
            }
            out.extend(s.drain(screen));
            out
        }
        (_, Some(file)) => vec![(
            WARN,
            format!("{call}: функция из {file} не прочиталась — ошибка в скрипте"),
        )],
        (_, None) => vec![(
            WARN,
            format!("{call}: такой функции нет в скриптах рядом с экраном"),
        )],
    }
}

/// Кнопка или надпись живого экрана игры.
#[derive(Clone, Debug)]
pub(crate) struct LiveBlock {
    pub button: bool,
    pub text: String,
    /// Слева, сверху, справа, снизу: пиксели раскладки.
    pub rect: [f32; 4],
    /// Надпись вылезает за свою кнопку.
    pub sticks_out: bool,
}

impl UiScreens {
    /// Идёт «Симуляция» экрана (И.11к).
    pub(crate) fn live(&self) -> bool {
        self.live.is_some()
    }

    /// Начать или кончить «Симуляцию» экрана: экран живёт, как в игре — кнопки
    /// нажимаются, `open` и `back` переходят, остальное пишется в «Консоль». В конце
    /// снова виден экран, с которого начали, такой, как в файле.
    pub(crate) fn set_live(&mut self, on: bool) {
        if on == self.live.is_some() {
            return;
        }
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        if on {
            let name = screen.current().to_owned();
            screen.show(&name);
            open.grab = None;
            self.said.push((
                ACCENT,
                format!(
                    "▶ Симуляция экрана «{name}»: кнопки работают, как в игре. Esc или «Стоп» — \
                     к правке"
                ),
            ));
            self.live = Some(name);
            // Скрипт экрана из `script(…)` — не модуль функций: его ведёт `ScreenLogic`.
            let own = screen
                .script()
                .zip(self.project.as_deref())
                .map(|(p, root)| root.join(p));
            let (scripts, said) = LiveScripts::load(&open.dir, own.as_deref());
            self.scripts = Some(scripts);
            self.said.extend(said);
            // Скрипт экрана, как в игре: старые события правки не в счёт, экран
            // «открывается» заново — его `ui.on_open` пишет первые `screen.*`.
            screen.take_events();
            self.screen_logic = self
                .project
                .as_deref()
                .and_then(|root| reyvec_screen::ScreenLogic::new(screen, root))
                .map(|l| {
                    self.said
                        .push((TEXT_DIM, format!("скрипт экрана: {}", l.path())));
                    (l, Vec::new())
                });
            screen.announce_opened();
        } else {
            self.scripts = None;
            self.screen_logic = None;
            self.live_trail.clear();
            let start = self.live.take().unwrap_or_default();
            screen.pointer_leave();
            screen.show(&start);
            self.reload();
            self.said
                .push((TEXT_DIM, "■ Симуляция экрана закончена".to_owned()));
        }
    }

    /// Кнопки и надписи экрана, который сейчас живёт в «Симуляции» (сценарии ищут их по
    /// надписи). Вне «Симуляции» пусто: там щелчок выбирает блок, а не нажимает.
    pub(crate) fn live_blocks(&self) -> Vec<LiveBlock> {
        fn walk(
            s: &UiScreen,
            el: &Element,
            path: &mut Vec<usize>,
            button: Option<[f32; 4]>,
            out: &mut Vec<LiveBlock>,
        ) {
            let rect = s.block_rect(path);
            let mut inside = button;
            if let Some(r) = rect {
                let is_button = el.type_name == "Button";
                if (is_button || el.type_name == "Text")
                    && let Some(text) = s.text_inside(path)
                {
                    out.push(LiveBlock {
                        button: is_button,
                        text,
                        rect: r,
                        sticks_out: button.is_some_and(|b| {
                            r[0] < b[0] - 1.0
                                || r[1] < b[1] - 1.0
                                || r[2] > b[2] + 1.0
                                || r[3] > b[3] + 1.0
                        }),
                    });
                }
                if is_button {
                    inside = rect;
                }
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                walk(s, c, path, inside, out);
                path.pop();
            }
        }
        let mut out = Vec::new();
        if self.live.is_some()
            && let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref())
            && let Some(root) = screen.root()
        {
            walk(screen, root, &mut Vec::new(), None, &mut out);
        }
        out
    }

    /// Середина кнопки с надписью `text` в пикселях раскладки (для тестов).
    #[cfg(test)]
    pub(crate) fn button_center(&self, text: &str) -> Option<[f32; 2]> {
        let screen = self.open.as_ref()?.screen.as_ref()?;
        fn walk(
            s: &UiScreen,
            el: &Element,
            path: &mut Vec<usize>,
            text: &str,
        ) -> Option<Vec<usize>> {
            if el.type_name == "Button" && s.text_inside(path).as_deref() == Some(text) {
                return Some(path.clone());
            }
            for (i, c) in el.children.iter().enumerate() {
                path.push(i);
                let found = walk(s, c, path, text);
                path.pop();
                if found.is_some() {
                    return found;
                }
            }
            None
        }
        let path = walk(screen, screen.root()?, &mut Vec::new(), text)?;
        let r = screen.block_rect(&path)?;
        Some([(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5])
    }

    /// Ширина и высота блока `path` на показе правки, пока тянут (для тестов).
    #[cfg(test)]
    pub(crate) fn preview_rect(&self, path: &[usize]) -> Option<[f32; 4]> {
        self.preview.as_ref()?.1.block_rect(path)
    }

    /// Строки для «Консоли», накопленные с прошлого раза.
    pub(crate) fn take_said(&mut self) -> Vec<(Color32, String)> {
        std::mem::take(&mut self.said)
    }

    /// Мышь и клавиши симуляции достаются экрану, как в игре; нажатые кнопки пишут в
    /// «Консоль», что сделала бы игра.
    pub(super) fn live_input(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        ppp: f32,
        response: &egui::Response,
    ) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(screen) = open.screen.as_mut() else {
            return;
        };
        let to_px = |p: egui::Pos2| [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp];
        match response.hover_pos() {
            Some(p) => {
                screen.pointer_move(to_px(p));
            }
            None => screen.pointer_leave(),
        }
        // Tab и стрелки egui отдаёт и кнопкам редактора. В «Симуляции» они ходят по кнопкам
        // экрана, поэтому фокус остаётся только у полей, где пишут.
        let ctx = ui.ctx();
        if !ctx.text_edit_focused()
            && let Some(id) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        // Клавиши — экрану, только если ни одно поле редактора их не ждёт.
        let free = ui.ctx().memory(|m| m.focused().is_none());
        let (down, up, scroll, keys, text, esc) = ui.input(|i| {
            // Клавиша: имя для `ui.on_key` (только первое нажатие) и ход навигации.
            let keys: Vec<(Option<&'static str>, Option<UiKey>, bool)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        repeat,
                        modifiers,
                    } => Some((
                        key_name(physical_key.unwrap_or(*key)),
                        live_key(*key, modifiers.shift),
                        *repeat,
                    )),
                    _ => None,
                })
                .collect();
            let text: String = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.as_str()),
                    _ => None,
                })
                .collect();
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.smooth_scroll_delta.y,
                keys,
                text,
                i.key_pressed(egui::Key::Escape),
            )
        });
        // Нажатия зажатой кнопки с `.repeat` экран копит сам (Вз.4).
        let mut events = screen.take_repeats();
        if down && response.hovered() {
            screen.pointer_down();
        }
        if up && let Some(e) = screen.pointer_up() {
            events.push(e);
        }
        if scroll != 0.0 && response.hovered() {
            screen.wheel(-scroll / 40.0);
        }
        let typing = screen.typing();
        if free {
            if typing && !text.is_empty() {
                screen.type_text(&text);
            }
            for (name, k, repeat) in keys {
                // Свой `ui.on_key` скрипта забирает клавишу у навигации экрана (Вт.1).
                let taken = name.is_some_and(|n| {
                    if repeat {
                        screen.script_takes(n)
                    } else {
                        screen.press_key(n)
                    }
                });
                if !taken
                    && let Some(k) = k
                    && let Some(e) = screen.key(k)
                {
                    events.push(e);
                }
            }
        }
        for UiEvent::Click { name, actions } in events {
            self.said.push((TEXT, format!("Нажата кнопка «{name}»")));
            for a in &actions {
                let lines = react(screen, a, &open.dir, self.scripts.as_mut());
                self.said.extend(lines);
            }
        }
        // Скрипт экрана: обработчики `ui.on_*`, проснувшиеся `wait()`, записи `screen.*`.
        if let Some((logic, said_errors)) = self.screen_logic.as_mut() {
            if logic.reload_changed() > 0 {
                self.said.push((
                    TEXT_DIM,
                    format!("скрипт экрана перечитан: {}", logic.path()),
                ));
                said_errors.clear();
            }
            let dt = f64::from(ui.input(|i| i.stable_dt));
            let commands = logic.step(screen, dt);
            self.said.extend(host_said(screen, commands));
            for e in logic.errors() {
                if !said_errors.contains(&e) {
                    self.said.push((BAD, format!("скрипт экрана: {e}")));
                    said_errors.push(e);
                }
            }
        } else {
            // Без скрипта событий некому слушать: очередь не копится.
            screen.take_events();
        }
        // Плашка поверх экрана: идёт симуляция, а не правка.
        let painter = ui.painter_at(rect);
        let chip = "Симуляция экрана · Esc — к правке";
        let font = egui::FontId::proportional(FONT_BODY);
        let galley = painter.layout_no_wrap(chip.to_owned(), font, Color32::WHITE);
        let r = Rect::from_min_size(
            rect.left_top() + vec2(12.0, 12.0),
            galley.size() + vec2(2.0 * GAP_M, 2.0 * GAP_XS),
        );
        painter.rect_filled(r, 6, ACCENT);
        painter.galley(r.min + vec2(GAP_M, GAP_XS), galley, Color32::WHITE);
        painter.rect_stroke(
            rect.shrink(1.0),
            0,
            Stroke::new(2.0, ACCENT),
            StrokeKind::Inside,
        );
        ui.ctx().request_repaint();
        let go = screen.take_file_go();
        if esc && free && !typing && !screen.script_takes("escape") {
            self.set_live(false);
        } else if let Some(go) = go {
            self.follow_file(go);
        }
    }

    /// Переход в другой файл экранов в «Симуляции» (витрина UI), как в игре:
    /// `open("kalkulyator.rui")` открывает тот файл вкладкой и продолжает симуляцию в
    /// нём, `back()` с его первого экрана возвращает в прежний.
    fn follow_file(&mut self, go: reyvec_ui::FileGo) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (dir, file) = (open.dir.clone(), open.file.clone());
        let mut trail = std::mem::take(&mut self.live_trail);
        let (to, screen) = match &go {
            reyvec_ui::FileGo::To(target) => {
                let Some((f, screen)) = reyvec_ui::screen_file(target) else {
                    return;
                };
                let path = dir.join(f);
                if !path.is_file() {
                    self.said.push((
                        BAD,
                        format!("open(\"{target}\"): файла {} нет", path.display()),
                    ));
                    self.live_trail = trail;
                    return;
                }
                trail.push(dir.join(&file));
                (path, screen.map(str::to_owned))
            }
            reyvec_ui::FileGo::Back => match trail.pop() {
                Some(p) => (p, None),
                None => return,
            },
        };
        let (Some(to_dir), Some(to_file)) = (
            to.parent().map(Path::to_path_buf),
            to.file_name().map(|n| n.to_string_lossy().into_owned()),
        ) else {
            self.live_trail = trail;
            return;
        };
        self.said
            .push((ACCENT, format!("→ переход в файл {to_file}")));
        self.set_live(false);
        self.open_at(&to_dir, &to_file);
        if let Some(s) = self.open.as_mut().and_then(|o| o.screen.as_mut()) {
            if let Some(name) = &screen {
                s.show(name);
            }
            s.set_came_from_file(!trail.is_empty());
        }
        self.set_live(true);
        self.live_trail = trail;
    }
}

#[cfg(test)]
mod tests {
    /// Скрипты экранов, лежащие рядом, — не ошибка «Симуляции»: привязанный к соседнему
    /// экрану молчит, про ничей сказано по-русски, что его надо привязать.
    #[test]
    fn screen_scripts_nearby_are_not_errors() {
        let dir = std::env::temp_dir().join(format!("reyvec-live-near-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, text: &str| std::fs::write(dir.join(name), text).unwrap();
        let screen_script = "ui.on_click(\"go\", function()\nend)\n";
        put(
            "shop.rui",
            "head {\n    script(\"ui/shop.luau\")\n}\nscreen Shop { }\n",
        );
        put("shop.luau", screen_script);
        put(
            "main.luau",
            "-- ui.on_click тут только упомянут\nfunction go() ui.close() end\n",
        );
        let (_, said) = super::LiveScripts::load(&dir, None);
        assert!(said.is_empty(), "{said:?}");
        put("lost.luau", screen_script);
        put("bad.luau", "function (\n");
        let (_, said) = super::LiveScripts::load(&dir, None);
        let said: Vec<String> = said.into_iter().map(|(_, t)| t).collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said.iter().any(|t| t.contains("bad.luau:1")), "{said:?}");
        assert!(
            said.iter()
                .any(|t| t.contains("lost.luau") && t.contains("не привязан")),
            "{said:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Витрина UI: в «Симуляции» работает скрипт экрана, как в игре: `ui.on_open`
    /// пишет список кнопок `screen.keys`, `ui.on_click` с номером строки считает,
    /// табло показывает `screen.shown`. Скрипт — калькулятор из инструкции Роману.
    #[test]
    fn simulation_runs_the_screen_script() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-live-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/vitrina")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/vitrina/kalkulyator.rui"),
            "head {\n    script(\"ui/vitrina/kalkulyator.luau\")\n}\n\nscreen Main {\n    \
             Column(spacing: 12) {\n        Text(\"\\(screen.shown)\").text_size(48)\n        \
             Grid(columns: 4, spacing: 8) {\n            for k in screen.keys {\n                \
             Button(\"\\(k.label)\").id(key).size(64, 64)\n            }\n        }\n    }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/vitrina/kalkulyator.luau"),
            include_str!("../../../tests/vitrina/kalkulyator.luau"),
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("kalkulyator.rui");
        bot.settle();
        // Правка: скрипт не идёт, кнопок нет.
        assert!(bot.ui.ui_button_at("7").is_none());
        bot.click("Симуляция");
        bot.settle();
        let press = |bot: &mut Bot, label: &str| {
            let at = bot
                .ui
                .ui_button_at(label)
                .unwrap_or_else(|| panic!("на экране нет кнопки «{label}»"));
            bot.click_at(at);
            bot.settle();
        };
        let shown = |bot: &Bot| bot.ui.ui_screens().shown_value("screen.shown");
        let text_v = |t: &str| Some(reyvec_ui::syntax::Value::Text(t.to_owned()));
        assert_eq!(shown(&bot), text_v("0"));
        // Сценарии находят кнопки живого экрана по надписям.
        let (_, blocks) = bot.ui.live_blocks().unwrap();
        assert!(
            blocks.iter().any(|b| b.button && b.text == "7"),
            "{blocks:?}"
        );
        assert!(blocks.iter().any(|b| !b.button && b.text == "0"));
        for k in ["1", "2", "+", "3", "0", "×", "2", "="] {
            press(&mut bot, k);
        }
        assert_eq!(shown(&bot), text_v("84"));
        for k in ["÷", "0", "="] {
            press(&mut bot, k);
        }
        assert_eq!(shown(&bot), text_v("Ошибка"));
        // Вт.1: клавиатура доходит до `ui.on_key` скрипта.
        press(&mut bot, "C");
        let key = |bot: &mut Bot, k: egui::Key| {
            for pressed in [true, false] {
                bot.frame(vec![egui::Event::Key {
                    key: k,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
            }
            bot.settle();
        };
        for k in [
            egui::Key::Num1,
            egui::Key::Num2,
            egui::Key::Plus,
            egui::Key::Num3,
        ] {
            key(&mut bot, k);
        }
        key(&mut bot, egui::Key::Enter);
        assert_eq!(shown(&bot), text_v("15"));
        let log = bot.ui.log_lines().join("\n");
        assert!(
            log.contains("скрипт экрана: ui/vitrina/kalkulyator.luau"),
            "{log}"
        );
        // Скрипт экрана не читается ещё раз как модуль функций кнопок.
        assert!(!log.contains("скрипт не читается"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Витрина UI: `open("файл.rui")` в «Симуляции» открывает экран другого файла и
    /// симуляция идёт дальше в нём; «Назад» с него возвращает.
    #[test]
    fn simulation_goes_to_another_screen_file() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-live-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/main_menu.rui"),
            "screen MainMenu {\n    Button(\"Калькулятор\") { open(\"calculator.rui\") }.size(200, 50)\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/calculator.rui"),
            "screen Main {\n    Button(\"В меню\") { back() }.size(200, 50)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("main_menu.rui");
        bot.settle();
        bot.click("Симуляция");
        bot.settle();
        let press = |bot: &mut Bot, label: &str| {
            let at = bot
                .ui
                .ui_button_at(label)
                .unwrap_or_else(|| panic!("на экране нет кнопки «{label}»"));
            bot.click_at(at);
            bot.settle();
        };
        press(&mut bot, "Калькулятор");
        assert!(bot.ui.ui_screens().live(), "симуляция идёт дальше");
        assert!(
            bot.ui.ui_button_at("В меню").is_some(),
            "открыт файл калькулятора"
        );
        press(&mut bot, "В меню");
        assert!(bot.ui.ui_screens().live());
        assert!(bot.ui.ui_button_at("Калькулятор").is_some(), "назад в меню");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вз.4: зажатая кнопка с `.repeat` в «Симуляции» нажимается снова и снова.
    #[test]
    fn simulation_repeats_a_held_button() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-live-repeat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Main {\n    Button(\"Ещё\") { log(\"плюс\") }.repeat(0.05).size(200, 50)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.click("Симуляция");
        bot.settle();
        let at = bot.ui.ui_button_at("Ещё").unwrap();
        bot.frame(vec![egui::Event::PointerMoved(at)]);
        bot.frame(vec![egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }]);
        // Часы экрана идут вместе с рисованием, не быстрее 0,1 с за кадр.
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            bot.frame(vec![]);
        }
        let pressed = bot.ui.log_lines().join("\n").matches("плюс").count();
        assert!(pressed >= 3, "нажатий: {pressed}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tab в «Симуляции» ходит по кнопкам экрана, а не редактора, сколько ни нажимай.
    #[test]
    fn simulation_keeps_tab_to_the_screen() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-live-tab-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Main {\n    Column {\n        Button(\"Раз\") { log(\"1\") }\n        \
             Button(\"Два\") { log(\"2\") }\n        Button(\"Три\") { log(\"3\") }\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.click("Симуляция");
        bot.settle();
        let mut pressed = Vec::new();
        for _ in 0..3 {
            for key in [egui::Key::Tab, egui::Key::Enter] {
                bot.frame(vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }]);
                bot.settle();
            }
            let log = bot.ui.log_lines().join("\n");
            pressed.push(log.matches("Нажата кнопка").count());
        }
        assert_eq!(pressed, [1, 2, 3]);
        let log = bot.ui.log_lines().join("\n");
        let names = ["«Раз»", "«Два»", "«Три»"];
        assert!(names.iter().all(|n| log.contains(n)), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.13в: в «Симуляции» функции скриптов выполняются: `game.heal` меняет здоровье в
    /// примере, `ui.open` переходит, ошибка функции — красной строкой в «Консоли».
    #[test]
    fn simulation_runs_script_functions() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-live-luau-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Main {\n    Column {\n        Bar(game.hero.hp / game.hero.hp_max).size(300, 16)\n        \
             Button(\"Лечить\") { heal_hero() }\n        Button(\"Дальше\") { go() }\n        \
             Button(\"Сломано\") { broken() }\n    }\n}\nscreen Second {\n    \
             Button(\"Обратно\") { back() }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/hud.luau"),
            "function heal_hero()\n    game.heal(2)\n    ui.log(\"вылечил\")\nend\n\
             function go()\n    ui.open(\"Second\")\nend\n\
             function broken()\n    error(\"ой\")\nend\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        let num = |v: f32| Some(reyvec_ui::syntax::Value::Number(v));
        assert_eq!(bot.ui.ui_screens().shown_value("game.hero.hp"), num(3.0));
        bot.click("Симуляция");
        let press = |bot: &mut Bot, label: &str| {
            let at = bot
                .ui
                .ui_button_at(label)
                .unwrap_or_else(|| panic!("на экране нет кнопки «{label}»"));
            bot.click_at(at);
        };
        press(&mut bot, "Лечить");
        assert_eq!(bot.ui.ui_screens().shown_value("game.hero.hp"), num(2.0));
        press(&mut bot, "Сломано");
        press(&mut bot, "Дальше");
        assert!(
            bot.ui.ui_button_at("Обратно").is_some(),
            "ui.open не перешёл"
        );
        let log = bot.ui.log_lines().join("\n");
        for want in [
            "heal_hero(): функция из hud.luau",
            "game.heal(2): здоровье героя 2",
            "консоль: вылечил",
            "broken(): ошибка:",
            "→ переход на экран «Second»",
        ] {
            assert!(log.contains(want), "нет «{want}» в консоли:\n{log}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
