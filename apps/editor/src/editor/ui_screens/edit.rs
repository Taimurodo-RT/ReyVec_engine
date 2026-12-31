//! Правка экрана: операции с блоками, запись файла, отмена.

use super::*;

pub(super) fn is_container(el: &Element) -> bool {
    CONTAINERS.contains(&el.type_name.as_str())
}

/// Блок внутри кнопки — её надпись, а не блок файла: его не тащат и не убирают.
pub(super) fn inside_button(s: &UiScreen, path: &[usize]) -> bool {
    (1..path.len()).any(|n| {
        s.element(&path[..n])
            .is_some_and(|e| e.type_name == "Button")
    })
}

/// Блок под точкой `px`; спрятанные и закреплённые щелчок проходит насквозь — выбирается
/// тот, в ком они лежат.
pub(super) fn pick_through(
    s: &UiScreen,
    px: [f32; 2],
    hidden: &HashSet<Vec<usize>>,
    locked: &HashSet<Vec<usize>>,
) -> Option<Vec<usize>> {
    let path = s.block_at(px)?;
    let n = (1..=path.len())
        .find(|&n| hidden.contains(&path[..n]) || locked.contains(&path[..n]))
        .map_or(path.len(), |n| n - 1);
    (n > 0).then(|| path[..n].to_vec())
}

pub(super) fn own_block(s: &UiScreen, mut path: Vec<usize>) -> Vec<usize> {
    while inside_button(s, &path) {
        path.pop();
    }
    path
}

pub(super) fn op_for(d: &Dragged, place: Place) -> Op {
    match d {
        Dragged::Block(from) => Op::Move(from.clone(), place),
        Dragged::New(text) => Op::Insert(place, text.clone()),
    }
}

/// Куда ставить блок из библиотеки по щелчку: внутрь выбранного столбца, после
/// выбранного блока, а без выбора — в конец экрана.
pub(super) fn default_place(s: &UiScreen, selected: Option<&[usize]>) -> Option<Place> {
    match selected
        .filter(|p| !inside_button(s, p))
        .and_then(|p| s.element(p))
    {
        Some(el) if el.pos.file != 0 => None,
        // Холст (корень экрана) — тоже контейнер: блок ложится в конец экрана.
        Some(el) if is_container(el) || selected.is_some_and(<[usize]>::is_empty) => {
            Some(Zone::Inside.place(el))
        }
        Some(el) => Some(Zone::After.place(el)),
        None => s.root().map(|r| Zone::Inside.place(r)),
    }
}

/// Путь блока, имя которого стоит на строке `line` и в столбце `column` файла экрана.
pub(super) fn find_at(s: &UiScreen, line: u32, column: u32) -> Option<Vec<usize>> {
    fn walk(el: &Element, path: &mut Vec<usize>, at: (u32, u32)) -> Option<Vec<usize>> {
        for (i, c) in el.children.iter().enumerate() {
            path.push(i);
            if c.pos.file == 0 && (c.pos.line, c.pos.column) == at {
                return Some(path.clone());
            }
            if let Some(p) = walk(c, path, at) {
                return Some(p);
            }
            path.pop();
        }
        None
    }
    walk(s.root()?, &mut Vec::new(), (line, column))
}

/// Подпись шага отмены для правки строения экрана.
pub(super) fn op_label(op: &Op) -> &'static str {
    match op {
        Op::Insert(..) => "новый блок",
        Op::Move(..) | Op::MoveFree(..) => "перенос блока",
        Op::Remove(_) => "удаление блока",
        Op::Duplicate(_) => "копия блока",
        Op::Rename(..) => "имя блока",
        Op::NewScreen => "новый экран",
    }
}

/// Аргументы `.free(x, y)`: целые пиксели экрана 1920×1080.
pub(super) fn free_args(x: f32, y: f32) -> String {
    format!("{}, {}", x.round(), y.round())
}

