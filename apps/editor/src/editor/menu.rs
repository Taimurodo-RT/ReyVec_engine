//! Меню правой кнопки, одно на весь редактор (КМ.1, `docs/editor-context-menu.md`).
//!
//! Вкладка не строит меню сама, а отдаёт строку и свои пункты:
//!
//! ```ignore
//! let r = row(ui); // ответ ВСЕЙ строки, Sense::click()
//! if menu::right_clicked(&r) {
//!     select(item); // сначала выбрать то, по чему щёлкнули
//! }
//! menu::show(&r, |m| {
//!     if m.item("folder-open", "Открыть").clicked() { … }
//!     m.separator();
//!     if m.item("trash", "Удалить").key("Delete").danger().clicked() { … }
//! });
//! ```
//!
//! Правила, которые держит этот модуль:
//! - `show` вызывается каждый кадр без условий вокруг: условие, которое меняется от щелчка,
//!   закрывает меню через кадр («меню есть иногда»);
//! - меню открывается на всей площади ответа (в отладке проверяется, что он ловит щелчки);
//! - пункты одного вида: значок Lucide слева, текст, клавиша справа, подсказка при
//!   наведении; опасные — красным; лишние черты-разделители не рисуются.

use std::path::Path;

use egui::{Color32, Response, RichText, Ui};

use super::icons;
use super::theme::*;
use super::tool::Request;

/// Наименьшая ширина меню: пункты не прыгают по ширине от меню к меню.
pub(crate) const MIN_WIDTH: f32 = 220.0;

/// Правый щелчок по строке в этом кадре: пора выбрать то, что под мышью (до меню).
pub(crate) fn right_clicked(r: &Response) -> bool {
    r.secondary_clicked()
}

/// Подключить меню к ответу `r`. Вызывать каждый кадр; `items` рисует пункты, только
/// пока меню открыто. Если пунктов не оказалось, меню закрывается само.
pub(crate) fn show(r: &Response, items: impl FnOnce(&mut Menu<'_>)) {
    debug_assert!(
        r.sense.senses_click(),
        "меню правой кнопки на ответе, который не ловит щелчки: возьми ответ всей строки"
    );
    r.context_menu(|ui| {
        ui.set_min_width(MIN_WIDTH);
        let mut m = Menu::new(ui);
        items(&mut m);
        if m.shown == 0 {
            m.ui.close();
        }
    });
}

/// Общие пункты любого файла проекта (КМ.3): одинаковые во всех вкладках и в одном
/// порядке, всегда в конце меню. `in_assets` — меню нарисовано в самих «Ассетах»:
/// пункта «Показать в «Ассетах»» там нет.
pub(crate) fn file_items(m: &mut Menu<'_>, file: &Path, out: &mut Vec<Request>, in_assets: bool) {
    m.separator();
    if !in_assets
        && m.item("folder-tree", "Показать в «Ассетах»")
            .hint("Файл выбран в проводнике редактора; там же видно, где он используется")
            .clicked()
    {
        out.push(Request::ShowInAssets(file.to_path_buf()));
    }
    if m.item("clipboard-copy", "Копировать путь")
        .hint(file.display().to_string())
        .clicked()
    {
        m.ui.ctx().copy_text(file.display().to_string());
    }
    if m.item("folder-search", "Показать в проводнике Windows")
        .clicked()
    {
        out.push(Request::Reveal(file.to_path_buf()));
    }
}

/// Открыто ли сейчас меню у ответа `r` (строку можно подсвечивать, пока оно открыто).
pub(crate) fn is_open(r: &Response) -> bool {
    r.context_menu_opened()
}

/// Пункт меню того же вида, что у [`Menu::item`], прямо в `ui` — для меню, которые
/// открывает чужой код (холст узлов `egui-snarl`): закрывать меню после щелчка там
/// должен сам вызывающий.
pub(crate) fn raw_item(ui: &mut Ui, icon: &str, text: &str) -> Response {
    let label = RichText::new(text).color(TEXT);
    let button = match icons::image(ui.ctx(), icon, TEXT_DIM) {
        Some(img) => egui::Button::image_and_text(img, label),
        None => egui::Button::new(label),
    };
    ui.add(button)
}

/// Открытое меню: пункты добавляются по одному.
pub(crate) struct Menu<'u> {
    ui: &'u mut Ui,
    /// Сколько пунктов уже нарисовано.
    shown: usize,
    /// Разделитель попросили: он рисуется перед следующим пунктом, если тот будет.
    gap: bool,
}

