//! Открытые вкладки файлов и экранов, перечитывание с диска.

use super::*;

impl UiScreens {
    /// Заранее, в своём потоке, разобрать экраны папки `ui/` проекта: буквы их текстов
    /// готовятся один раз на всю программу (это самое долгое), и переход на «Интерфейс»
    /// потом не подвисает.
    pub(crate) fn warm(&mut self, project: Option<&Path>) {
        let Some(project) = project else {
            return;
        };
        if self.warmed.as_deref() == Some(project) {
            return;
        }
        self.warmed = Some(project.to_path_buf());
        let dir = project.join("ui");
        let _ = std::thread::Builder::new()
            .name("ui-warm".into())
            .spawn(move || {
                let Ok(list) = std::fs::read_dir(&dir) else {
                    return;
                };
                let mut files: Vec<String> = list
                    .filter_map(|e| e.ok())
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .filter(|n| n.ends_with(".rui"))
                    .collect();
                files.sort();
                for f in files {
                    let _ = load(&dir, &f);
                }
            });
    }

    /// Папка проекта; файлы и открытый экран перечитываются, если поменялись.
    /// Текст экрана в «Текстовом» режиме набран, но не записан (с ошибкой он не пишется):
    /// имя файла.
    pub(crate) fn unsaved_text(&self) -> Option<String> {
        self.text
            .as_ref()
            .filter(|t| t.dirty())
            .map(|t| crate::editor::project_files::file_name(&t.path))
    }

    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let dir = project.map(|p| p.join("ui"));
        if dir != self.dir {
            self.dir = dir;
            self.project = project.map(Path::to_path_buf);
            self.sample = project.map(sample::Sample::load).unwrap_or_default();
            self.sample_found = None;
            self.open = None;
            self.parked.clear();
            self.order.clear();
            self.started = false;
            self.dialog = None;
            self.checked = None;
        }
        if let Some(open) = self.open.as_mut()
            && open
                .pending
                .as_ref()
                .is_some_and(|(.., t)| t.elapsed() >= SETTLE)
            && let Some((edit, pos, _)) = open.pending.take()
        {
            self.apply_chosen(&edit, pos);
        }
        if self.checked.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.checked = Some(Instant::now());
        self.files = self.dir.as_deref().map(rui_files).unwrap_or_default();
        if !self.started
            && self.open.is_none()
            && let Some(first) = self.files.first().cloned()
        {
            self.started = true;
            self.open_file(&first);
        }
        // Файлы, которые экран дочитал уже при рисовании (свой эффект букв `{fx=…}`,
        // картинки и значки из реплик), — тоже под слежкой: иначе их правка не видна
        // до перезапуска (проверки на ПК, А.11).
        if let Some(o) = self.open.as_mut()
            && let Some(screen) = &o.screen
        {
            for f in screen.files() {
                if !o.watched.iter().any(|(p, _)| p == f) {
                    o.watched.push((f.clone(), modified(f)));
                }
            }
        }
        let changed = self.open.as_ref().is_some_and(|o| {
            o.watched
                .iter()
                .any(|(p, at)| modified(p).is_some_and(|m| Some(m) != *at))
        });
        if changed {
            self.reload();
        }
    }

    /// Открыть файл папки `ui/` во вкладке.
    pub(super) fn open_file(&mut self, file: &str) {
        if let Some(dir) = self.dir.clone() {
            self.open_at(&dir, file);
        }
    }

    /// Открытый экран — ссылкой (К.4).
    pub(crate) fn here(&self) -> Option<Link> {
        self.open.as_ref().map(|o| Link::file(Self::path_of(o)))
    }

    /// Открыть файл экрана по ссылке (файл из папки `ui/` проекта или движка).
    pub(crate) fn open_link(&mut self, link: &Link) -> bool {
        let (Some(dir), Some(file)) = (link.file.parent(), link.file.file_name()) else {
            return false;
        };
        match link.file.extension().and_then(|e| e.to_str()) {
            // Экраны и темы (тема — таблицей, И.14д) — во вкладке.
            Some("rui" | "ruit") => {}
            // Файл стилей — текстом (И.14г).
            Some("ruis") => {
                self.set_mode(Mode::Text);
                match RuiText::open(&link.file) {
                    Ok(t) => self.text = Some(t),
                    Err(e) => {
                        if let Some(o) = self.open.as_mut() {
                            o.note = Some(e);
                        }
                    }
                }
                return true;
            }
            _ => return false,
        }
        self.open_at(dir, &file.to_string_lossy());
        true
    }

    /// Путь файла вкладки.
    pub(super) fn path_of(o: &Open) -> PathBuf {
        o.dir.join(&o.file)
    }

    /// Открыть файл `dir/file` во вкладке: уже открытый становится видимым, новый
    /// встаёт последней вкладкой.
    pub(super) fn open_at(&mut self, dir: &Path, file: &str) {
        let path = dir.join(file);
        if self.open.as_ref().is_some_and(|o| Self::path_of(o) == path) {
            return;
        }
        self.started = true;
        if let Some(o) = self.parked.iter().find(|o| Self::path_of(o) == path) {
            let id = o.id;
            self.activate(id);
            return;
        }
        self.new_tab(dir, file);
    }

    /// Экран `screen` файла `dir/file` в своей вкладке: уже открытая с ним становится
    /// видимой, иначе — новая вкладка (И.11н, «открыть все экраны во вкладках»).
    pub(super) fn open_screen_tab(&mut self, dir: &Path, file: &str, screen: &str) {
        let path = dir.join(file);
        let shows = |o: &Open| {
            Self::path_of(o) == path && o.screen.as_ref().is_some_and(|s| s.current() == screen)
        };
        self.started = true;
        if self.open.as_ref().is_some_and(shows) {
            return;
        }
        if let Some(o) = self.parked.iter().find(|o| shows(o)) {
            let id = o.id;
            self.activate(id);
            return;
        }
        self.new_tab(dir, file);
        self.show_screen(screen);
    }

    /// Сделать видимой вкладку `id`.
    pub(super) fn activate(&mut self, id: u64) {
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            return;
        }
        let Some(i) = self.parked.iter().position(|o| o.id == id) else {
            return;
        };
        let next = self.parked.remove(i);
        if let Some(now) = self.open.replace(next) {
            self.parked.push(now);
        }
        self.reload();
    }

    /// Новая последняя вкладка с файлом `dir/file`.
    pub(super) fn new_tab(&mut self, dir: &Path, file: &str) {
        if let Some(now) = self.open.take() {
            self.parked.push(now);
        }
        let id = self.next_tab;
        self.next_tab += 1;
        self.order.push(id);
        self.open = Some(Open {
            id,
            dir: dir.to_path_buf(),
            file: file.to_owned(),
            screen: None,
            error: None,
            watched: Vec::new(),
            key: 0,
            selected: None,
            also: Vec::new(),
            anchor: None,
            marquee: Default::default(),
            hovered: None,
            closed: HashSet::new(),
            drawn: None,
            pending: None,
            steps: Steps::new(UNDO),
            typing: None,
            text_pick: None,
            typing_icon: None,
            icon_pick: None,
            typing_arg: None,
            src: String::new(),
            note: None,
            functions: None,
            gaps: Vec::new(),
            size: None,
            settled: false,
            hidden: HashSet::new(),
            locked: HashSet::new(),
            renaming: None,
            flash: None,
            table: false,
            grab: None,
            lens: lens::Lens::default(),
            lens_to: None,
            lens_for: None,
            refocus: 0,
            refocus_at: None,
            ppp: 1.0,
            free_drag: None,
        });
        self.reload();
        self.modernize_open();
    }

    /// Старые слова языка (Ст.6: `.font(30)`, `layer Hud`, `.layer(menu)`) в файле
    /// открытой вкладки и в подключённых к нему файлах — переписать по-новому. Экран от
    /// этого не меняется; заметка вкладки говорит, сколько слов заменено. Делается при
    /// открытии вкладки, а не на каждое перечитывание: текст, который сейчас печатают,
    /// не трогается.
    pub(super) fn modernize_open(&mut self) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let mut files = vec![Self::path_of(open)];
        if let Some(s) = &open.screen {
            files.extend(s.files().iter().cloned());
        }
        let mut n = 0;
        for f in files {
            let rui = f
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "rui" | "ruit" | "ruis"));
            if !rui {
                continue;
            }
            let Ok(src) = std::fs::read_to_string(&f) else {
                continue;
            };
            if let Some((out, k)) = reyvec_ui::lexicon::modernize(&src)
                && crate::editor::disk::write(&f, out).is_ok()
            {
                n += k;
            }
        }
        if n == 0 {
            return;
        }
        self.reload();
        if let Some(o) = self.open.as_mut() {
            o.note = Some(format!(
                "Обновил старые слова языка в файле ({n}): .font(30) → .text_size(30), layer → overlay, .layer(…) → .tier(…)"
            ));
        }
    }

    /// Закрыть вкладку `id`: видимой становится соседняя.
    pub(super) fn close(&mut self, id: u64) {
        let Some(i) = self.order.iter().position(|t| *t == id) else {
            return;
        };
        self.order.remove(i);
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            self.open = None;
            if let Some(next) = self.order.get(i.min(self.order.len().saturating_sub(1)))
                && let Some(k) = self.parked.iter().position(|o| o.id == *next)
            {
                self.open = Some(self.parked.remove(k));
                self.reload();
            }
        } else {
            self.parked.retain(|o| o.id != id);
        }
    }

    /// Вкладки по порядку: номер, файл и экран, который в ней виден.
    pub(super) fn tab_list(&self) -> Vec<(u64, PathBuf, Option<String>)> {
        self.order
            .iter()
            .filter_map(|id| {
                let o = self.open.iter().chain(&self.parked).find(|o| o.id == *id)?;
                let screen = o.screen.as_ref().map(|s| s.current().to_owned());
                Some((*id, Self::path_of(o), screen))
            })
            .collect()
    }

    /// Открыт ли файл `path` хоть в одной вкладке.
    pub(super) fn is_open(&self, path: &Path) -> bool {
        self.open
            .iter()
            .chain(&self.parked)
            .any(|o| Self::path_of(o) == path)
    }

    /// Разобрать файл заново: экран, выбранный в нём, тема и язык сохраняются.
    pub(super) fn reload(&mut self) {
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let (dir, file) = (open.dir.clone(), open.file.clone());
        let file = file.as_str();
        open.key = open.key.wrapping_add(1);
        let main = dir.join(file);
        open.src = std::fs::read_to_string(&main).unwrap_or_default();
        open.table = theme_table::is_theme_file(&main);
        match load_over(&dir, file, None, open.screen.as_mut()) {
            Ok((mut screen, langs, gaps)) => {
                open.gaps = gaps;
                open.functions = folder_functions(&dir);
                if let Some(old) = &open.screen {
                    let name = old.current().to_owned();
                    screen.show(&name);
                }
                open.watched = screen
                    .files()
                    .iter()
                    .cloned()
                    .chain(langs)
                    .map(|p| {
                        let at = modified(&p);
                        (p, at)
                    })
                    .collect();
                if open
                    .selected
                    .as_ref()
                    .is_some_and(|p| screen.element(p).is_none())
                {
                    open.selected = None;
                }
                open.also.retain(|p| screen.element(p).is_some());
                open.hidden.retain(|p| screen.element(p).is_some());
                open.locked.retain(|p| screen.element(p).is_some());
                open.screen = Some(screen);
                open.error = None;
            }
            Err(e) => {
                if open.watched.is_empty() {
                    open.watched.push((main.clone(), modified(&main)));
                }
                for (path, at) in &mut open.watched {
                    *at = modified(path);
                }
                open.error = Some(e);
            }
        }
        // Текст файла в текстовом режиме — каким файл стал (если своих правок нет); текст
        // экрана другого файла сменяется текстом видимой вкладки.
        let active = self.open.as_ref().map(Self::path_of);
        if self.mode == Mode::Text
            && let Some(p) = active
            && let Some(t) = self.text.as_ref()
            && t.path != p
            && !t.dirty()
            && has_screen(&t.path)
        {
            self.text = RuiText::open(&p).ok();
        }
        if let Some(t) = self.text.as_mut() {
            t.follow_file();
        }
    }

    /// Фон окна просмотра для видеокарты: ровный цвет или `None` — уровень позади.
    pub(crate) fn backdrop(&self) -> Option<[f32; 4]> {
        (!self.level_behind).then_some(BACKDROP)
    }

    /// Вкладки открытых файлов над экраном и рамка экрана в `full`: возвращает
    /// прямоугольник, где движок рисует экран. Поля вокруг рамки закрашены.
    pub(crate) fn frame_rect(&mut self, ui: &mut Ui, full: Rect) -> Rect {
        let bar = Rect::from_min_size(full.min, vec2(full.width(), BAR_HEIGHT));
        let mut area = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
        if self.mode == Mode::Text {
            area = self.text_panes(ui, area);
        }
        // Инструменты стоят под холстом, а не поверх: иначе не видно низ экрана игры.
        self.tools = None;
        if matches!(self.mode, Mode::Visual | Mode::Motion)
            && self.live.is_none()
            && self.open.as_ref().is_some_and(|o| o.screen.is_some())
        {
            let top = area.bottom() - TOOLS_HEIGHT;
            let strip = Rect::from_min_max(pos2(area.left(), top), area.max);
            area.max.y = top;
            let p = ui.painter();
            p.rect_filled(strip, 0, PANEL);
            p.hline(
                strip.x_range(),
                strip.top() + 0.5,
                Stroke::new(LINE, BORDER),
            );
            self.tools = Some(strip);
        }
        let rect = fit(area.shrink(GAP_L), self.frame_size()).unwrap_or(area);
        let painter = ui.painter();
        painter.rect_filled(bar, 0, PANEL);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(LINE, BORDER));
        // Поля вокруг рамки: движок рисует только в рамке, остальное — фон редактора.
        for side in margins(area, rect) {
            painter.rect_filled(side, 0, BG);
        }
        if rect != area {
            painter.rect_stroke(
                rect,
                0,
                Stroke::new(LINE, BORDER_STRONG),
                StrokeKind::Outside,
            );
        }
        self.file_tabs(ui, bar);
        self.shown = Some(rect);
        rect
    }

    /// Рамка экрана в прошлом кадре.
    pub(crate) fn shown_rect(&self) -> Option<Rect> {
        self.shown
    }

    /// Открыт текстовый режим: правой панели нет, её место у быстрых панелей (И.14б).
    pub(crate) fn text_mode(&self) -> bool {
        self.mode == Mode::Text
    }
}
