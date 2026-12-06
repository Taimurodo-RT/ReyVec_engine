//! Выбор мышью и клавишами, открытие файла и все клавиши проводника.

use super::*;

impl Explorer {
    pub(super) fn open_item(&mut self, path: &Path) {
        if path.is_dir() {
            return self.go(path.to_path_buf());
        }
        if let Some(project) = self.project.clone() {
            self.quick.opened(&project, path);
        }
        // Какая вкладка покажет файл, решает каркас (К.4): проводник только отдаёт ссылку.
        let out = Out::Go(Link::file(path));
        self.out.push(out);
    }

    pub(super) fn select_click(&mut self, path: &Path, mods: Modifiers) {
        if mods.command {
            if let Some(i) = self.selected.iter().position(|p| p == path) {
                self.selected.remove(i);
            } else {
                self.selected.push(path.to_path_buf());
            }
            self.anchor = Some(path.to_path_buf());
        } else if mods.shift
            && let Some(a) = self.anchor.clone()
        {
            let pos = |p: &Path| self.items.iter().position(|i| i.path == p);
            if let (Some(a), Some(b)) = (pos(&a), pos(path)) {
                let (lo, hi) = (a.min(b), a.max(b));
                self.selected = self.items[lo..=hi].iter().map(|i| i.path.clone()).collect();
            }
        } else {
            self.selected = vec![path.to_path_buf()];
            self.anchor = Some(path.to_path_buf());
        }
    }

    /// Стрелки: следующий или прошлый файл (в плитках вверх-вниз — через ряд).
    pub(super) fn step(&mut self, by: isize, shift: bool) {
        if self.items.is_empty() {
            return;
        }
        let cur = self
            .selected
            .last()
            .and_then(|p| self.items.iter().position(|i| &i.path == p));
        let next = match cur {
            Some(c) => (c as isize + by).clamp(0, self.items.len() as isize - 1) as usize,
            None => 0,
        };
        let path = self.items[next].path.clone();
        let mods = Modifiers {
            shift,
            ..Default::default()
        };
        self.select_click(&path, mods);
        if !shift {
            self.anchor = Some(path);
        }
        self.scroll_to = true;
    }

    /// Клавиши проводника. Возвращает, сколько плиток в ряду (для стрелок вверх-вниз).
    pub(super) fn keys(&mut self, ui: &Ui, busy: &Busy) -> usize {
        let per_row = ui
            .data(|d| d.get_temp::<usize>(egui::Id::unique("explorer-per-row")))
            .unwrap_or(1)
            .max(1);
        let ctx = ui.ctx().clone();
        if ctx.egui_wants_keyboard_input()
            || self.creating.is_some()
            || self.naming.is_some()
            || self.converting.is_some()
            || self.many.is_some()
        {
            // Пока печатают имя или поиск, клавиши принадлежат полю.
            return per_row;
        }
        let (copy, cut, paste) = ctx.input_mut(|i| {
            let ev = |want: fn(&egui::Event) -> bool| i.events.iter().any(want);
            let copy = ev(|e| matches!(e, egui::Event::Copy));
            let cut = ev(|e| matches!(e, egui::Event::Cut));
            let paste = ev(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));
            let mut cmd = |k| i.consume_key(Modifiers::COMMAND, k);
            (
                copy || cmd(Key::C),
                cut || cmd(Key::X),
                paste || cmd(Key::V),
            )
        });
        let k = |m: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(m, key));
        if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::N) {
            self.ask_create(self.dir.clone(), NewKind::Folder);
        }
        if k(Modifiers::COMMAND, Key::N) {
            let kind = self.creating.as_ref().map_or(NewKind::Folder, |c| c.kind);
            self.ask_create(self.dir.clone(), kind);
        }
        if k(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || k(Modifiers::COMMAND, Key::Y) {
            self.redo();
        }
        if k(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
        if k(Modifiers::COMMAND, Key::A) {
            self.selected = self.items.iter().map(|i| i.path.clone()).collect();
        }
        if copy && !self.selected.is_empty() {
            self.clipboard = Some((self.selected.clone(), false));
            self.say(
                format!("Скопировано в буфер: {}", things_word(self.selected.len())),
                false,
            );
        }
        if cut && !self.selected.is_empty() {
            self.clipboard = Some((self.selected.clone(), true));
            self.say(
                format!(
                    "Вырезано: {}. Ctrl+V — положить",
                    things_word(self.selected.len())
                ),
                false,
            );
        }
        if paste {
            self.paste(busy);
        }
        if k(Modifiers::NONE, Key::Delete) {
            self.delete(busy);
        }
        if k(Modifiers::NONE, Key::F2) {
            if self.selected.len() > 1 {
                self.ask_many();
            } else if let Some(p) = self.selected.last().cloned()
                && !self.is_fixed(&p)
            {
                self.renaming = Some((p.clone(), pf::file_name(&p), true));
            }
        }
        if k(Modifiers::NONE, Key::Enter)
            && let Some(p) = self.selected.last().cloned()
        {
            self.look.close();
            self.open_item(&p);
        }
        // Пробел — быстрый просмотр (А.1), Esc его закрывает.
        if k(Modifiers::NONE, Key::Space) {
            self.toggle_look();
        }
        if self.look.open && k(Modifiers::NONE, Key::Escape) {
            self.look.close();
        }
        if k(Modifiers::NONE, Key::Backspace) || k(Modifiers::ALT, Key::ArrowLeft) {
            self.go_back();
        }
        if k(Modifiers::ALT, Key::ArrowRight) {
            self.go_forward();
        }
        if k(Modifiers::ALT, Key::ArrowUp)
            && let Some(up) = self.up_dir()
        {
            self.go(up);
        }
        if k(Modifiers::COMMAND, Key::F) {
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique("explorer-search")));
        }
        // Ctrl+1…7 — поставить или снять метку (Э.5).
        const DIGITS: [Key; super::super::labels::COUNT] = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
        ];
        for (i, key) in DIGITS.into_iter().enumerate() {
            if k(Modifiers::COMMAND, key) {
                self.toggle_label(i as u8);
            }
        }
        let row = if self.view == ViewKind::Tiles {
            per_row as isize
        } else {
            1
        };
        for shift in [false, true] {
            let m = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            for (key, by) in [
                (Key::ArrowLeft, -1),
                (Key::ArrowRight, 1),
                (Key::ArrowUp, -row),
                (Key::ArrowDown, row),
            ] {
                if k(m, key) {
                    self.step(by, shift);
                }
            }
        }
        per_row
    }
}
