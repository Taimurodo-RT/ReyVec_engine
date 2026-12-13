//! Библиотека готовых экранов и свои куски (И.13ж).
//!
//! - Готовые экраны (`templates/*.rui`, вшиты в редактор): главное меню с настройками,
//!   пауза с «Выйти в меню?», «Вы уверены?», экран игры (здоровье и монеты), сумка,
//!   загрузка. Все в одном тёмном виде, свои стили — в самом файле, тем не требуют.
//!   «Сюжетные экраны» (МС.3) — копия `engine-content/ui/story.rui`: игра берёт
//!   `ui/story.rui` проекта вместо экранов с полки движка.
//!   Окно «Создать» начинает новый файл с выбранного экрана, а «Новый экран в открытом
//!   файле» — дописывает его экраны в открытый файл.
//! - Свои куски: выбранный блок со всем внутри — «В библиотеку…» — файл
//!   `ui/library/<имя>.rui`. В библиотеке «Добавить блок» они в группе «Мои куски» и
//!   ставятся, как обычные блоки. Папка `ui/library` служебная: экранов в ней нет.

use super::*;

/// Папка своих кусков внутри `ui/`.
pub(crate) const PIECES: &str = "library";

/// Готовый экран: название, подсказка, имя файла, текст.
pub(crate) const SCREENS: [(&str, &str, &str, &str); 8] = [
    (
        "Главное меню",
        "Название, «Новая игра», «Продолжить», «Настройки» с громкостью и музыкой, «Выход»",
        "main_menu",
        include_str!("templates/main_menu.rui"),
    ),
    (
        "Пауза",
        "Затемнение мира, «Продолжить», «Сохранить», «Выйти в меню» с вопросом",
        "pause",
        include_str!("templates/pause.rui"),
    ),
    (
        "Вы уверены?",
        "Окно с вопросом и кнопками «Да» и «Нет»",
        "confirm",
        include_str!("templates/confirm.rui"),
    ),
    (
        "Экран игры",
        "Здоровье полоской и монеты в углу поверх мира",
        "hud",
        include_str!("templates/hud.rui"),
    ),
    (
        "Сумка",
        "Предметы сеткой с прокруткой, у каждого имя и число",
        "inventory",
        include_str!("templates/inventory.rui"),
    ),
    (
        "Загрузка",
        "Полоска загрузки и совет внизу экрана",
        "loading",
        include_str!("templates/loading.rui"),
    ),
    (
        "Сюжетные экраны",
        "Окно разговора с выборами, журнал, история, пузырь и голос за кадром — копия \
         экранов сюжета с полки движка: файл ui/story.rui игры заменяет их, его можно \
         перекрашивать",
        "story",
        include_str!("../../../../../engine-content/ui/story.rui"),
    ),
    (
        "Экран игры слоями",
        "Слои: полоса игры, подсказки сквозь мышь и окно «Сумка», которое закрывает всё под собой",
        "layers",
        include_str!("templates/layers.rui"),
    ),
];

/// Свой кусок библиотеки: имя и текст блока.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece {
    pub(crate) name: String,
    pub(crate) text: String,
}

/// Строка-шапка файла куска.
const PIECE_HEAD: &str =
    "// Кусок библиотеки «Интерфейса»: ставится через «Добавить блок» → «Мои куски».\n";

