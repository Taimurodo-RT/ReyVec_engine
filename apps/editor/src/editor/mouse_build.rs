//! Проверка Л.8: комнату-головоломку собирают мышкой в настоящем интерфейсе редактора.
//!
//! Тест рисует редактор без окна (egui), находит кнопки и поля по их надписям (как
//! программа чтения с экрана — через дерево доступности egui) и щёлкает по ним мышью,
//! печатает числа с клавиатуры. Правки ложатся в файл сцены тем же путём, что в
//! редакторе ([`super::apply_to_doc`]). Потом собранная сцена играется в движке.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use reyvec_scene::SceneFile;

use super::doc::SceneDoc;
use super::scenario::{Widget, widget};
use super::ui::{EditorUi, Info, PlayState};
use super::viewport::View;

const W: f32 = 1600.0;
const H: f32 = 2400.0;

static NO_HIDDEN: std::sync::LazyLock<HashSet<Vec<usize>>> = std::sync::LazyLock::new(HashSet::new);

/// Редактор без окна, которым управляют мышью и клавишами.
pub(super) struct Bot {
    ctx: egui::Context,
    pub ui: EditorUi,
    pub doc: SceneDoc,
    pub view: View,
    pub widgets: Vec<Widget>,
    clipboard: Option<String>,
    /// Зажатые клавиши (Shift, Ctrl) в каждом кадре.
    mods: Modifiers,
    /// Плашка «уровень поменяли в другом месте» (имя файла) и что на ней выбрали.
    pub conflict: Option<String>,
    pub chosen: Option<bool>,
    /// Сколько раз попросили «Сохранить всё».
    pub saved_all: usize,
    /// Просьбы «Играть» отдельным окном (Пр.6): `true` — с открытой сцены.
    pub games: Vec<bool>,
}

