//! Разъём инструмента (К.2, `docs/editor-growth.md`): что каркас редактора знает о
//! вкладке, которая рисует себя сама на всё окно («Сюжет», «Данные», дальше — другие).
//!
//! Каркас (`ui.rs`) перебирает такие вкладки одним циклом: видимую рисует, остальные
//! только сохраняет; их просьбы (записать в консоль, открыть скрипт или уровень) выполняет
//! сам. Вкладка не зовёт соседей и не трогает поля каркаса — только отдаёт [`Request`].
//! Новая вкладка на всё окно — своя структура с этим разъёмом и одна строка в
//! [`super::ui::EditorUi::tool_mut`].
//!
//! Вкладка с панелями («Интерфейс», К.2б) отвечает [`Tool::panels`] = `true`: каркас
//! рисует общие панели слева, справа и снизу, а вкладка — свои вкладки в них
//! ([`Tool::panel`]) и середину ([`Tool::draw`]). Клавиши правки она забирает сама
//! ([`Tool::keys`]).

use std::path::{Path, PathBuf};

use egui::{Color32, Rect, Ui};

use super::layout::{Side, Tab};
use super::link::Link;

/// Просьба вкладки к каркасу.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    /// Строка в консоль.
    Log(Color32, String),
    /// Перейти по ссылке «файл + место» (К.4): какая вкладка её покажет, решает каркас
    /// по виду файла (`link::opens`): уровень — «Мир», скрипт — редактор кода, таблица —
    /// «Данные», экран — «Интерфейс», заметка — «Сюжет», модель — редактор моделей.
    Go(Link),
    /// Показать файл в проводнике Windows.
    Reveal(PathBuf),
    /// Перейти в «Ассеты» и выбрать там файл (КМ.3: общий пункт меню файла).
    ShowInAssets(PathBuf),
    /// Открыть программой Windows (блокнот, просмотр картинок…).
    OpenFile(PathBuf),
    /// Файлы на диске поменялись: перечитать списки ассетов.
    FilesChanged,
}

/// Что отменит Ctrl+Z и что вернёт Ctrl+Y во вкладке (К.3б): подписи шагов истории,
/// `None` — шага нет.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Undo<'a> {
    pub undo: Option<&'a str>,
    pub redo: Option<&'a str>,
}

impl From<(Color32, String)> for Request {
    fn from((c, t): (Color32, String)) -> Self {
        Request::Log(c, t)
    }
}

/// Вкладка, которая рисует себя сама: на всё место между полосами окна или (с
/// [`Tool::panels`]) в середине и своих вкладках общих панелей.
pub(crate) trait Tool {
    /// Проект открыт или сменился: перечитать свои файлы (ничего не делает, если тот же).
    fn sync(&mut self, project: Option<&Path>);
    /// Кадр вкладки, пока её видно (у вкладки с панелями — середина). Ответ — просьбы к
    /// каркасу.
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request>;
    /// Записать незаписанные правки (зовётся каждый кадр, пока вкладку не видно).
    fn save_dirty(&mut self);
    /// Есть правки, которых нет на диске.
    fn has_unsaved(&self) -> bool;
    /// «Сбросить вкладку» после ошибки: начать с чистого листа.
    fn reset(&mut self);

    /// «Сохранить файл» в полосе окна: записать файл, который сейчас правят во вкладке.
    /// Пока вкладка не умеет отделить его от остальных — всё незаписанное вкладки.
    fn save_current(&mut self) {
        self.save_dirty();
    }

    /// Что не записано, словами для окна закрытия (`None` — «правки во вкладке»).
    fn unsaved_note(&self) -> Option<String> {
        None
    }
    /// Проект открыт, вкладку пока не видно: подготовиться заранее (зовётся каждый кадр).
    fn warm(&mut self, _project: Option<&Path>) {}