impl<'u> Menu<'u> {
    pub(crate) fn new(ui: &'u mut Ui) -> Self {
        Self {
            ui,
            shown: 0,
            gap: false,
        }
    }

    /// Пункт со значком Lucide `icon` (имя как на lucide.dev) и надписью `text`.
    /// Нарисуется при вызове [`Entry::clicked`].
    #[must_use = "пункт рисуется в .clicked()"]
    pub(crate) fn item(&mut self, icon: &'static str, text: impl Into<String>) -> Entry<'_, 'u> {
        Entry {
            menu: self,
            icon,
            text: text.into(),
            key: None,
            hint: None,
            enabled: true,
            danger: false,
            checked: false,
        }
    }

    /// Черта между группами пунктов. В начале, в конце и дважды подряд не рисуется.
    pub(crate) fn separator(&mut self) {
        self.gap = self.shown > 0;
    }

    /// Подменю «Текст ▸».
    pub(crate) fn sub(&mut self, icon: &'static str, text: &str, f: impl FnOnce(&mut Menu<'_>)) {
        self.before_item();
        let image = icons::image(self.ui.ctx(), icon, TEXT_DIM);
        let button = match image {
            Some(img) => egui::Button::image_and_text(img, text),
            None => egui::Button::new(text),
        };
        egui::containers::menu::SubMenuButton::from_button(button).ui(self.ui, |ui| {
            ui.set_min_width(MIN_WIDTH);
            let mut m = Menu::new(ui);
            f(&mut m);
        });
    }

    /// Свой виджет в меню (поле поиска, полоска цветов). Закрыть меню — [`Menu::close`].
    pub(crate) fn custom<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.before_item();
        f(self.ui)
    }

    /// `Ui` меню — для данных egui (`ui.data_mut`) после щелчка по пункту.
    pub(crate) fn ui(&self) -> &Ui {
        self.ui
    }

    /// Закрыть меню (после своего виджета).
    pub(crate) fn close(&mut self) {
        self.ui.close();
    }

    fn before_item(&mut self) {
        if self.gap {
            self.ui.separator();
            self.gap = false;
        }
        self.shown += 1;
    }
}

/// Пункт меню, пока его настраивают.
pub(crate) struct Entry<'m, 'u> {
    menu: &'m mut Menu<'u>,
    icon: &'static str,
    text: String,
    key: Option<String>,
    hint: Option<String>,
    enabled: bool,
    danger: bool,
    checked: bool,
}

