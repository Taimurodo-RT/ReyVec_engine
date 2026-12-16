//! Левая панель «Экран»: строка значков, библиотека блоков, дерево; «Отладчик экрана».

use super::*;

impl UiScreens {
    /// Проблемы открытого экрана для «Отладчика экрана».
    pub(super) fn problems(&self) -> Vec<crate::editor::ui_screens::debug::Problem> {
        let Some(open) = self.open.as_ref() else {
            return Vec::new();
        };
        let facts = crate::editor::ui_screens::debug::Facts {
            error: open.error.as_deref(),
            functions: open.functions.as_deref(),
            gaps: &open.gaps,
            size: open.size,
            settled: open.settled,
        };
        let mut out = crate::editor::ui_screens::debug::check(open.screen.as_ref(), &facts);
        // Ст.5: пути данных, которых игра не даёт.
        if let Some(screen) = open.screen.as_ref() {
            for (pos, m) in screen.data_problems(&data_schema(&open.dir)) {
                out.push(crate::editor::ui_screens::debug::Problem {
                    level: crate::editor::ui_screens::debug::Level::Warn,
                    text: format!("Данные, строка {}: {m}", pos.line),
                    path: None,
                });
            }
        }
        // ЛЭ.7: имена обработчиков скрипта экрана против блоков `.id(…)` и экранов.
        if let Some(screen) = open.screen.as_ref()
            && let Some(script) = screen.script()
        {
            let root = self.project.clone().unwrap_or_else(|| open.dir.clone());
            let handlers = script_handlers(&root.join(script));
            let handlers: Vec<(&str, String)> = handlers
                .iter()
                .map(|(k, n)| (k.as_str(), n.clone()))
                .collect();
            for m in screen.facts().check_handlers(&handlers) {
                out.push(crate::editor::ui_screens::debug::Problem {
                    level: crate::editor::ui_screens::debug::Level::Warn,
                    text: format!("Скрипт {script}: {m}"),
                    path: None,
                });
            }
        }
        out
    }

    /// Сколько проблем у открытого экрана (число на вкладке отладчика).
    pub(crate) fn problem_count(&self) -> usize {
        self.problems().len()
    }

    /// Нижняя вкладка «Отладчик экрана»: проблемы открытого экрана; щелчок по строке
    /// выбирает блок.
    pub(crate) fn debugger(&mut self, ui: &mut Ui) {
        use crate::editor::ui_screens::debug::Level;
        let found = self.problems();
        let Some(open) = self.open.as_mut() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        // Заготовка «упрощения для сборки» (2026-12-09): что можно запечь в картинку.
        if let Some(s) = open.screen.as_ref() {
            ui.label(
                RichText::new(bake_line(&s.bake_plan()))
                    .small()
                    .color(TEXT_DIM),
            )
            .on_hover_text(
                "Для финальной сборки неподвижные ветки экрана можно нарисовать один раз в \
                 картинку. Нельзя: данные игры, кнопки и состояния, движение, живой фон, \
                 ролик, прокрутка. Само запекание — позже, во вкладке «Сборка».",
            );
            ui.add_space(GAP_S);
        }
        if found.is_empty() {
            ui.label(RichText::new("Проблем не нашлось").color(GOOD));
            ui.label(
                RichText::new(
                    "Проверяется: кнопки без действия, переходы на несуществующие экраны, \
                     функции, которых нет в скриптах .luau рядом, тексты, что не влезли, \
                     блоки за краем окна игры, пробелы в переводах.",
                )
                .small()
                .color(MUTED),
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("ui-debug")
            .auto_shrink(false)
            .show(ui, |ui| {
                for p in &found {
                    let (mark, color) = match p.level {
                        Level::Error => ("Ошибка", BAD),
                        Level::Warn => ("Внимание", WARN),
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(mark).small().color(color));
                        let r = ui.selectable_label(
                            p.path.is_some() && open.selected == p.path,
                            p.text.as_str(),
                        );
                        if r.clicked()
                            && let Some(path) = &p.path
                        {
                            open.selected = Some(path.clone());
                            for n in 1..path.len() {
                                open.closed.remove(&path[..n]);
                            }
                        }
                    });
                }
            });
    }

