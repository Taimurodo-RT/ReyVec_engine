//! Действия с файлами из проводника: перенос, переименование, удаление, вставка, создание, отмена и повтор.

use super::*;

impl Explorer {
    pub(super) fn say(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.out
            .push(Out::Log(if error { BAD } else { TEXT_DIM }, text.clone()));
        self.note = Some((text, error));
    }

    /// Запомнить сделанное для отмены и перечитать папки.
    pub(super) fn did(&mut self, done: Done) {
        self.redo.clear();
        self.remember(done);
    }

    /// Запомнить для отмены, не трогая повтор.
    pub(super) fn remember(&mut self, done: Done) {
        let label = done_label(&done);
        self.remember_as(label, done);
    }

    pub(super) fn remember_as(&mut self, label: String, done: Done) {
        if let Done::Moved { moves, .. } = &done {
            self.thumbs.forget();
            if let Some(project) = self.project.clone() {
                self.quick.follow(&project, moves);
            }
        }
        self.undo.push((label, done));
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.out.push(Out::FilesChanged);
        self.refresh();
    }

    /// Нельзя трогать: открыто в редакторе или папка проекта.
    pub(super) fn blocked(&self, paths: &[PathBuf], busy: &Busy) -> Option<String> {
        for p in paths {
            if self.in_shelf(p) {
                return Some(shelf::READ_ONLY.into());
            }
            if self.is_fixed(p) {
                return Some(format!(
                    "Папку «{}» проекта не переименовать и не удалить",
                    pf::file_name(p)
                ));
            }
            if let Some(scene) = busy.scene
                && (p == scene || pf::inside(scene, p))
            {
                return Some(format!(
                    "Сцена «{}» открыта в «Мире»: сначала откройте другую",
                    pf::file_name(scene)
                ));
            }
        }
        None
    }

    /// Переписывание ссылок не должно задеть сцену с несохранёнными правками.
    pub(super) fn refs_blocked(&self, moves: &[(PathBuf, PathBuf)], busy: &Busy) -> Option<String> {
        let (Some(project), Some(scene)) = (&self.project, busy.scene) else {
            return None;
        };
        if !busy.scene_dirty {
            return None;
        }
        let touches = pf::plan_refs(project, moves)
            .iter()
            .any(|e| e.file == scene);
        touches.then(|| {
            format!(
                "В сцене «{}» есть ссылки на эти файлы и несохранённые правки: сначала Ctrl+S в «Мире»",
                pf::file_name(scene)
            )
        })
    }