    /// Вкладка с панелями: каркас рисует общие панели, вкладка — середину и свои вкладки.
    fn panels(&self) -> bool {
        false
    }
    /// Вкладка на всё окно без своих панелей: каркас оставляет поля по краям.
    fn padded(&self) -> bool {
        false
    }
    /// Спрятать сейчас общую панель `side` (у «Интерфейса» в текстовом режиме — правую:
    /// её место занимают быстрые панели у кода). Размер панели каркас помнит.
    fn hides(&self, _side: Side) -> bool {
        false
    }
    /// Своя вкладка панели. `false` — вкладка не её, рисует каркас.
    fn panel(&mut self, _ui: &mut Ui, _tab: Tab) -> bool {
        false
    }
    /// Значки справа в строке вкладок панели, когда открыта вкладка `tab`.
    fn panel_header(&mut self, _ui: &mut Ui, _tab: Tab, _strip: Rect) {}
    /// Число на ярлыке вкладки панели (например, сколько ошибок).
    fn badge(&self, _tab: Tab) -> Option<usize> {
        None
    }
    /// Где в прошлом кадре была середина вкладки, которую рисует движок (окно просмотра).
    fn viewport(&self) -> Option<Rect> {
        None
    }
    /// Клавиши правки (Ctrl+Z, Delete…) вкладки. `true` — забрала, каркасу не трогать.
    fn keys(&mut self, _ctx: &egui::Context) -> bool {
        false
    }
    /// Вкладка «живёт, как в игре» (у «Интерфейса» — «Симуляция» экрана).
    fn live(&self) -> bool {
        false
    }
    /// Начать или кончить «Симуляцию».
    fn set_live(&mut self, _on: bool) {}

    /// Своя история правок для меню «Правка» (пока вкладку видно; у сцены «Мира» — своя).
    fn history(&self) -> Undo<'_> {
        Undo::default()
    }
    /// Отменить (`back`) или вернуть шаг своей истории — пункт меню «Правка».
    fn step(&mut self, _back: bool) {}

    /// Где вкладка сейчас: её файл и место (для «назад / вперёд», К.4).
    fn here(&self) -> Option<Link> {
        None
    }
    /// Показать место по ссылке. `false` — такой файл вкладка не показывает.
    fn open(&mut self, _link: &Link) -> bool {
        false
    }
}