    /// Значки в строке вкладки «Экран», справа: «Открыть» (файлы и экраны проекта),
    /// «Создать», «Импорт» и «Добавить блок» (библиотека).
    pub(crate) fn header(&mut self, ui: &mut Ui, strip: Rect) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let mut open_lib = None;
        let mut open_list = None;
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(strip.shrink2(vec2(GAP_S, 0.0)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let add = named_icon(
                    ui,
                    "plus",
                    SMALL_ICON + 4.0,
                    "Добавить блок",
                    "Библиотека блоков и готовых наборов",
                    self.open.as_ref().is_some_and(|o| o.screen.is_some()),
                );
                open_lib = Some(add);
                if named_icon(
                    ui,
                    "import",
                    SMALL_ICON + 4.0,
                    "Импорт",
                    "Перенести файлы экранов из другого проекта",
                    true,
                )
                .clicked()
                {
                    let at = project
                        .canonicalize()
                        .ok()
                        .and_then(|p| p.parent().map(Path::to_path_buf))
                        .unwrap_or_else(|| project.clone());
                    self.dialog = Some(Dialog::Import {
                        typed: at.display().to_string(),
                        at,
                        picked: Vec::new(),
                        note: None,
                    });
                }
                if named_icon(
                    ui,
                    "file-plus",
                    SMALL_ICON + 4.0,
                    "Создать",
                    "Новый экран: пустой холст или готовый экран из библиотеки",
                    true,
                )
                .clicked()
                {
                    self.dialog = Some(Dialog::Create {
                        name: free_name(&project.join(UI_FOLDER)),
                        folder: String::new(),
                        new_folder: false,
                        note: None,
                        template: None,
                    });
                }
                let r = named_icon(
                    ui,
                    "folder-open",
                    SMALL_ICON + 4.0,
                    "Открыть",
                    "Файлы экранов (.rui) этого проекта и экраны в них",
                    true,
                );
                if r.clicked() {
                    self.opener = Some(opener(&project, String::new(), None));
                }
                open_list = Some(r);
            },
        );
        // Библиотека открывается справа от панели, поверх экрана: блок из неё тащат и на
        // дерево, и прямо на экран.
        // «Открыть» — список под значком, а не окно посреди экрана.
        if let Some(r) = open_list {
            let done = egui::Popup::from_toggle_button_response(&r)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .align(egui::RectAlign::BOTTOM_END)
                .width(360.0)
                .show(|ui| self.open_menu(ui, &project))
                .is_some_and(|r| r.inner);
            if done {
                egui::Popup::close_id(ui.ctx(), egui::Popup::default_response_id(&r));
            }
        }
        if let Some(add) = open_lib {
            egui::Popup::from_toggle_button_response(&add)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .align(egui::RectAlign::RIGHT_START)
                .width(300.0)
                .show(|ui| self.library(ui));
        }
    }

    /// Библиотека: простые блоки и готовые наборы. Щелчок — внутрь выбранного или после
    /// него; можно перетащить на дерево или на экран.
    pub(super) fn library(&mut self, ui: &mut Ui) {
        let mut ops = Vec::new();
        let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
            return;
        };
        let selected = self.open.as_ref().and_then(|o| o.selected.clone());
        let target = default_place(screen, selected.as_deref());
        ui.label(
            RichText::new("Щелчок — внутрь выбранного или после него; можно перетащить")
                .small()
                .color(MUTED),
        );
        for (group, list) in [("Блоки", &LIBRARY[..]), ("Готовые", &READY[..])] {
            ui.add_space(GAP_M);
            ui.label(RichText::new(group).small().color(TEXT_DIM));
            ui.horizontal_wrapped(|ui| {
                for (name, hint, text) in list {
                    let r = ui
                        .add(
                            egui::Button::new(*name)
                                .small()
                                .sense(Sense::click_and_drag()),
                        )
                        .on_hover_text(*hint);
                    r.dnd_set_drag_payload(Dragged::New((*text).to_owned()));
                    if r.clicked()
                        && let Some(place) = target
                    {
                        ops.push(Op::Insert(place, (*text).to_owned()));
                    }
                }
            });
        }
        self.lib_elements(ui, &mut ops, target);
        self.own_pieces(ui, &mut ops, target);
        self.run(ops);
    }

    /// Левая панель «Экран»: дерево блоков открытого экрана, как дерево папок в
    /// «Ассетах»: значок вида блока, имя, справа глаз и замок. Правая кнопка —
    /// «Фокус», «Переименовать», «Удалить».
    pub(crate) fn list(&mut self, ui: &mut Ui) {
        self.dialogs(ui.ctx());
        self.sample_window(ui.ctx());
        self.sizes_window(ui.ctx());
        if self.project.is_none() {
            ui.label(RichText::new("Проект не открыт").color(MUTED));
            return;
        }
        if self.mode == Mode::Text {
            self.file_tree(ui);
            return;
        }
        let mut ops: Vec<Op> = Vec::new();
        let frame = self.frame_size();
        let Some(Open {
            screen,
            error,
            selected,
            also,
            anchor,
            hovered,
            closed,
            hidden,
            locked,
            renaming,
            flash,
            ..
        }) = self.open.as_mut()
        else {
            ui.label(
                RichText::new(
                    "Файл экрана не открыт. Значки справа вверху: «Открыть» — файлы экранов \
                     проекта, «Создать» — новый файл.",
                )
                .color(MUTED),
            );
            return;
        };
        if let Some(e) = error {
            ui.label(RichText::new(e.as_str()).color(BAD));
            ui.add_space(GAP_L);
        }
        let Some(screen) = screen.as_mut() else {
            return;
        };
        // F2 — переименовать выбранный блок (двойной щелчок в дереве теперь «Фокус»).
        if renaming.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && ui.input(|i| i.key_pressed(egui::Key::F2))
            && let Some(p) = selected.as_ref()
            && let Some(el) = screen.element(p)
        {
            *renaming = Some((p.clone(), el.id.clone().unwrap_or_default()));
        }
        if let Some(root) = screen.root() {
            ui.spacing_mut().item_spacing.y = 0.0;
            canvas_row(ui, root, frame, selected, also, &mut ops);
            if root.children.is_empty() {
                ui.add_space(GAP_S);
                ui.label(
                    RichText::new(
                        "Холст пуст: блоки — значок «+» (Добавить блок) справа вверху или \
                         перетащите их на холст",
                    )
                    .small()
                    .color(MUTED),
                );
            }
            let mut path = Vec::new();
            let order = tree_order(screen, closed);
            for (i, child) in root.children.iter().enumerate() {
                path.push(i);
                let view = TreeView {
                    selected,
                    also,
                    anchor,
                    order: &order,
                    hovered,
                    closed,
                    hidden,
                    locked,
                    renaming,
                    flash,
                    ops: &mut ops,
                };
                tree(ui, child, &mut path, view, screen);
                path.pop();
            }
        }
        self.run(ops);
    }
}