impl Entry<'_, '_> {
    /// Клавиша справа серым («F2», «Ctrl+C»).
    pub(crate) fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Подсказка при наведении (и у недоступного пункта — почему недоступен).
    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Доступен ли пункт; недоступный виден серым.
    pub(crate) fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    /// Опасный пункт (удалить, стереть): красная надпись и значок.
    pub(crate) fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Пункт-выбор из нескольких (шаг сетки): галочка справа у выбранного.
    pub(crate) fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self
    }

    /// Нарисовать пункт; `true` — по нему щёлкнули (меню уже закрыто).
    pub(crate) fn clicked(self) -> bool {
        let Entry {
            menu,
            icon,
            text,
            key,
            hint,
            enabled,
            danger,
            checked,
        } = self;
        menu.before_item();
        let ui = &mut *menu.ui;
        let (fg, ic): (Color32, Color32) = if danger { (BAD, BAD) } else { (TEXT, TEXT_DIM) };
        let label = RichText::new(&text).color(fg);
        let mut button = match icons::image(ui.ctx(), icon, ic) {
            Some(img) => egui::Button::image_and_text(img, label),
            None => egui::Button::new(label),
        };
        let key = match (checked, key) {
            (true, Some(k)) => Some(format!("✓  {k}")),
            (true, None) => Some("✓".to_owned()),
            (false, k) => k,
        };
        if let Some(k) = key {
            button = button.shortcut_text(RichText::new(k).color(MUTED));
        }
        let mut r = ui.add_enabled(enabled, button);
        // Для чтения с экрана и тестов мышью — надпись без клавиши справа.
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, &text));
        if let Some(h) = hint {
            r = if enabled {
                r.on_hover_text(h)
            } else {
                r.on_disabled_hover_text(h)
            };
        }
        let clicked = r.clicked();
        if clicked {
            ui.close();
        }
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Sense, vec2};

    /// Окно 400×300 с одной строкой-кнопкой наверху; `items` — пункты её меню.
    struct Stand {
        ctx: egui::Context,
        picked: usize,
        clicked: Vec<&'static str>,
        labels: Vec<String>,
    }

    impl Stand {
        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.set_fonts(reyvec_app::for_editor::fonts());
            ctx.enable_accesskit();
            Self {
                ctx,
                picked: 0,
                clicked: Vec::new(),
                labels: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<Event>, row_on: bool) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
                events,
                ..Default::default()
            };
            let picked = &mut self.picked;
            let clicked = &mut self.clicked;
            let mut out = self.ctx.run_ui(input, |root| {
                egui::CentralPanel::default().show(root, |ui| {
                    let (_, r) = ui.allocate_exact_size(vec2(300.0, 24.0), Sense::click());
                    if right_clicked(&r) {
                        *picked += 1;
                    }
                    show(&r, |m| {
                        if !row_on {
                            return;
                        }
                        m.separator();
                        if m.item("folder-open", "Открыть").key("Enter").clicked() {
                            clicked.push("Открыть");
                        }
                        m.separator();
                        m.separator();
                        if m.item("trash", "Удалить").danger().enabled(false).clicked() {
                            clicked.push("Удалить");
                        }
                        m.separator();
                    });
                });
            });
            out.textures_delta.clear();
            self.labels = out
                .platform_output
                .accesskit_update
                .map(|u| {
                    u.nodes
                        .iter()
                        .filter_map(|(_, n)| n.label().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
        }

        fn right_click(&mut self, at: Pos2, row_on: bool) {
            self.frame(vec![Event::PointerMoved(at)], row_on);
            for pressed in [true, false] {
                self.frame(
                    vec![Event::PointerButton {
                        pos: at,
                        button: PointerButton::Secondary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    }],
                    row_on,
                );
            }
            for _ in 0..3 {
                self.frame(Vec::new(), row_on);
            }
        }
    }

    #[test]
    fn right_click_selects_first_and_menu_stays_open() {
        let mut s = Stand::new();
        s.frame(Vec::new(), true);
        // По правому краю строки, а не по надписи: меню ловит всю площадь.
        s.right_click(Pos2::new(290.0, 15.0), true);
        assert_eq!(s.picked, 1, "правый щелчок сначала выбирает строку");
        assert!(
            s.labels.iter().any(|l| l.starts_with("Открыть")),
            "{:?}",
            s.labels
        );
        assert!(s.labels.iter().any(|l| l == "Удалить"), "{:?}", s.labels);
        // Через несколько кадров меню всё ещё открыто.
        for _ in 0..5 {
            s.frame(Vec::new(), true);
        }
        assert!(s.labels.iter().any(|l| l.starts_with("Открыть")));
    }

    #[test]
    fn empty_menu_does_not_stay_open() {
        let mut s = Stand::new();
        s.frame(Vec::new(), false);
        s.right_click(Pos2::new(100.0, 15.0), false);
        assert_eq!(s.picked, 1);
        // Пустое меню закрылось: следующее открытие с пунктами — снова с нуля.
        s.frame(Vec::new(), true);
        assert!(
            !s.labels.iter().any(|l| l.starts_with("Открыть")),
            "{:?}",
            s.labels
        );
    }

    /// Каждое имя значка в пунктах меню редактора есть в Lucide: иначе в отладке пункт
    /// падает на проверке значка, а в сборке рисуется без значка.
    #[test]
    fn every_menu_icon_exists() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        let mut missing = Vec::new();
        let marks = [".item(\"", ".sub(\"", "menu_item(ui, \""];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                for mark in marks {
                    for (at, _) in text.match_indices(mark) {
                        let rest = &text[at + mark.len()..];
                        let Some(end) = rest.find('"') else { continue };
                        let name = &rest[..end];
                        if !reyvec_icons::has(name) {
                            missing.push(format!("{}: «{name}»", p.display()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "нет в Lucide:\n{}", missing.join("\n"));
    }

    /// Меню правой кнопки строятся только здесь (правило 13 `docs/editor-growth.md`):
    /// прямой `context_menu` в коде вкладки — тест красный.
    #[test]
    fn nobody_builds_menus_past_this_module() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root];
        let mut found = Vec::new();
        let marks = [
            concat!(".context", "_menu("),
            concat!("Popup::context", "_menu("),
        ];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().is_none_or(|x| x != "rs") || p.ends_with("editor/menu.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                for (n, line) in text.lines().enumerate() {
                    if marks.iter().any(|m| line.contains(m)) {
                        found.push(format!("{}:{}", p.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "меню мимо menu.rs (возьми menu::show):\n{}",
            found.join("\n")
        );
    }
}
