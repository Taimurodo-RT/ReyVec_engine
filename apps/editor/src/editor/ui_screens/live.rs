//! «Симуляция» экрана: ввод достаётся экрану, реакции — в консоль.

use super::*;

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

/// Что нажатие сделало бы в игре — строка «Консоли» (И.11к). `open` и `back` экран уже
/// сделал сам, язык и тема переключаются здесь же; функции скриптов в редакторе не
/// выполняются — видно, какую и с чем позвала бы игра и в каком она скрипте.
pub(super) fn react(screen: &mut UiScreen, a: &UiAction, dir: &Path) -> (Color32, String) {
    let args: Vec<String> = a.args.iter().map(value_text).collect();
    let first = args.first().cloned().unwrap_or_default();
    match a.name.as_str() {
        "open" => (ACCENT, format!("→ переход на экран «{first}»")),
        "back" => (ACCENT, format!("← назад, на экран «{}»", screen.current())),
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
        name => {
            let call = format!("{name}({})", args.join(", "));
            match script_with(dir, name) {
                Some(file) => (
                    ACCENT,
                    format!(
                        "{call}: в игре выполнится функция из {file} (переход на уровень, \
                         сохранение — что в ней написано)"
                    ),
                ),
                None => (
                    WARN,
                    format!("{call}: такой функции нет в скриптах рядом с экраном"),
                ),
            }
        }
    }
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
        } else {
            let start = self.live.take().unwrap_or_default();
            screen.pointer_leave();
            screen.show(&start);
            self.reload();
            self.said
                .push((TEXT_DIM, "■ Симуляция экрана закончена".to_owned()));
        }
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
        // Клавиши — экрану, только если ни одно поле редактора их не ждёт.
        let free = ui.ctx().memory(|m| m.focused().is_none());
        let (down, up, scroll, keys, text, esc) = ui.input(|i| {
            let keys: Vec<UiKey> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => live_key(*key, modifiers.shift),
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
        let mut events = Vec::new();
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
            for k in keys {
                if let Some(e) = screen.key(k) {
                    events.push(e);
                }
            }
        }
        for UiEvent::Click { name, actions } in events {
            self.said.push((TEXT, format!("Нажата кнопка «{name}»")));
            for a in &actions {
                let line = react(screen, a, &open.dir);
                self.said.push(line);
            }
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
        if esc && free && !typing {
            self.set_live(false);
        }
    }
}