/// Подпись шага отмены для правки выбранного блока.
pub(super) fn edit_label(edit: &Edit) -> String {
    match edit {
        Edit::Set(name, _) => format!("свойство «{name}»"),
        Edit::Remove(name) => format!("без «{name}»"),
        Edit::Text(_) => "текст".into(),
        Edit::Size(..) => "размер".into(),
        Edit::Actions(_) => "действия кнопки".into(),
        Edit::StateSet(state, name, _) => format!("«{name}» в .{state}"),
        Edit::StateRemove(state, name) => format!("без «{name}» в .{state}"),
        Edit::StateRename(_, new) => format!("условие .{new}"),
        Edit::StateDrop(state) => format!("без .{state}"),
        Edit::Arg(name, Some(_)) => format!("«{name}» в скобках"),
        Edit::Arg(name, None) => format!("без «{name}» в скобках"),
        Edit::First(_) => "значение в скобках".to_owned(),
        Edit::Head(kind, Some(_)) => format!("{kind} в head"),
        Edit::Head(kind, None) => format!("без {kind} в head"),
        Edit::Wrap(head) => format!("блок в {head}"),
        Edit::Unwrap(_) => "без условия вокруг блока".to_owned(),
        Edit::WrapHead(_, head) => format!("условие {head}"),
        Edit::Kind(to) => format!("раскладка {to}"),
    }
}

/// Почему блоки таблицы темы не правятся мышью.
pub(super) const TABLE_NOTE: &str = "Это таблица темы: её блоки показывают тему. Щёлкните блок — справа его базовый стиль; цвета и числа темы — там же";

