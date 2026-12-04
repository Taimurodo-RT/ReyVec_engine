//! Разъём инструмента (К.2, `docs/editor-growth.md`): что каркас редактора знает о
//! вкладке, которая рисует себя сама на всё окно («Сюжет», «Данные», дальше — другие).
//!
//! Каркас (`ui.rs`) перебирает такие вкладки одним циклом: видимую рисует, остальные
//! только сохраняет; их просьбы (записать в консоль, открыть скрипт или уровень) выполняет
//! сам. Вкладка не зовёт соседей и не трогает поля каркаса — только отдаёт [`Request`].
//! Новая вкладка на всё окно — своя структура с этим разъёмом и одна строка в
//! [`super::ui::EditorUi::tool_mut`].

use std::path::{Path, PathBuf};

use egui::{Color32, Ui};

/// Просьба вкладки к каркасу.
#[derive(Debug)]
pub(crate) enum Request {
    /// Строка в консоль.
    Log(Color32, String),
    /// Открыть скрипт на строке в редакторе кода.
    OpenScript(PathBuf, usize),
    /// Показать файл в проводнике Windows.
    Reveal(PathBuf),
    /// Открыть уровень (сцену) в «Мире».
    OpenLevel(PathBuf),
}

impl From<(Color32, String)> for Request {
    fn from((c, t): (Color32, String)) -> Self {
        Request::Log(c, t)
    }
}

/// Вкладка, которая рисует себя сама на всё место между полосами окна.
pub(crate) trait Tool {
    /// Проект открыт или сменился: перечитать свои файлы (ничего не делает, если тот же).
    fn sync(&mut self, project: Option<&Path>);
    /// Кадр вкладки, пока её видно. Ответ — просьбы к каркасу.
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request>;
    /// Записать незаписанные правки (зовётся каждый кадр, пока вкладку не видно).
    fn save_dirty(&mut self);
    /// Есть правки, которых нет на диске.
    fn has_unsaved(&self) -> bool;
    /// «Сбросить вкладку» после ошибки: начать с чистого листа.
    fn reset(&mut self);
}

impl Tool for super::story_ui::StoryUi {
    fn sync(&mut self, project: Option<&Path>) {
        Self::sync(self, project);
    }
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        Self::draw(self, ui)
    }
    fn save_dirty(&mut self) {
        Self::save_dirty(self);
    }
    fn has_unsaved(&self) -> bool {
        Self::has_unsaved(self)
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
}

impl Tool for super::data_ui::DataUi {
    fn sync(&mut self, project: Option<&Path>) {
        Self::sync(self, project);
    }
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        Self::draw(self, ui)
    }
    fn save_dirty(&mut self) {
        Self::save_dirty(self);
    }
    fn has_unsaved(&self) -> bool {
        Self::has_unsaved(self)
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
}