    pub(super) fn move_into(&mut self, items: Vec<PathBuf>, dir: &Path, busy: &Busy) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.is_root(dir) {
            return self.say(
                "Прямо в «Проект» класть нельзя: только в scenes или assets",
                true,
            );
        }
        if self.in_shelf(dir) {
            return self.say(shelf::READ_ONLY, true);
        }
        // Из «Движка» не переносят, а копируют в проект.
        if !items.is_empty() && items.iter().all(|p| self.in_shelf(p)) {
            return self.copy_items_into(items, dir.to_path_buf());
        }
        let moves: Vec<(PathBuf, PathBuf)> = items
            .into_iter()
            .filter(|p| p.parent() != Some(dir))
            .map(|p| {
                let to = dir.join(pf::file_name(&p));
                (p, to)
            })
            .collect();
        if moves.is_empty() {
            return;
        }
        let from: Vec<PathBuf> = moves.iter().map(|(f, _)| f.clone()).collect();
        if let Some(why) = self
            .blocked(&from, busy)
            .or_else(|| self.refs_blocked(&moves, busy))
        {
            return self.say(why, true);
        }
        let n = moves.len();
        let to: Vec<PathBuf> = moves.iter().map(|(_, t)| t.clone()).collect();
        let unfixed = pf::unfixed_refs(&project, &moves);
        match pf::move_all(&project, moves) {
            Ok(done) => {
                let refs = match &done {
                    Done::Moved { refs, .. } => refs.len(),
                    _ => 0,
                };
                self.did(done);
                self.say(moved_note(n, &pf::file_name(dir), refs), false);
                self.warn_unfixed(&unfixed);
                if dir == self.dir {
                    self.selected = to;
                }
            }
            Err(e) => self.say(e, true),
        }
    }

    /// Ссылки в скриптах и экранах перенос не правит (К.4в): назвать их в консоли
    /// строками «файл:строка», чтобы поправить руками.
    fn warn_unfixed(&mut self, unfixed: &[(PathBuf, usize)]) {
        if unfixed.is_empty() {
            return;
        }
        let places: Vec<String> = unfixed
            .iter()
            .map(|(f, line)| {
                let rel = self.rel(f).unwrap_or_else(|| pf::file_name(f));
                format!("{rel}:{line}")
            })
            .collect();
        self.say(
            format!(
                "Пути в скриптах и экранах не правятся сами, поправьте руками: {}",
                places.join(", ")
            ),
            true,
        );
    }

    pub(super) fn rename(&mut self, path: PathBuf, name: String, busy: &Busy) {
        let name = name.trim().to_owned();
        if name == pf::file_name(&path) {
            return;
        }
        if let Err(e) = pf::check_name(&name) {
            return self.say(e, true);
        }
        let Some(project) = self.project.clone() else {
            return;
        };
        let to = path.with_file_name(&name);
        let moves = vec![(path.clone(), to.clone())];
        if let Some(why) = self
            .blocked(std::slice::from_ref(&path), busy)
            .or_else(|| self.refs_blocked(&moves, busy))
        {
            return self.say(why, true);
        }
        let unfixed = pf::unfixed_refs(&project, &moves);
        match pf::move_all(&project, moves) {
            Ok(done) => {
                let refs = match &done {
                    Done::Moved { refs, .. } => refs.len(),
                    _ => 0,
                };
                self.did(done);
                let mut note = format!("Переименовано в «{name}»");
                if refs > 0 {
                    note.push_str(&format!(", ссылки исправлены в {}", files_word(refs)));
                }
                self.say(note, false);
                self.warn_unfixed(&unfixed);
                self.selected = vec![to.clone()];
                self.anchor = Some(to);
            }
            Err(e) => self.say(e, true),
        }
    }

    pub(super) fn delete(&mut self, busy: &Busy) {
        let items = self.selected.clone();
        self.delete_items(items, busy);
    }

    pub(super) fn delete_items(&mut self, items: Vec<PathBuf>, busy: &Busy) {
        if items.is_empty() {
            return;
        }
        if let Some(why) = self.blocked(&items, busy) {
            return self.say(why, true);
        }
        let Some(project) = self.project.clone() else {
            return;
        };
        // Удалённое, на которое ссылаются сцены, сломает их: предупредить словами. Из
        // общего указателя ссылок: обход всего проекта здесь останавливал окно.
        let used = refs_from_outside(&project, &items);
        match pf::trash(&project, &items) {
            Ok(done) => {
                self.did(done);
                let mut note = format!("Удалено: {} (Ctrl+Z вернёт)", things_word(items.len()));
                if used > 0 {
                    note.push_str(&format!(
                        ". Внимание: на удалённое ссылаются {}",
                        files_word(used)
                    ));
                }
                self.say(note, used > 0);
                self.selected.clear();
            }
            Err(e) => self.say(e, true),
        }
    }

    pub(super) fn paste(&mut self, busy: &Busy) {
        self.paste_into(self.dir.clone(), busy);
    }

    pub(super) fn paste_into(&mut self, dir: PathBuf, busy: &Busy) {
        let Some((items, cut)) = self.clipboard.clone() else {
            return;
        };
        if self.is_root(&dir) {
            return self.say(
                "Прямо в «Проект» класть нельзя: откройте scenes или assets",
                true,
            );
        }
        if self.in_shelf(&dir) {
            return self.say(shelf::READ_ONLY, true);
        }
        if cut {
            self.move_into(items, &dir, busy);
            self.clipboard = None;
            return;
        }
        self.copy_items_into(items, dir);
    }

    /// Скопировать в папку проекта (вставка из буфера, перетаскивание из «Движка»).
    pub(super) fn copy_items_into(&mut self, items: Vec<PathBuf>, dir: PathBuf) {
        let Some(project) = self.project.clone() else {
            return;
        };
        match pf::copy_into(&project, &dir, &items) {
            Ok(done) => {
                if let Done::Created(made) = &done {
                    self.selected = made.clone();
                }
                self.did(done);
                self.say(format!("Скопировано: {}", things_word(items.len())), false);
            }
            Err(e) => self.say(e, true),
        }
    }

    /// Открыть окно «Создать» для папки `dir`.
    pub(crate) fn ask_create(&mut self, dir: PathBuf, kind: NewKind) {
        if self.in_shelf(&dir) {
            return self.say(shelf::READ_ONLY, true);
        }
        self.renaming = None;
        self.creating = Some(Creating {
            dir,
            name: kind.stem().to_owned(),
            kind,
            touched: false,
            first: true,
            error: None,
        });
    }

    /// Создать из окна: имя без окончания и вид. Ошибка — что сказать в окне.
    pub(super) fn create_named(
        &mut self,
        dir: &Path,
        stem: &str,
        kind: NewKind,
    ) -> Result<(), String> {
        let name = format!("{}{}", stem.trim(), kind.ext());
        pf::check_name(&name)?;
        // Из корня «Проекта» — в стандартную папку своего вида (скрипт в `scenes/scripts`).
        let routed;
        let dir = match self.project.clone().filter(|_| self.is_root(dir)) {
            Some(project) => {
                routed = project.join(super::super::project::home_for(
                    &name,
                    kind == NewKind::Folder,
                ));
                std::fs::create_dir_all(&routed)
                    .map_err(|e| format!("Папка «{}» не создаётся: {e}", pf::file_name(&routed)))?;
                routed.as_path()
            }
            None => dir,
        };
        if dir.join(&name).exists() {
            return Err(format!("В «{}» уже есть «{name}»", pf::file_name(dir)));
        }
        let (done, path) = pf::create(dir, &name, kind.text())?;
        self.did(done);
        self.search.clear();
        if dir != self.dir {
            self.go(dir.to_path_buf());
        }
        self.selected = vec![path.clone()];
        self.anchor = Some(path);
        self.scroll_to = true;
        self.say(format!("Создано: «{name}»"), false);
        Ok(())
    }

    /// Повторить отменённое (Ctrl+Y).
    pub(super) fn redo(&mut self) {
        let (Some((label, again)), Some(project)) = (self.redo.pop(), self.project.clone()) else {
            return self.say("Повторять нечего", false);
        };
        match pf::redo(&project, again) {
            Ok(done) => {
                let select = match &done {
                    Done::Moved { moves, .. } => moves.iter().map(|(_, t)| t.clone()).collect(),
                    Done::Created(paths) => paths.clone(),
                    Done::Trashed(_) => Vec::new(),
                    Done::Swapped { made, .. } => made.clone(),
                };
                self.remember_as(label.clone(), done);
                self.say(format!("Повторено: {label}"), false);
                self.show(select);
                self.out.push(Out::FilesChanged);
                self.refresh();
            }
            Err(e) => self.say(e, true),
        }
    }

    /// Открыть папку первого из путей и выбрать их.
    pub(super) fn show(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.close_bin();
        if let Some(dir) = paths[0].parent()
            && dir != self.dir
        {
            self.go(dir.to_path_buf());
        }
        self.selected = paths;
        self.scroll_to = true;
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y (для меню «Правка», К.3б).
    pub(crate) fn history(&self) -> super::super::tool::Undo<'_> {
        super::super::tool::Undo {
            undo: self.undo.last().map(|(l, _)| l.as_str()),
            redo: self.redo.last().map(|(l, _)| l.as_str()),
        }
    }

    /// Отменить (`back`) или повторить — из меню «Правка».
    pub(crate) fn step_history(&mut self, back: bool) {
        if back { self.undo() } else { self.redo() }
    }

    pub(super) fn undo(&mut self) {
        let (Some((label, done)), Some(project)) = (self.undo.pop(), self.project.clone()) else {
            return self.say("Отменять нечего", false);
        };
        match pf::undo(&project, done) {
            Ok((back, again)) => {
                self.say(format!("Отменено: {label}"), false);
                self.redo.push((label, again));
                self.show(back);
                self.out.push(Out::FilesChanged);
                self.refresh();
            }
            Err(e) => self.say(e, true),
        }
    }
}

/// Сколько файлов вне `items` ссылается на них (по готовому указателю ссылок; пока он
/// собирается — 0, предупреждения нет).
pub(super) fn refs_from_outside(project: &Path, items: &[PathBuf]) -> usize {
    let Some(index) = crate::editor::refs::current(project) else {
        return 0;
    };
    let mut files: Vec<PathBuf> = items
        .iter()
        .flat_map(|p| index.users_of(p))
        .map(|u| u.file)
        .filter(|f| !items.iter().any(|i| f == i || pf::inside(f, i)))
        .collect();
    files.sort();
    files.dedup();
    files.len()
}