impl Tool for super::story_ui::StoryUi {
    fn here(&self) -> Option<Link> {
        Self::here(self)
    }
    fn open(&mut self, link: &Link) -> bool {
        self.open_link(link)
    }
    fn sync(&mut self, project: Option<&Path>) {
        Self::sync(self, project);
    }
    fn history(&self) -> Undo<'_> {
        Self::history(self)
    }
    fn step(&mut self, back: bool) {
        self.step_note(back);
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
    fn here(&self) -> Option<Link> {
        Self::here(self)
    }
    fn open(&mut self, link: &Link) -> bool {
        self.open_link(link)
    }
    fn sync(&mut self, project: Option<&Path>) {
        Self::sync(self, project);
    }
    fn history(&self) -> Undo<'_> {
        Self::history(self)
    }
    fn step(&mut self, back: bool) {
        self.step_open(back);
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

impl Tool for super::speech_ui::SpeechUi {
    fn padded(&self) -> bool {
        true
    }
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

impl Tool for super::ui_screens::UiScreens {
    fn here(&self) -> Option<Link> {
        Self::here(self)
    }
    fn open(&mut self, link: &Link) -> bool {
        self.open_link(link)
    }
    fn sync(&mut self, project: Option<&Path>) {
        Self::sync(self, project);
    }
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        // Экран игры отдельно от уровня (на ровном фоне, в рамке размера окна) или поверх
        // него: щелчок выбирает блок, камера стоит.
        let full = ui.max_rect();
        let rect = self.frame_rect(ui, full);
        let ppp = ui.ctx().pixels_per_point();
        self.view(ui, rect, ppp);
        let go = self.take_go();
        let mut out: Vec<Request> = self.take_said().into_iter().map(Request::from).collect();
        if !go.is_empty() {
            out.push(Request::FilesChanged);
        }
        out.extend(go.into_iter().map(Request::Go));
        out
    }
    fn save_dirty(&mut self) {
        // Правки мышью пишутся сразу; текст с ошибкой не пишется вовсе.
    }
    fn has_unsaved(&self) -> bool {
        self.unsaved_text().is_some()
    }
    fn unsaved_note(&self) -> Option<String> {
        self.unsaved_text().map(|name| {
            format!("текст экрана «{name}» (с ошибкой — не запишется, исправь в «Интерфейсе»)")
        })
    }
    fn reset(&mut self) {
        *self = Self::default();
    }
    fn warm(&mut self, project: Option<&Path>) {
        Self::warm(self, project);
    }
    fn panels(&self) -> bool {
        true
    }
    fn hides(&self, side: Side) -> bool {
        side == Side::Right && self.text_mode()
    }
    fn panel(&mut self, ui: &mut Ui, tab: Tab) -> bool {
        match tab {
            // Свойства прокручиваются сами, настройки просмотра под ними стоят на месте.
            Tab::UiProps => self.props(ui),
            Tab::UiLogic => {
                egui::ScrollArea::vertical()
                    .id_salt("ui-logic")
                    .auto_shrink(false)
                    .show(ui, |ui| self.logic(ui));
            }
            Tab::UiDebug => self.debugger(ui),
            Tab::UiScreens => {
                egui::ScrollArea::vertical()
                    .id_salt("ui-screens-list")
                    .auto_shrink(false)
                    .show(ui, |ui| self.list(ui));
            }
            _ => return false,
        }
        true
    }
    fn panel_header(&mut self, ui: &mut Ui, tab: Tab, strip: Rect) {
        // «Экран» слева: «Открыть», «Создать», «Импорт» и «Добавить блок» — справа в
        // строке вкладки, как в Figma.
        if tab == Tab::UiScreens {
            self.header(ui, strip);
        }
    }
    fn badge(&self, tab: Tab) -> Option<usize> {
        (tab == Tab::UiDebug).then(|| self.problem_count())
    }
    fn viewport(&self) -> Option<Rect> {
        self.shown_rect()
    }
    fn keys(&mut self, ctx: &egui::Context) -> bool {
        // Ctrl+Z, Delete и копия — про экран (файл .rui), не про сцену. Пока набирают
        // текст, клавиши у поля ввода.
        if ctx.egui_wants_keyboard_input() {
            return true;
        }
        use egui::{Key, Modifiers};
        let (redo, undo, del, dup) = ctx.input_mut(|i| {
            let redo = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y);
            (
                redo,
                i.consume_key(Modifiers::COMMAND, Key::Z),
                i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::COMMAND, Key::D),
            )
        });
        self.shortcut(undo, redo, del, dup);
        true
    }
    fn live(&self) -> bool {
        Self::live(self)
    }
    fn history(&self) -> Undo<'_> {
        Self::history(self)
    }
    fn step(&mut self, back: bool) {
        Self::step(self, back);
    }
    fn set_live(&mut self, on: bool) {
        Self::set_live(self, on);
    }
}

/// Проводник «Ассетов» (К.2в): рисуется на всё место «Ассетов». Проект он не открывает
/// сам: папку проекта ведёт каркас.
impl Tool for super::explorer::Explorer {
    fn sync(&mut self, _project: Option<&Path>) {}
    fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        self.draw_now(ui)
    }
    fn save_dirty(&mut self) {}
    fn has_unsaved(&self) -> bool {
        false
    }
    fn history(&self) -> Undo<'_> {
        Self::history(self)
    }
    fn step(&mut self, back: bool) {
        self.step_history(back);
    }
    fn reset(&mut self) {
        let project = self.project().map(Path::to_path_buf);
        *self = Self::new(project.as_deref());
    }
}