impl UiScreens {
    /// Правки строения экрана: каждая пишет файл, перечитывает его и выбирает блок.
    pub(super) fn run(&mut self, ops: Vec<Op>) {
        for op in ops {
            let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
                return;
            };
            let pos_of = |p: &[usize]| {
                screen
                    .element(p)
                    .filter(|e| e.pos.file == 0)
                    .map(|e| (e.pos.line, e.pos.column))
            };
            let names: Vec<String> = screen.names().map(str::to_owned).collect();
            let done: Result<(String, Option<(u32, u32)>), String> = match &op {
                Op::Insert(place, text) => self.with_src(|src| {
                    reyvec_ui::edit::insert_block(src, *place, text)
                        .map(|p| (p.text, Some((p.line, p.column))))
                }),
                Op::Move(from, place) => match pos_of(from) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::move_block(src, l, c, *place)
                            .map(|p| (p.text, Some((p.line, p.column))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::MoveFree(from, place, [x, y]) => match pos_of(from) {
                    Some((l, c)) => self.with_src(|src| {
                        // Свойство дописывается в сам блок, начало блока не сдвигается.
                        let set =
                            reyvec_ui::edit::set_modifier(src, l, c, "free", &free_args(*x, *y))?;
                        reyvec_ui::edit::move_block(&set, l, c, *place)
                            .map(|p| (p.text, Some((p.line, p.column))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Duplicate(path) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::duplicate_block(src, l, c)
                            .map(|p| (p.text, Some((p.line, p.column))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Remove(path) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        reyvec_ui::edit::remove_block(src, l, c).map(|t| (t, None))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::Rename(path, name) => match pos_of(path) {
                    Some((l, c)) => self.with_src(|src| {
                        let name = name.trim();
                        let t = if name.is_empty() {
                            reyvec_ui::edit::remove_modifier(src, l, c, "id")
                        } else {
                            reyvec_ui::edit::set_modifier(src, l, c, "id", &id_arg(name))
                        };
                        t.map(|t| (t, Some((l, c))))
                    }),
                    None => Err("блок из другого файла: его правят там".into()),
                },
                Op::NewScreen => {
                    let name = (2..)
                        .map(|i| format!("Screen{i}"))
                        .find(|n| !names.contains(n))
                        .unwrap_or_default();
                    self.with_src(|src| {
                        let sep = if src.ends_with('\n') { "" } else { "\n" };
                        Ok((
                            format!("{src}{sep}\nscreen {name} {{\n}}{CANVAS_MODS}\n"),
                            None,
                        ))
                    })
                }
            };
            let label = op_label(&op);
            let result = done.and_then(|(text, at)| self.write(label, text).map(|()| at));
            let Some(open) = self.open.as_mut() else {
                return;
            };
            match result {
                Ok(at) => {
                    open.note = None;
                    if matches!(op, Op::NewScreen)
                        && let Some(screen) = open.screen.as_mut()
                        && let Some(last) = screen.names().last().map(str::to_owned)
                    {
                        screen.show(&last);
                    }
                    let screen = open.screen.as_ref();
                    open.selected = at.and_then(|(l, c)| screen.and_then(|s| find_at(s, l, c)));
                    if let Some(p) = &open.selected {
                        for n in 1..p.len() {
                            open.closed.remove(&p[..n]);
                        }
                    }
                }
                Err(e) => open.note = Some(e),
            }
        }
    }

    /// Текст файла открытого экрана, пропущенный через правку `f`.
    pub(super) fn with_src<T>(
        &self,
        f: impl FnOnce(&str) -> Result<T, String>,
    ) -> Result<T, String> {
        let Some(open) = self.open.as_ref() else {
            return Err("файл не открыт".into());
        };
        let path = Self::path_of(open);
        let src = std::fs::read_to_string(&path)
            .map_err(|e| format!("Не прочитать {}: {e}", path.display()))?;
        f(&src)
    }

    /// Записать новый текст файла открытого экрана (прежний — в «Отменить») и перечитать.
    pub(super) fn write(&mut self, label: &str, text: String) -> Result<(), String> {
        if self.theme_table() {
            return Err(TABLE_NOTE.into());
        }
        self.put(label, text)
    }

    /// Записать текст файла видимой вкладки как он есть (с шагом «Отменить»).
    pub(super) fn put(&mut self, label: &str, text: String) -> Result<(), String> {
        let Some(open) = self.open.as_mut() else {
            return Err("файл не открыт".into());
        };
        let path = Self::path_of(open);
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        if old == text {
            return Ok(());
        }
        crate::editor::disk::write_soon(&path, &text)
            .map_err(|e| format!("Не записать {}: {e}", path.display()))?;
        open.steps.push(label, old);
        self.reload();
        Ok(())
    }

    /// Библиотека значков (Зн.3): поставить значок `name` выбранному блоку — значку
    /// `Icon` или кнопке. Ответ — словами, кому поставили; ошибка — почему нет.
    pub(crate) fn put_icon(
        &mut self,
        name: &str,
        look: Option<&crate::editor::icon_library::IconLook>,
    ) -> Result<String, String> {
        let open = self
            .open
            .as_ref()
            .ok_or("Откройте экран во вкладке «Интерфейс» и выберите значок или кнопку")?;
        let screen = open
            .screen
            .as_ref()
            .ok_or("Экран не прочитан: в файле ошибка")?;
        let el = open
            .selected
            .as_ref()
            .and_then(|p| screen.element(p))
            .ok_or("Во «Интерфейсе» не выбран блок: выберите значок или кнопку")?;
        let quoted = reyvec_ui::edit::quote(name);
        let (edits, what) = match el.type_name.as_str() {
            // Значку — и настройки из библиотеки (Зн.5): размер, толщина, цвет.
            "Icon" => {
                let mut edits = vec![Edit::First(quoted)];
                if let Some(l) = look {
                    edits.push(Edit::Set("size", reyvec_ui::edit::number(l.size.round())));
                    let file = name.starts_with(crate::editor::icon_collection::PREFIX)
                        || screen_icon_file(Some(open.dir.as_path()), name);
                    if !file {
                        edits.push(Edit::Set("weight", l.weight.to_owned()));
                    }
                    if let Some([r, g, b]) = l.color {
                        edits.push(Edit::Set("color", format!("#{r:02X}{g:02X}{b:02X}")));
                    }
                }
                (edits, "значку")
            }
            // У кнопки размер и цвет общие с надписью: только значок.
            "Button" => (
                vec![Edit::Arg("icon", Some(quoted))],
                match look {
                    Some(l) if *l != Default::default() => {
                        "кнопке. Размер, толщина и цвет из библиотеки не перешли: у кнопки они \
                         общие с надписью"
                    }
                    _ => "кнопке",
                },
            ),
            other => {
                return Err(format!(
                    "Выбран блок {other}: значок ставится только значку (Icon) или кнопке"
                ));
            }
        };
        let pos = el.pos;
        self.apply_many(&edits, pos);
        Ok(what.to_owned())
    }

    /// Записать правку выбранного блока в файл и сразу перечитать его.
    pub(super) fn apply(&mut self, edit: &Edit, pos: reyvec_ui::Pos) {
        self.apply_many(std::slice::from_ref(edit), pos);
    }

    /// Правка из панели справа (раунд 10): если выбрано несколько блоков того же вида,
    /// что и главный, оформление (модификаторы, состояния) ставится всем одной записью
    /// файла и одним шагом «Отменить». Текст, значения и действия — только главному.
    pub(super) fn apply_chosen(&mut self, edit: &Edit, pos: reyvec_ui::Pos) {
        let look = matches!(
            edit,
            Edit::Set(..)
                | Edit::Remove(_)
                | Edit::StateSet(..)
                | Edit::StateRemove(..)
                | Edit::StateRename(..)
                | Edit::StateDrop(_)
        );
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let others: Vec<reyvec_ui::Pos> = match (look && !open.table, open.screen.as_ref()) {
            (true, Some(screen)) => {
                let kind = open
                    .selected
                    .as_ref()
                    .and_then(|p| screen.element(p))
                    .map(|e| e.type_name.clone());
                open.also
                    .iter()
                    .filter_map(|p| screen.element(p))
                    .filter(|e| Some(&e.type_name) == kind.as_ref() && e.pos.file == 0)
                    .map(|e| e.pos)
                    .filter(|p| *p != pos)
                    .collect()
            }
            _ => Vec::new(),
        };
        if others.is_empty() || pos.file != 0 {
            self.apply(edit, pos);
            return;
        }
        let path = Self::path_of(open);
        let src = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                open.note = Some(format!("Не прочитать {}: {e}", path.display()));
                return;
            }
        };
        // С конца файла к началу: правка ниже не сдвигает места блоков выше.
        let mut all: Vec<reyvec_ui::Pos> = std::iter::once(pos).chain(others).collect();
        all.sort_by_key(|p| std::cmp::Reverse((p.line, p.column)));
        all.dedup();
        let mut out = src.clone();
        for p in &all {
            match edit_text(&out, std::slice::from_ref(edit), *p) {
                Ok(t) => out = t,
                Err(e) => {
                    open.note = Some(e);
                    return;
                }
            }
        }
        if out == src {
            return;
        }
        match crate::editor::disk::write_soon(&path, &out) {
            Ok(()) => {
                open.steps
                    .push(format!("{} ({} блока)", edit_label(edit), all.len()), src);
                open.note = None;
                self.reload();
            }
            Err(e) => open.note = Some(format!("Не записать {}: {e}", path.display())),
        }
    }

    /// Несколько правок одного блока одной записью файла (и одним шагом «Отменить»).
    pub(super) fn apply_many(&mut self, edits: &[Edit], pos: reyvec_ui::Pos) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        if pos.file != 0 {
            open.note = Some("Блок из другого файла: его правят там".into());
            return;
        }
        let path = Self::path_of(open);
        if open.table {
            // Таблица темы (И.14д2): правка выбранного блока — в базовый стиль его вида.
            let screen = open.screen.as_ref();
            let kind = open
                .selected
                .as_ref()
                .and_then(|p| screen?.element(p))
                .map(|el| el.type_name.clone());
            let theme = screen.and_then(|s| s.theme()).map(str::to_owned);
            let Some(kind) = kind else {
                open.note = Some(TABLE_NOTE.into());
                return;
            };
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            match super::theme_table::edit_base(&src, theme.as_deref(), &kind, edits) {
                Ok(out) => {
                    let label = edits
                        .first()
                        .map_or_else(|| "стиль темы".into(), edit_label);
                    if let Err(e) = self.put(&format!("{kind}: {label}"), out)
                        && let Some(o) = self.open.as_mut()
                    {
                        o.note = Some(e);
                    }
                }
                Err(e) => open.note = Some(e),
            }
            return;
        }
        let src = match std::fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => {
                open.note = Some(format!("Не прочитать {}: {e}", path.display()));
                return;
            }
        };
        let done = edit_text(&src, edits, pos);
        match done {
            Ok(out) if out == src => {}
            Ok(out) => match crate::editor::disk::write_soon(&path, &out) {
                Ok(()) => {
                    let label = edits
                        .first()
                        .map_or_else(|| "правка блока".into(), edit_label);
                    open.steps.push(label, src);
                    open.note = None;
                    self.reload();
                }
                Err(e) => open.note = Some(format!("Не записать {}: {e}", path.display())),
            },
            Err(e) => open.note = Some(e),
        }
    }

    /// Отменить (`back`) или повторить отменённое: нынешний текст файла уходит в другой
    /// список.
    pub(super) fn step_back(&mut self, back: bool) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let path = Self::path_of(open);
        let mut text = std::fs::read_to_string(&path).unwrap_or_default();
        let done = if back {
            open.steps.undo(&mut text)
        } else {
            open.steps.redo(&mut text)
        };
        if done.is_none() {
            return;
        }
        match crate::editor::disk::write_soon(&path, &text) {
            Ok(()) => self.reload(),
            Err(e) => {
                // Не записалось: шаг обратно в свой список.
                if back {
                    open.steps.redo(&mut text);
                } else {
                    open.steps.undo(&mut text);
                }
                open.note = Some(format!("Не записать {}: {e}", path.display()));
            }
        }
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в открытом экране (К.3б).
    pub(crate) fn history(&self) -> crate::editor::tool::Undo<'_> {
        let steps = self.open.as_ref().map(|o| &o.steps);
        crate::editor::tool::Undo {
            undo: steps.and_then(Steps::undo_label),
            redo: steps.and_then(Steps::redo_label),
        }
    }

    /// Отменить (`back`) или вернуть правку экрана — из меню «Правка».
    pub(crate) fn step(&mut self, back: bool) {
        if self.live.is_none() {
            self.step_back(back);
        }
    }

    /// Клавиши правки экрана (И.11м): Ctrl+Z, Ctrl+Y (Ctrl+Shift+Z), Delete, Ctrl+D.
    pub(crate) fn shortcut(&mut self, undo: bool, redo: bool, delete: bool, copy: bool) {
        if self.live.is_some() {
            return;
        }
        if undo {
            self.step_back(true);
        } else if redo {
            self.step_back(false);
        }
        // Несколько выбранных (И.13и) — одним шагом отмены.
        if (delete || copy) && self.open.as_ref().is_some_and(|o| !o.also.is_empty()) {
            self.remove_or_copy_chosen(delete);
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(path) = open.selected.clone() else {
            return;
        };
        if path.is_empty()
            || inside_button(screen, &path)
            || screen.element(&path).is_none_or(|e| e.pos.file != 0)
        {
            return;
        }
        if delete {
            self.run(vec![Op::Remove(path)]);
        } else if copy {
            self.run(vec![Op::Duplicate(path)]);
        }
    }
}

/// Свой значок экрана — картинка `ui/icons/<имя>.svg`: толщина у него не меняется.
fn screen_icon_file(ui_dir: Option<&std::path::Path>, name: &str) -> bool {
    reyvec_icons::Set::of(name) == reyvec_icons::Set::Lucide
        && ui_dir.is_some_and(|d| d.join(format!("icons/{name}.svg")).is_file())
}