impl Bot {
    pub fn new(root: &Path, scene: PathBuf, text: String) -> Self {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        super::theme::apply(&ctx);
        ctx.enable_accesskit();
        // Разделы панели «Интерфейс» в тестах сразу развёрнуты: тесты щёлкают по полям
        // внутри. Свёрнутые по умолчанию проверяет `panel_sections_start_folded`.
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(super::ui_screens::SECTIONS_OPEN), true));
        let doc = SceneDoc::new(Some(scene), text);
        let mut ui = EditorUi::new(Some(root));
        ui.scene_changed(doc.file());
        let mut bot = Self {
            ctx,
            ui,
            doc,
            view: View {
                center: [0.0, 0.0],
                zoom: 0.25,
                size: [f64::from(W), f64::from(H)],
            },
            widgets: Vec::new(),
            clipboard: None,
            mods: Modifiers::NONE,
            conflict: None,
            chosen: None,
            saved_all: 0,
            games: Vec::new(),
        };
        bot.frame(Vec::new());
        bot.frame(Vec::new());
        bot
    }

    pub fn file(&self) -> &SceneFile {
        self.doc.file().expect("сцена читается")
    }

    /// Один кадр редактора с событиями `events`; действия интерфейса применяются к сцене.
    pub fn frame(&mut self, events: Vec<Event>) {
        let file = self.doc.file().cloned();
        let scene_text = self.doc.text().to_owned();
        let conflict = self.conflict.clone();
        let info = Info {
            level_conflict: conflict.as_deref(),
            play: PlayState::Edit,
            maximized: false,
            frameless: true,
            fps: 60.0,
            idle: false,
            frame_ms: 16.0,
            gpu_ms: None,
            adapter: "",
            scene: file.as_ref(),
            scene_text: Some(&scene_text),
            parts_moved: &[],
            scene_name: "puzzle.ron",
            error: self.doc.error(),
            view: Some(self.view),
            dirty: self.doc.dirty(),
            unsaved: &[],
            can_undo: self.doc.can_undo(),
            can_redo: self.doc.can_redo(),
            undo_label: self.doc.undo_label(),
            redo_label: self.doc.redo_label(),
            history: self.doc.history(),
            can_save: false,
            hidden: &NO_HIDDEN,
            can_paste: self.clipboard.is_some(),
            scenes: &[],
            level: None,
            can_restore: false,
            scene_path: None,
            ejected: false,
            travel_note: None,
            time_scale: 1.0,
            simulating: false,
            shape: None,
            shapes_side: false,
            controls: None,
            debug: None,
        };
        // Зажатые клавиши — событием в начале кадра, как от окна.
        let mut events = events;
        if self.mods != Modifiers::NONE {
            events.insert(0, Event::ModifiersChanged(self.mods));
        }
        // Правка текста из меню и кнопок «Отменить/Вернуть» — событием, как в окне (mod.rs).
        let cmds = super::menu::take_text_cmds(&self.ctx);
        events.extend(super::menu::text_events(&cmds, || None));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(W, H))),
            events,
            ..Default::default()
        };
        let ui = &mut self.ui;
        let mut out = self.ctx.run_ui(input, |root| ui.draw(root, &info));
        out.textures_delta.clear();
        // Экран «Интерфейса» раскладывается под окно просмотра, как перед рисованием
        // (видеокарты нет, но рамки блоков нужны для щелчков и ручек).
        if let Some(r) = ui.viewport() {
            let _ = ui.ui_layer([r.width(), r.height()]);
        }
        self.widgets = out
            .platform_output
            .accesskit_update
            .map(|u| u.nodes.iter().filter_map(|(_, n)| widget(n)).collect())
            .unwrap_or_default();
        for action in self.ui.take_actions() {
            if let super::ui::Action::LevelConflict(take) = action {
                self.chosen = Some(take);
                continue;
            }
            if action == super::ui::Action::SaveAll {
                self.saved_all += 1;
                continue;
            }
            if let super::ui::Action::PlayGame(from_scene) = action {
                self.games.push(from_scene);
                continue;
            }
            let before = self.doc.file().map(super::shape);
            let Some(done) = super::apply_to_doc(&mut self.doc, action, self.clipboard.as_deref())
            else {
                continue;
            };
            if let Some(t) = done.copied {
                self.clipboard = Some(t);
            }
            if !done.changed {
                continue;
            }
            if self.doc.file().map(super::shape) != before {
                self.ui.structure_changed();
                self.ui.select(done.select);
            }
            self.ui.scene_changed(self.doc.file());
        }
    }

    /// Несколько пустых кадров: интерфейс успокоился.
    pub fn settle(&mut self) {
        for _ in 0..3 {
            self.frame(Vec::new());
        }
    }

    /// Все виджеты с надписью или значением `text`.
    /// Вкладка интерфейса по имени: из одинаковых — нижняя.
    pub fn ui_tab(&mut self, text: &str) {
        let tab = self
            .all(text)
            .into_iter()
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .unwrap_or_else(|| panic!("нет вкладки «{text}»"));
        self.click_at(tab.rect.center());
    }

    pub fn all(&self, text: &str) -> Vec<Widget> {
        self.widgets
            .iter()
            .filter(|w| w.label == text || w.value == text)
            .cloned()
            .collect()
    }

    /// Все виджеты, надпись которых начинается с `text` (пункты меню: «Вставить Ctrl+V»).
    pub fn all_starting(&self, text: &str) -> Vec<Widget> {
        self.widgets
            .iter()
            .filter(|w| w.label.starts_with(text))
            .cloned()
            .collect()
    }

    /// Единственный (или первый сверху) виджет с надписью `text`.
    pub fn find(&self, text: &str) -> Widget {
        let mut all = self.all(text);
        all.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        all.into_iter().next().unwrap_or_else(|| {
            let mut seen: Vec<_> = self
                .widgets
                .iter()
                .map(|w| format!("{:?} «{}» «{}»", w.role, w.label, w.value))
                .collect();
            seen.sort();
            seen.dedup();
            panic!("на экране нет «{text}». Есть:\n{}", seen.join("\n"))
        })
    }

    /// Щелчок левой кнопкой в точке `at`.
    pub fn click_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(vec![Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        self.settle();
    }

    /// Ctrl+S: сохранить открытый файл (кнопки «Сохранить» у кода больше нет).
    pub fn save_key(&mut self) {
        self.frame(vec![Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        self.settle();
    }

    /// Двойной щелчок левой кнопкой в точке `at`.
    pub fn double_click(&mut self, at: Pos2) {
        // Пауза дольше 0,3 с: иначе прошлый щелчок сделает из двойного тройной.
        for _ in 0..20 {
            self.frame(Vec::new());
        }
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false, true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    /// Щелчок правой кнопкой по виджету с надписью `text` (открывает его меню).
    pub fn right_click(&mut self, text: &str) {
        let at = self.find(text).rect.center();
        self.right_click_at(at);
    }

    /// Щелчок правой кнопкой в точке `at`.
    pub fn right_click_at(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Secondary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }

    /// Щелчок по виджету с надписью `text`.
    pub fn click(&mut self, text: &str) {
        let w = self.find(text);
        assert!(!w.disabled, "«{text}» недоступна");
        self.click_at(w.rect.center());
    }

    /// Тащит мышью из `from` в `to` и отпускает.
    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        self.drag_with(from, to, Modifiers::NONE);
    }

    /// Тащит мышью с зажатыми клавишами `mods` (Shift, Ctrl).
    pub fn drag_with(&mut self, from: Pos2, to: Pos2, mods: Modifiers) {
        self.mods = mods;
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: mods,
        }]);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)]);
        }
        self.frame(vec![Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: mods,
        }]);
        self.mods = Modifiers::NONE;
        self.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        self.settle();
    }

    /// Открывает «Добавить блок» (если закрыто) и набирает `name` в поиске (курсор там,
    /// пока не стоит в другом поле), без Enter: плитка блока видна, какая бы группа ни
    /// была выбрана.
    pub fn find_block(&mut self, name: &str) {
        let open = self
            .widgets
            .iter()
            .any(|w| w.label == "Элементы библиотеки" && w.role == Role::Button);
        if !open {
            self.click("Добавить блок");
        }
        self.frame(vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        self.frame(vec![Event::Text(name.to_owned())]);
        self.settle();
    }

    /// Ставит блок `name` из «Добавить блок»: поиск и щелчок по плитке.
    pub fn add_block(&mut self, name: &str) {
        self.find_block(name);
        self.pick(name);
    }

    /// Печатает `text` в поле, где стоит курсор (старое содержимое — выделено и заменено).
    pub fn type_text(&mut self, text: &str) {
        self.frame(vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        self.frame(vec![Event::Text(text.to_owned())]);
        self.frame(vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        self.settle();
    }

    /// Поля чисел в строке с подписью `label` (слева направо).
    pub fn numbers_right_of(&self, label: &str, nth: usize) -> Vec<Widget> {
        let mut labels = self.all(label);
        labels.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        let l = labels
            .get(nth)
            .unwrap_or_else(|| panic!("нет подписи «{label}» №{nth}"))
            .clone();
        let mut out: Vec<Widget> = self
            .widgets
            .iter()
            .filter(|w| w.role == Role::SpinButton)
            .filter(|w| w.rect.left() > l.rect.left())
            .filter(|w| (w.rect.center().y - l.rect.center().y).abs() < l.rect.height())
            .cloned()
            .collect();
        out.sort_by(|a, b| a.rect.left().total_cmp(&b.rect.left()));
        out
    }

    /// Вписывает число в поле: щелчок, текст, Enter.
    pub fn set_number(&mut self, field: &Widget, value: f64) {
        self.click_at(field.rect.center());
        self.type_text(&value.to_string());
    }

    /// Щелчок по пункту открытого меню или списка `text` (не по строке иерархии и не по
    /// самому списку с таким значением).
    pub fn pick(&mut self, text: &str) {
        let mut all: Vec<Widget> = self
            .widgets
            .iter()
            .filter(|w| w.label == text)
            .filter(|w| !matches!(w.role, Role::ComboBox | Role::ListItem | Role::Label))
            .cloned()
            .collect();
        all.sort_by(|a, b| a.rect.top().total_cmp(&b.rect.top()));
        if all.is_empty() {
            let mut seen: Vec<_> = self
                .widgets
                .iter()
                .filter(|w| !matches!(w.role, Role::TextRun | Role::Label))
                .map(|w| format!("{:?} «{}» «{}» {:?}", w.role, w.label, w.value, w.rect))
                .collect();
            seen.sort();
            panic!("нет пункта «{text}». Есть:\n{}", seen.join("\n"));
        }
        let w = all.into_iter().next().unwrap();
        assert!(!w.disabled, "пункт «{text}» недоступен");
        self.click_at(w.rect.center());
    }

    /// Выбирает предмет щелчком по его строке в иерархии.
    pub fn select(&mut self, name: &str) {
        let w = self
            .widgets
            .iter()
            .find(|w| w.role == Role::ListItem && w.label == name)
            .unwrap_or_else(|| panic!("в иерархии нет «{name}»"))
            .clone();
        self.click_at(w.rect.center());
    }

    /// В самом нижнем выпадающем списке со значением `now` выбирает `to` (у нового
    /// провода его списки — последние в карточке).
    pub fn choose(&mut self, now: &str, to: &str) {
        let w = self
            .widgets
            .iter()
            .filter(|w| w.role == Role::ComboBox && w.value == now)
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .unwrap_or_else(|| {
                let lists: Vec<String> = self
                    .widgets
                    .iter()
                    .filter(|w| w.role == Role::ComboBox)
                    .map(|w| format!("«{}» {:?}", w.value, w.rect))
                    .collect();
                panic!(
                    "нет списка со значением «{now}». Есть: {}",
                    lists.join(", ")
                )
            })
            .clone();
        self.click_at(w.rect.center());
        self.scroll_list_to(w.rect.bottom(), to);
        self.pick(to);
    }

    /// Прокручивает открытый выпадающий список, пока пункт `text` не окажется в его
    /// видимой части (список ниже поля `below` высотой `combo_height`): длинный
    /// список (уровни проекта) иначе прячет пункт, и щелчок мимо.
    fn scroll_list_to(&mut self, below: f32, text: &str) {
        let limit = below + 200.0 - 12.0;
        for _ in 0..60 {
            let Some(item) = self
                .widgets
                .iter()
                .filter(|w| w.label == text)
                .filter(|w| !matches!(w.role, Role::ComboBox | Role::ListItem | Role::Label))
                .min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
                .cloned()
            else {
                return;
            };
            if item.rect.center().y <= limit {
                return;
            }
            let at = pos2(item.rect.center().x, below + 40.0);
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0.0, -40.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            }]);
            self.settle();
        }
    }

    /// Вписывает числа в поля строки с подписью `label`.
    pub fn numbers(&mut self, label: &str, values: &[Option<f64>]) {
        for (k, v) in values.iter().enumerate() {
            let Some(v) = v else { continue };
            let field = self.numbers_right_of(label, 0)[k].clone();
            self.set_number(&field, *v);
        }
    }

    /// Печатает текст без Enter (в поле, где курсор).
    pub fn type_only(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
        self.settle();
    }

    /// «+ Провод» к предмету `to`: имя ищется в поиске меню.
    pub fn wire(&mut self, to: &str) {
        self.click("+ Провод");
        self.type_only(to);
        self.pick(to);
    }

    /// Выбирает блок экрана щелчком по строке дерева «БЛОКИ».
    pub fn select_ui(&mut self, title: &str) {
        let w = self
            .widgets
            .iter()
            .find(|w| w.role == Role::Button && w.label == title)
            .unwrap_or_else(|| panic!("в дереве нет «{title}»"))
            .clone();
        self.click_at(w.rect.center());
    }

    /// Новый пустой предмет из «+» с именем `name`.
    /// Разделы панели «Интерфейс» сначала свёрнуты, как у человека.
    pub fn fold_sections_like_a_person(&mut self) {
        self.ctx
            .data_mut(|d| d.insert_temp(egui::Id::unique(super::ui_screens::SECTIONS_OPEN), false));
    }

    pub fn new_empty(&mut self, name: &str) {
        self.click("+");
        self.pick("Пустой предмет");
        let field = self
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.value == "предмет")
            .expect("поле имени нового предмета")
            .clone();
        self.click_at(field.rect.center());
        self.type_text(name);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ron_edit;
    use super::*;
    use reyvec_scene::{NodeDesc, SceneWorld, ShapeCache};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn index(file: &SceneFile, name: &str) -> usize {
        file.nodes
            .iter()
            .position(|n| n.name == name)
            .unwrap_or_else(|| panic!("нет «{name}»"))
    }

    /// Комната-головоломка без логики: только стены, герой и готовые детали на местах
    /// (у платформ остаётся путь самой детали).
    fn without_logic(text: &str, dir: &Path) -> String {
        let file = SceneFile::parse_in(text, Some(dir)).unwrap();
        let mut t = text.to_owned();
        for (name, field) in [
            ("дальняя плита", "wires"),
            ("плита у двери", "wires"),
            ("рычаг", "wires"),
            ("плот", "path"),
            ("лифт", "path"),
            ("шипы", "props"),
        ] {
            t = ron_edit::remove_field(&t, &[index(&file, name)], field).unwrap();
        }
        let mut gone = [index(&file, "замок"), index(&file, "начало")];
        gone.sort_unstable();
        for i in gone.into_iter().rev() {
            t = ron_edit::remove_node(&t, &[i]).unwrap();
        }
        t
    }

    fn run(w: &mut SceneWorld, from: f64, seconds: f64) -> f64 {
        let mut t = from;
        for _ in 0..(seconds * 60.0).round() as usize {
            t += 1.0 / 60.0;
            w.update_at(t);
        }
        t
    }

    fn stand(w: &mut SceneWorld, x: f64) {
        w.set_player_body(reyvec_scene::game::Body::new([x, -0.64]));
    }

    /// Виды блоков экрана по порядку, вложенные — в скобках (надпись кнопки не в счёт).
    fn shape(el: &reyvec_ui::model::Element) -> String {
        let kids: Vec<String> = el.children.iter().map(shape).collect();
        if kids.is_empty() || el.type_name == "Button" {
            el.type_name.clone()
        } else {
            format!("{}({})", el.type_name, kids.join(" "))
        }
    }

    /// КМ.2: правый щелчок по пустому месту сцены снимает выбор и показывает меню сцены,
    /// а не меню предмета, выбранного раньше.
    #[test]
    fn right_click_on_empty_scene_shows_scene_menu_not_old_selection() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/one.rscene");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [(name: \"ящик\")])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.ui.select(Some(vec![0]));
        bot.settle();
        let at = bot.ui.viewport().expect("окно сцены").center();
        bot.right_click_at(at);
        assert!(bot.ui.selection().is_empty(), "выбор снят");
        assert!(
            bot.all_starting("Дублировать").is_empty(),
            "меню прошлого предмета"
        );
        assert!(!bot.all_starting("Вставить").is_empty(), "меню сцены");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// К.1б: файл уровня поменяли в другом месте при своих правках — над сценой плашка,
    /// её кнопки доходят до редактора.
    #[test]
    fn level_conflict_banner_offers_both_choices() {
        let dir =
            std::env::temp_dir().join(format!("reyvec-mouse-conflict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        assert!(
            bot.all("Взять с диска").is_empty(),
            "без чужих правок плашки нет"
        );
        bot.conflict = Some("empty.ron".into());
        bot.settle();
        bot.click("Оставить моё");
        assert_eq!(bot.chosen, Some(false));
        bot.click("Взять с диска");
        assert_eq!(bot.chosen, Some(true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// К.1в: Ctrl+Shift+S и «Файл → Сохранить всё» просят записать всё во всех вкладках —
    /// и в «Мире», и в «Данных», где у Ctrl+S свой смысл.
    /// Кнопки «Сохранить файл» и «Сохранить проект» в полосе окна: файл — тот, что
    /// правят в видимой вкладке (здесь скрипт «Логики»), проект — всё несохранённое.
    #[test]
    fn save_file_and_project_buttons() {
        let dir =
            std::env::temp_dir().join(format!("reyvec-mouse-savefile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        let scene = dir.join("scenes/empty.rscene");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let script = dir.join("scripts/door.luau");
        std::fs::write(&script, "-- дверь\n").unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Сохранить проект");
        assert_eq!(bot.saved_all, 1);
        bot.ui.show_script(&script);
        bot.settle();
        bot.ui.code.as_mut().unwrap().text = "-- дверь открыта\n".into();
        bot.click("Сохранить файл");
        assert_eq!(
            std::fs::read_to_string(&script).unwrap(),
            "-- дверь открыта\n"
        );
        assert!(!bot.ui.code.as_ref().unwrap().dirty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// «Отменить» и «Вернуть» в полосе окна — одни на все вкладки (Роман, 2026-12-12): в
    /// скрипте «Логики» отменяют правку текста, а не сцену; своих кнопок у вкладок нет.
    #[test]
    fn undo_and_redo_buttons_follow_the_visible_tab() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        let scene = dir.join("scenes/empty.rscene");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let script = dir.join("scripts/door.luau");
        std::fs::write(&script, "-- дверь\n").unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        let enabled = |bot: &Bot, name: &str| !bot.find(name).disabled;
        assert!(!enabled(&bot, "Отменить"), "в пустой сцене отменять нечего");
        bot.ui.show_script(&script);
        bot.settle();
        let field = bot.find("-- дверь\n").rect;
        bot.click_at(field.center());
        bot.type_text("-- открыта");
        let typed = bot.ui.code.as_ref().unwrap().text.clone();
        assert_ne!(typed, "-- дверь\n");
        assert!(enabled(&bot, "Отменить"));
        for _ in 0..5 {
            if !enabled(&bot, "Отменить") {
                break;
            }
            bot.click("Отменить");
        }
        assert_eq!(bot.ui.code.as_ref().unwrap().text, "-- дверь\n");
        assert!(bot.ui.take_actions().is_empty(), "сцену не трогали");
        assert!(enabled(&bot, "Вернуть"));
        while enabled(&bot, "Вернуть") {
            bot.click("Вернуть");
        }
        assert_eq!(bot.ui.code.as_ref().unwrap().text, typed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Пр.6: «Играть» — вся игра отдельным окном, с меню или с открытой сцены; рядом
    /// «Симуляция» (в окне сцены, F5) и «Без героя». В «Интерфейсе» «Играть» тоже есть.
    #[test]
    fn play_game_offers_menu_or_open_scene() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-game-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.rscene");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.find("Симуляция");
        bot.find("Без героя");
        bot.click("Играть");
        bot.click("С этой сцены");
        bot.click("Играть");
        bot.click("С начала (главное меню)");
        assert_eq!(bot.games, [true, false]);
        bot.click("Интерфейс");
        bot.settle();
        bot.click("Играть");
        bot.click("С начала (главное меню)");
        assert_eq!(bot.games, [true, false, false]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_all_from_keys_in_any_tab() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-saveall-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        let keys = Event::Key {
            key: Key::S,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND | Modifiers::SHIFT,
        };
        bot.frame(vec![keys.clone()]);
        assert_eq!(bot.saved_all, 1, "в «Мире»");
        bot.ui.open_workspace(super::super::layout::DATA_WORKSPACE);
        bot.settle();
        bot.frame(vec![keys]);
        assert_eq!(bot.saved_all, 2, "в «Данных»");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// К.2: вкладки на всё окно («Данные», «Сюжет») рисуются через общий разъём: таблица
    /// создаётся мышью и записывается, заметки видны деревом, просьба «открыть уровень»
    /// уводит в «Мир».
    #[test]
    fn full_window_tabs_work_through_the_shell() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-tools-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = dir.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene.clone(), text);
        bot.ui.open_workspace(super::super::layout::DATA_WORKSPACE);
        bot.settle();
        bot.click("+ таблица");
        bot.settle();
        let tables: Vec<_> = std::fs::read_dir(dir.join("data"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.path()
                    .extension()
                    .is_some_and(|x| x == super::super::ext::TABLE)
            })
            .collect();
        assert_eq!(tables.len(), 1, "новая таблица записана");
        bot.ui.open_workspace(super::super::layout::STORY_WORKSPACE);
        bot.settle();
        assert!(!bot.all("Персонажи").is_empty(), "дерево сюжета нарисовано");
        assert!(!bot.ui.tabs_unsaved());
        bot.ui
            .handle_requests_for_test(vec![super::super::tool::Request::Go(
                super::super::link::Link::file(scene.clone()),
            )]);
        assert_eq!(bot.ui.workspace_name(), "Мир");
        bot.settle();
        // К.4: ссылка на таблицу ведёт в «Данные», на заметку — в «Сюжет»; «назад» и
        // «вперёд» ходят по этим местам через вкладки.
        let table = tables[0].path();
        bot.ui
            .handle_requests_for_test(vec![super::super::tool::Request::Go(
                super::super::link::Link::file(table),
            )]);
        bot.settle();
        assert_eq!(bot.ui.workspace_name(), "Данные");
        let note = std::fs::read_dir(dir.join("story/characters"))
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .next()
            .unwrap();
        bot.ui
            .handle_requests_for_test(vec![super::super::tool::Request::Go(
                super::super::link::Link::file(note),
            )]);
        bot.settle();
        assert_eq!(bot.ui.workspace_name(), "Сюжет");
        bot.click("Шаг назад");
        bot.settle();
        assert_eq!(bot.ui.workspace_name(), "Данные");
        bot.click("Шаг назад");
        bot.settle();
        assert_eq!(bot.ui.workspace_name(), "Мир");
        bot.click("Шаг вперёд");
        bot.settle();
        assert_eq!(bot.ui.workspace_name(), "Данные");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Раунд 9: кнопка со значком из библиотеки, значок меняется полем «Значок» в
    /// панели «Стиль» и убирается крестиком; кнопка-значок — без надписи.
    #[test]
    fn add_menu_has_groups_search_recent_and_favourites() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-addmenu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        let tile = |bot: &Bot, name: &str| {
            bot.widgets
                .iter()
                .any(|w| w.label == name && w.role == Role::Button)
        };

        // Пусто в «Недавних» — открыта «Раскладка»; щелчок по группе меняет плитки.
        bot.click("Добавить блок");
        assert!(tile(&bot, "Столбец") && !tile(&bot, "Кнопка"));
        bot.click("Кнопки");
        assert!(tile(&bot, "Кнопка") && tile(&bot, "Кнопка-значок"));
        assert!(!tile(&bot, "Столбец"));

        // Поиск сразу под курсором, Enter ставит первый найденный и закрывает меню.
        bot.type_text("полос");
        assert!(read().contains("Bar(0.6)"), "{}", read());
        assert!(!tile(&bot, "Элементы библиотеки"), "меню закрылось");

        // Снова открыть — «Недавние» с полоской; ★ — она и в «Избранном».
        bot.click("Добавить блок");
        assert!(tile(&bot, "Полоска") && !tile(&bot, "Столбец"));
        bot.click("В избранное");
        bot.click("Избранное");
        assert!(tile(&bot, "Полоска"));
        bot.find("Убрать из избранного");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn button_icon_is_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Кнопка со значком");
        assert!(
            read().contains("Button(\"Играть\", icon: \"play\")"),
            "{}",
            read()
        );
        let field = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.label == "Значок кнопки")
            .expect("поле значка")
            .clone();
        assert_eq!(field.value, "play");
        bot.click_at(field.rect.center());
        bot.type_text("ph:gear");
        assert!(
            read().contains("Button(\"Играть\", icon: \"ph:gear\")"),
            "{}",
            read()
        );
        // «×» в строке значка (другие «×» на панели — у других полей).
        let field = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.label == "Значок кнопки")
            .expect("поле значка")
            .clone();
        let clear = bot
            .all("Убрать значок, оставить надпись")
            .into_iter()
            .min_by(|a, b| {
                let d = |w: &Widget| (w.rect.center().y - field.rect.center().y).abs();
                d(a).total_cmp(&d(b))
            })
            .expect("крестик у значка");
        bot.click_at(clear.rect.center());
        assert!(read().contains("Button(\"Играть\") {"), "{}", read());
        bot.add_block("Кнопка-значок");
        assert!(read().contains("Button(icon: \"settings\")"), "{}", read());
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.1: значения в скобках блоков правятся мышью — связь ползунка с данными,
    /// подсказка поля ввода, имя значка, значение полоски из данных.
    #[test]
    fn block_values_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        let set = |bot: &mut Bot, block: &str, field: &str, now: &str, typed: &str| {
            bot.add_block(block);
            let w = bot
                .widgets
                .iter()
                .find(|w| w.role == Role::TextInput && w.label == field)
                .unwrap_or_else(|| panic!("нет поля «{field}» у «{block}»"))
                .clone();
            assert_eq!(w.value, now, "{block}: {field}");
            bot.click_at(w.rect.center());
            bot.type_text(typed);
        };
        set(
            &mut bot,
            "Ползунок",
            "Связь с данными",
            "settings.audio.volume",
            "settings.audio.music_volume",
        );
        assert!(
            read().contains("Slider($settings.audio.music_volume, from: 0, to: 1"),
            "{}",
            read()
        );
        set(&mut bot, "Поле ввода", "Подсказка поля", "", "Как зовут?");
        assert!(
            read().contains("TextField($settings.player.name, max: 16, hint: \"Как зовут?\")"),
            "{}",
            read()
        );
        set(&mut bot, "Значок", "Имя значка", "star", "sword");
        assert!(read().contains("Icon(\"sword\")"), "{}", read());
        set(
            &mut bot,
            "Полоска",
            "Значение полоски из данных",
            "0.6",
            "game.hero.hp / 5",
        );
        assert!(read().contains("Bar(game.hero.hp / 5)"), "{}", read());
        let parsed = reyvec_ui::UiScreen::parse(&read());
        assert!(parsed.is_ok(), "{:?}", parsed.err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СЛ.2: слой в дереве зовётся своим именем, глаз прячет его только в редакторе, а
    /// новый блок ложится в выбранный слой.
    /// Вз.7, Вт.6: «Поведение» без выбранного блока — «Данные экрана»: «Задать при открытии»
    /// создаёт скрипт с `screen.shown = ""` в `ui.on_open`. У кнопки с `.id` —
    /// «Скрипту слышно»: «+ В скрипт» дописывает обработчик и открывает скрипт на нём,
    /// второй раз — только открывает.
    #[test]
    fn logic_tab_writes_what_the_script_hears() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-heard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let file = dir.join("ui/lavka.rui");
        std::fs::write(
            &file,
            "screen Main {\n    Text(\"\\(screen.shown)\")\n    \
             Button(\"Купить\") { log(\"x\") }.id(buy)\n}\n",
        )
        .unwrap();
        let script = dir.join("ui/lavka.luau");
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.ui_tab("Поведение");
        bot.settle();
        bot.find("screen.shown");
        bot.click("Задать при открытии");
        bot.settle();
        let made = std::fs::read_to_string(&script)
            .unwrap_or_else(|_| panic!("скрипт не создан: {}", bot.ui.log_lines().join("\n")));
        assert!(
            made.contains("ui.on_open(\"Main\", function()\n    screen.shown = \"\""),
            "{made}"
        );
        assert_eq!(made.matches("screen.shown =").count(), 1, "{made}");
        let rui = std::fs::read_to_string(&file).unwrap();
        assert!(rui.contains("script(\"ui/lavka.luau\")"), "{rui}");
        // Скрипт открылся во вкладке «Логика» редактора: назад к экрану.
        bot.click("Интерфейс");
        bot.settle();
        bot.ui_tab("Поведение");
        bot.settle();
        bot.find("задаётся в скрипте");

        bot.select_ui("Button #buy «Купить»");
        bot.settle();
        bot.ui_tab("Поведение");
        bot.settle();
        // Заготовка уже ловит нажатие «buy»: первая строка — «К скрипту».
        bot.find("→ К скрипту");
        bot.click("+ В скрипт");
        bot.settle();
        let now = std::fs::read_to_string(&script).unwrap();
        assert!(now.contains("ui.on_hover(\"buy\", function(row)"), "{now}");
        assert_eq!(now.matches("ui.on_click(\"buy\"").count(), 1, "{now}");
        let code = bot
            .ui
            .code
            .as_ref()
            .expect("скрипт открыт в редакторе кода");
        assert_eq!(code.path, script);
        assert_eq!(code.text, now, "открыт новый текст, не старый");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Витрина UI: «Создать» у скрипта экрана — файл рядом с экраном с заготовкой,
    /// `script(…)` в `head`, файл открыт в редакторе кода.
    #[test]
    fn screen_script_is_created_from_the_card() {
        let dir =
            std::env::temp_dir().join(format!("reyvec-mouse-new-script-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/vitrina")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let file = dir.join("ui/vitrina/kalk.rui");
        std::fs::write(&file, "screen Main {\n    Text(\"0\")\n}\n").unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("kalk.rui");
        bot.settle();
        bot.select_ui("Холст «Main»");
        bot.click("Создать скрипт");
        bot.settle();
        let script = dir.join("ui/vitrina/kalk.luau");
        let made = std::fs::read_to_string(&script)
            .unwrap_or_else(|_| panic!("скрипт не создан: {}", bot.ui.log_lines().join("\n")));
        assert!(made.contains("ui.on_open(\"Main\", function()"), "{made}");
        let rui = std::fs::read_to_string(&file).unwrap();
        assert!(rui.contains("script(\"ui/vitrina/kalk.luau\")"), "{rui}");
        assert_eq!(
            bot.ui.code.as_ref().map(|c| c.path.clone()),
            Some(script.clone()),
            "скрипт открыт в редакторе кода"
        );
        assert_eq!(
            bot.ui.code.as_ref().and_then(|c| c.problem_text()),
            None,
            "скрипту экрана функция update не нужна"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn screen_script_field_suggests_scripts_and_makes_a_graph() {
        let dir =
            std::env::temp_dir().join(format!("reyvec-mouse-script-hints-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/menu")).unwrap();
        std::fs::create_dir_all(dir.join("ui/vitrina")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        std::fs::write(dir.join("ui/menu/glavnoe.luau"), "-- меню\n").unwrap();
        std::fs::write(dir.join("ui/menu/drugoe.luau"), "-- другое\n").unwrap();
        let file = dir.join("ui/vitrina/schet.rui");
        std::fs::write(
            &file,
            "screen Main {\n    Text(\"\\(screen.shown)\")\n    Button(\"Ещё\").id(more)\n}\n",
        )
        .unwrap();
        let read = || std::fs::read_to_string(&file).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("schet.rui");
        bot.settle();
        bot.select_ui("Холст «Main»");
        // Набрали часть имени — под полем подсказки, щелчок берёт скрипт сразу.
        bot.click("Скрипт экрана");
        bot.type_only("glav");
        bot.click("ui/menu/glavnoe.luau");
        bot.settle();
        assert!(
            read().contains("script(\"ui/menu/glavnoe.luau\")"),
            "{}",
            read()
        );
        // Скрипт стёрли из поля — снова «Создать граф»: файл узлов с событиями экрана.
        bot.click("Скрипт экрана");
        for key in [Key::A, Key::Backspace, Key::Enter] {
            bot.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: if key == Key::A {
                    Modifiers::COMMAND
                } else {
                    Modifiers::NONE
                },
            }]);
        }
        bot.settle();
        assert!(!read().contains("script("), "{}", read());
        bot.select_ui("Холст «Main»");
        bot.click("Создать граф");
        bot.settle();
        let graph = dir.join("ui/vitrina/schet.rlogic");
        let made = std::fs::read_to_string(&graph)
            .unwrap_or_else(|_| panic!("граф не создан: {}", bot.ui.log_lines().join("\n")));
        assert!(
            read().contains("script(\"ui/vitrina/schet.rlogic\")"),
            "{}",
            read()
        );
        let g = reyvec_script::graph::parse(&made).unwrap();
        let luau = reyvec_script::graph::to_luau(&g).unwrap().text;
        assert!(luau.contains("ui.on_open(\"Main\""), "{luau}");
        assert!(luau.contains("screen.shown = \"\""), "{luau}");
        assert!(luau.contains("ui.on_click(\"more\""), "{luau}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn layers_show_in_the_tree() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-layers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let file = dir.join("ui/sloi.rui");
        let src =
            "screen Main {\n    Layer(\"Низ\") { }\n    Layer(\"Окно\") { }.passthrough()\n}\n";
        std::fs::write(&file, src).unwrap();
        let read = || std::fs::read_to_string(&file).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.find("Слой «Низ»");
        bot.click("Спрятать: Слой «Окно»");
        bot.find("Показать: Слой «Окно»");
        assert_eq!(read(), src, "глаз файл не меняет");
        bot.select_ui("Слой «Низ»");
        bot.add_block("Текст");
        bot.settle();
        let mut s = reyvec_ui::UiScreen::parse(&read()).unwrap();
        s.show("Main");
        assert_eq!(
            shape(s.root().unwrap()),
            "Main(Layer(Text) Layer)",
            "{}",
            read()
        );
        // СЛ.3: текст — в слой «Окно» из меню строки дерева.
        let row = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::Button && w.label == "Text «Текст»")
            .expect("строка текста в дереве")
            .rect
            .center();
        bot.right_click_at(row);
        bot.click("В слой");
        bot.click("Окно");
        bot.settle();
        let mut s = reyvec_ui::UiScreen::parse(&read()).unwrap();
        s.show("Main");
        assert_eq!(
            shape(s.root().unwrap()),
            "Main(Layer Layer(Text))",
            "{}",
            read()
        );
        // «+ Слой» у холста, имя и «Мышь насквозь» у слоя.
        bot.select_ui("Холст «Main»");
        bot.click("+ Слой");
        bot.settle();
        assert!(read().contains("Layer(\"Слой 1\")"), "{}", read());
        bot.select_ui("Слой «Слой 1»");
        let w = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.label == "Имя слоя")
            .expect("поле имени слоя")
            .clone();
        bot.click_at(w.rect.center());
        bot.type_text("Подсказки");
        assert!(read().contains("Layer(\"Подсказки\")"), "{}", read());
        bot.select_ui("Слой «Подсказки»");
        bot.click("Мышь насквозь");
        bot.settle();
        assert_eq!(read().matches(".passthrough()").count(), 2, "{}", read());
        // СЛ.5: «Окно».
        bot.click("Окно");
        bot.settle();
        assert!(read().contains(".modal()"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Вз.4: у кнопки в «Поведение» → «Нажатие» — повтор, удержание и двойной щелчок.
    #[test]
    fn press_kinds_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-press-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Кнопка");
        bot.ui_tab("Поведение");
        bot.click("повторять, пока держат");
        bot.settle();
        assert!(read().contains(".repeat()"), "{}", read());
        bot.click("нажимать после удержания");
        bot.settle();
        assert!(read().contains(".hold()"), "{}", read());
        let w = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.label == "Двойной щелчок")
            .expect("поле двойного щелчка")
            .clone();
        bot.click_at(w.rect.center());
        bot.type_text("open, Main");
        assert!(read().contains(".double(open, Main)"), "{}", read());
        reyvec_ui::UiScreen::parse(&read()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.2: поведение блока мышью — плашка переключает да/нет в данных игры, тащится
    /// и висит над точкой мира.
    #[test]
    fn block_behaviour_is_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-beh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Прямоугольник");
        // Что делает блок — во вкладке «Поведение» интерфейса (И1).
        bot.ui_tab("Поведение");
        bot.click("Ничего");
        bot.click("Переключает да/нет");
        assert!(read().contains(".toggle($game.hero.dead)"), "{}", read());
        let field = |bot: &Bot, label: &str| {
            bot.widgets
                .iter()
                .find(|w| w.role == Role::TextInput && w.label == label)
                .unwrap_or_else(|| panic!("нет поля «{label}»"))
                .clone()
        };
        let w = field(&bot, "Данные поведения");
        assert_eq!(w.value, "game.hero.dead");
        bot.click_at(w.rect.center());
        bot.type_text("settings.audio.music");
        assert!(
            read().contains(".toggle($settings.audio.music)"),
            "{}",
            read()
        );
        bot.click("тащится");
        assert!(read().contains(".drag(1)"), "{}", read());
        // Вз.5: куда тащится.
        bot.click("не выходит из родителя");
        assert!(read().contains(".drag_limit(parent)"), "{}", read());
        bot.choose("куда угодно", "только вбок");
        assert!(read().contains(".drag_limit(x, parent)"), "{}", read());
        // Клавиша (Вз.3): действие игры нажимает блок.
        bot.choose("Нет", "Прыжок");
        assert!(read().contains(".hotkey(\"прыжок\")"), "{}", read());
        // Подсказка (Вз.3б).
        let w = field(&bot, "Текст подсказки");
        bot.click_at(w.rect.center());
        bot.type_text("Сумка героя");
        assert!(read().contains(".tip(\"Сумка героя\")"), "{}", read());
        // Озвучка (ТК.10): что скажет голос и читать ли самому.
        let w = field(&bot, "Что скажет голос");
        bot.click_at(w.rect.center());
        bot.type_text("Сумка");
        assert!(read().contains(".alt(\"Сумка\")"), "{}", read());
        bot.click("читать, когда слова меняются");
        assert!(read().contains(".announce()"), "{}", read());
        // «Над точкой» — в «Стиль» → «Раскладка».
        bot.click("Стиль");
        let w = field(&bot, "Точка мира");
        bot.click_at(w.rect.center());
        bot.type_text("game.boss");
        assert!(read().contains(".follow(game.boss)"), "{}", read());
        bot.ui_tab("Поведение");
        bot.click("Переключает да/нет");
        bot.click("Ничего");
        assert!(!read().contains(".toggle("), "{}", read());
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok(), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.3: тексты со вставками данных игры и «виден, когда…» правятся мышью.
    /// Разделы справа открываются по имени: два раздела с одним именем открывались вместе.
    #[test]
    fn style_sections_have_different_names() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Main {\n    Column {\n        Bar(0.5)\n        Icon(\"sword\")\n        \
             Slider($settings.audio.volume)\n        Toggle($settings.audio.music)\n        \
             Grid(columns: 2) { Text(\"раз\") }\n        Button(\"Играть\") { log(\"1\") }\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        for row in ["Bar", "Icon", "Slider", "Toggle", "Grid", "Button «Играть»"] {
            bot.select_ui(row);
            bot.settle();
            // Заголовок раздела — кнопка во всю ширину панели высотой 22.
            let mut names: Vec<String> = bot
                .widgets
                .iter()
                .filter(|w| {
                    w.role == Role::Button
                        && w.rect.width() > 200.0
                        && (w.rect.height() - 22.0).abs() < 0.5
                })
                .map(|w| w.label.clone())
                .collect();
            assert!(names.len() > 3, "{row}: {names:?}");
            names.sort();
            let all = names.len();
            names.dedup();
            assert_eq!(
                all,
                names.len(),
                "{row}: имя раздела повторяется, {names:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_inserts_and_visibility_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-inserts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Текст");
        bot.click("+ Данные игры");
        bot.click("game.hero.coins");
        assert!(
            read().contains("Text(\"Текст \\(game.hero.coins)\")"),
            "{}",
            read()
        );
        let field = |bot: &Bot, label: &str| {
            bot.widgets
                .iter()
                .find(|w| w.role == Role::TextInput && w.label == label)
                .unwrap_or_else(|| panic!("нет поля «{label}»"))
                .clone()
        };
        let w = field(&bot, "Текст со вставками");
        assert_eq!(w.value, "Текст \\(game.hero.coins)");
        bot.click_at(w.rect.center());
        bot.type_text("Монет: \\(game.hero.coins)");
        assert!(
            read().contains("Text(\"Монет: \\(game.hero.coins)\")"),
            "{}",
            read()
        );
        bot.click("Виден по данным");
        bot.click("game.hero.dead");
        assert!(read().contains(".visible(game.hero.dead)"), "{}", read());
        let w = field(&bot, "Условие видимости");
        bot.click_at(w.rect.center());
        bot.type_text("game.hero.coins > 2");
        assert!(
            read().contains(".visible(game.hero.coins > 2)"),
            "{}",
            read()
        );
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok(), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Проверка Б.3: неверный путь во вставке не оставляет на холсте старое число, а
    /// вставка, набранная руками в обычном тексте, остаётся вставкой, а не буквами.
    #[test]
    fn a_wrong_insert_shows_on_the_canvas_and_a_typed_insert_stays_an_insert() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-b3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Текст");
        bot.click("+ Данные игры");
        bot.click("game.hero.coins");
        bot.settle();
        let shown = |bot: &Bot| {
            bot.ui
                .ui_screens()
                .shown_text_of_chosen()
                .unwrap_or_default()
        };
        let before = shown(&bot);
        assert!(
            before.starts_with("Текст") && before.len() > "Текст".len(),
            "{before}"
        );
        let field = |bot: &Bot, label: &str| {
            bot.widgets
                .iter()
                .find(|w| w.role == Role::TextInput && w.label == label)
                .unwrap_or_else(|| panic!("нет поля «{label}»"))
                .clone()
        };
        // Неверный путь: холст не держит старое число.
        let w = field(&bot, "Текст со вставками");
        bot.click_at(w.rect.center());
        bot.type_text("Монет: \\(game.hero.nety)");
        bot.settle();
        assert!(read().contains("\\(game.hero.nety)"), "{}", read());
        let now = shown(&bot);
        assert!(now.starts_with("Монет: "), "холст показывает старое: {now}");
        assert_ne!(now, before);
        // Вставку убрали — текст обычный; набрали её руками — снова вставка.
        let w = field(&bot, "Текст со вставками");
        bot.click_at(w.rect.center());
        bot.type_text("Монет: ");
        bot.settle();
        assert!(read().contains("Text(\"Монет:\")"), "{}", read());
        let w = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.value == "Монет:")
            .expect("поле обычного текста")
            .clone();
        bot.click_at(w.rect.center());
        bot.type_text("Монет: \\(game.hero.coins)");
        bot.settle();
        assert!(
            read().contains("Text(\"Монет: \\(game.hero.coins)\")"),
            "{}",
            read()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.5: роль, слой и скрипт экрана, свой тон и переменная темы блока — мышью.
    #[test]
    fn screen_and_theme_values_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-scr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        let field = |bot: &Bot, label: &str| {
            bot.widgets
                .iter()
                .find(|w| w.role == Role::TextInput && w.label == label)
                .unwrap_or_else(|| panic!("нет поля «{label}»"))
                .clone()
        };
        bot.click("Холст «Main»");
        bot.click("По роли");
        bot.click("Меню");
        assert!(read().contains(".tier(menu)"), "{}", read());
        bot.click("Нет");
        bot.click("Окно разговора");
        assert!(read().contains(".role(say)"), "{}", read());
        let w = field(&bot, "Скрипт экрана");
        bot.click_at(w.rect.center());
        bot.type_text("scenes/scripts/ekrany/menu.rlogic");
        assert!(
            read().contains("script(\"scenes/scripts/ekrany/menu.rlogic\")"),
            "{}",
            read()
        );
        bot.click("Добавить кнопку");
        bot.settle();
        bot.click("Как в теме");
        bot.click("Ошибка");
        assert!(read().contains(".tone(error)"), "{}", read());
        let w = field(&bot, "Новая переменная");
        bot.click_at(w.rect.center());
        bot.type_text("gap: 4");
        assert!(read().contains(".var(gap: 4)"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// СВ.6: повтор `for` и условие `if` вокруг блока — мышью: обернуть, поправить,
    /// убрать.
    #[test]
    fn wraps_are_set_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.add_block("Текст");
        bot.click("+ Повтор…");
        bot.settle();
        assert!(
            read().contains("    for item in 3 {\n        Text("),
            "{}",
            read()
        );
        let w = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.label == "Повтор вокруг блока")
            .expect("поле повтора")
            .clone();
        assert_eq!(w.value, "item in 3");
        bot.click_at(w.rect.center());
        bot.type_text("item in 2");
        assert!(read().contains("for item in 2 {"), "{}", read());
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok(), "{}", read());
        bot.click("Убрать повтор");
        bot.settle();
        assert!(!read().contains("for "), "{}", read());
        bot.click("+ Если…");
        bot.settle();
        assert!(
            read().contains("    if game.hero.hp < 2 {\n        Text("),
            "{}",
            read()
        );
        assert!(reyvec_ui::UiScreen::parse(&read()).is_ok(), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11б: экран интерфейса собран мышкой с нуля — новый файл, блоки из библиотеки
    /// щелчком и перетаскиванием, перенос, копия, правка текста, новый экран.
    #[test]
    fn game_screen_is_built_with_the_mouse_from_scratch() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || {
            let src = std::fs::read_to_string(&file).unwrap();
            let s = reyvec_ui::UiScreen::parse(&src).unwrap_or_else(|e| panic!("{e}\n{src}"));
            (shape(s.root().unwrap()), src)
        };
        assert_eq!(read().0, "Main");

        // Готовое меню, внутрь него — текст, он едет вверх и получает свои слова.
        bot.add_block("Меню");
        assert_eq!(read().0, "Main(Column(Text Button Button Button))");
        bot.add_block("Текст");
        assert_eq!(read().0, "Main(Column(Text Button Button Button Text))");
        bot.click("Выше");
        assert_eq!(read().0, "Main(Column(Text Button Button Text Button))");
        let field = bot
            .widgets
            .iter()
            .find(|w| w.role == Role::TextInput && w.value == "Текст")
            .expect("поле текста блока")
            .clone();
        bot.click_at(field.rect.center());
        bot.type_text("Привет");
        assert!(read().1.contains("Text(\"Привет\")"), "{}", read().1);

        // Полоску тащат из библиотеки (она открыта справа от дерева) и бросают на верх
        // строки «Играть» — встаёт перед ней.
        bot.find_block("Полоска");
        let bar = bot
            .widgets
            .iter()
            .find(|w| w.label == "Полоска" && w.role == Role::Button)
            .expect("плитка «Полоска»")
            .rect
            .center();
        let row = bot.find("Button «Играть»").rect;
        bot.drag(bar, pos2(row.center().x, row.top() + 2.0));
        assert_eq!(read().0, "Main(Column(Text Bar Button Button Text Button))");
        // Строку «Выйти» тащат на низ заголовка «Меню» — она переезжает за него.
        let quit = bot.find("Button «Выйти»").rect.center();
        let title = bot.find("Text «Меню»").rect;
        bot.drag(quit, pos2(title.center().x, title.bottom() - 2.0));
        assert_eq!(read().0, "Main(Column(Text Button Bar Button Button Text))");

        // Копия и «Убрать».
        bot.select_ui("Text «Привет»");
        bot.click("Копия");
        assert_eq!(
            read().0,
            "Main(Column(Text Button Bar Button Button Text Text))"
        );
        bot.click("Убрать");
        assert_eq!(read().0, "Main(Column(Text Button Bar Button Button Text))");
        bot.click("Отменить");
        assert_eq!(
            read().0,
            "Main(Column(Text Button Bar Button Button Text Text))"
        );

        // Имя кнопке — правой кнопкой по строке дерева, «Переименовать».
        bot.right_click("Button «Играть»");
        bot.click("Переименовать");
        bot.type_text("play");
        assert!(read().1.contains(".id(play)"), "{}", read().1);
        bot.find("Button #play «Играть»");
        // Глаз прячет блок только в редакторе: в файле ничего не меняется.
        let before = read().1;
        bot.click("Спрятать: Button #play «Играть»");
        bot.find("Показать: Button #play «Играть»");
        assert_eq!(read().1, before);

        // Второй экран — пустой («Создать» → «Новый экран в открытом файле»), в него
        // ставится готовое окно.
        bot.click("Создать");
        bot.click("Новый экран в открытом файле");
        bot.find("new_screen.rui · Screen2");
        // «Открыть» → значок у файла: каждый его экран в своей вкладке (И.11н).
        bot.click("Открыть");
        // Окно ещё раз-другой меняет высоту, пока не встанет на место.
        bot.settle();
        bot.click("Открыть все экраны во вкладках");
        bot.find("new_screen.rui · Main");
        bot.find("new_screen.rui · Screen2");
        assert!(read().1.contains("screen Screen2 {"), "{}", read().1);
        bot.add_block("Окно");
        let src = read().1;
        let mut s = reyvec_ui::UiScreen::parse(&src).unwrap();
        s.show("Screen2");
        assert_eq!(
            shape(s.root().unwrap()),
            "Screen2(Column(Text Text Button))"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11з: плавающая панель добавляет блоки, ручки рамки меняют размер и
    /// поворачивают выбранный блок — в файле `.width`, `.height`, `.rotate`.
    #[test]
    fn screen_frame_handles_resize_and_turn() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-frame-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить прямоугольник");
        assert!(read().contains("Rect()"), "{}", read());
        bot.settle();
        // Угол рамки тянут вправо-вниз: блок шире и выше.
        let corner = bot.find("Размер 1 1").rect.center();
        bot.drag(corner, corner + vec2(60.0, 30.0));
        let src = read();
        let size: Vec<f32> = src
            .split("Rect().size(")
            .nth(1)
            .and_then(|t| t.split(')').next())
            .map(|t| t.split(',').map(|n| n.trim().parse().unwrap()).collect())
            .unwrap_or_default();
        assert!(
            size.len() == 2 && size[0] > 210.0 && size[1] > 105.0,
            "{src}"
        );
        assert!(
            !src.contains(".width(") && !src.contains(".height("),
            "{src}"
        );
        // Кружок над рамкой тянут вправо и вниз — блок повёрнут.
        bot.settle();
        let knob = bot.find("Повернуть").rect.center();
        let (top, bottom) = (
            bot.find("Размер 0 -1").rect.center(),
            bot.find("Размер 0 1").rect.center(),
        );
        let center = pos2(knob.x, (top.y + bottom.y) * 0.5);
        let r = center.y - knob.y;
        // С Shift угол идёт шагами по 15°: ровно 90.
        bot.drag_with(knob, pos2(center.x + r, center.y), Modifiers::SHIFT);
        let src = read();
        assert!(src.contains(".rotate(90)"), "{src}");
        // Общая «Отменить» в верхней полосе убирает поворот, «Вернуть» — ставит обратно.
        bot.click("Отменить");
        assert!(!read().contains(".rotate("), "{}", read());
        bot.click("Вернуть");
        assert!(read().contains(".rotate(90)"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11и: действия кнопки собираются во вкладке «Поведение» — команда из меню, своя
    /// функция в скрипте рядом с экраном, порядок и удаление.
    #[test]
    fn button_actions_are_set_in_the_logic_tab() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-logic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить кнопку");
        assert!(read().contains("Button("), "{}", read());
        bot.ui_tab("Поведение");
        bot.click("+ Действие");
        bot.click("Назад");
        // У новой кнопки уже есть «Написать в консоль»; «Назад» встаёт вторым.
        let src = read();
        assert!(src.find("log(") < src.find("back()"), "{src}");
        // Своя функция: дописана в new_screen.luau, кнопка её зовёт.
        bot.click("+ Действие");
        bot.click("Новая функция…");
        // Поле имени получает курсор само: имя и Enter.
        bot.type_text("start_game");
        let src = read();
        assert!(
            src.contains("back()") && src.contains("start_game()"),
            "{src}"
        );
        let script = std::fs::read_to_string(dir.join("ui/new_screen.luau")).unwrap();
        assert!(script.contains("function start_game()"), "{script}");
        // «Раньше» у последнего действия ставит его перед «Назад», «Убрать» у первого —
        // убирает запись в консоль.
        let up = bot.all("Раньше");
        let up = up
            .iter()
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .unwrap();
        bot.click_at(up.rect.center());
        let src = read();
        assert!(src.find("start_game()") < src.find("back()"), "{src}");
        bot.click("Убрать действие");
        let src = read();
        assert!(
            !src.contains("log(") && src.contains("start_game()"),
            "{src}"
        );
        assert_eq!(src.matches("back()").count(), 1, "{src}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11к: «Симуляция» оживляет экран: кнопки нажимаются, экраны сменяются, а что
    /// сделала бы игра — в «Консоли». Esc возвращает к правке на первый экран.
    #[test]
    fn screen_simulation_presses_buttons_and_logs_reactions() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/menu.rui"),
            "screen Main {\n    Column {\n        Button(\"Настройки\") { open(Settings) }\n        \
             Button(\"Играть\") { start_game(2) }\n        Button(\"Выход\") { quit() }\n    \
             }\n}\nscreen Settings {\n    Button(\"Назад\") { log(\"готово\") back() }\n}\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ui/menu.luau"),
            "function start_game(level)\n    ui.log(level)\nend\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.click("Симуляция");
        let press = |bot: &mut Bot, label: &str| {
            let at = bot
                .ui
                .ui_button_at(label)
                .unwrap_or_else(|| panic!("на экране нет кнопки «{label}»"));
            bot.click_at(at);
        };
        press(&mut bot, "Играть");
        press(&mut bot, "Выход");
        press(&mut bot, "Настройки");
        // Экран сменился: видна кнопка «Назад», её нажатие возвращает.
        press(&mut bot, "Назад");
        assert!(bot.ui.ui_button_at("Настройки").is_some());
        let log = bot.ui.log_lines().join("\n");
        for want in [
            "Симуляция экрана «Main»",
            "start_game(2): функция из menu.luau",
            "консоль: 2",
            "quit(): в игре здесь игра закроется",
            "→ переход на экран «Settings»",
            "консоль: \"готово\"",
            "← назад, на экран «Main»",
        ] {
            assert!(log.contains(want), "нет «{want}» в консоли:\n{log}");
        }
        // Esc — снова правка: щелчок по кнопке выбирает её, а не нажимает.
        bot.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        bot.settle();
        assert!(
            bot.ui
                .log_lines()
                .iter()
                .any(|l| l.contains("Симуляция экрана закончена"))
        );
        let before = bot.ui.log_lines().len();
        press(&mut bot, "Выход");
        assert_eq!(bot.ui.log_lines().len(), before);
        assert!(!bot.all("Размер 1 1").is_empty(), "кнопка не выбрана");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11м: пока угол рамки тянут, блок в окне уже другого размера, а файл прежний;
    /// Ctrl+Z, Ctrl+Y и Delete работают с клавиатуры.
    #[test]
    fn frame_drag_is_seen_live_and_keys_undo() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить прямоугольник");
        bot.settle();
        let before = read();
        let corner = bot.find("Размер 1 1").rect.center();
        bot.frame(vec![Event::PointerMoved(corner)]);
        bot.frame(vec![Event::PointerButton {
            pos: corner,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        let mut widths = Vec::new();
        for k in 1..=6 {
            bot.frame(vec![Event::PointerMoved(
                corner + vec2(10.0 * k as f32, 5.0 * k as f32),
            )]);
            if let Some(r) = bot.ui.ui_screens().preview_rect(&[0]) {
                widths.push(r[2] - r[0]);
            }
        }
        // Тянут: на показе блок шире с каждым шагом, файл не тронут.
        assert!(widths.len() >= 2, "нет показа правки");
        assert!(
            widths.windows(2).all(|w| w[1] >= w[0]) && widths[widths.len() - 1] > widths[0],
            "{widths:?}"
        );
        assert_eq!(read(), before);
        bot.frame(vec![Event::PointerButton {
            pos: corner + vec2(60.0, 30.0),
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        bot.settle();
        let sized = read();
        assert!(sized.contains(".size("), "{sized}");
        assert!(bot.ui.ui_screens().preview_rect(&[0]).is_none());
        let key = |bot: &mut Bot, key: Key, modifiers: Modifiers| {
            bot.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]);
            bot.settle();
        };
        key(&mut bot, Key::Z, Modifiers::COMMAND);
        assert_eq!(read(), before);
        key(&mut bot, Key::Y, Modifiers::COMMAND);
        assert_eq!(read(), sized);
        key(&mut bot, Key::Delete, Modifiers::NONE);
        assert!(!read().contains("Rect("), "{}", read());
        key(&mut bot, Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
        assert!(
            !read().contains("Rect("),
            "повтор без отменённого ничего не меняет"
        );
        key(&mut bot, Key::Z, Modifiers::COMMAND);
        assert_eq!(read(), sized);
        // Настройки просмотра — под шестерёнкой в строке вкладок (И.11н).
        assert!(bot.all("Окно игры").is_empty());
        bot.click("Настройки просмотра");
        bot.find("Окно игры");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.11о: текстовый режим — файл текстом, рядом экран; правильный текст через миг
    /// записан, с ошибкой — нет, и видно строку ошибки.
    #[test]
    fn text_mode_writes_only_text_that_parses() {
        let dir = std::env::temp_dir().join(format!("reyvec-mouse-text-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/styles")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/styles/look.rui"),
            "style Button { .padding(8) }\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Текстовый");
        // Слева — все файлы .rui, и стили тоже.
        bot.find("look.rui");
        let field = bot
            .widgets
            .iter()
            .filter(|w| w.role == Role::MultilineTextInput || w.role == Role::TextInput)
            .max_by(|a, b| a.rect.area().total_cmp(&b.rect.area()))
            .map(|w| w.rect.center())
            .expect("нет поля текста");
        bot.click_at(field);
        let wait = |bot: &mut Bot| {
            std::thread::sleep(
                super::super::ui_screens::text::CHECK_AFTER + std::time::Duration::from_millis(80),
            );
            bot.settle();
        };
        bot.frame(vec![Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        bot.type_only("screen Main {\n    Button(\"Играть\") { back() }\n}\n");
        wait(&mut bot);
        assert!(read().contains("Button(\"Играть\")"), "{}", read());
        // Ошибка: файл прежний, внизу — что не так.
        let good = read();
        bot.type_only("Button(");
        wait(&mut bot);
        assert_eq!(read(), good);
        assert!(
            bot.widgets
                .iter()
                .any(|w| w.value.starts_with("Не записано") || w.label.starts_with("Не записано")),
            "нет строки ошибки"
        );
        // Каркас (К.2б) знает о незаписанном тексте только через разъём вкладки.
        assert!(bot.ui.tabs_unsaved());
        assert!(
            bot.ui
                .save_tabs()
                .iter()
                .any(|l| l.contains("текст экрана «new_screen.rui»")),
            "{:?}",
            bot.ui.save_tabs()
        );
        bot.click("Визуальный");
        bot.find("Добавить кнопку");
        // «Сбросить вкладку» после ошибки — тоже через разъём: вкладка начисто.
        bot.ui
            .tool_mut(super::super::layout::UI_WORKSPACE)
            .unwrap()
            .reset();
        assert!(!bot.ui.tabs_unsaved());
        bot.settle();
        bot.find("Добавить блок");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Л.8: вся логика комнаты-головоломки (точка появления, счётчик-замок, провода плит
    /// и рычага, урон шипов, пути плота и лифта) собрана щелчками и цифрами в «Логике». Сцена
    /// совпадает с написанной руками и проходится.
    /// ЛВ.2: поведение узлами собирается мышью. Провод из события, брошенный в пустоту,
    /// открывает поиск подходящих узлов; выбранный узел встаёт и сразу подключается;
    /// предмет пишется в карточке; сохранённый граф переводится в Luau.
    /// Роман 2026-12-09: левая кнопка выделяет (щелчок по узлу — только его, рамка по
    /// пустому месту — все внутри), Delete убирает выделенные.
    #[test]
    fn nodes_are_picked_with_the_left_button_and_deleted() {
        let dir = std::env::temp_dir().join(format!("reyvec-pick-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vybor.rlogic");
        std::fs::write(&file, crate::editor::logic_nodes::STARTER).unwrap();
        let scene = root().join("scenes/logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        bot.settle();
        fn nodes(bot: &Bot) -> &crate::editor::logic_nodes::NodeGraph {
            bot.ui.code.as_ref().unwrap().nodes().unwrap()
        }
        let group = |bot: &Bot, title: &str| {
            bot.widgets
                .iter()
                .find(|w| w.label.starts_with(&format!("{title}  ·")))
                .unwrap()
                .rect
                .center()
        };
        bot.click_at(group(&bot, "Ход"));
        bot.double_click(bot.find("Ждать").rect.center());
        let picked = |bot: &Bot| nodes(bot).picked(&bot.ctx).len();
        let head = |bot: &Bot, id: u32| {
            let g = nodes(bot);
            let r = g.rects[&id];
            g.view
                .to_screen(egui::pos2(r.center().x, r.top() + 14.0))
                .unwrap()
        };
        // Щелчок по шапке узла — выделен только он.
        let wait = nodes(&bot)
            .graph()
            .nodes
            .iter()
            .find(|n| n.kind == "wait")
            .unwrap()
            .id;
        for _ in 0..20 {
            bot.frame(Vec::new());
        }
        bot.click_at(head(&bot, wait));
        assert_eq!(picked(&bot), 1, "щелчок выделил узел");
        // Щелчок по пустому месту — выделение снято.
        let empty = nodes(&bot).view.to_screen(egui::pos2(60.0, 520.0)).unwrap();
        for _ in 0..20 {
            bot.frame(Vec::new());
        }
        bot.click_at(empty);
        assert_eq!(picked(&bot), 0, "щелчок мимо снял выделение");
        // Рамка левой кнопкой по пустому месту — выделены оба узла.
        let from = nodes(&bot).view.to_screen(egui::pos2(8.0, 8.0)).unwrap();
        let to = nodes(&bot)
            .view
            .to_screen(egui::pos2(900.0, 400.0))
            .unwrap();
        bot.drag(from, to);
        assert_eq!(picked(&bot), 2, "рамка выделила оба");
        // Delete — оба ушли.
        bot.frame(vec![Event::Key {
            key: Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        bot.settle();
        assert!(
            nodes(&bot).graph().nodes.is_empty(),
            "Delete убрал выделенные"
        );
        // Крестик в шапке убирает узел сразу.
        std::thread::sleep(std::time::Duration::from_millis(350));
        bot.double_click(bot.find("Ждать").rect.center());
        for _ in 0..5 {
            bot.frame(Vec::new());
        }
        let id = nodes(&bot).graph().nodes[0].id;
        let close = {
            let g = nodes(&bot);
            let r = g.rects[&id];
            g.view
                .to_screen(egui::pos2(r.right() - 18.0, r.top() + 16.0))
                .unwrap()
        };
        bot.click_at(close);
        bot.settle();
        assert!(nodes(&bot).graph().nodes.is_empty(), "крестик убрал узел");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ЛН.2: узлы берут из библиотеки справа. Двойной щелчок ставит узел следом за
    /// прошлым и сразу с проводом; узел тянут на холст мышью.
    #[test]
    fn library_nodes_are_added_with_double_clicks_and_drag() {
        let dir = std::env::temp_dir().join(format!("reyvec-ln2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cep.rlogic");
        std::fs::write(&file, crate::editor::logic_nodes::STARTER).unwrap();
        let scene = root().join("scenes/logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        bot.settle();
        fn nodes(bot: &Bot) -> &crate::editor::logic_nodes::NodeGraph {
            bot.ui.code.as_ref().unwrap().nodes().unwrap()
        }
        // Группы свёрнуты: узлов не видно, пока группу не раскрыли.
        assert!(bot.all("Ждать").is_empty(), "группа «Ход» свёрнута");
        let group = |bot: &Bot, title: &str| {
            bot.widgets
                .iter()
                .find(|w| w.label.starts_with(&format!("{title}  ·")))
                .unwrap_or_else(|| panic!("нет группы «{title}»"))
                .rect
                .center()
        };
        bot.click_at(group(&bot, "Ход"));
        bot.double_click(bot.find("Ждать").rect.center());
        bot.click_at(group(&bot, "Предметы уровня"));
        bot.double_click(bot.find("Показать").rect.center());
        let g = nodes(&bot).graph();
        let id = |kind: &str| g.nodes.iter().find(|n| n.kind == kind).expect(kind).id;
        let (wait, show) = (id("wait"), id("scene.show"));
        for (from, to) in [(1, wait), (wait, show)] {
            assert!(
                g.wires
                    .iter()
                    .any(|w| w.from == (from, "next".into()) && w.to == (to, "in".into())),
                "{from} → {to}: {:?}",
                g.wires
            );
        }
        // Узел тянут из библиотеки на холст: встаёт под мышью, без провода.
        // Раскрытые группы сворачиваются обратно — список снова короткий.
        bot.click_at(group(&bot, "Предметы уровня"));
        bot.click_at(group(&bot, "Ход"));
        bot.click_at(group(&bot, "Звук и эффекты"));
        for _ in 0..20 {
            bot.frame(Vec::new());
        }
        let from = bot.find("Тряска").rect.center();
        let to = nodes(&bot)
            .view
            .to_screen(egui::pos2(300.0, 420.0))
            .unwrap();
        bot.drag(from, to);
        let g = nodes(&bot).graph();
        let shake = g
            .nodes
            .iter()
            .find(|n| n.kind == "scene.shake")
            .expect("узел встал там, куда бросили");
        assert!((shake.at.0 - 300.0).abs() < 2.0 && (shake.at.1 - 420.0).abs() < 2.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nodes_are_built_with_the_mouse() {
        let dir = std::env::temp_dir().join(format!("reyvec-lv2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lovushka.rlogic");
        std::fs::write(&file, crate::editor::logic_nodes::STARTER).unwrap();
        let scenes = root().join("scenes");
        let scene = scenes.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        bot.settle();
        fn nodes(bot: &Bot) -> &crate::editor::logic_nodes::NodeGraph {
            bot.ui.code.as_ref().unwrap().nodes().unwrap()
        }
        let from = nodes(&bot)
            .pin_at(1, true, 0)
            .expect("выход события на экране");
        bot.drag(from, from + egui::vec2(220.0, 60.0));
        bot.type_only("Показать");
        let item = bot
            .widgets
            .iter()
            .filter(|w| w.label.trim() == "Показать")
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .expect("в меню провода есть «Показать»")
            .clone();
        bot.click_at(item.rect.center());
        let g = nodes(&bot).graph();
        let show = g
            .nodes
            .iter()
            .find(|n| n.kind == "scene.show")
            .expect("узел встал")
            .id;
        assert!(
            g.wires
                .iter()
                .any(|w| w.from == (1, "next".into()) && w.to == (show, "in".into())),
            "{:?}",
            g.wires
        );
        // Имя предмета — в поле карточки (подсказка «…»).
        bot.settle();

        // Библиотека узлов справа (ЛН.2): её поле поиска — не поле карточки.
        let library = bot.find("Узлы").rect.left();
        let field = bot
            .widgets
            .iter()
            .filter(|w| w.role == Role::TextInput && w.value.is_empty() && w.rect.left() < library)
            // Поле поиска поведений — слева; поле карточки — правее всех.
            .max_by(|a, b| a.rect.left().total_cmp(&b.rect.left()))
            .expect("поле «предмет»")
            .clone();
        // Поля холста доступность egui сообщает в координатах холста: на экран — через
        // `View`. Правый край поля: левый может лежать под проводом, а провод берёт
        // щелчок себе.
        let at = nodes(&bot)
            .view
            .to_screen(egui::pos2(field.rect.right() - 8.0, field.rect.center().y))
            .unwrap();
        bot.click_at(at);
        bot.type_only("шипы ловушки");
        bot.save_key();
        let saved = std::fs::read_to_string(&file).unwrap();
        let luau = reyvec_script::graph::to_luau(&reyvec_script::graph::parse(&saved).unwrap())
            .unwrap_or_else(|e| panic!("{e:?}\n{saved}"));
        assert!(
            luau.text
                .contains("function on_touch(me, hero)\n    scene.show(\"шипы ловушки\")"),
            "{}",
            luau.text
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ЛН.1: значение берётся прямо в поле узла через «▾» — без отдельного узла на холсте.
    #[test]
    fn field_value_is_picked_from_the_menu() {
        let dir = std::env::temp_dir().join(format!("reyvec-ln1-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("zhdat.rlogic");
        std::fs::write(&file, crate::editor::logic_nodes::STARTER).unwrap();
        let scene = root().join("scenes/logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        bot.settle();
        fn nodes(bot: &Bot) -> &crate::editor::logic_nodes::NodeGraph {
            bot.ui.code.as_ref().unwrap().nodes().unwrap()
        }
        let from = nodes(&bot).pin_at(1, true, 0).expect("выход события");
        bot.drag(from, from + egui::vec2(220.0, 60.0));
        bot.type_only("Ждать");
        let item = bot
            .widgets
            .iter()
            .filter(|w| w.label.trim() == "Ждать")
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .expect("в меню провода есть «Ждать»")
            .clone();
        bot.click_at(item.rect.center());
        bot.settle();
        let menu = bot
            .widgets
            .iter()
            .find(|w| w.label.starts_with("секунды: откуда"))
            .expect("у поля «секунды» есть «▾»")
            .clone();
        let at = nodes(&bot).view.to_screen(menu.rect.center()).unwrap();
        bot.click_at(at);
        bot.click("Поле героя");
        bot.click("герой X");
        let g = nodes(&bot);
        let wait = g
            .snarl
            .nodes()
            .find(|n| n.kind == "wait")
            .expect("узел «Ждать»");
        assert!(wait.folded.contains_key("секунды"), "значение в поле");
        assert!(
            !g.snarl.nodes().any(|n| n.kind == "value.hero"),
            "отдельного узла на холсте нет"
        );
        bot.save_key();
        let saved = std::fs::read_to_string(&file).unwrap();
        let luau = reyvec_script::graph::to_luau(&reyvec_script::graph::parse(&saved).unwrap())
            .unwrap_or_else(|e| panic!("{e:?}\n{saved}"));
        assert!(luau.text.contains("wait(hero.x)"), "{}", luau.text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ЛВ.4: «Разложить» расставляет узлы по ходу; правка видна как несохранённая.
    #[test]
    fn nodes_are_arranged_with_one_click() {
        let dir = std::env::temp_dir().join(format!("reyvec-lv4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("lovushka.rlogic");
        let sample = root().join("scenes/scripts/trap-nodes.rlogic");
        std::fs::copy(&sample, &file).unwrap();
        let scene = root().join("scenes/logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        bot.click("Разложить");
        let code = bot.ui.code.as_ref().unwrap();
        assert!(code.dirty(), "новые места узлов — правка файла");
        // Значения, свёрнутые в поля, места на холсте не занимают.
        let g = code.nodes().unwrap().visible_graph();
        assert!(g.nodes.len() > 4);
        bot.settle();
        // Нарисованные карточки — с полями, шапками и настройками — не перекрываются.
        let cards = &bot.ui.code.as_ref().unwrap().nodes().unwrap().rects;
        for a in &g.nodes {
            for b in g.nodes.iter().filter(|b| b.id > a.id) {
                let both = cards[&a.id].intersect(cards[&b.id]);
                assert!(
                    !both.is_positive(),
                    "узлы {} и {} наехали: {both:?}",
                    a.id,
                    b.id
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Каждый узел каталога рисуется карточкой обычного размера: ничто внутри не
    /// растягивает её на весь холст.
    #[test]
    fn every_node_card_has_a_sane_size() {
        let dir = std::env::temp_dir().join(format!("reyvec-cards-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let kinds = reyvec_script::graph::kinds();
        let nodes: String = kinds
            .iter()
            .enumerate()
            .map(|(i, k)| {
                let at = ((i % 10) * 600, (i / 10) * 500);
                format!(
                    "(id: {}, kind: \"{k}\", at: ({}, {})),\n",
                    i + 1,
                    at.0,
                    at.1
                )
            })
            .collect();
        let file = dir.join("vse.rlogic");
        std::fs::write(
            &file,
            format!("(format: \"reyvec-logic\", version: 1, nodes: [{nodes}])"),
        )
        .unwrap();
        let scene = root().join("scenes/logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.settle();
        bot.ui.show_script(&file);
        bot.settle();
        let cards = &bot.ui.code.as_ref().unwrap().nodes().unwrap().rects;
        assert!(cards.len() > 50, "{}", cards.len());
        for (id, r) in cards {
            assert!(
                r.width() < 560.0 && r.height() < 420.0,
                "{}: {:?}",
                kinds[*id as usize - 1],
                r.size()
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn puzzle_room_logic_is_built_with_the_mouse() {
        let dir = root().join("scenes");
        let scene = dir.join("puzzle-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let goal = SceneFile::parse_in(&text, Some(&dir)).unwrap();
        let mut bot = Bot::new(&root(), scene, without_logic(&text, &dir));
        bot.click("Логика");

        // Точка появления — пустой предмет с деталью.
        bot.new_empty("начало");
        bot.click("+ Деталь");
        bot.pick("Точка появления");
        bot.numbers("Место", &[Some(-5.2), Some(-0.78)]);

        // Счётчик-замок: открылся — дверь открывается.
        bot.new_empty("замок");
        bot.numbers("Место", &[Some(-1.4), Some(0.0)]);
        bot.click("+ Деталь");
        bot.pick("Счётчик-замок");
        bot.wire("дверь");

        // Плиты: нажата — плюс один и огонёк, отпущена — минус один и огонёк гаснет.
        for (plate, lamp) in [("дальняя плита", "огонёк 1"), ("плита у двери", "огонёк 2")]
        {
            bot.select(plate);
            bot.wire("замок");
            bot.wire("замок");
            bot.choose("нажата", "отпущена");
            bot.choose("плюс один", "минус один");
            bot.wire(lamp);
            bot.wire(lamp);
            bot.choose("нажата", "отпущена");
            bot.choose("показать", "спрятать");
        }

        // Шипы ранят на 5.
        bot.select("шипы");
        bot.click("+ Свойство");
        bot.pick("Урон");
        bot.numbers("Урон", &[Some(5.0)]);

        // Плот и лифт — готовая деталь «платформа», путь у неё уже есть: плот ждёт
        // рычага и едет на 0,8 м вправо, лифт ездит сам на 1,38 м вверх.
        bot.select("плот");
        bot.numbers("Точка 2", &[Some(0.8)]);
        bot.click("едет с начала");
        bot.select("рычаг");
        bot.wire("плот");
        bot.wire("плот");
        bot.choose("нажата", "отпущена");
        bot.choose("поехать", "встать");
        bot.select("лифт");
        bot.numbers("Точка 2", &[Some(0.0), Some(1.38)]);
        bot.numbers("Стоит", &[Some(1.2)]);

        // Сцена та же, что написана руками (порядок предметов не важен).
        let built = bot.file().clone();
        assert_eq!(built.nodes.len(), goal.nodes.len());
        // Новые предметы получили постоянные номера (Сб.1), старые остались без них; в
        // остальном — как руками.
        let id = |name: &str| built.nodes[index(&built, name)].id;
        assert_eq!((id("начало"), id("замок")), (Some(1), Some(2)));
        assert_eq!(built.nodes.iter().filter(|n| n.id.is_some()).count(), 2);
        for want in &goal.nodes {
            let mut got: NodeDesc = built.nodes[index(&built, &want.name)].clone();
            got.id = None;
            assert_eq!(&got, want, "предмет «{}»", want.name);
        }

        // И проходится: ящик на плиту, герой на дальнюю — дверь открыта; флажок ловит
        // после шипов.
        let mut lib = reyvec_vector::ShapeLibrary::new(0.001);
        let mut w = SceneWorld::new(&built, &mut lib, &mut ShapeCache::new()).unwrap();
        let mut t = run(&mut w, 0.0, 0.5);
        assert!((w.player_body().unwrap().pos[0] + 5.2).abs() < 0.01);
        assert!(w.move_body("ящик", [-1.85, -0.65]));
        stand(&mut w, -3.2);
        t = run(&mut w, t, 1.5);
        assert_eq!(w.counter("замок").unwrap().count, 2);
        assert_eq!(w.is_hidden("огонёк 1"), Some(false));
        assert_eq!(w.door("дверь").unwrap().open, 1.0);
        stand(&mut w, -0.6);
        t = run(&mut w, t, 0.3);
        assert_eq!(w.checkpoint("флажок 1"), Some(true));
        w.set_player_body(reyvec_scene::game::Body::new([1.5, -1.3]));
        run(&mut w, t, 0.5);
        let x = w.player_body().unwrap().pos[0];
        assert!((x + 0.6).abs() < 0.05, "не появился у флажка: {x}");
    }

    /// ЛК.2: настройки поведения правятся в карточке «Поведения», второе поведение
    /// добавляется из меню; в файл ложится список `behaviours` с `params`.
    #[test]
    fn behaviour_settings_are_set_with_the_mouse() {
        let dir = root().join("scenes");
        let scene = dir.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.select("плитка ловушки");
        bot.find("Задержка");
        bot.find("Держать");
        bot.numbers("Задержка", &[Some(0.9)]);
        let node = |bot: &Bot| bot.file().nodes[index(bot.file(), "плитка ловушки")].clone();
        let b = &node(&bot).behaviours;
        assert_eq!(b.len(), 1);
        assert_eq!(
            b[0].params.get("delay"),
            Some(&reyvec_scene::Prop::Number(0.9))
        );
        assert_eq!(
            b[0].params.get("hold"),
            Some(&reyvec_scene::Prop::Number(1.2))
        );

        bot.click("+ Поведение");
        bot.type_only("props");
        bot.pick("scripts/props-demo.luau");
        let b = node(&bot).behaviours;
        assert_eq!(b.len(), 2, "{b:?}");
        assert_eq!(b[1].file, "scripts/props-demo.luau");
        assert_eq!(
            b[0].params.get("delay"),
            Some(&reyvec_scene::Prop::Number(0.9))
        );
    }

    /// ЛК.3: в иерархии «Логики» фильтр «Только с логикой» оставляет предметы с
    /// деталями, скриптами и проводами.
    #[test]
    fn logic_filter_keeps_only_objects_with_logic() {
        let dir = root().join("scenes");
        let scene = dir.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.find("границы");
        bot.find("плита");
        bot.click("Только с логикой");
        assert!(bot.all("границы").is_empty(), "стены без логики спрятаны");
        bot.find("плита");
        bot.find("плитка ловушки");
        bot.click("Только с логикой");
        bot.find("границы");
    }

    /// ЛК.5: на странице «Поведения» «+» создаёт поведение из образца (открытие кода бот
    /// не исполняет — это `Action::OpenScript`).
    #[test]
    fn new_behaviour_from_the_library() {
        let dir = root().join("scenes");
        let made = dir.join("scripts/povedenie.luau");
        let _ = std::fs::remove_file(&made);
        let scene = dir.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.click("Поведения");
        bot.click("+");
        bot.pick("Каждый кадр");
        let ok = made.is_file();
        let text = std::fs::read_to_string(&made).unwrap_or_default();
        let _ = std::fs::remove_file(&made);
        assert!(ok, "файл поведения создан");
        assert!(text.contains("function update"), "{text}");
    }

    /// Образец узлами (демо-платформер): «+» → «Ходит туда-сюда» — файл `.rlogic`
    /// создан, узлы разложены, холст открывается без ошибок.
    #[test]
    fn walker_sample_is_made_from_the_menu() {
        let dir = root().join("scenes");
        let made = dir.join("scripts/hodit.rlogic");
        let _ = std::fs::remove_file(&made);
        let scene = dir.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.click("Поведения");
        bot.click("+");
        bot.pick("Ходит туда-сюда");
        bot.settle();
        // Открыть файл — дело каркаса (`Action::OpenScript`), бот его не исполняет.
        bot.ui.show_script(&made);
        for _ in 0..3 {
            bot.settle();
        }
        let text = std::fs::read_to_string(&made).unwrap_or_default();
        let _ = std::fs::remove_file(&made);
        assert!(text.contains("value.math"), "{text}");
        let code = bot.ui.code.as_ref().expect("файл открыт");
        let g = code.nodes().expect("холстом");
        assert_eq!(g.error_count(), 0);
        // Разложены: не все узлы в одной точке.
        let places: std::collections::BTreeSet<_> = g
            .graph()
            .nodes
            .iter()
            .map(|n| (n.at.0 as i32, n.at.1 as i32))
            .collect();
        assert!(places.len() > 3, "{places:?}");
    }

    /// КМ.4: в списке «Поведения» меню файла открывается правым щелчком по значку
    /// строки, а не только по имени.
    #[test]
    fn logic_file_row_menu_opens_on_the_icon() {
        let dir = root().join("scenes");
        let scene = dir.join("logic-room.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.click("Поведения");
        bot.settle();
        let name = bot
            .widgets
            .iter()
            .find(|w| w.label.starts_with("coin"))
            .unwrap_or_else(|| {
                panic!(
                    "нет строки coin: {:?}",
                    bot.widgets.iter().map(|w| &w.label).collect::<Vec<_>>()
                )
            })
            .rect;
        // Значок — слева от имени.
        bot.right_click_at(pos2(name.left() - 10.0, name.center().y));
        assert!(
            !bot.all_starting("Открыть в новой вкладке").is_empty(),
            "меню по значку строки"
        );
        assert!(!bot.all_starting("Удалить…").is_empty());
    }

    /// КМ.5: правая кнопка по строке листа «Данных» — меню строки; «Копия строки ниже»
    /// добавляет строку, «Удалить строку» есть в том же меню.
    #[test]
    fn data_sheet_row_has_a_menu() {
        let dir = std::env::temp_dir().join(format!("reyvec-data-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        for (rel, text) in reyvec_data::EXAMPLE {
            let p = dir.join("data").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.ui.open_workspace(super::super::layout::DATA_WORKSPACE);
        bot.settle();
        bot.ui
            .handle_requests_for_test(vec![super::super::tool::Request::Go(
                super::super::link::Link::file(dir.join("data/eda.rtable")),
            )]);
        bot.settle();
        let rows = |bot: &Bot| bot.all("hleb").len() + bot.all("hleb_2").len();
        let before = rows(&bot);
        let cell = bot.find("hleb").rect;
        // Пункт меню назван точно, без подсказки клавиш (у значков строки — «(Ctrl+D)»).
        let items = |bot: &Bot| bot.all("Копия строки ниже").len();
        assert_eq!(items(&bot), 0);
        bot.right_click_at(cell.center());
        assert_eq!(items(&bot), 1, "меню строки открыто");
        assert!(!bot.all("Удалить строку").is_empty());
        bot.click("Копия строки ниже");
        bot.settle();
        assert!(rows(&bot) > before, "копия строки добавлена");
        assert_eq!(items(&bot), 0, "меню закрыто");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Выход на уровень (Пр.2): деталь «Выход на уровень» ставится мышью, уровень и
    /// точка выбираются списками, провод к выходу сам становится «перейти».
    #[test]
    fn exit_to_another_level_is_set_with_the_mouse() {
        let dir = root().join("scenes");
        let scene = dir.join("level-yard.rscene");
        let text = std::fs::read_to_string(&scene).unwrap();
        let mut bot = Bot::new(&root(), scene, text);
        bot.click("Логика");
        bot.new_empty("люк");
        bot.click("+ Деталь");
        bot.pick("Выход на уровень");
        let exit = |bot: &Bot| {
            bot.file().nodes[index(bot.file(), "люк")]
                .exit
                .clone()
                .expect("у люка выход")
        };
        let to = exit(&bot).to;
        assert!(to.ends_with(".rscene") && to.contains('/'), "{to}");
        bot.choose(&to, "scenes/level-cellar.rscene");
        assert_eq!(exit(&bot).to, "scenes/level-cellar.rscene");
        bot.choose("начало уровня", "дверь во двор");
        assert_eq!(exit(&bot).point, "дверь во двор");
        // Провод от другого предмета к люку — действие «перейти».
        bot.new_empty("кнопка люка");
        bot.click("+ Деталь");
        bot.pick("Кнопка");
        bot.wire("люк");
        let w = &bot.file().nodes[index(bot.file(), "кнопка люка")].wires;
        assert_eq!(w[0].action, reyvec_scene::WireAction::Travel, "{w:?}");
    }
}