/// Свои куски папки `ui/library`, по имени.
pub(crate) fn pieces(ui_dir: &Path) -> Vec<Piece> {
    let mut out: Vec<Piece> = std::fs::read_dir(ui_dir.join(PIECES))
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "rui"))
                .filter_map(|p| {
                    let text = std::fs::read_to_string(&p).ok()?;
                    // Файлы с `piece` — элементы (группа «Элементы»), не куски.
                    if text.lines().any(|l| l.starts_with("piece ")) {
                        return None;
                    }
                    let body: String = text
                        .lines()
                        .skip_while(|l| l.trim_start().starts_with("//") || l.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    Some(Piece {
                        name: p.file_stem()?.to_string_lossy().into_owned(),
                        text: body.trim_end().to_owned(),
                    })
                })
                .filter(|p| !p.text.is_empty())
                .collect()
        })
        .unwrap_or_default();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Текст блока без отступа первой строки (как он стоит в файле, строки внутри — от его
/// начала).
fn dedent(text: &str, indent: &str) -> String {
    text.lines()
        .map(|l| l.strip_prefix(indent).unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Записать кусок `name` из блока в строке `line`, столбце `column` текста `src`.
pub(crate) fn save_piece(
    ui_dir: &Path,
    src: &str,
    line: u32,
    column: u32,
    name: &str,
) -> Result<PathBuf, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|', '.']) {
        return Err("имя куска — без / \\ : * ? \" < > | и точек".into());
    }
    let text = reyvec_ui::edit::block_text(src, line, column)?;
    let indent = reyvec_ui::edit::block_at(src, line, column)
        .map(|b| b.indent)
        .unwrap_or_default();
    let dir = ui_dir.join(PIECES);
    let path = dir.join(format!("{name}.rui"));
    if path.exists() {
        return Err(format!("кусок «{name}» уже есть"));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("папка не создана: {e}"))?;
    let body = dedent(&text, &indent);
    crate::editor::disk::write(&path, format!("{PIECE_HEAD}\n{}\n", body.trim_end()))
        .map_err(|e| format!("кусок не записан: {e}"))?;
    Ok(path)
}

/// Экраны готового файла без шапки-комментария: их дописывают в открытый файл. Имена
/// экранов, которые в файле уже есть, получают номер.
pub(crate) fn screens_for(text: &str, taken: &[String]) -> String {
    let body: String = text
        .lines()
        .skip_while(|l| l.trim_start().starts_with("//") || l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = body;
    for name in taken {
        let pat = format!("screen {name} {{");
        if out.contains(&pat) {
            let mut n = 2;
            while taken.contains(&format!("{name}{n}")) {
                n += 1;
            }
            out = out.replace(&pat, &format!("screen {name}{n} {{"));
            out = out.replace(&format!("open({name})"), &format!("open({name}{n})"));
        }
    }
    out
}

impl UiScreens {
    /// «Источник» в окне «Новый экран»: с чего начать — новый пустой холст или готовый
    /// экран из библиотеки движка.
    pub(super) fn template_picker(ui: &mut Ui, chosen: &mut Option<usize>, width: f32) {
        let shown = match chosen {
            Some(i) => SCREENS[*i].0,
            None => "Новый",
        };
        egui::ComboBox::from_id_salt("ui-create-source")
            .width(width)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(chosen.is_none(), "Новый")
                    .on_hover_text("Пустой холст размером с окно игры")
                    .clicked()
                {
                    *chosen = None;
                }
                ui.separator();
                for (i, (title, hint, ..)) in SCREENS.iter().enumerate() {
                    if ui
                        .selectable_label(*chosen == Some(i), *title)
                        .on_hover_text(*hint)
                        .clicked()
                    {
                        *chosen = Some(i);
                    }
                }
            });
    }

    /// Дописать экраны готового файла `i` в открытый файл.
    pub(super) fn add_template_screens(&mut self, i: usize) {
        let Some((title, _, _, text)) = SCREENS.get(i) else {
            return;
        };
        let taken: Vec<String> = self
            .open
            .as_ref()
            .and_then(|o| o.screen.as_ref())
            .map(|s| s.names().map(str::to_owned).collect())
            .unwrap_or_default();
        let added = screens_for(text, &taken);
        let done = self.with_src(|src| {
            let mut s = src.trim_end().to_owned();
            s.push_str(&format!(
                "\n\n// Готовый экран «{title}» из библиотеки.\n{added}\n"
            ));
            Ok(s)
        });
        let first = added
            .lines()
            .find_map(|l| l.strip_prefix("screen "))
            .and_then(|l| l.split_whitespace().next())
            .map(str::to_owned);
        match done.and_then(|t| self.write(&format!("экран «{title}»"), t)) {
            Ok(()) => {
                if let Some(name) = first {
                    self.show_screen(&name);
                }
            }
            Err(e) => {
                if let Some(o) = self.open.as_mut() {
                    o.note = Some(e);
                }
            }
        }
    }

    /// Группа «Мои куски» в библиотеке «Добавить блок».
    pub(super) fn own_pieces(&mut self, ui: &mut Ui, ops: &mut Vec<Op>, target: Option<Place>) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let list = pieces(&dir);
        ui.add_space(GAP_M);
        ui.label(RichText::new("Мои куски").small().color(TEXT_DIM));
        if list.is_empty() {
            ui.label(
                RichText::new("Пока нет: выберите блок и «В библиотеку…» справа")
                    .small()
                    .color(MUTED),
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for p in list {
                let r = ui
                    .add(
                        egui::Button::new(p.name.as_str())
                            .small()
                            .sense(Sense::click_and_drag()),
                    )
                    .on_hover_text(format!("ui/{PIECES}/{}.rui", p.name));
                r.dnd_set_drag_payload(Dragged::New(p.text.clone()));
                if r.clicked()
                    && let Some(place) = target
                {
                    ops.push(Op::Insert(place, p.text.clone()));
                }
            }
        });
    }

    /// «В библиотеку…» у выбранного блока: имя и запись куска.
    pub(super) fn piece_from_block(&mut self, ui: &mut Ui) {
        let Some(dir) = self.dir.clone() else {
            return;
        };
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(pos) = open
            .selected
            .as_ref()
            .and_then(|p| open.screen.as_ref()?.element(p))
            .map(|el| el.pos)
        else {
            return;
        };
        if pos.file != 0 {
            return;
        }
        let mut go = false;
        let mut cancel = false;
        match self.piece_name.as_mut() {
            None => {
                if ui
                    .button("В библиотеку…")
                    .on_hover_text(
                        "Блок со всем внутри станет своим куском: «Добавить блок» → «Мои \
                         куски» поставит его в любой экран проекта",
                    )
                    .clicked()
                {
                    self.piece_name = Some(String::new());
                }
            }
            Some(name) => {
                ui.horizontal(|ui| {
                    ui.label("Имя куска");
                    let r = ui.add(
                        egui::TextEdit::singleline(name)
                            .hint_text("карточка")
                            .desired_width(120.0),
                    );
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    go |= ui.button("Сохранить кусок").clicked();
                    cancel = named_icon(ui, "x", SMALL_ICON, "Отмена", "", true).clicked();
                });
            }
        }
        if cancel {
            self.piece_name = None;
        }
        if go && let Some(name) = self.piece_name.clone() {
            match self.with_src(|src| save_piece(&dir, src, pos.line, pos.column, &name)) {
                Ok(path) => {
                    self.piece_name = None;
                    self.said.push((
                        ACCENT,
                        format!("кусок «{}» в библиотеке: {}", name.trim(), path.display()),
                    ));
                }
                Err(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.note = Some(e);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Каждый готовый экран читается, у его кнопок нет мёртвых действий и функций без
    /// скрипта, тексты влезают, а с примером данных нет ошибок путей.
    /// СЛ.6: в экране слоями «Сумка» открывает окно, которое закрывает кнопки под собой,
    /// а «Закрыть» убирает его.
    #[test]
    fn layers_screen_opens_its_bag_window() {
        let src = include_str!("templates/layers.rui");
        let mut s = reyvec_ui::UiScreen::parse(src).unwrap();
        // Данные игры, как в примере редактора: без них полоска здоровья не считается.
        s.set_number("game.hero.hp", 3.0);
        s.set_number("game.hero.hp_max", 5.0);
        let view = [1920.0, 1080.0];
        let center = |s: &mut reyvec_ui::UiScreen, name: &str| {
            let t = s
                .draw(view)
                .targets
                .iter()
                .find(|t| t.name == name)
                .cloned();
            t.map(|t| [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5])
        };
        let click = |s: &mut reyvec_ui::UiScreen, at: [f32; 2]| {
            s.pointer_move(at);
            s.pointer_down();
            s.pointer_up();
        };
        assert!(center(&mut s, "Закрыть").is_none(), "окно спрятано");
        let bag = center(&mut s, "Сумка").unwrap();
        click(&mut s, bag);
        let close = center(&mut s, "Закрыть").expect("окно открылось");
        assert!(!s.pointer_move(bag), "под окном «Сумка» не нажимается");
        click(&mut s, close);
        assert!(center(&mut s, "Закрыть").is_none(), "окно закрылось");
    }

    #[test]
    fn every_ready_screen_reads_without_problems() {
        let dir = std::env::temp_dir().join(format!("reyvec-templates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (title, _, file, text) in SCREENS {
            let name = format!("{file}.rui");
            std::fs::write(dir.join(&name), text).unwrap();
            let (mut s, ..) = load(&dir, &name).unwrap_or_else(|e| panic!("«{title}»: {e}"));
            let f = super::super::sample::find(text);
            super::super::sample::Sample::default().apply(&f, &mut s, true);
            let names: Vec<String> = s.names().map(str::to_owned).collect();
            for n in &names {
                assert!(s.show(n), "«{title}»: экран {n}");
                s.draw([1920.0, 1080.0]);
                assert!(s.problem().is_none(), "«{title}», {n}: {:?}", s.problem());
                assert!(
                    s.overflowing().is_empty(),
                    "«{title}», {n}: не влезло {:?}",
                    s.overflowing()
                );
            }
            // Ошибок отладчика нет: кнопки зовут только команды движка, без скриптов.
            use crate::editor::ui_screens::debug::{Facts, Level, check};
            let facts = Facts {
                error: None,
                functions: Some(&[]),
                gaps: &[],
                size: Some([1920.0, 1080.0]),
                settled: true,
            };
            for n in &names {
                s.show(n);
                let errors: Vec<_> = check(Some(&s), &facts)
                    .into_iter()
                    .filter(|p| p.level == Level::Error)
                    .collect();
                assert!(errors.is_empty(), "«{title}», {n}: {errors:#?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn template_screens_get_free_names_in_an_open_file() {
        let text = SCREENS[0].3;
        let out = screens_for(text, &["MainMenu".into(), "Settings".into()]);
        assert!(out.contains("screen MainMenu2 {"), "{out}");
        assert!(out.contains("screen Settings2 {"), "{out}");
        assert!(out.contains("open(Settings2)"), "{out}");
        assert!(!out.starts_with("//"));
    }

    #[test]
    fn piece_is_saved_and_read_back() {
        let dir = std::env::temp_dir().join(format!("reyvec-pieces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = "screen Main {\n    Column {\n        Row(spacing: 8) {\n            Text(\"А\")\n            Text(\"Б\")\n        }\n        .background(#00000060)\n    }\n}\n";
        std::fs::write(dir.join("a.rui"), src).unwrap();
        let (s, ..) = load(&dir, "a.rui").unwrap();
        let pos = s.element(&[0, 0]).unwrap().pos;
        save_piece(&dir, src, pos.line, pos.column, "пара").unwrap();
        assert!(
            save_piece(&dir, src, pos.line, pos.column, "пара").is_err(),
            "имя занято"
        );
        let list = pieces(&dir);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "пара");
        assert!(
            list[0]
                .text
                .starts_with("Row(spacing: 8) {\n    Text(\"А\")"),
            "{}",
            list[0].text
        );
        assert!(
            list[0].text.ends_with(".background(#00000060)"),
            "{}",
            list[0].text
        );
        // Кусок ставится в другой экран и читается.
        let other = "screen B {\n    Column {\n    }\n}\n";
        let place = reyvec_ui::edit::Place::Inside(2, 5);
        let placed = reyvec_ui::edit::insert_block(other, place, &list[0].text).unwrap();
        std::fs::write(dir.join("b.rui"), &placed.text).unwrap();
        load(&dir, "b.rui").expect("экран с куском читается");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Мышью: «Создать» → «Главное меню» → файл с готовым экраном; «Сумка» — в открытый
    /// файл; блок «В библиотеку…» — кусок в ui/library и в «Мои куски».
    #[test]
    fn ready_screens_and_pieces_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-templates-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.choose("Новый", "Главное меню");
        bot.click("Создать экран");
        bot.settle();
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        assert!(read().contains("screen MainMenu {"), "{}", read());
        bot.click("Создать");
        bot.choose("Новый", "Сумка");
        bot.click("Экран «Сумка» в открытом файле");
        bot.settle();
        assert!(read().contains("screen Inventory {"), "{}", read());
        // Кусок: выбрать надпись и сохранить в библиотеку.
        // Видно добавленный экран «Сумка»: выбрать его заголовок.
        bot.select_ui("Text «Сумка»");
        bot.click("В библиотеку…");
        let field = bot
            .widgets
            .iter()
            .find(|w| {
                w.role == egui::accesskit::Role::TextInput
                    && w.value.is_empty()
                    && w.label.is_empty()
            })
            .expect("поле имени куска")
            .clone();
        bot.click_at(field.rect.center());
        bot.type_text("заголовок");
        bot.settle();
        let list = pieces(&dir.join("ui"));
        assert_eq!(list.len(), 1, "{list:?}");
        assert!(
            list[0].text.starts_with("Text(\"Сумка\")"),
            "{}",
            list[0].text
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Окно «Новый экран»: папка — из списка или новая, источник — из списка.
    #[test]
    fn new_screen_window_picks_folder_and_source_from_lists() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-new-screen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/hud")).unwrap();
        std::fs::create_dir_all(dir.join("ui/styles")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.find("Новый экран");
        // Служебной папки styles в списке нет, своя hud есть.
        bot.choose("ui/", "ui/hud/");
        bot.choose("Новый", "Пауза");
        bot.click("Создать экран");
        bot.settle();
        let made = std::fs::read_to_string(dir.join("ui/hud/new_screen.rui")).unwrap();
        assert!(made.contains("screen Pause"), "{made}");
        // Новая папка: имя вписывают под списком.
        bot.click("Создать");
        bot.choose("ui/", "Новая папка…");
        let field = bot
            .widgets
            .iter()
            .find(|w| {
                w.role == egui::accesskit::Role::TextInput
                    && w.value.is_empty()
                    && w.label.is_empty()
            })
            .expect("поле новой папки")
            .clone();
        bot.click_at(field.rect.center());
        bot.type_text("menu");
        bot.click("Создать экран");
        bot.settle();
        assert!(dir.join("ui/menu/new_screen.rui").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