/// Строка «Для сборки» отладчика: сколько блоков запекается и в сколько картинок.
pub(super) fn bake_line(plan: &reyvec_ui::bake::BakePlan) -> String {
    let (baked, all) = plan.counts();
    let pictures = plan.roots().len();
    let word = match (pictures % 10, pictures % 100) {
        (1, n) if n != 11 => "картинка",
        (2..=4, n) if !(12..=14).contains(&n) => "картинки",
        _ => "картинок",
    };
    format!("Для сборки: запечь можно {baked} из {all} блоков — {pictures} {word}")
}

/// Схема данных игры для экранов из папки `dir` (Ст.5): схема движка и свой
/// `dannye.ruid` проекта (в этой папке или выше, до папки `ui`). Нет схемы движка — пусто,
/// проверки нет. Файлы перечитываются не чаще раза в секунду: схему спрашивают каждый
/// кадр (отладчик, списки путей), а меняют её руками.
pub(super) fn data_schema(dir: &Path) -> std::rc::Rc<reyvec_ui::schema::Schema> {
    type Cache =
        std::collections::HashMap<PathBuf, (Instant, std::rc::Rc<reyvec_ui::schema::Schema>)>;
    thread_local! {
        static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::default();
    }
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, s)) = c.get(dir)
            && at.elapsed() < std::time::Duration::from_secs(1)
        {
            return s.clone();
        }
        let s = std::rc::Rc::new(read_data_schema(dir));
        c.insert(dir.to_path_buf(), (Instant::now(), s.clone()));
        s
    })
}

fn read_data_schema(dir: &Path) -> reyvec_ui::schema::Schema {
    use reyvec_ui::schema::{FILE, Schema};
    let engine = reyvec_files::engine_root().join("ui").join(FILE);
    let mut out = std::fs::read_to_string(engine)
        .ok()
        .and_then(|t| Schema::parse(&t).ok())
        .unwrap_or_default();
    for d in dir.ancestors().take(4) {
        if let Ok(t) = std::fs::read_to_string(d.join(FILE)) {
            if let Ok(own) = Schema::parse(&t) {
                out.merge(own);
            }
            break;
        }
        if d.file_name().is_some_and(|n| n == "ui") {
            break;
        }
    }
    out
}

/// Обработчики `ui.on_*` файла скрипта экрана (ЛЭ.7): вид и имя. Файл разбирается тем же
/// Luau, что в игре, и только когда он поменялся.
fn script_handlers(path: &Path) -> std::rc::Rc<Vec<(String, String)>> {
    type Cache = std::collections::HashMap<
        PathBuf,
        (
            Option<std::time::SystemTime>,
            std::rc::Rc<Vec<(String, String)>>,
        ),
    >;
    thread_local! {
        static CACHE: std::cell::RefCell<Cache> = std::cell::RefCell::default();
    }
    let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some((at, h)) = c.get(path)
            && *at == changed
        {
            return h.clone();
        }
        let mut scripts = reyvec_script::Scripts::new();
        let id = scripts.load_screen(path);
        let h: std::rc::Rc<Vec<(String, String)>> = std::rc::Rc::new(
            scripts
                .screen_handlers(id)
                .into_iter()
                .map(|(k, n)| (k.to_owned(), n))
                .collect(),
        );
        c.insert(path.to_path_buf(), (changed, h.clone()));
        h
    })
}
