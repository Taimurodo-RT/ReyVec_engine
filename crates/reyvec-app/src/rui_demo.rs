//! Экраны интерфейса игры из файлов `ui/` (шаги И.1–И.3а, решение 0022).
//!
//! - `ui/demo.rui` — пример меню и экрана «Настройки». F3 показывает и прячет его поверх
//!   любой сцены, F4 меняет тему; кнопки отвечают мыши, Tab, стрелкам и Enter и делают
//!   то, что написано в их скобках (И.3б): команды движка (`close()`, `open(Settings)`)
//!   выполняются здесь, свои функции — из `ui/demo.luau`; Shift+F3 пишет в лог и
//!   консоль, откуда взялось каждое свойство.
//! - `ui/hud.rui` — полоска здоровья и монеты в сцене с героем (И.3а): экран читает
//!   `game.hero.hp`, `game.hero.hp_max`, `game.hero.coins`, `game.hero.keys`, `game.hero.hurt`. Пока он
//!   читается без ошибок, старые сердечки на egui не рисуются.
//!
//! - `ui/space.rui` — значки над станками в сценах «3D» (И.9б): `game.machines.*`.
//!
//! - `ui/pause.rui` — меню паузы и «Управление» в сцене с героем (И.4в): Esc открывает,
//!   мир стоит. Состояние меню (какой экран, ждём ли клавишу, сами клавиши) хранит
//!   [`crate::game_ui::GameUi`], экран только показывает его и сообщает о нажатиях.
//!   Пока файл читается без ошибок, меню на egui не рисуется.
//!
//! Экран читается вместе с темами и стилями из его `head` и с языками из `ui/lang`;
//! любой из этих файлов перечитывается, когда меняется (проверка раз в четверть
//! секунды), так что правка сразу видна в окне. Если в файле ошибка, вместо экрана видна
//! плашка с текстом ошибки и местом в файле, а прежний разобранный экран ждёт: после
//! исправления вернётся новый.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use reyvec_scene::DebugCommand;
use reyvec_scene::game::Action;
use reyvec_screen::ScreenHost;
use reyvec_story::Value as ScriptValue;
use reyvec_text::GlyphAtlas;
use reyvec_ui::model::Layer as UiLayer;
use reyvec_ui::schema::{self, Schema};
use reyvec_ui::syntax::Value;
use reyvec_ui::{Texts, UiAction, UiCost, UiDraw, UiError, UiEvent, UiKey, UiPad, UiScreen};
use winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};

use crate::controls::MenuAction;
use crate::gamepad::PadMenu;

/// Стрелка или A геймпада — для экрана интерфейса.
fn ui_pad(key: PadMenu) -> UiPad {
    match key {
        PadMenu::Left => UiPad::Left,
        PadMenu::Right => UiPad::Right,
        PadMenu::Up => UiPad::Up,
        PadMenu::Down => UiPad::Down,
        PadMenu::Confirm | PadMenu::Back | PadMenu::Start => UiPad::Confirm,
    }
}
use crate::game_ui::{PauseCommand, PauseData};
use reyvec_story::bridge::{Action as StoryAction, Slot};

/// Экраны и подключённые файлы, если папки репозитория нет рядом (собранная программа
/// на другом ПК).
const BUILT_IN: &[(&str, &str)] = &[
    ("demo.rui", include_str!("../../../ui/demo.rui")),
    ("hud.rui", include_str!("../../../ui/hud.rui")),
    ("menu.rui", include_str!("../../../ui/menu.rui")),
    ("pause.rui", include_str!("../../../ui/pause.rui")),
    ("phone.rui", include_str!("../../../ui/phone.rui")),
    ("space.rui", include_str!("../../../ui/space.rui")),
    // Стандартный экран разговора — с полки движка (МС.2).
    (
        "story.rui",
        include_str!("../../../engine-content/ui/story.rui"),
    ),
];
const BUILT_IN_FILES: &[(&str, &str)] = &[
    ("themes/base", include_str!("../../../ui/themes/base.rui")),
    ("styles/demo", include_str!("../../../ui/styles/demo.rui")),
    ("styles/hud", include_str!("../../../ui/styles/hud.rui")),
    ("styles/pause", include_str!("../../../ui/styles/pause.rui")),
];
/// Картинки примера (И.6б), пути — как в файлах экранов.
const BUILT_IN_IMAGES: &[(&str, &[u8])] = &[
    (
        "images/anvil.png",
        include_bytes!("../../../ui/images/anvil.png"),
    ),
    (
        "images/plate.png",
        include_bytes!("../../../ui/images/plate.png"),
    ),
    (
        "images/plate_hover.png",
        include_bytes!("../../../ui/images/plate_hover.png"),
    ),
    (
        "images/plate_down.png",
        include_bytes!("../../../ui/images/plate_down.png"),
    ),
];

/// Векторные рисунки примера (И.6в).
const BUILT_IN_VECTORS: &[(&str, &[u8])] = &[(
    "images/divider.svg",
    include_bytes!("../../../ui/images/divider.svg"),
)];

/// Живые фоны примера (И.6г).
const BUILT_IN_EFFECTS: &[(&str, &str)] = &[(
    "fx/sparks.slang",
    include_str!("../../../ui/fx/sparks.slang"),
)];

/// Даёт экрану, разобранному из вшитого текста, вшитые картинки.
fn add_built_in_images(screen: &mut UiScreen) {
    for (path, source) in BUILT_IN_EFFECTS {
        screen.set_effect(path, source);
    }
    for (path, bytes) in BUILT_IN_VECTORS {
        match reyvec_ui::image::UiVector::parse(bytes) {
            Ok(v) => screen.set_vector(path, v),
            Err(e) => tracing::warn!("интерфейс: вшитый рисунок {path}: {e}"),
        }
    }
    for (path, bytes) in BUILT_IN_IMAGES {
        match reyvec_ui::image::decode_png(bytes) {
            Ok(img) => screen.set_image(path, img),
            Err(e) => tracing::warn!("интерфейс: вшитая картинка {path}: {e}"),
        }
    }
}

const BUILT_IN_SCRIPT: &str = include_str!("../../../ui/demo.luau");

/// Папка, от которой считается путь `script("ui/demo.luau")` экрана (ЛЭ.3): та, где
/// лежит `ui/`. Папки `ui/` нет (программу унесли от проекта) — скрипт встроенного
/// примера кладётся во временную папку, чтобы меню F3 работало и там.
/// Имя клавиши для `ui.on_key` (Вт.1) по месту на клавиатуре: `w` — та же клавиша и в
/// русской раскладке. `None` — клавиша, которой нет в `reyvec_ui::KEY_NAMES`.
fn key_name(key: &winit::event::KeyEvent) -> Option<&'static str> {
    let PhysicalKey::Code(code) = key.physical_key else {
        return None;
    };
    use KeyCode as K;
    Some(match code {
        K::ArrowUp => "up",
        K::ArrowDown => "down",
        K::ArrowLeft => "left",
        K::ArrowRight => "right",
        K::Space => "space",
        K::Enter | K::NumpadEnter => "enter",
        K::Escape => "escape",
        K::Tab => "tab",
        K::Backspace => "backspace",
        K::Delete => "delete",
        K::Home => "home",
        K::End => "end",
        K::PageUp => "page_up",
        K::PageDown => "page_down",
        K::Insert => "insert",
        K::ShiftLeft | K::ShiftRight => "shift",
        K::ControlLeft | K::ControlRight => "ctrl",
        K::AltLeft | K::AltRight => "alt",
        K::F1 => "f1",
        K::F2 => "f2",
        K::F3 => "f3",
        K::F4 => "f4",
        K::F5 => "f5",
        K::F6 => "f6",
        K::F7 => "f7",
        K::F8 => "f8",
        K::F9 => "f9",
        K::F10 => "f10",
        K::F11 => "f11",
        K::F12 => "f12",
        K::Minus | K::NumpadSubtract => "minus",
        K::NumpadAdd => "plus",
        K::Equal => "equals",
        K::Comma => "comma",
        K::Period | K::NumpadDecimal => "period",
        K::Slash | K::NumpadDivide => "slash",
        K::Digit0 | K::Numpad0 => "0",
        K::Digit1 | K::Numpad1 => "1",
        K::Digit2 | K::Numpad2 => "2",
        K::Digit3 | K::Numpad3 => "3",
        K::Digit4 | K::Numpad4 => "4",
        K::Digit5 | K::Numpad5 => "5",
        K::Digit6 | K::Numpad6 => "6",
        K::Digit7 | K::Numpad7 => "7",
        K::Digit8 | K::Numpad8 => "8",
        K::Digit9 | K::Numpad9 => "9",
        K::KeyA => "a",
        K::KeyB => "b",
        K::KeyC => "c",
        K::KeyD => "d",
        K::KeyE => "e",
        K::KeyF => "f",
        K::KeyG => "g",
        K::KeyH => "h",
        K::KeyI => "i",
        K::KeyJ => "j",
        K::KeyK => "k",
        K::KeyL => "l",
        K::KeyM => "m",
        K::KeyN => "n",
        K::KeyO => "o",
        K::KeyP => "p",
        K::KeyQ => "q",
        K::KeyR => "r",
        K::KeyS => "s",
        K::KeyT => "t",
        K::KeyU => "u",
        K::KeyV => "v",
        K::KeyW => "w",
        K::KeyX => "x",
        K::KeyY => "y",
        K::KeyZ => "z",
        _ => return None,
    })
}

/// Путь файла от папки `ui` без `.` и `..`; `None` — выходит за папку.
fn tidy_path(p: &Path) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for c in p.components() {
        match c {
            std::path::Component::Normal(s) => parts.push(s.to_string_lossy().into_owned()),
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                parts.pop()?;
            }
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn script_root(dir: &Path) -> PathBuf {
    if dir.exists() {
        return dir.parent().unwrap_or(dir).to_path_buf();
    }
    let root = std::env::temp_dir().join("reyvec-built-in");
    let file = root.join("ui/demo.luau");
    let same = std::fs::read_to_string(&file).is_ok_and(|t| t == BUILT_IN_SCRIPT);
    if !same {
        let _ = std::fs::create_dir_all(root.join("ui"));
        if let Err(e) = std::fs::write(&file, BUILT_IN_SCRIPT) {
            tracing::warn!("интерфейс: скрипт встроенного примера: {e}");
        }
    }
    root
}
const BUILT_IN_LANGS: &[(&str, &str)] = &[
    ("ru", include_str!("../../../ui/lang/ru.ron")),
    ("en", include_str!("../../../ui/lang/en.ron")),
    ("ja", include_str!("../../../ui/lang/ja.ron")),
];

/// Запасной шрифт примера, если папки `ui/fonts` рядом нет (И.10б).
const BUILT_IN_FONTS: &[&[u8]] = &[include_bytes!("../../../ui/fonts/NotoSansJP-ui.ttf")];

/// Запасные шрифты интерфейса (И.10б): все `*.ttf` и `*.otf` из `ui/fonts` по имени
/// файла, без папки — вшитые. Читаются один раз за запуск.
fn fallback_fonts(dir: &Path) -> &'static [std::sync::Arc<Vec<u8>>] {
    static FONTS: std::sync::OnceLock<Vec<std::sync::Arc<Vec<u8>>>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let folder = dir.join("fonts");
        let Ok(list) = std::fs::read_dir(&folder) else {
            return BUILT_IN_FONTS
                .iter()
                .map(|f| std::sync::Arc::new(f.to_vec()))
                .collect();
        };
        let mut files: Vec<PathBuf> = list
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("ttf") || x.eq_ignore_ascii_case("otf"))
            })
            .collect();
        files.sort();
        files
            .into_iter()
            .filter_map(|p| match std::fs::read(&p) {
                Ok(data) => Some(std::sync::Arc::new(data)),
                Err(e) => {
                    tracing::warn!("интерфейс: шрифт {} не прочитать: {e}", p.display());
                    None
                }
            })
            .collect()
    })
}

/// Главный язык: его слова видны, если в другом языке ключа нет.
const MAIN_LANG: &str = "ru";

/// Как часто смотреть, не поменялся ли файл.
const POLL: Duration = Duration::from_millis(250);

/// Что знает о герое полоска здоровья (`game.hero.*`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HeroData {
    pub hp: u32,
    pub hp_max: u32,
    pub coins: u32,
    /// Ключи в руках (Дм.4, `game.hero.keys`).
    pub keys: u32,
    /// Неуязвим после удара: полоска светлеет.
    pub hurt: bool,
    /// Герой повержен (Дм.5): в игре с проектом мир стоит, пока игрок не выберет
    /// «С флажка» (`game.load_checkpoint()`) или «В меню» (`game.main_menu()`).
    pub dead: bool,
}

/// Открытый документ или страница сайта (Сц.6, Ин.1).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct OpenDocument {
    pub title: String,
    pub text: String,
    pub kind: String,
    /// Ссылки страницы: (имя документа, заголовок).
    pub links: Vec<(String, String)>,
    /// Можно вернуться на прошлую страницу.
    pub back: bool,
}

/// Что знает о нынешнем уровне экран (`game.level.*`, Дм.5).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LevelData {
    /// Название уровня (`title` файла сцены или имя файла).
    pub name: String,
    /// Монеты, собранные на этом уровне.
    pub coins: u32,
    /// Сколько монет на уровне всего (Дм.8, предметы с `coin: true`); 0 — уровень
    /// монет не считает (монеты только из скриптов).
    pub coins_total: u32,
    /// Герой дошёл до финиша (выход с `finish: true`): мир стоит, ждёт «Дальше»
    /// (`game.next_level()`).
    pub done: bool,
    /// Игра пройдена: финиш последнего уровня (выход с `finish: true` без `to`) и
    /// «Дальше» на нём. Мир стоит, экран показывает титры (`game.finished`).
    pub finished: bool,
    /// Хозяин уровня рядом с экраном и цел (Дм.8, `game.boss.*`): большая полоска.
    pub boss: Option<BossData>,
    /// Сколько секунд шёл мир на уровне (Дм.8т): `game.level.time` и «1:05» в
    /// `game.level.time_text`.
    pub time: f64,
    /// Итог игры с этим уровнем (Дм.8х, `game.total.*`): для титров.
    pub total: GameTotal,
    /// Подсказка таблички, у которой стоит герой (Дм.8с, `game.hint.*`), с клавишами.
    pub hint: Option<String>,
    /// Вещи игрока (Жн.6, `game.items.*`): предметы таблицы `predmety`, которые у него есть.
    pub items: Vec<Thing>,
    /// Найденные умения героя (Жн.3, `game.abilities.*`): имена из `ABILITIES` и уровни.
    pub abilities: Vec<(&'static str, u32)>,
    /// Уровень и опыт героя (Иг.6, `game.hero.level*`, `game.hero.xp*`): нет таблицы
    /// уровней — `None`.
    pub growth: Option<reyvec_scene::progression::Growth>,
    /// Мана героя (Иг.2, `game.hero.mana*`): сейчас и всего; без маны — `None`.
    pub mana: Option<(f64, f64)>,
    /// Открытый документ (Сц.6): заголовок, текст, вид (`gazeta`, `pismo`, `sajt`…),
    /// ссылки и есть ли путь назад (Ин.1).
    pub document: Option<OpenDocument>,
    /// Карта мира (Жн.8).
    pub map: MapView,
    /// Уровень-задачка (Жн.11): ходы, за сколько — три звезды, звёзды сейчас.
    pub puzzle: Option<PuzzleView>,
}

/// Задачка уровня для экранов (Жн.11, `game.puzzle.*`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PuzzleView {
    pub moves: u32,
    pub par: u32,
    pub stars: u32,
    /// Секунд на три звезды (0 — время не считается) и сколько уже идёт.
    pub time: u32,
    pub seconds: u32,
}

/// Комната на карте (Жн.8), в точках экрана от середины окна карты (y вниз): `x`, `y` —
/// середина, `w`, `h` — размер; `m…` — то же для мини-карты.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MapCell {
    pub name: String,
    pub at: [f64; 4],
    pub mini: [f64; 4],
    pub seen: bool,
    pub here: bool,
    /// Файл комнаты (для `mark_room`) и отметил ли её игрок (Жн.8).
    pub path: String,
    pub marked: bool,
}

/// Карта мира для экранов (Жн.8): комнаты и где герой.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MapView {
    pub rooms: Vec<MapCell>,
    pub hero: [f64; 2],
    pub mini_hero: [f64; 2],
    /// Герой в комнате карты.
    pub here: bool,
    pub seen: usize,
    /// Станции (Жн.9): имя, место в окне карты, открыта ли, та ли, у которой герой.
    pub stations: Vec<MapPin>,
    /// Герой отдыхает у станции: с карты можно перейти к другой.
    pub at_station: bool,
    /// Двери между комнатами (Жн.8): место в окне карты, стоит ли стена вертикально,
    /// открыта ли хоть одна из двух комнат.
    pub doors: Vec<([f64; 2], bool, bool)>,
}

/// Станция на карте (Жн.9).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct MapPin {
    pub name: String,
    pub at: [f64; 2],
    pub open: bool,
    pub here: bool,
    /// Хаб (Жн.9): к нему с карты откуда угодно.
    pub hub: bool,
}

/// Карта в экраны (Жн.8): `game.map.rooms` (`.name`, `.x`, `.y`, `.w`, `.h`, `.mx`, `.my`,
/// `.mw`, `.mh`, `.seen`, `.here`), `game.map.hero.x/.y/.mx/.my`, `game.map.shown`,
/// `game.map.seen` — сколько открыто.
fn show_map(s: &mut UiScreen, map: &MapView) {
    s.set_count("game.map.rooms", map.rooms.len());
    for (i, r) in map.rooms.iter().enumerate() {
        let k = |f: &str| format!("game.map.rooms.{i}.{f}");
        s.set_text(&k("name"), &r.name);
        for (f, v) in ["x", "y", "w", "h"].iter().zip(r.at) {
            s.set_number(&k(f), v);
        }
        for (f, v) in ["mx", "my", "mw", "mh"].iter().zip(r.mini) {
            s.set_number(&k(f), v);
        }
        s.set_flag(&k("seen"), r.seen);
        s.set_flag(&k("here"), r.here);
        s.set_text(&k("path"), &r.path);
        s.set_flag(&k("marked"), r.marked);
    }
    s.set_number("game.map.hero.x", map.hero[0]);
    s.set_number("game.map.hero.y", map.hero[1]);
    s.set_number("game.map.hero.mx", map.mini_hero[0]);
    s.set_number("game.map.hero.my", map.mini_hero[1]);
    s.set_flag("game.map.shown", map.here);
    s.set_number("game.map.seen", map.seen as f64);
    s.set_count("game.map.stations", map.stations.len());
    for (i, st) in map.stations.iter().enumerate() {
        let k = |f: &str| format!("game.map.stations.{i}.{f}");
        s.set_text(&k("name"), &st.name);
        s.set_number(&k("x"), st.at[0]);
        s.set_number(&k("y"), st.at[1]);
        s.set_flag(&k("open"), st.open);
        s.set_flag(&k("here"), st.here);
        s.set_flag(&k("hub"), st.hub);
        s.set_flag(&k("go"), st.open && !st.here && (map.at_station || st.hub));
    }
    s.set_flag("game.map.at_station", map.at_station);
    // Двери (Жн.8): `game.map.doors` (`.x`, `.y`, `.w`, `.h`, `.seen`) — проём в общей
    // стене двух связанных комнат.
    s.set_count("game.map.doors", map.doors.len());
    for (i, (at, upright, seen)) in map.doors.iter().enumerate() {
        let k = |f: &str| format!("game.map.doors.{i}.{f}");
        s.set_number(&k("x"), at[0]);
        s.set_number(&k("y"), at[1]);
        let (w, h) = if *upright { (10.0, 18.0) } else { (18.0, 10.0) };
        s.set_number(&k("w"), w);
        s.set_number(&k("h"), h);
        s.set_flag(&k("seen"), *seen);
    }
    s.set_flag(
        "game.map.rest_hint",
        !map.stations.is_empty() && !map.at_station,
    );
}

/// Вещь игрока (Жн.6): предмет из таблицы, сколько их и в руке ли он.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Thing {
    pub id: String,
    pub name: String,
    pub about: String,
    /// Картинка: полный путь к PNG или пусто.
    pub icon: String,
    /// Вид из таблицы (`klyuch`, `oruzhie`…): значок, если картинки нет.
    pub kind: String,
    pub count: u32,
    pub held: bool,
}

/// Вещи в экраны (Жн.6): `game.items` — сколько, `game.items.N.id`, `.name`, `.about`,
/// `.icon`, `.count`, `.held`; `game.hand.shown` и `game.hand.name` — что в руке.
fn show_things(s: &mut UiScreen, items: &[Thing], said: &str) {
    s.set_text("game.hand.said", said);
    s.set_count("game.items", items.len());
    for (i, t) in items.iter().enumerate() {
        s.set_text(&format!("game.items.{i}.id"), &t.id);
        s.set_text(&format!("game.items.{i}.name"), &t.name);
        s.set_text(&format!("game.items.{i}.about"), &t.about);
        s.set_text(&format!("game.items.{i}.icon"), &t.icon);
        s.set_text(&format!("game.items.{i}.kind"), &t.kind);
        s.set_number(&format!("game.items.{i}.count"), f64::from(t.count));
        s.set_flag(&format!("game.items.{i}.held"), t.held);
    }
    let hand = items.iter().find(|t| t.held);
    s.set_flag("game.hand.shown", hand.is_some());
    s.set_text("game.hand.name", hand.map_or("", |t| t.name.as_str()));
}

/// Умения в экраны (Жн.3): `game.abilities.<имя>` — найдено ли (`dash`, `double_jump`,
/// `wall_jump`, `ledge`), `game.abilities.<имя>_level` — уровень (0 — не найдено),
/// `game.abilities.count` — сколько найдено.
fn show_abilities(s: &mut UiScreen, found: &[(&str, u32)]) {
    for (name, _) in reyvec_script::progress::ABILITIES {
        let level = found.iter().find(|(n, _)| n == name).map_or(0, |(_, l)| *l);
        s.set_flag(&format!("game.abilities.{name}"), level > 0);
        s.set_number(&format!("game.abilities.{name}_level"), f64::from(level));
    }
    s.set_number("game.abilities.count", found.len() as f64);
}

/// Уровень героя в экраны (Иг.6): `game.hero.leveled` — в проекте есть таблица
/// уровней; `game.hero.level`, `.level_name`, `.xp`, `.xp_next` (0 — уровень последний),
/// `.xp_part` — доля пути до следующего уровня 0…1.
fn show_growth(s: &mut UiScreen, g: Option<&reyvec_scene::progression::Growth>) {
    let g = g.cloned().unwrap_or_default();
    s.set_flag("game.hero.leveled", g.level > 0);
    s.set_number("game.hero.level", g.level as f64);
    s.set_text("game.hero.level_name", &g.name);
    s.set_number("game.hero.xp", g.xp);
    s.set_number("game.hero.xp_next", g.next.unwrap_or(0.0));
    s.set_number(
        "game.hero.xp_part",
        if g.level > 0 { g.part() } else { 0.0 },
    );
}

/// Итог игры (Дм.8х): монеты [взято, всего] и время пройденных уровней. В сохранение
/// не пишется: после «Продолжить» итог считается с уровня, с которого продолжили.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GameTotal {
    pub coins: [u32; 2],
    pub time: f64,
}

impl GameTotal {
    /// Итог вместе с уровнем: его монеты [взято, всего] и время.
    pub(crate) fn with_level(self, coins: [u32; 2], time: f64) -> Self {
        Self {
            coins: [self.coins[0] + coins[0], self.coins[1] + coins[1]],
            time: self.time + time,
        }
    }
}

/// Сколько секунд после подъёма уровня героя стоит `game.hero.level_up` (Иг.6).
const LEVEL_UP_SHOWN: f32 = 2.5;

/// Сколько секунд в начале уровня стоит `game.level.intro` (Дм.8ф).
const LEVEL_INTRO: f64 = 2.5;

/// Время для экрана (Дм.8т): «1:05» — минуты и секунды, дробь отброшена.
fn minutes(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Хозяин уровня для экранов (Дм.8): имя предмета и здоровье.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BossData {
    pub name: String,
    pub hp: u32,
    pub hp_max: u32,
}

/// Плашка над целью или врагом (И.9, `game.targets.*` в `ui/hud.rui`): где она на
/// картинке сцены (пиксели; `None` — цель не видна) и здоровье.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Plate {
    pub at: Option<[f32; 2]>,
    pub hp: u32,
    pub hp_max: u32,
}

/// Станок сцены «3D» (И.9б, `game.machines.*` в `ui/space.rui`): имя модели, где точка
/// над ним на картинке (пиксели; `None` — не виден) и не загорожен ли он стеной.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Machine {
    pub name: String,
    pub at: Option<[f32; 2]>,
    pub seen: bool,
}

/// Модели сцены «3D», над которыми висят значки `ui/space.rui`: имя начинается с этого
/// слова.
pub(crate) const MACHINE_WORD: &str = "станок";

/// Пример песочницы (И.9б): за сколько секунд станок делает заказ и какую долю этого
/// времени стоит без угля.
const MACHINE_CYCLE: f32 = 12.0;
const MACHINE_NO_COAL: f32 = 0.25;

/// Ползунки шин громкости (Зв.2) по порядку `reyvec_audio::Bus::ALL`.
const BUS_PATHS: [&str; 3] = [
    "settings.audio.sfx",
    "settings.audio.music_volume",
    "settings.audio.voice",
];

/// Настройки звука для экрана «Настройки» (`settings.audio.*`, И.3в).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SoundSettings {
    /// Общая громкость от 0 до 1.
    pub volume: f32,
    /// Громкость шин (Зв.2): звуки, музыка, голос.
    pub buses: [f32; 3],
    pub music: bool,
}

/// Один экран из файла со слежкой за правкой.
struct Page {
    /// Файл экрана в папке `ui/`.
    file: String,
    /// Номер экрана для ключа атласа: у каждого экрана свой атлас.
    slot: u64,
    /// Экран вместе со своим скриптом логики (ЛЭ.3): `script("…")` в `head` файла.
    host: Option<ScreenHost>,
    /// Экран был виден в прошлом кадре: по перемене скрипт узнаёт `on_open`/`on_close`.
    visible: bool,
    /// Когда скрипт экрана шагал в прошлый раз: его часы (`wait()`) идут по кадрам.
    stepped: Option<Instant>,
    /// Когда файл скрипта проверяли на правку.
    script_checked: Instant,
    /// Ошибка скрипта экрана, уже показанная плашкой.
    script_error: Option<String>,
    /// Плашка с ошибкой разбора файла (свой маленький экран).
    error: Option<UiScreen>,
    /// Меняется при каждом новом разборе: по нему (вместе с номером сборки экрана)
    /// видеокарта перезагружает атлас букв.
    key: u64,
    /// Файлы экрана и когда они менялись в последний раз.
    watched: Vec<(PathBuf, Option<SystemTime>)>,
    checked: Instant,
    /// Последняя ошибка пересчёта по данным игры, уже показанная в логе.
    problem: Option<String>,
    /// Пути данных экрана, которых нет в схеме игры (стабилизация UI, шаг 5): строки для
    /// панели F1, считаются при каждом чтении файла.
    data_problems: Vec<String>,
    /// Ошибки имён скрипта экрана (ЛЭ.7): `ui.on_*` без блока или экрана. Считаются
    /// при чтении экрана и правке скрипта.
    name_problems: Vec<String>,
    /// Когда экран рисовался в прошлый раз: от этого идёт время переходов (И.4б).
    drawn: Option<Instant>,
    /// Ролики экрана (Вд.2б): их проигрыватели.
    videos: crate::ui_video::UiVideos,
    /// Папка `ui` проекта игры, если в ней есть свой файл этого экрана (Дм.1): тогда
    /// экран читается оттуда, а не из папки примера движка.
    own_dir: Option<PathBuf>,
    /// Папка `ui` проекта: от неё ищутся и файлы переходов `open("x.rui")`.
    project_ui: Option<PathBuf>,
    /// Файлы, из которых пришли переходами `open("x.rui")` (витрина UI): `back()` с
    /// первого экрана возвращает в последний.
    trail: Vec<String>,
}

impl Page {
    fn new(file: &str, slot: u64) -> Self {
        Self {
            file: file.to_owned(),
            slot,
            host: None,
            visible: false,
            stepped: None,
            script_checked: Instant::now(),
            script_error: None,
            error: None,
            key: 0,
            watched: Vec::new(),
            checked: Instant::now(),
            problem: None,
            data_problems: Vec::new(),
            name_problems: Vec::new(),
            drawn: None,
            videos: Default::default(),
            own_dir: None,
            project_ui: None,
            trail: Vec::new(),
        }
    }

    /// Свой файл экрана у проекта (Дм.1): если в папке `ui` проекта есть файл с тем же
    /// именем, экран читается оттуда.
    fn with_project(mut self, project_ui: Option<&Path>) -> Self {
        self.project_ui = project_ui.map(Path::to_path_buf);
        self.own_dir = project_ui
            .filter(|ui| ui.join(&self.file).is_file())
            .map(Path::to_path_buf);
        self
    }

    fn poll(&mut self, dir: &Path, now: bool, choice: &Choice) {
        if !now && self.checked.elapsed() < POLL {
            return;
        }
        self.checked = Instant::now();
        // Дочитанное при рисовании (свой эффект букв, вставки из реплик) — тоже под
        // слежкой (проверки на ПК, А.11).
        if let Some(s) = self.host.as_ref().map(ScreenHost::ui) {
            for f in s.files() {
                if !self.watched.iter().any(|(p, _)| p == f) {
                    self.watched.push((f.clone(), modified(f)));
                }
            }
        }
        let changed = self
            .watched
            .iter()
            .any(|(path, at)| modified(path).is_some_and(|m| Some(m) != *at));
        if changed {
            self.load(dir, choice);
        }
    }

    fn load(&mut self, engine: &Path, choice: &Choice) {
        let own = self.own_dir.clone();
        let dir = own.as_deref().unwrap_or(engine);
        // Переводы: свои у проекта, если у него есть папка `lang`, иначе общие.
        let lang_dir = if dir.join("lang").is_dir() {
            dir
        } else {
            engine
        };
        self.key = self.key.wrapping_add(1);
        let main = dir.join(&self.file);
        let loaded = if main.exists() {
            UiScreen::load(dir, &self.file)
        } else {
            // Папки нет: пример, вшитый в программу.
            let src = BUILT_IN
                .iter()
                .find(|(f, _)| *f == self.file.as_str())
                .map_or("", |(_, t)| t);
            UiScreen::parse_with(src, &self.file, &mut |path| {
                BUILT_IN_FILES
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, t)| (*t).to_owned())
                    .ok_or_else(|| "во встроенном примере такого файла нет".to_owned())
            })
            .map(|mut s| {
                add_built_in_images(&mut s);
                s
            })
        };
        match loaded {
            Ok(mut screen) => {
                for font in fallback_fonts(dir) {
                    if let Err(e) = screen.add_fallback_font(font.clone()) {
                        tracing::warn!("интерфейс: {e}");
                    }
                }
                let texts = texts(lang_dir);
                let files: Vec<PathBuf> = match &texts {
                    Ok(t) => t.files().to_vec(),
                    Err(_) => lang_files(lang_dir),
                };
                let applied = texts.and_then(|texts| {
                    for gap in texts.gaps() {
                        tracing::warn!("интерфейс: {gap}");
                    }
                    screen.set_texts(texts)?;
                    screen.set_lang(&choice.lang)?;
                    match &choice.theme {
                        Some(t) => screen.set_theme(t).map(|_| ()),
                        None => Ok(()),
                    }
                });
                self.watch(&screen, files);
                if let Err(e) = applied {
                    return self.show_error(&e);
                }
                tracing::info!("интерфейс: прочитан ui/{}", self.file);
                self.data_problems = data_problems(&screen, engine, own.as_deref(), &self.file);
                for p in &self.data_problems {
                    tracing::warn!("интерфейс: {p}");
                }
                // Тот же файл перечитан: `screen.*` и скрипт остаются (правка на лету).
                match self.host.as_mut() {
                    Some(host) => host.replace_ui(screen),
                    None => self.host = Some(ScreenHost::new(screen, &script_root(dir))),
                }
                self.check_names();
                self.script_error = None;
                self.videos.screen_replaced();
                self.error = None;
                self.problem = None;
            }
            Err(e) => {
                // Следим за прежними файлами и за самим экраном: исправят — перечитаем.
                if self.watched.is_empty() {
                    self.watched.push((main.clone(), modified(&main)));
                }
                for (path, at) in &mut self.watched {
                    *at = modified(path);
                }
                self.show_error(&e);
            }
        }
    }

    /// Проверка имён скрипта (ЛЭ.7) в `name_problems` и в лог.
    fn check_names(&mut self) {
        self.name_problems = self
            .host
            .as_ref()
            .map(ScreenHost::name_problems)
            .unwrap_or_default();
        for p in &self.name_problems {
            tracing::warn!("интерфейс: {p}");
        }
    }

    fn watch(&mut self, screen: &UiScreen, langs: Vec<PathBuf>) {
        self.watched = screen
            .files()
            .iter()
            .cloned()
            .chain(langs)
            .map(|p| {
                let at = modified(&p);
                (p, at)
            })
            .collect();
    }

    fn show_error(&mut self, e: &UiError) {
        let message = match e {
            UiError::File { .. } => e.to_string(),
            _ => format!("{}: {e}", self.file),
        };
        self.show_text(&message);
    }

    fn show_text(&mut self, message: &str) {
        tracing::warn!("интерфейс: ошибка в {message}");
        self.error = UiScreen::parse(&error_screen(message)).ok();
    }

    /// Переход в другой файл экранов (витрина UI): `open("kalkulyator.rui")` читает тот
    /// файл на место этого (путь от папки нынешнего), `back()` с его первого экрана —
    /// обратно. Скрипт нового файла узнаёт `on_open`; прежний `on_close` не получает.
    fn follow_file(&mut self, engine: &Path, choice: &Choice) {
        let Some(go) = self.host.as_mut().and_then(|h| h.ui_mut().take_file_go()) else {
            return;
        };
        let mut trail = self.trail.clone();
        let (file, screen) = match &go {
            reyvec_ui::FileGo::To(target) => {
                let Some((file, screen)) = reyvec_ui::screen_file(target) else {
                    return;
                };
                let base = Path::new(&self.file).parent().unwrap_or(Path::new(""));
                let Some(file) = tidy_path(&base.join(file)) else {
                    tracing::warn!("интерфейс: open(\"{target}\") — файл вне папки ui");
                    return;
                };
                (file, screen.map(str::to_owned))
            }
            reyvec_ui::FileGo::Back => match trail.pop() {
                Some(file) => (file, None),
                None => return,
            },
        };
        let dir = self
            .project_ui
            .as_deref()
            .filter(|ui| ui.join(&file).is_file());
        if dir.is_none() && !engine.join(&file).is_file() {
            tracing::warn!("интерфейс: перехода нет — файла ui/{file} нет");
            self.name_problems
                .push(format!("{}: перехода нет — файла ui/{file} нет", self.file));
            return;
        }
        if matches!(go, reyvec_ui::FileGo::To(_)) {
            trail.push(self.file.clone());
        }
        let mut fresh = Page::new(&file, self.slot).with_project(self.project_ui.as_deref());
        fresh.load(engine, choice);
        if let Some(ui) = fresh.host.as_mut().map(ScreenHost::ui_mut) {
            if let Some(s) = &screen {
                ui.show(s);
            }
            ui.set_came_from_file(!trail.is_empty());
        }
        fresh.trail = trail;
        tracing::info!("интерфейс: переход в ui/{file}");
        *self = fresh;
    }

    /// Шаг скрипта экрана (ЛЭ.3): `visible` — рисуется ли экран в этом кадре. Перемену
    /// скрипт узнаёт как `on_open`/`on_close`; спрятанный экран не шагает. Возвращает
    /// команды скрипта игре по порядку (`ui.close`, `game.*`).
    fn logic(&mut self, visible: bool) -> Vec<reyvec_screen::Command> {
        let Some(host) = self.host.as_mut() else {
            return Vec::new();
        };
        if !host.has_logic() {
            self.visible = visible;
            host.ui_mut().take_events();
            return Vec::new();
        }
        if visible != self.visible {
            self.visible = visible;
            if visible {
                host.ui_mut().announce_opened();
            } else {
                host.ui_mut().announce_closed();
            }
        } else if !visible {
            return Vec::new();
        }
        if self.script_checked.elapsed() >= POLL {
            self.script_checked = Instant::now();
            if host.reload_changed() > 0 {
                self.name_problems = host.name_problems();
            }
        }
        let now = crate::clock::now();
        let dt = self
            .stepped
            .map_or(0.0, |t| now.duration_since(t).as_secs_f64().min(0.1));
        self.stepped = visible.then_some(now);
        let commands = host.step(dt);
        let error = host.errors().into_iter().next();
        if error != self.script_error {
            match &error {
                Some(e) => {
                    let text = format!("{}: {e}", self.file);
                    self.show_text(&text);
                }
                None => self.error = None,
            }
            self.script_error = error;
        }
        commands
    }

    /// Время процессора на экран и плашку ошибки с прошлого раза (стабилизация UI).
    fn take_cost(&mut self) -> UiCost {
        let mut cost = UiCost::default();
        if let Some(s) = self.host.as_mut().map(ScreenHost::ui_mut) {
            cost.add(&s.take_cost());
        }
        if let Some(e) = self.error.as_mut() {
            cost.add(&e.take_cost());
        }
        cost
    }

    /// Есть ли у экрана скрипт логики.
    fn has_logic(&self) -> bool {
        self.host.as_ref().is_some_and(ScreenHost::has_logic)
    }

    /// Экран прочитан без ошибок.
    fn ready(&self) -> bool {
        self.host.is_some() && self.error.is_none()
    }

    /// Список рисования, атлас и ключ атласа. Ошибку пересчёта по данным игры
    /// показывает плашкой, пока её не исправят.
    fn frame(&mut self, dir: &Path, viewport: [f32; 2], choice: &Choice) -> Draw<'_> {
        self.follow_file(dir, choice);
        self.poll(dir, false, choice);
        // Плавные переходы: время с прошлого кадра (не больше 0.1 с, если экран прятали).
        let now = crate::clock::now();
        let dt = self
            .drawn
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        self.drawn = Some(now);
        if let Some(s) = self.host.as_mut().map(ScreenHost::ui_mut) {
            s.advance(dt);
            let dir = self.own_dir.as_deref().unwrap_or(dir);
            self.videos.sync(s, dir, f64::from(dt));
            s.draw(viewport);
            // Ошибка по данным игры (нет пути, не тот вид значения) экран не заменяет
            // (Ст.2): он рисуется дальше, а ошибка — в логе и красной строкой на
            // панели F1 (`RuiDemo::problems`). Плашка — только у ошибок разбора файла
            // и скрипта: тогда экрана нет вовсе.
            let now = s.problem().map(|e| format!("{}: {e}", self.file));
            if now != self.problem {
                if let Some(m) = &now {
                    tracing::warn!("интерфейс: ошибка в {m}");
                }
                self.problem = now;
            }
        }
        let screen = match (
            self.error.as_mut(),
            self.host.as_mut().map(ScreenHost::ui_mut),
        ) {
            (Some(e), _) => e,
            (None, Some(s)) => s,
            (None, None) => return None,
        };
        let (draw, atlas) = screen.draw_with_atlas(viewport);
        // Ключ атласа — его отметка (`GlyphAtlas::stamp`): она своя у каждого атласа и
        // меняется только с новой буквой. Перечитали файл с теми же буквами — видеокарта
        // текстуру не пересоздаёт (раньше ключ менялся при каждой перезагрузке экрана).
        // Отметку берём после рисования: оно могло добавить буквы.
        let key = (self.slot << 60) | atlas.stamp() & ((1 << 60) - 1);
        Some((draw, atlas, key))
    }
}

/// Слой для видеокарты: список рисования, атлас букв и ключ атласа.
pub(crate) type Layer<'a> = (&'a UiDraw, &'a GlyphAtlas, u64);
type Draw<'a> = Option<Layer<'a>>;

impl RuiDemo {
    /// Язык сюжета для языка интерфейса (Нв.10): основной язык — пусто (тексты из
    /// файлов диалогов), иначе код языка (`en`).
    pub(crate) fn story_lang(&self) -> &str {
        if self.choice.lang == MAIN_LANG {
            ""
        } else {
            &self.choice.lang
        }
    }
}

/// Что игрок выбрал: сохраняется, когда файлы перечитываются.
struct Choice {
    /// Тема, выбранная F4.
    theme: Option<String>,
    /// Язык, выбранный кнопкой «Язык».
    lang: String,
}

/// Что интерфейс просит у игры: команды миру сцены и выход.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    World(DebugCommand),
    Quit,
    /// Ползунок громкости и переключатель музыки в «Настройках» (И.3в).
    Volume(f32),
    /// Громкость шины (Зв.2): звуки игры, музыка или голос.
    BusVolume(reyvec_audio::Bus, f32),
    Music(bool),
    /// Кнопка меню паузы (И.4в).
    Pause(PauseCommand),
    /// Меню паузы перешло на этот экран (`open(Controls)`, `back()`).
    PauseScreen(&'static str),
    /// Кнопка экрана разговора (МС.2).
    Story(StoryAction),
    /// Своя реплика игрока в живом разговоре (Рч.2): строка ввода экрана разговора.
    StorySay(String),
    /// «Новая игра» главного меню (Пр.4): первая сцена с начала.
    NewGame,
    /// «Продолжить» главного меню с сохранения (Пр.5).
    LoadGame,
    /// Сохранить игру в ячейку (с 1, Нв.3в): `save_slot(n)` меню паузы.
    SaveSlot(usize),
    /// Загрузить ячейку: `load_slot(n)` меню паузы или главного меню.
    LoadSlot(usize),
    /// «Выбор главы» (Нв.5): новая игра сразу с этого диалога.
    StartChapter(String),
    /// Плитка «Витрины» (Жн): новая игра с этой сцены проекта (путь от его папки).
    StartScene(String),
    /// `hold("klyuch")` (Жн.6): взять вещь в руку, ещё раз — убрать.
    Hold(String),
    /// `travel_to("У входа")` (Жн.9): быстрый переход к открытой станции.
    Station(String),
    /// `mark_room(room.path)` (Жн.8): флажок игрока на комнате карты, ещё раз — снять.
    MarkRoom(String),
    /// `game.spend(n)` из скрипта экрана (ЛЭ.3): потратить монеты героя.
    Spend(u32),
    /// Звук экрана (Вз.6): нажатие блока с `.sound(…)` или вход в состояние со звуком.
    Sound(PathBuf),
    /// Прочитать вслух (ТК.10).
    Speak(String),
    /// Озвучку выключили: замолчать.
    SpeechOff,
    /// «Дальше» на экране «Уровень пройден» (`game.next_level()`, Дм.5).
    NextLevel,
    /// «С флажка» после «Герой повержен» (`game.load_checkpoint()`, Дм.5): загрузить
    /// сохранение игры, а без него — просто продолжить с начала уровня.
    LoadCheckpoint,
}

/// Экраны файла `ui/pause.rui`: их понимает [`crate::game_ui::GameUi`].
const PAUSE_SCREENS: &[&str] = &["Pause", "Controls", "SaveGame", "LoadGame", "Things", "Map"];

/// Действия героя в `ui/pause.rui`: `bind(jump)`, данные `settings.controls.jump`.
fn action_id(a: Action) -> &'static str {
    match a {
        Action::Left => "left",
        Action::Right => "right",
        Action::Up => "up",
        Action::Down => "down",
        Action::Jump => "jump",
        Action::Dash => "dash",
        Action::Attack => "attack",
        Action::Grab => "grab",
        Action::Switch => "switch",
    }
}

/// Настройки поведения в `ui/pause.rui` по порядку `controls::OPTIONS`:
/// `next_option(aim)`, данные `settings.controls.aim`.
const OPTION_IDS: &[&str] = &["aim", "camera"];

/// Свои действия кнопок меню паузы и подсказка, как их писать.
const PAUSE_ACTIONS: &str = "bind(jump), add_key(jump), next_option(aim), reset_controls(), \
                             save_story(), load_story(), save_slot(1), load_slot(1), main_menu(), \
                             hold(вещь), travel_to(станция), mark_room(комната), close(), quit()";

pub(crate) struct RuiDemo {
    /// Окно «Эффекты экрана» (Эф.1): его экран — верхний слой.
    pub(crate) fx_lab: crate::fx_lab::FxLab,
    dir: PathBuf,
    /// Папка `ui` проекта игры (Дм.1): её файлы экранов заменяют одноимённые общие.
    project_ui: Option<PathBuf>,
    /// Нынешний уровень для `game.level.*` (Дм.5).
    level: LevelData,
    /// Уровень героя в прошлом кадре и до какой секунды `started` стоит
    /// `game.hero.level_up` (Иг.6).
    growth_seen: (usize, f32),
    shown: bool,
    /// Меню F3 из `ui/demo.rui`, а у игры с проектом — главное меню из `ui/menu.rui`.
    demo: Page,
    /// Главное меню (Пр.4): имя игры; `None` — песочница без проекта, меню — пример F3.
    main_menu: Option<String>,
    /// Проект — приложение (витрина UI): его экран модальный, какой бы слой ни назвал.
    app: bool,
    /// «Новая игра» уже нажата: меню можно закрыть и вернуться в игру.
    game_started: bool,
    /// За главным меню живой уровень-меню (Кам.3): ключ `game.menu_scene`, фон меню
    /// прозрачный.
    menu_live: bool,
    /// Есть файл сохранения игры (Пр.5): «Продолжить» видна и до начала игры.
    game_saved: bool,
    /// Ячейки сохранений (Нв.3в) для ключей `game.saves`.
    saves: Vec<crate::save_slots::SlotInfo>,
    /// Задачки для экрана выбора (Жн.11, `game.puzzles.*`).
    puzzles: Vec<crate::puzzles::PuzzleCard>,
    /// «Дополнительно» главного меню (Нв.5): что есть в истории и что открыто.
    extras: Option<(reyvec_story::extras::Extras, reyvec_story::extras::Unlocked)>,
    /// Комната музыки играет этот трек (путь от папки проекта), пока меню на экране.
    room_music: Option<String>,
    /// Галерея: открытая на весь экран картинка (номер с 1).
    viewing: Option<usize>,
    hud: Page,
    /// Меню паузы (И.4в) и было ли оно видно в прошлом кадре.
    pause: Page,
    pause_open: bool,
    /// Экран разговора (МС.2) и ключи `story.*` этого кадра; `None` — разговора нет.
    story: Page,
    talk: Option<Vec<(String, Slot)>>,
    /// Точка над говорящим нынешней реплики (МС.4).
    speaker: Option<[f32; 2]>,
    /// Затемнение перехода между уровнями (Пр.2): `game.travel` в полоске здоровья.
    curtain: bool,
    talk_open: bool,
    choice: Choice,
    requests: Vec<Request>,
    /// Экраны интерфейса в мире (И.7): имя (`ui` у `Screen` сцены), размер картинки и
    /// экран `ui/<имя>.rui`.
    world: Vec<(String, [u32; 2], Page)>,
    /// Мышь по экранам в мире (И.7б): где она в окне, над каким экраном, на каком
    /// нажата кнопка мыши и какой экран получает Tab и Enter (по нему щёлкнули).
    cursor: Option<[f32; 2]>,
    world_hover: Option<String>,
    world_pressed: Option<String>,
    world_focus: Option<String>,
    /// Сумка экрана «Инвентарь» (И.8а): предметы и их число. Данные держит игра (здесь —
    /// песочница), а что с ними делают кнопки, решает скрипт экрана (ЛЭ.3): он шлёт
    /// команды `game.give`, `game.take`, `game.move`.
    bag: Vec<(String, u32)>,
    /// Плашки над целями сцены с героем (И.9) для этого кадра.
    plates: Vec<Plate>,
    /// Что сказало последнее сочетание вещей (Жн.6, `game.hand.said`).
    things_note: String,
    /// Подписи над «Местами» (Жн.5): текст и точка на картинке сцены.
    spots: Vec<(String, Option<[f32; 2]>)>,
    /// Значки над станками в сцене «3D» (И.9б): `None` — сцена не «3D», экрана нет.
    space: Page,
    machines: Option<Vec<Machine>>,
    /// От этого идут часы станков примера.
    started: Instant,
    /// Размер интерфейса из «Настроек» (И.10а): 1 — как задумано.
    ui_scale: f32,
    /// Названия клавиш действий для `{key=…}` (ТК.5), их даёт приложение.
    key_names: std::collections::BTreeMap<String, String>,
    /// Имя игрока из поля «Имя» в «Настройках» (И.10в).
    player_name: String,
    /// Скорость печати реплик из «Настроек» (ТК.6), букв в секунду; 0 — сразу.
    text_speed: f32,
    /// Озвучка текста для незрячих (ТК.10) из «Настроек».
    speech: bool,
    /// Настройки новеллы (Нв.3г): «Пропуск» и непрочитанного, пауза «Авто», секунд.
    skip_all: bool,
    auto_delay: f32,
}

/// Экран, которому предлагается ввод (МЭ.6): меню F3 или главное меню, экраны в мире,
/// меню паузы, разговор.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputPage {
    Demo,
    World,
    Pause,
    Story,
    /// Экран героя, пока игра ждёт выбора игрока (Дм.5): «Уровень пройден», «Герой
    /// повержен» — кнопки HUD.
    Hud,
}

impl RuiDemo {
    pub(crate) fn new() -> Self {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let mut demo = Self {
            fx_lab: crate::fx_lab::FxLab::new(&dir),
            dir,
            project_ui: None,
            extras: None,
            room_music: None,
            viewing: None,
            level: LevelData::default(),
            shown: false,
            demo: Page::new("demo.rui", 1),
            main_menu: None,
            app: false,
            game_started: false,
            menu_live: false,
            game_saved: false,
            saves: Vec::new(),
            puzzles: Vec::new(),
            hud: Page::new("hud.rui", 2),
            pause: Page::new("pause.rui", 3),
            pause_open: false,
            story: Page::new("story.rui", 5),
            speaker: None,
            curtain: false,
            talk: None,
            talk_open: false,
            choice: Choice {
                theme: None,
                lang: MAIN_LANG.to_owned(),
            },
            requests: Vec::new(),
            world: Vec::new(),
            cursor: None,
            world_hover: None,
            world_pressed: None,
            world_focus: None,
            bag: vec![("Меч".into(), 1), ("Зелье".into(), 3), ("Руда".into(), 12)],
            plates: Vec::new(),
            things_note: String::new(),
            spots: Vec::new(),
            space: Page::new("space.rui", 4),
            machines: None,
            started: crate::clock::now(),
            growth_seen: (0, 0.0),
            ui_scale: 1.0,
            key_names: Default::default(),
            player_name: String::new(),
            text_speed: crate::story_screen::TYPE_SPEED,
            speech: false,
            skip_all: false,
            auto_delay: crate::story_screen::AUTO_BASE.as_secs_f32(),
        };
        demo.demo.load(&demo.dir, &demo.choice);
        demo.hud.load(&demo.dir, &demo.choice);
        demo.pause.load(&demo.dir, &demo.choice);
        demo.space.load(&demo.dir, &demo.choice);
        demo.story.load(&demo.dir, &demo.choice);
        demo
    }

    /// Читает ли экран HUD ключ `key` (Дм.5): игра ждёт выбора игрока после поражения или
    /// финиша, только если экран умеет его показать — иначе мир встал бы без кнопок.
    /// Смотрятся файлы `.rui` папки `ui` проекта, а без неё — общий `hud.rui`.
    pub(crate) fn hud_shows(&self, key: &str) -> bool {
        if let Some(ui) = &self.project_ui
            && let Ok(list) = std::fs::read_dir(ui)
        {
            let found = list.filter_map(|e| e.ok().map(|e| e.path())).any(|p| {
                p.extension().is_some_and(|x| x == "rui")
                    && std::fs::read_to_string(&p).is_ok_and(|t| t.contains(key))
            });
            if found {
                return true;
            }
        }
        let dir = self.hud.own_dir.as_deref().unwrap_or(&self.dir);
        let text = std::fs::read_to_string(dir.join(&self.hud.file)).unwrap_or_else(|_| {
            BUILT_IN
                .iter()
                .find(|(f, _)| *f == self.hud.file.as_str())
                .map_or(String::new(), |(_, t)| (*t).to_owned())
        });
        text.contains(key)
    }

    /// Данные нынешнего уровня для экранов (`game.level.*`, Дм.5).
    pub(crate) fn set_level(&mut self, level: LevelData) {
        self.level = level;
    }

    /// Папка проекта игры (Дм.1): экраны, для которых в `<проект>/ui` есть свой файл
    /// (меню, HUD, пауза, разговор…), читаются оттуда; остальные — общие из примера.
    /// Звать до [`Self::set_main_menu`].
    pub(crate) fn set_project(&mut self, project: &Path) {
        let ui = project.join("ui");
        if !ui.is_dir() {
            return;
        }
        self.project_ui = Some(ui);
        let own = self.project_ui.as_deref();
        for page in [
            &mut self.demo,
            &mut self.hud,
            &mut self.pause,
            &mut self.story,
            &mut self.space,
        ] {
            let file = page.file.clone();
            let slot = page.slot;
            let fresh = Page::new(&file, slot).with_project(own);
            if fresh.own_dir.is_some() {
                tracing::info!("интерфейс: {file} — свой у проекта");
                *page = fresh;
                page.load(&self.dir, &self.choice);
            }
        }
    }

    /// Игра с проектом (Пр.4): вместо примера F3 — главное меню из `ui/menu.rui`, и
    /// начинают с него. `name` — имя игры для заголовка меню.
    pub(crate) fn set_main_menu(&mut self, name: &str) {
        self.demo = Page::new("menu.rui", 1).with_project(self.project_ui.as_deref());
        self.demo.load(&self.dir, &self.choice);
        self.main_menu = Some(name.to_owned());
        self.game_started = false;
        self.shown = true;
    }

    /// Приложение (витрина UI): экран `screen` (файл от папки `ui` проекта) открыт сразу
    /// и спрятать его нельзя, как главное меню до начала игры: за ним ничего нет.
    /// Звать после [`Self::set_project`].
    pub(crate) fn set_app(&mut self, screen: &str, name: &str) {
        self.demo = Page::new(screen, 1).with_project(self.project_ui.as_deref());
        self.demo.load(&self.dir, &self.choice);
        self.main_menu = Some(name.to_owned());
        self.app = true;
        self.game_started = false;
        self.shown = true;
    }

    /// Есть ли файл сохранения игры (Пр.5): тогда «Продолжить» главного меню видна
    /// сразу и загружает его.
    pub(crate) fn set_saved(&mut self, saved: bool) {
        self.game_saved = saved;
    }

    /// Задачки для экрана выбора (Жн.11).
    pub(crate) fn set_puzzles(&mut self, puzzles: Vec<crate::puzzles::PuzzleCard>) {
        self.puzzles = puzzles;
    }

    /// Ячейки сохранений (Нв.3в): что показать в меню «Сохранить» и «Загрузить».
    pub(crate) fn set_saves(&mut self, saves: Vec<crate::save_slots::SlotInfo>) {
        self.saves = saves;
    }

    /// «Дополнительно» (Нв.5): что есть в истории и что игрок открыл.
    pub(crate) fn set_extras(
        &mut self,
        extras: Option<(reyvec_story::extras::Extras, reyvec_story::extras::Unlocked)>,
    ) {
        self.extras = extras;
    }

    /// Трек комнаты музыки (путь от папки проекта), пока главное меню на экране.
    pub(crate) fn room_music(&self) -> Option<&str> {
        self.room_music
            .as_deref()
            .filter(|_| self.main_menu_shown())
    }

    /// Главное меню на экране: мир стоит, Esc паузу не открывает.
    pub(crate) fn main_menu_shown(&self) -> bool {
        self.main_menu.is_some() && self.shown
    }

    /// Главное меню нельзя спрятать, пока игра не начата: за ним ничего нет.
    fn menu_locked(&self) -> bool {
        self.main_menu.is_some() && !self.game_started
    }

    /// Кнопки главного меню (Пр.4): `start_game()` и `continue_game()`. `false` — не они
    /// или главного меню нет.
    fn menu_action(&mut self, name: &str, args: &[Value]) -> bool {
        if self.main_menu.is_none() {
            return false;
        }
        match name {
            // «Дополнительно» (Нв.5): галерея, главы, комната музыки. Закрытое не
            // открывается и не играет.
            "view_picture" => {
                let n = slot_number(args);
                self.viewing = n.filter(|&n| self.extra_open(Extra::Picture, n));
            }
            "start_chapter" => {
                let Some(dialog) = slot_number(args)
                    .filter(|&n| self.extra_open(Extra::Chapter, n))
                    .and_then(|n| self.extras.as_ref()?.0.chapters.get(n - 1))
                    .map(|c| c.dialog.clone())
                else {
                    return true;
                };
                self.room_music = None;
                self.requests.push(Request::StartChapter(dialog));
                self.game_started = true;
                self.shown = false;
            }
            "play_music" => {
                self.room_music = slot_number(args)
                    .filter(|&n| self.extra_open(Extra::Music, n))
                    .and_then(|n| self.extras.as_ref()?.0.music.get(n - 1).cloned());
            }
            "stop_music" => self.room_music = None,
            // Ячейка сохранения (Нв.3в): загрузить, если в ней что-то есть.
            "load_slot" => {
                let n = slot_number(args);
                if n.is_some_and(|n| self.saves.get(n - 1).is_some_and(|s| s.used)) {
                    self.requests.push(Request::LoadSlot(n.unwrap_or(1)));
                    self.game_started = true;
                    self.shown = false;
                }
            }
            // Новая игра с другой сцены проекта (плитки «Витрины», Жн): путь от папки
            // проекта, только вниз по папкам.
            "hold" => {
                if let Some(Value::Text(id)) = args.first() {
                    self.requests.push(Request::Hold(id.clone()));
                }
            }
            "start_scene" => {
                let Some(Value::Text(path)) = args.first() else {
                    return true;
                };
                if !scene_path_ok(path) {
                    tracing::warn!(
                        "start_scene(\"{path}\"): нужен путь .rscene, .rfloor или .rspace внутри проекта"
                    );
                    return true;
                }
                self.room_music = None;
                self.requests.push(Request::StartScene(path.clone()));
                self.game_started = true;
                self.shown = false;
            }
            "start_game" => {
                self.room_music = None;
                self.requests.push(Request::NewGame);
                self.game_started = true;
                self.shown = false;
            }
            // В начатую игру — просто вернуться; до неё — загрузить сохранение (Пр.5).
            "continue_game" => {
                if self.game_started {
                    self.shown = false;
                } else if self.game_saved {
                    self.requests.push(Request::LoadGame);
                    self.game_started = true;
                    self.shown = false;
                }
            }
            _ => return false,
        }
        true
    }

    /// Открыт ли пункт `n` (с 1) раздела «Дополнительно».
    fn extra_open(&self, kind: Extra, n: usize) -> bool {
        let Some((x, u)) = &self.extras else {
            return false;
        };
        let i = n.wrapping_sub(1);
        match kind {
            Extra::Picture => x.pictures.get(i).is_some_and(|p| u.pictures.contains(p)),
            Extra::Music => x.music.get(i).is_some_and(|p| u.music.contains(p)),
            Extra::Chapter => x
                .chapters
                .get(i)
                .is_some_and(|c| u.chapters.contains(&c.dialog)),
        }
    }

    /// В главное меню (Пр.4, Дм.5): пауза закрывается, мир стоит уже за меню. `false` —
    /// у игры без проекта главного меню нет.
    pub(crate) fn open_main_menu(&mut self) -> bool {
        if self.main_menu.is_none() {
            return false;
        }
        self.requests.push(Request::Pause(PauseCommand::Resume));
        if !self.shown {
            self.toggle();
        }
        if let Some(s) = self.demo.host.as_mut().map(ScreenHost::ui_mut) {
            while s.back() {}
        }
        true
    }

    /// За главным меню живой уровень-меню (Кам.3): экран меню видит `game.menu_scene`.
    pub(crate) fn set_menu_live(&mut self, on: bool) {
        self.menu_live = on;
    }

    /// Начатой игры больше нет (Кам.3: за меню снова уровень-меню): «Продолжить» — только
    /// с сохранения, меню не спрятать.
    pub(crate) fn forget_game(&mut self) {
        self.game_started = false;
    }

    /// Сюжет новеллы кончился (Нв.6): главное меню, «Продолжить» — только с сохранения.
    pub(crate) fn end_game(&mut self) {
        if self.open_main_menu() {
            self.game_started = false;
        }
    }

    /// Что интерфейс попросил у игры с прошлого кадра.
    pub(crate) fn take_requests(&mut self) -> Vec<Request> {
        // Звуки экранов (Вз.6): со всех, что показаны.
        let pages = [
            &mut self.demo,
            &mut self.hud,
            &mut self.pause,
            &mut self.story,
            &mut self.space,
        ];
        let worlds = self.world.iter_mut().map(|(_, _, p)| p);
        for page in pages.into_iter().chain(worlds) {
            if let Some(s) = page.host.as_mut().map(ScreenHost::ui_mut) {
                for f in s.take_sounds() {
                    self.requests.push(Request::Sound(f));
                }
                // Озвучка (ТК.10): каждый показанный экран говорит, что под мышью или
                // фокусом и что объявляет сам.
                s.set_speech(self.speech);
                for t in s.take_speech() {
                    self.requests.push(Request::Speak(t));
                }
            }
        }
        // Что ползунки и переключатели поменяли по связи `$settings.…`.
        if let Some(s) = self.demo.host.as_mut().map(ScreenHost::ui_mut) {
            for c in s.take_changes() {
                match (c.path.as_str(), &c.value) {
                    ("settings.audio.volume", Value::Number(v)) => {
                        self.requests.push(Request::Volume(*v));
                    }
                    (
                        "settings.audio.sfx"
                        | "settings.audio.music_volume"
                        | "settings.audio.voice",
                        Value::Number(v),
                    ) => {
                        let bus = match c.path.as_str() {
                            "settings.audio.sfx" => reyvec_audio::Bus::Sfx,
                            "settings.audio.voice" => reyvec_audio::Bus::Voice,
                            _ => reyvec_audio::Bus::Music,
                        };
                        self.requests.push(Request::BusVolume(bus, *v));
                    }
                    ("settings.audio.music", Value::Name(on)) => {
                        self.requests.push(Request::Music(on == "true"));
                    }
                    // Размер интерфейса (И.10а): у всех экранов со следующего кадра.
                    ("settings.ui.scale", Value::Number(v)) => self.ui_scale = *v,
                    // Скорость печати реплик (ТК.6).
                    ("settings.text.speed", Value::Number(v)) => self.text_speed = v.max(0.0),
                    // Новелла (Нв.3г): «Пропуск» и непрочитанного, пауза «Авто».
                    ("settings.text.skip_all", Value::Name(on)) => self.skip_all = on == "true",
                    ("settings.text.auto_delay", Value::Number(v)) => {
                        self.auto_delay = v.clamp(0.0, 10.0);
                    }
                    // Озвучка текста (ТК.10).
                    ("settings.text.voice", Value::Name(on)) => {
                        self.speech = on == "true";
                        if !self.speech {
                            self.requests.push(Request::SpeechOff);
                        }
                    }
                    // Имя игрока из поля ввода (И.10в): по букве, в консоль — по Enter.
                    ("settings.player.name", Value::Text(t)) => t.clone_into(&mut self.player_name),
                    (path, v) => {
                        tracing::info!("интерфейс: {path} = {}", reyvec_ui::data::show(v));
                    }
                }
            }
        }
        std::mem::take(&mut self.requests)
    }

    /// Действия нажатой кнопки по порядку: команды движка (`close()`, `quit()`…) — здесь;
    /// `open` и `back` экран уже сделал сам. Любое другое имя — дело скрипта экрана
    /// (ЛЭ.3): он слушает блок по `.id` (`ui.on_click`, `ui.on_drop`), а имя в скобках
    /// ничего не зовёт. У экрана без скрипта такое имя — ошибка. `world` — кнопка на
    /// экране в мире с этим номером (И.7б), `None` — в меню F3.
    fn run(&mut self, actions: &[UiAction], world: Option<usize>) {
        for a in actions {
            if a.is_command() {
                if !matches!(a.name.as_str(), "open" | "back") {
                    self.command(&a.name, &a.args.iter().map(to_script).collect::<Vec<_>>());
                }
                continue;
            }
            if self.menu_action(&a.name, &a.args) {
                continue;
            }
            let page = self.page_mut(world);
            if !page.has_logic() {
                let text = format!(
                    "{}, {}: {}() — не команда, а у экрана нет скрипта. Добавьте в head \
                     script(\"…\"), блоку .id(имя) и в скрипте ui.on_click(\"имя\", …)",
                    page.file, a.pos, a.name
                );
                page.show_text(&text);
            }
        }
    }

    /// Команды сумки (ЛЭ.3): `give(имя, сколько)` кладёт (такой уже есть — к нему),
    /// `take(имя, сколько)` забирает (кончился — ячейки нет), `move(откуда, куда)`
    /// меняет ячейки местами (номера с 1, как строки в Luau). `false` — не они.
    fn bag_command(&mut self, name: &str, args: &[ScriptValue]) -> bool {
        let number = |i: usize| match args.get(i) {
            Some(ScriptValue::Int(n)) => Some(*n),
            Some(ScriptValue::Float(f)) => Some(*f as i64),
            _ => None,
        };
        let item = match args.first() {
            Some(ScriptValue::Text(t)) => Some(t.as_str()),
            _ => None,
        };
        let count = number(1).unwrap_or(1).clamp(0, 1_000_000) as u32;
        match (name, item) {
            ("give", Some(what)) => match self.bag.iter_mut().find(|(n, _)| n == what) {
                Some((_, n)) => *n = n.saturating_add(count),
                None if count > 0 => self.bag.push((what.to_owned(), count)),
                None => {}
            },
            ("take", Some(what)) => {
                if let Some(i) = self.bag.iter().position(|(n, _)| n == what) {
                    self.bag[i].1 = self.bag[i].1.saturating_sub(count);
                    if self.bag[i].1 == 0 {
                        self.bag.remove(i);
                    }
                }
            }
            ("move", None) => {
                let cell = |i: usize| {
                    number(i)
                        .and_then(|n| usize::try_from(n - 1).ok())
                        .filter(|n| *n < self.bag.len())
                };
                if let (Some(from), Some(to)) = (cell(0), cell(1)) {
                    self.bag.swap(from, to);
                }
            }
            ("give" | "take" | "move", _) => {
                tracing::warn!("интерфейс: game.{name}: не те значения");
            }
            _ => return false,
        }
        true
    }

    /// Экран, чья кнопка нажата: в мире с номером `world` или меню F3.
    fn page_mut(&mut self, world: Option<usize>) -> &mut Page {
        match world.and_then(|i| self.world.get_mut(i)) {
            Some((_, _, page)) => page,
            None => &mut self.demo,
        }
    }

    /// Команды скрипта экрана (ЛЭ.3): `ui.close()`, `game.respawn()`… `ui.open` и
    /// `ui.back` хозяин экрана уже сделал сам.
    fn host_commands(&mut self, commands: Vec<reyvec_screen::Command>) {
        for (name, args) in commands {
            let short = name.split_once('.').map_or(name.as_str(), |(_, n)| n);
            self.command(short, &args);
        }
    }

    /// Команда движка: из скобок кнопки или из Luau (`ui.close()`, `game.respawn()`).
    /// `false` — такой команды нет (в каталоге `ui`/`game` её быть не должно).
    fn command(&mut self, name: &str, args: &[ScriptValue]) -> bool {
        match name {
            "close" => self.shown = self.menu_locked(),
            "quit" => self.requests.push(Request::Quit),
            "log" => {
                let text: Vec<String> = args.iter().map(script_text).collect();
                tracing::info!("интерфейс: {}", text.join(" "));
            }
            "next_lang" => self.next_lang(),
            // Ссылка на сайт (ТК.8): `{a=https://…}` или `url("https://…")`.
            "url" => match args.first() {
                Some(ScriptValue::Text(url)) => open_url(url),
                _ => tracing::warn!("интерфейс: url(\"https://…\") — нужен адрес в кавычках"),
            },
            "next_theme" => self.cycle_theme(),
            "give" | "take" | "move" => {
                self.bag_command(name, args);
            }
            "respawn" => self.requests.push(Request::World(DebugCommand::Respawn)),
            // Страницы документов (Ин.1): ссылка и «Назад».
            "open_page" => match args.first() {
                Some(ScriptValue::Text(id)) if !id.is_empty() => self
                    .requests
                    .push(Request::World(DebugCommand::Page(Some(id.clone())))),
                _ => tracing::warn!("интерфейс: open_page(\"имя\") — нужно имя документа"),
            },
            "page_back" => self.requests.push(Request::World(DebugCommand::Page(None))),
            "next_level" => self.requests.push(Request::NextLevel),
            "load_checkpoint" => self.requests.push(Request::LoadCheckpoint),
            "main_menu" => {
                if !self.open_main_menu() {
                    tracing::warn!("интерфейс: main_menu() — у игры без проекта главного меню нет");
                }
            }
            "heal" => {
                let n = match args.first() {
                    Some(ScriptValue::Int(i)) => *i,
                    Some(ScriptValue::Float(f)) => *f as i64,
                    _ => 0,
                };
                self.requests.push(Request::World(
                    DebugCommand::Health(n.clamp(1, 1000) as u32),
                ));
            }
            "spend" => {
                let n = match args.first() {
                    Some(ScriptValue::Int(i)) => *i,
                    Some(ScriptValue::Float(f)) => *f as i64,
                    _ => 0,
                };
                self.requests
                    .push(Request::Spend(n.clamp(0, i64::from(u32::MAX)) as u32));
            }
            other => {
                tracing::warn!("интерфейс: неизвестная команда {other}");
                return false;
            }
        }
        true
    }

    /// F3: показать или спрятать.
    pub(crate) fn toggle(&mut self) {
        if self.shown && self.menu_locked() {
            return;
        }
        self.shown = !self.shown;
        if !self.shown
            && let Some(s) = self.demo.host.as_mut().map(ScreenHost::ui_mut)
        {
            s.stop_typing();
        }
        if self.shown {
            // Файлы могли поменять, пока экран был спрятан.
            self.demo.poll(&self.dir, true, &self.choice);
            // Меню открылось: окна въезжают заново (`.enter` в разметке).
            if let Some(s) = self.demo.host.as_mut().map(ScreenHost::ui_mut) {
                s.restart_enter();
            }
        }
    }

    /// Ошибки экранов по данным игры (Ст.2): экраны с ними рисуются дальше, а строки
    /// видны на панели F1.
    pub(crate) fn problems(&self) -> Vec<String> {
        let mut out: Vec<String> = [&self.demo, &self.hud, &self.pause, &self.story]
            .into_iter()
            .chain(self.world.iter().map(|(_, _, page)| page))
            .flat_map(|page| {
                page.problem
                    .iter()
                    .chain(&page.data_problems)
                    .chain(&page.name_problems)
                    .cloned()
            })
            .collect();
        out.dedup();
        out
    }

    /// Время процессора на все экраны с прошлого вызова: панель F1 забирает его раз в
    /// секунду (стабилизация UI, шаг 1).
    pub(crate) fn take_cost(&mut self) -> UiCost {
        let mut cost = UiCost::default();
        for page in [
            &mut self.demo,
            &mut self.hud,
            &mut self.pause,
            &mut self.story,
        ] {
            cost.add(&page.take_cost());
        }
        for (_, _, page) in &mut self.world {
            cost.add(&page.take_cost());
        }
        cost
    }

    /// Полоска здоровья из `ui/hud.rui` прочитана без ошибок: старую рисовать не нужно.
    pub(crate) fn hud_ready(&self) -> bool {
        self.hud.ready()
    }

    /// Меню паузы из `ui/pause.rui` прочитано без ошибок: окно egui не нужно.
    pub(crate) fn pause_ready(&self) -> bool {
        self.pause.ready()
    }

    /// Экран разговора `ui/story.rui` прочитан без ошибок: окно egui не нужно.
    pub(crate) fn story_ready(&self) -> bool {
        self.story.ready()
    }

    /// Ключи `story.*` для этого кадра (МС.2); `None` — разговора на экране нет.
    pub(crate) fn set_story(&mut self, talk: Option<Vec<(String, Slot)>>) {
        self.talk = talk;
    }

    /// Игра ждёт выбора игрока на экране героя (Дм.5): герой повержен, уровень
    /// пройден или вся игра пройдена (титры), и экран это показывает. Тогда мышь и клавиши — кнопкам HUD.
    fn hud_waiting(&self) -> bool {
        // «В меню» открыло главное меню: оно выше, кнопки HUD под ним не нажимаются.
        if self.main_menu_shown() {
            return false;
        }
        let Some(s) = self
            .hud
            .host
            .as_ref()
            .map(ScreenHost::ui)
            .filter(|_| self.hud.ready())
        else {
            return false;
        };
        let on = |path: &str| matches!(s.data().get(path), Some(Value::Name(v)) if v == "true");
        on("game.hero.dead") || on("game.level.done") || on("game.finished")
    }

    /// Мышь и клавиши кнопкам экрана героя, пока игра ждёт выбора (Дм.5): щелчок,
    /// стрелки и Tab — по кнопкам, Enter и пробел — нажать.
    fn hud_event(&mut self, event: &WindowEvent, offset: [f32; 2], shift: bool) -> bool {
        let Some(screen) = self.hud.host.as_mut().map(ScreenHost::ui_mut) else {
            return false;
        };
        let event = match event {
            WindowEvent::CursorMoved { position, .. } => {
                screen.pointer_move([position.x as f32 - offset[0], position.y as f32 - offset[1]]);
                return false;
            }
            WindowEvent::CursorLeft { .. } => {
                screen.pointer_leave();
                return false;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => return screen.pointer_down(),
                ElementState::Released => match screen.pointer_up() {
                    Some(e) => e,
                    None => return false,
                },
            },
            WindowEvent::KeyboardInput { event: key, .. } if key.state == ElementState::Pressed => {
                let k = match &key.logical_key {
                    Key::Named(NamedKey::Tab) if shift => UiKey::Prev,
                    Key::Named(NamedKey::Tab | NamedKey::ArrowDown | NamedKey::ArrowRight) => {
                        UiKey::Next
                    }
                    Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => UiKey::Prev,
                    Key::Named(NamedKey::Enter | NamedKey::Space) => UiKey::Activate,
                    _ => return false,
                };
                // Enter без выбранной кнопки нажимает первую («Дальше», «С флажка»).
                if k == UiKey::Activate && screen.focused().is_none() {
                    screen.take_key(UiKey::Next);
                }
                match screen.take_key(k) {
                    (_, Some(e)) => e,
                    (took, None) => return took,
                }
            }
            _ => return false,
        };
        let UiEvent::Click { name, actions } = event;
        tracing::info!("интерфейс: нажата кнопка «{name}» экрана героя");
        self.run_hud(&actions);
        true
    }

    /// Действия кнопок экрана героя (Дм.5): скрипта у HUD нет, поэтому в скобках
    /// пишут прямо команды игры — `{ next_level() }`, `{ load_checkpoint() }`,
    /// `{ main_menu() }` (те же, что `game.*` в скрипте экрана).
    fn run_hud(&mut self, actions: &[UiAction]) {
        for a in actions {
            if matches!(a.name.as_str(), "open" | "back") {
                continue;
            }
            let args: Vec<ScriptValue> = a.args.iter().map(to_script).collect();
            if !self.command(&a.name, &args) {
                let text = format!(
                    "{}, {}: {}() — такой команды игры нет",
                    self.hud.file, a.pos, a.name
                );
                self.hud.show_text(&text);
            }
        }
    }

    /// Мышь для экрана разговора: как у меню паузы.
    fn story_event(&mut self, event: &WindowEvent, offset: [f32; 2], shift: bool) -> bool {
        let Some(screen) = self.story.host.as_mut().map(ScreenHost::ui_mut) else {
            return false;
        };
        // Строка ввода живого разговора (Рч.2): пока в ней пишут, клавиши — её.
        let typed = match typing(screen, event, shift) {
            Typed::Took(took) => return took,
            Typed::Event(e) => Some(e),
            Typed::No => None,
        };
        let event = if let Some(e) = typed {
            e
        } else {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    screen.pointer_move([
                        position.x as f32 - offset[0],
                        position.y as f32 - offset[1],
                    ]);
                    return false;
                }
                WindowEvent::CursorLeft { .. } => {
                    screen.pointer_leave();
                    return false;
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let lines = wheel_lines(*delta);
                    if screen.wheel(lines) {
                        return true;
                    }
                    // Колесо вверх мимо списков — откат на реплику назад (Нв.3).
                    if lines < 0.0
                        && matches!(screen.data().get("story.back"), Some(Value::Name(n)) if n == "true")
                    {
                        self.requests.push(Request::Story(StoryAction::Back));
                        return true;
                    }
                    return screen.pointer_over();
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => match state {
                    ElementState::Pressed => return screen.pointer_down(),
                    ElementState::Released => match screen.pointer_up() {
                        Some(e) => e,
                        None => return false,
                    },
                },
                _ => return false,
            }
        };
        let UiEvent::Click { actions, .. } = event;
        self.run_story(&actions);
        true
    }

    /// Действия кнопки экрана разговора: ответы уходят сюжету просьбами, историю
    /// открывает сам экран (экран `History` файла, если он есть).
    fn run_story(&mut self, actions: &[UiAction]) {
        for a in actions {
            if matches!(a.name.as_str(), "open" | "back") {
                continue;
            }
            // Строка ввода живого разговора (Рч.2): набранное — персонажу, поле — пустое.
            if a.name == "story_say" {
                if let Some(s) = self.story.host.as_mut().map(ScreenHost::ui_mut) {
                    let text = match s.data().get("story.input") {
                        Some(Value::Text(t)) => t.trim().to_owned(),
                        _ => String::new(),
                    };
                    s.set_text("story.input", "");
                    if !text.is_empty() {
                        self.requests.push(Request::StorySay(text));
                    }
                }
                continue;
            }
            let arg = match a.args.first() {
                Some(Value::Number(n)) => Some(f64::from(*n)),
                _ => None,
            };
            match StoryAction::parse(&a.name, arg) {
                Some(StoryAction::History) => {
                    if let Some(s) = self.story.host.as_mut().map(ScreenHost::ui_mut)
                        && !s.back()
                    {
                        // Экран истории — по роли (МС.4); старые файлы — по имени.
                        let name = s
                            .screen_with_role("history")
                            .unwrap_or("History")
                            .to_owned();
                        s.open(&name);
                    }
                }
                Some(action) => self.requests.push(Request::Story(action)),
                None => {
                    self.story.show_text(&format!(
                        "story.rui, {}: такого действия у разговора нет: {}(). Есть: {}",
                        a.pos,
                        a.name,
                        StoryAction::NAMES.join("(), ") + "()"
                    ));
                    return;
                }
            }
        }
    }

    /// Клавиша меню паузы (стрелки, W и S, Enter): выбор кнопки и нажатие. Esc сюда не
    /// приходит: «назад» по меню делает игра сама.
    pub(crate) fn pause_key(&mut self, key: MenuAction) {
        if !self.pause_open || !self.pause.ready() {
            return;
        }
        let Some(screen) = self.pause.host.as_mut().map(ScreenHost::ui_mut) else {
            return;
        };
        let k = match key {
            MenuAction::Up => UiKey::Prev,
            MenuAction::Down => UiKey::Next,
            MenuAction::Select => UiKey::Activate,
            MenuAction::Back => return,
        };
        if let Some(UiEvent::Click { actions, .. }) = screen.key(k) {
            self.run_pause(&actions);
        }
    }

    /// Клавиша действия игры (Вз.3): `names` — имена нажатого действия. Экраны сверху
    /// вниз по слоям, как у мыши; блок с `.hotkey(имя)` нажимается, клавиша съедена.
    pub(crate) fn hotkey(&mut self, names: &[String], pause: bool) -> bool {
        if names.is_empty() {
            return false;
        }
        for page in self.input_order(pause) {
            let host = match page {
                InputPage::Demo if self.shown && self.demo.error.is_none() => {
                    self.demo.host.as_mut()
                }
                InputPage::Pause => self.pause.host.as_mut(),
                InputPage::Story => self.story.host.as_mut(),
                InputPage::Hud => self.hud.host.as_mut(),
                InputPage::Demo | InputPage::World => None,
            };
            let Some(screen) = host.map(ScreenHost::ui_mut) else {
                continue;
            };
            let modal = match page {
                InputPage::Demo => screen.modal(),
                InputPage::Story | InputPage::World => false,
                InputPage::Pause | InputPage::Hud => true,
            };
            let (took, event) = screen.hotkey(names);
            if let Some(UiEvent::Click { name, actions }) = event {
                tracing::info!("интерфейс: клавиша нажала кнопку «{name}»");
                match page {
                    InputPage::Demo => self.run(&actions, None),
                    InputPage::Pause => self.run_pause(&actions),
                    InputPage::Story => self.run_story(&actions),
                    InputPage::Hud => self.run_hud(&actions),
                    InputPage::World => {}
                }
            }
            if took {
                return true;
            }
            if modal {
                return false;
            }
        }
        // Идёт игра: мышь экрану героя не достаётся, но клавиша его кнопки работает
        // («Карта» в углу). В паузе, меню и разговоре клавиша не его.
        if pause || self.talk_open || self.modal_open() || !self.hud.ready() {
            return false;
        }
        let Some(screen) = self.hud.host.as_mut().map(ScreenHost::ui_mut) else {
            return false;
        };
        let (took, event) = screen.hotkey(names);
        if let Some(UiEvent::Click { name, actions }) = event {
            tracing::info!("интерфейс: клавиша нажала кнопку «{name}»");
            self.run_hud(&actions);
        }
        took
    }

    /// Нажатия повтором (Вз.4, `.repeat`): зажатая кнопка любого экрана нажимается
    /// снова; выполняются, как нажатия мышью.
    fn run_repeats(&mut self) {
        for page in [
            InputPage::Demo,
            InputPage::Pause,
            InputPage::Story,
            InputPage::Hud,
        ] {
            let host = match page {
                InputPage::Demo => self.demo.host.as_mut(),
                InputPage::Pause => self.pause.host.as_mut(),
                InputPage::Story => self.story.host.as_mut(),
                InputPage::Hud => self.hud.host.as_mut(),
                InputPage::World => None,
            };
            let Some(screen) = host.map(ScreenHost::ui_mut) else {
                continue;
            };
            for UiEvent::Click { actions, .. } in screen.take_repeats() {
                match page {
                    InputPage::Demo => self.run(&actions, None),
                    InputPage::Pause => self.run_pause(&actions),
                    InputPage::Story => self.run_story(&actions),
                    InputPage::Hud => self.run_hud(&actions),
                    InputPage::World => {}
                }
            }
        }
    }

    /// Кнопки и надписи показанных экранов (пиксели картинки), нижние экраны раньше.
    /// За главным меню игры ещё нет, и её надписи не в счёт.
    pub(crate) fn labels(&self) -> Vec<reyvec_ui::UiLabel> {
        let menu = self.main_menu_shown();
        [&self.space, &self.hud, &self.story, &self.demo, &self.pause]
            .into_iter()
            .filter(|p| p.visible && (!menu || std::ptr::eq(*p, &raw const self.demo)))
            .filter_map(|p| p.host.as_ref().map(ScreenHost::ui))
            .flat_map(UiScreen::labels)
            .collect()
    }

    /// Мышь над тем, что нажимается, на одном из показанных экранов.
    pub(crate) fn over_button(&self) -> bool {
        [&self.hud, &self.story, &self.demo, &self.pause]
            .into_iter()
            .filter(|p| p.visible)
            .filter_map(|p| p.host.as_ref().map(ScreenHost::ui))
            .any(UiScreen::over_button)
    }

    /// Меню F3 показано (тогда геймпад — его, а не героя).
    pub(crate) fn shown(&self) -> bool {
        self.shown
    }

    /// Кнопка геймпада для меню F3 (И.12): стик выбирает, A нажимает, B — назад (из
    /// главного экрана — спрятать меню).
    pub(crate) fn pad(&mut self, key: PadMenu) {
        if !self.shown || self.demo.error.is_some() {
            return;
        }
        let Some(screen) = self.demo.host.as_mut().map(ScreenHost::ui_mut) else {
            return;
        };
        let event = match key {
            PadMenu::Back => {
                screen.set_input("gamepad");
                if screen.stop_typing() {
                    return;
                }
                if screen.modal() {
                    // Как Esc: назад по экранам, с первого — `close()` (МЭ.6).
                    screen.take_pad(UiPad::Back).1
                } else {
                    if !screen.back() {
                        self.shown = false;
                    }
                    return;
                }
            }
            PadMenu::Start => return,
            k => screen.pad(ui_pad(k)),
        };
        if let Some(UiEvent::Click { name, actions }) = event {
            tracing::info!("интерфейс: нажата кнопка «{name}» (геймпад)");
            self.run(&actions, None);
        }
    }

    /// То же для меню паузы из `ui/pause.rui`; «назад» по нему делает игра сама.
    pub(crate) fn pause_pad(&mut self, key: PadMenu) {
        if !self.pause_open || !self.pause.ready() {
            return;
        }
        let Some(screen) = self.pause.host.as_mut().map(ScreenHost::ui_mut) else {
            return;
        };
        if matches!(key, PadMenu::Back | PadMenu::Start) {
            return;
        }
        if let Some(UiEvent::Click { actions, .. }) = screen.pad(ui_pad(key)) {
            self.run_pause(&actions);
        }
    }

    /// Мышь для меню паузы. `true` — событие забрал интерфейс.
    fn pause_event(&mut self, event: &WindowEvent, offset: [f32; 2]) -> bool {
        let Some(screen) = self.pause.host.as_mut().map(ScreenHost::ui_mut) else {
            return false;
        };
        let event = match event {
            WindowEvent::CursorMoved { position, .. } => {
                screen.pointer_move([position.x as f32 - offset[0], position.y as f32 - offset[1]]);
                return false;
            }
            WindowEvent::CursorLeft { .. } => {
                screen.pointer_leave();
                return false;
            }
            // Колесо крутит прокрутку под мышью (И.8б).
            WindowEvent::MouseWheel { delta, .. } => {
                return screen.wheel(wheel_lines(*delta)) || screen.pointer_over();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => return screen.pointer_down(),
                ElementState::Released => match screen.pointer_up() {
                    Some(e) => e,
                    None => return false,
                },
            },
            _ => return false,
        };
        let UiEvent::Click { name, actions } = event;
        tracing::info!("интерфейс: меню паузы, нажата кнопка «{name}»");
        self.run_pause(&actions);
        true
    }

    /// Действия кнопки меню паузы: всё, что меняет игру, уходит ей просьбами.
    fn run_pause(&mut self, actions: &[UiAction]) {
        for a in actions {
            let arg = match a.args.first() {
                Some(Value::Name(n) | Value::Text(n)) => n.as_str(),
                _ => "",
            };
            let cmd = match a.name.as_str() {
                // Экран уже перешёл сам; куда — игра узнает ниже.
                "open" | "back" => continue,
                "close" => PauseCommand::Resume,
                "quit" => {
                    self.requests.push(Request::Quit);
                    continue;
                }
                "log" => {
                    let text: Vec<String> =
                        a.args.iter().map(|v| script_text(&to_script(v))).collect();
                    tracing::info!("интерфейс: {}", text.join(" "));
                    continue;
                }
                "next_lang" => {
                    self.next_lang();
                    continue;
                }
                "next_theme" => {
                    self.cycle_theme();
                    continue;
                }
                // Быстрый переход к станции (Жн.9), экран «Карта».
                "travel_to" => {
                    let name = a.args.first().map(|v| script_text(&to_script(v)));
                    if let Some(name) = name.filter(|t| !t.is_empty()) {
                        self.requests.push(Request::Station(name));
                    }
                    continue;
                }
                // Вещь в руку (Жн.6), экран «Вещи».
                "hold" => {
                    let id = a.args.first().map(|v| script_text(&to_script(v)));
                    if let Some(id) = id.filter(|t| !t.is_empty()) {
                        self.requests.push(Request::Hold(id));
                    }
                    continue;
                }
                // Отметка комнаты (Жн.8), экран «Карта».
                "mark_room" => {
                    let path = a.args.first().map(|v| script_text(&to_script(v)));
                    if let Some(path) = path.filter(|t| !t.is_empty()) {
                        self.requests.push(Request::MarkRoom(path));
                    }
                    continue;
                }
                "bind" | "add_key" => {
                    let Some(action) = Action::ALL.into_iter().find(|x| action_id(*x) == arg)
                    else {
                        let known: Vec<&str> = Action::ALL.into_iter().map(action_id).collect();
                        self.pause.show_text(&format!(
                            "pause.rui, {}: {}(действие) — одно из: {}",
                            a.pos,
                            a.name,
                            known.join(", ")
                        ));
                        return;
                    };
                    if a.name == "bind" {
                        PauseCommand::Bind(action)
                    } else {
                        PauseCommand::AddKey(action)
                    }
                }
                "next_option" => match OPTION_IDS.iter().position(|o| *o == arg) {
                    Some(i) => PauseCommand::NextOption(i),
                    None => {
                        self.pause.show_text(&format!(
                            "pause.rui, {}: next_option(настройка) — одна из: {}",
                            a.pos,
                            OPTION_IDS.join(", ")
                        ));
                        return;
                    }
                },
                // В главное меню (Пр.4): пауза закрывается, мир стоит уже за меню.
                "main_menu" if self.main_menu.is_some() => {
                    self.open_main_menu();
                    continue;
                }
                "reset_controls" => PauseCommand::ResetControls,
                "save_story" => PauseCommand::SaveStory,
                "load_story" => PauseCommand::LoadStory,
                // Ячейки сохранений (Нв.3в): номер с 1 до `SLOTS`.
                "save_slot" | "load_slot" => {
                    let Some(n) = slot_number(&a.args) else {
                        self.pause.show_text(&format!(
                            "pause.rui, {}: {}(номер) — номер ячейки от 1 до {}",
                            a.pos,
                            a.name,
                            crate::save_slots::SLOTS
                        ));
                        return;
                    };
                    if a.name == "save_slot" {
                        self.requests.push(Request::SaveSlot(n));
                    } else if self.saves.get(n - 1).is_some_and(|s| s.used) {
                        self.requests.push(Request::LoadSlot(n));
                    }
                    continue;
                }
                other => {
                    self.pause.show_text(&format!(
                        "pause.rui, {}: такого действия у меню паузы нет: {other}(). Есть: {PAUSE_ACTIONS}",
                        a.pos
                    ));
                    return;
                }
            };
            self.requests.push(Request::Pause(cmd));
        }
        if let Some(s) = self.pause.host.as_ref().map(ScreenHost::ui)
            && let Some(name) = PAUSE_SCREENS.iter().find(|n| **n == s.current())
        {
            self.requests.push(Request::PauseScreen(name));
        }
    }

    /// F4: следующая тема из подключённых. Ничего не делает, пока экран спрятан.
    pub(crate) fn next_theme(&mut self) {
        if self.shown {
            self.cycle_theme();
        }
    }

    fn cycle_theme(&mut self) {
        let Some(screen) = self.demo.host.as_mut().map(ScreenHost::ui_mut) else {
            return;
        };
        let themes: Vec<String> = screen.themes().iter().map(|t| (*t).to_owned()).collect();
        if themes.is_empty() {
            return;
        }
        let now = screen
            .theme()
            .and_then(|t| themes.iter().position(|n| n == t));
        let next = themes[now.map_or(0, |i| (i + 1) % themes.len())].clone();
        match screen.set_theme(&next) {
            Ok(_) => {
                tracing::info!("интерфейс: тема {next}");
                for page in [&mut self.hud, &mut self.pause, &mut self.space] {
                    if let Some(s) = page.host.as_mut().map(ScreenHost::ui_mut)
                        && let Err(e) = s.set_theme(&next)
                    {
                        page.show_error(&e);
                    }
                }
                self.choice.theme = Some(next);
            }
            Err(e) => self.demo.show_error(&e),
        }
    }

    /// `next_lang()`: следующий язык из `ui/lang`, для всех экранов.
    fn next_lang(&mut self) {
        let Some(screen) = self.demo.host.as_ref().map(ScreenHost::ui) else {
            return;
        };
        let langs: Vec<String> = screen.languages().map(|(c, _)| c.to_owned()).collect();
        let Some(now) = langs.iter().position(|c| *c == self.choice.lang) else {
            return;
        };
        let next = langs[(now + 1) % langs.len()].clone();
        for page in [
            &mut self.demo,
            &mut self.hud,
            &mut self.pause,
            &mut self.space,
            &mut self.story,
        ] {
            if let Some(s) = page.host.as_mut().map(ScreenHost::ui_mut)
                && let Err(e) = s.set_lang(&next)
            {
                page.show_error(&e);
            }
        }
        tracing::info!("интерфейс: язык {next}");
        self.choice.lang = next;
    }

    /// Мышь и клавиатура для экрана (И.2б). `offset` — где в окне левый верхний угол
    /// картинки, поверх которой нарисован интерфейс; `shift` — зажат ли Shift. `true` —
    /// событие забрал интерфейс (наведение мыши не забирает, оно нужно и камере).
    ///
    /// `pause` — меню паузы ждёт мышь (оно открыто и не ждёт клавишу для назначения):
    /// что не забрало меню F3, достаётся ему.
    pub(crate) fn on_event(
        &mut self,
        event: &WindowEvent,
        offset: [f32; 2],
        shift: bool,
        pause: bool,
    ) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = Some([position.x as f32, position.y as f32]);
            }
            WindowEvent::CursorLeft { .. } => self.cursor = None,
            _ => {}
        }
        // Экраны получают ввод сверху вниз по слоям (МЭ.6): слой берётся у экрана
        // (`.layer(…)` или роль). Модальный экран (меню, окно, панель) ниже ничего не
        // пускает. Экраны в мире — между интерфейсом и разговором, как раньше.
        for page in self.input_order(pause) {
            let (took, modal) = match page {
                InputPage::Demo => (
                    self.demo_event(event, offset, shift),
                    self.demo
                        .host
                        .as_ref()
                        .map(ScreenHost::ui)
                        .is_some_and(UiScreen::modal),
                ),
                InputPage::World => (self.world_event(event, shift), false),
                InputPage::Pause => (self.pause_event(event, offset), true),
                InputPage::Story => (self.story_event(event, offset, shift), false),
                InputPage::Hud => (self.hud_event(event, offset, shift), true),
            };
            if took {
                return true;
            }
            // Под модальным экраном мышь и клавиши экранам ниже не достаются. Движение
            // мыши и клавиши самой игры (их разбирает приложение) идут дальше.
            if modal {
                return false;
            }
        }
        false
    }

    /// Какие экраны сейчас получают ввод, сверху вниз по слоям (МЭ.6). При равных слоях
    /// порядок прежний: меню F3, экраны в мире, пауза, разговор.
    fn input_order(&self, pause: bool) -> Vec<InputPage> {
        let layer = |page: &Page| {
            page.host
                .as_ref()
                .map(ScreenHost::ui)
                .map_or(UiLayer::Hud, UiScreen::layer)
        };
        let mut order = Vec::with_capacity(4);
        if self.shown && self.demo.error.is_none() && self.demo.host.is_some() {
            // Главное меню — меню, даже если в его файле слой не написан.
            let top = if self.main_menu_shown() {
                UiLayer::Menu
            } else {
                UiLayer::World
            };
            order.push((layer(&self.demo).min(top), InputPage::Demo));
        }
        order.push((UiLayer::Hud, InputPage::World));
        if pause && self.pause_open && self.pause.ready() {
            order.push((layer(&self.pause).min(UiLayer::Menu), InputPage::Pause));
        }
        if self.talk_open && self.story.ready() {
            order.push((layer(&self.story), InputPage::Story));
        }
        if self.hud_waiting() {
            order.push((UiLayer::Dialog, InputPage::Hud));
        }
        order.sort_by_key(|(layer, _)| *layer);
        order.into_iter().map(|(_, page)| page).collect()
    }

    /// Открыт модальный экран из файла (МЭ.6): меню, окно или панель. Игра на это время
    /// останавливает мир.
    pub(crate) fn modal_open(&self) -> bool {
        self.shown
            && self.demo.error.is_none()
            && (self.app
                || self
                    .demo
                    .host
                    .as_ref()
                    .map(ScreenHost::ui)
                    .is_some_and(UiScreen::modal))
    }

    fn demo_event(&mut self, event: &WindowEvent, offset: [f32; 2], shift: bool) -> bool {
        if !self.shown || self.demo.error.is_some() {
            return false;
        }
        let Some(screen) = self.demo.host.as_mut().map(ScreenHost::ui_mut) else {
            return false;
        };
        // Пишут в поле: клавиши и IME — его (И.10в).
        let typed = match typing(screen, event, shift) {
            Typed::Took(took) => return took,
            Typed::Event(e) => Some(e),
            Typed::No => None,
        };
        let event = if let Some(e) = typed {
            e
        } else {
            match event {
                WindowEvent::CursorMoved { position, .. } => {
                    screen.pointer_move([
                        position.x as f32 - offset[0],
                        position.y as f32 - offset[1],
                    ]);
                    return false;
                }
                // Колесо над окном меню не крутит камеру за ним.
                // Колесо крутит прокрутку под мышью (И.8б).
                WindowEvent::MouseWheel { delta, .. } => {
                    return screen.wheel(wheel_lines(*delta)) || screen.pointer_over();
                }
                WindowEvent::CursorLeft { .. } => {
                    screen.pointer_leave();
                    return false;
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => match state {
                    ElementState::Pressed => return screen.pointer_down(),
                    ElementState::Released => match screen.pointer_up() {
                        Some(e) => e,
                        None => return false,
                    },
                },
                // Esc снимает верхний экран стопки: из «Настроек» — в меню, из меню — в игру.
                WindowEvent::KeyboardInput { event: key, .. }
                    if key.state == ElementState::Pressed
                        && key.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    // Свой `ui.on_key("escape", …)` скрипта экрана забирает Esc (Вт.1).
                    if !key.repeat && screen.press_key("escape") {
                        return true;
                    }
                    // Модальный экран сам идёт назад, а с первого экрана просит закрыть себя
                    // (`close()`): главное меню до начала игры так не закрыть (МЭ.6).
                    if screen.modal() {
                        match screen.take_key(UiKey::Back).1 {
                            Some(e) => e,
                            None => return true,
                        }
                    } else {
                        // Главное меню до начала игры и приложение Esc не прячет.
                        if !screen.back() {
                            self.shown = self.menu_locked();
                        }
                        return true;
                    }
                }
                WindowEvent::KeyboardInput { event: key, .. }
                    if key.state == ElementState::Pressed =>
                {
                    // Скрипту экрана — любая клавиша (`ui.on_key`, Вт.1). Клавиша со
                    // своим `ui.on_key` — только его: навигация её не трогает.
                    if let Some(name) = key_name(key) {
                        let taken = if key.repeat {
                            screen.script_takes(name)
                        } else {
                            screen.press_key(name)
                        };
                        if taken {
                            return true;
                        }
                    }
                    let k = match &key.logical_key {
                        Key::Named(NamedKey::Tab) if shift => UiKey::Prev,
                        Key::Named(NamedKey::Tab | NamedKey::ArrowDown) => UiKey::Next,
                        Key::Named(NamedKey::ArrowUp) => UiKey::Prev,
                        Key::Named(NamedKey::ArrowLeft) => UiKey::Left,
                        Key::Named(NamedKey::ArrowRight) => UiKey::Right,
                        Key::Named(NamedKey::Enter | NamedKey::Space) => UiKey::Activate,
                        _ => return false,
                    };
                    // Съедено, если экран модальный или клавиша что-то поменяла (МЭ.6):
                    // иначе она идёт ниже — разговору и игре.
                    match screen.take_key(k) {
                        (_, Some(e)) => e,
                        (took, None) => return took,
                    }
                }
                _ => return false,
            }
        };
        let UiEvent::Click { name, actions } = event;
        tracing::info!("интерфейс: нажата кнопка «{name}»");
        self.run(&actions, None);
        true
    }

    /// Shift+F3: откуда взялось каждое свойство экрана (стиль с файлом и строкой или сам
    /// блок) — в лог и в консоль разработчика.
    pub(crate) fn log_origins(&self) {
        match self.demo.host.as_ref().map(ScreenHost::ui) {
            Some(s) => {
                for line in s.explain().lines() {
                    tracing::info!("интерфейс: {line}");
                }
            }
            None => tracing::info!("интерфейс: экран ещё не прочитан"),
        }
    }

    /// Точка над говорящим на картинке сцены (МС.4, пиксели); `None` — его предмета в
    /// сцене нет или он за краем экрана. Звать перед [`Self::frame`].
    pub(crate) fn set_speaker(&mut self, at: Option<[f32; 2]>) {
        self.speaker = at;
    }

    /// Затемнение перехода между уровнями (Пр.2): экран героя плавно темнеет и светлеет
    /// (`game.travel` в `ui/hud.rui`).
    pub(crate) fn set_curtain(&mut self, on: bool) {
        self.curtain = on;
    }

    /// Цели и враги сцены для плашек над ними (И.9): звать перед [`Self::frame`].
    /// Названия клавиш действий для `{key=…}` в текстах (ТК.5); экраны получают их в
    /// следующем кадре.
    /// Скорость печати реплик, которую игрок выбрал в «Настройках» (ТК.6).
    pub(crate) fn text_speed(&self) -> f32 {
        self.text_speed
    }

    /// Размер интерфейса из «Настроек» (И.10а).
    pub(crate) fn ui_scale(&self) -> f32 {
        self.ui_scale
    }

    /// Размер интерфейса и скорость текста из файла настроек прошлого запуска.
    pub(crate) fn set_player_look(&mut self, ui_scale: f32, text_speed: f32, speech: bool) {
        self.ui_scale = ui_scale.clamp(0.5, 2.0);
        self.text_speed = text_speed.max(0.0);
        self.speech = speech;
    }

    /// Включена ли озвучка текста (ТК.10).
    pub(crate) fn speech(&self) -> bool {
        self.speech
    }

    /// Настройки новеллы (Нв.3г): «Пропуск» и непрочитанного, пауза «Авто», секунд.
    pub(crate) fn story_prefs(&self) -> (bool, f32) {
        (self.skip_all, self.auto_delay)
    }

    /// Настройки новеллы из файла прошлого запуска.
    pub(crate) fn set_story_prefs(&mut self, skip_all: bool, auto_delay: f32) {
        self.skip_all = skip_all;
        self.auto_delay = auto_delay.clamp(0.0, 10.0);
    }

    pub(crate) fn set_key_names(&mut self, names: std::collections::BTreeMap<String, String>) {
        self.key_names = names;
    }

    pub(crate) fn set_plates(&mut self, plates: &[Plate]) {
        plates.clone_into(&mut self.plates);
    }

    /// Что сказало сочетание вещей (Жн.6); пусто — ничего.
    pub(crate) fn set_things_note(&mut self, note: String) {
        self.things_note = note;
    }

    /// Подписи над «Местами» для этого кадра (Жн.5, `game.spots`).
    pub(crate) fn set_spots(&mut self, spots: Vec<(String, Option<[f32; 2]>)>) {
        self.spots = spots;
    }

    /// Станки сцены «3D» для этого кадра (И.9б); `None` — сцена не «3D».
    pub(crate) fn set_machines(&mut self, machines: Option<Vec<Machine>>) {
        self.machines = machines;
    }

    /// Что рисовать в этом кадре: список, атлас и ключ атласа. `None` — рисовать нечего.
    /// `viewport` — размер картинки, поверх которой рисуется интерфейс (пиксели);
    /// `hero` — данные героя, если в сцене он есть. Слои снизу вверх: полоска здоровья,
    /// над ней меню F3 (И.4а).
    pub(crate) fn frame(
        &mut self,
        viewport: [f32; 2],
        hero: Option<HeroData>,
        sound: SoundSettings,
        pause: Option<&PauseData>,
    ) -> Vec<Layer<'_>> {
        self.run_repeats();
        if self.shown
            && let Some(s) = self.demo.host.as_mut().map(ScreenHost::ui_mut)
        {
            // Имена языка и темы для экрана «Настройки»: settings.lang, settings.theme.
            let lang = s
                .languages()
                .find(|(c, _)| *c == self.choice.lang)
                .map_or_else(|| self.choice.lang.clone(), |(_, n)| n.to_owned());
            let theme = s.theme().unwrap_or("—").to_owned();
            s.set_text("settings.lang", &lang);
            s.set_text("settings.theme", &theme);
            // Связь в обе стороны: громкость и музыка — из игры, их же меняют ползунок
            // и переключатель. Музыку, включённую клавишей O, экран видит сам.
            s.set_number("settings.audio.volume", f64::from(sound.volume));
            for (path, v) in BUS_PATHS.iter().zip(sound.buses) {
                s.set_number(path, f64::from(v));
            }
            s.set_flag("settings.audio.music", sound.music);
            s.set_number("settings.ui.scale", f64::from(self.ui_scale));
            s.set_number("settings.text.speed", f64::from(self.text_speed));
            s.set_flag("settings.text.voice", self.speech);
            s.set_flag("settings.text.skip_all", self.skip_all);
            s.set_number("settings.text.auto_delay", f64::from(self.auto_delay));
            s.set_text("settings.player.name", &self.player_name);
            if let Some(name) = &self.main_menu {
                s.set_text("game.name", name);
                s.set_flag("game.started", self.game_started);
                s.set_flag("game.menu_scene", self.menu_live);
                s.set_flag("game.saved", self.game_saved);
                s.set_flag("game.can_continue", self.game_started || self.game_saved);
                show_saves(s, &self.saves);
                s.set_count("game.puzzles", self.puzzles.len());
                for (i, p) in self.puzzles.iter().enumerate() {
                    let k = |f: &str| format!("game.puzzles.{i}.{f}");
                    s.set_text(&k("name"), &p.name);
                    s.set_text(&k("scene"), &p.scene);
                    s.set_number(&k("stars"), f64::from(p.stars));
                    s.set_flag(&k("open"), p.open);
                    s.set_flag(&k("puzzle"), p.puzzle);
                    s.set_flag(&k("done"), p.done);
                }
                show_extras(
                    s,
                    self.extras.as_ref(),
                    self.project_ui.as_deref().and_then(Path::parent),
                    self.room_music.as_deref(),
                    self.viewing,
                );
            }
            show_bag(s, &self.bag);
        }
        for page in [
            &mut self.demo,
            &mut self.hud,
            &mut self.pause,
            &mut self.space,
            &mut self.story,
        ] {
            if let Some(s) = page.host.as_mut().map(ScreenHost::ui_mut) {
                s.set_ui_scale(self.ui_scale);
                s.set_key_names(self.key_names.clone());
            }
        }
        // Сначала данные игры в экраны, потом шаг их скриптов (ЛЭ.3), потом рисование:
        // команда скрипта (`ui.close()`) действует в этом же кадре.
        let space_on = self.machines.is_some();
        if let Some(machines) = &self.machines
            && let Some(s) = self.space.host.as_mut().map(ScreenHost::ui_mut)
        {
            let time = crate::clock::since(self.started).as_secs_f32();
            show_machines(s, machines, time);
        }
        if let Some(hero) = hero
            && let Some(s) = self.hud.host.as_mut().map(ScreenHost::ui_mut)
        {
            s.set_number("game.hero.hp", f64::from(hero.hp));
            s.set_number("game.hero.hp_max", f64::from(hero.hp_max));
            s.set_number("game.hero.coins", f64::from(hero.coins));
            s.set_number("game.hero.keys", f64::from(hero.keys));
            s.set_flag("game.hero.hurt", hero.hurt);
            s.set_flag("game.hero.dead", hero.dead);
            s.set_text("game.level.name", &self.level.name);
            s.set_number("game.level.coins", f64::from(self.level.coins));
            s.set_number("game.level.coins_total", f64::from(self.level.coins_total));
            s.set_flag("game.level.done", self.level.done);
            s.set_flag("game.finished", self.level.finished);
            let boss = self.level.boss.clone().unwrap_or_default();
            s.set_number("game.level.time", self.level.time);
            let total = self.level.total;
            s.set_number("game.total.coins", f64::from(total.coins[0]));
            s.set_number("game.total.coins_total", f64::from(total.coins[1]));
            s.set_text("game.total.time_text", &minutes(total.time));
            // Первые секунды уровня (Дм.8ф): экран может показать его название.
            s.set_flag("game.level.intro", self.level.time < LEVEL_INTRO);
            s.set_text("game.level.time_text", &minutes(self.level.time));
            s.set_flag("game.hint.shown", self.level.hint.is_some());
            s.set_text("game.hint.text", self.level.hint.as_deref().unwrap_or(""));
            s.set_flag("game.boss.shown", self.level.boss.is_some());
            s.set_text("game.boss.name", &boss.name);
            s.set_number("game.boss.hp", f64::from(boss.hp));
            s.set_number("game.boss.hp_max", f64::from(boss.hp_max.max(1)));
            s.set_flag("game.travel", self.curtain);
            show_plates(s, &self.plates);
            s.set_count("game.spots", self.spots.len());
            for (i, (text, at)) in self.spots.iter().enumerate() {
                s.set_text(&format!("game.spots.{i}.text"), text);
                s.set_point(&format!("game.spots.{i}"), *at);
            }
            show_things(s, &self.level.items, &self.things_note);
            show_abilities(s, &self.level.abilities);
            show_growth(s, self.level.growth.as_ref());
            let (mana, mana_max) = self.level.mana.unwrap_or((0.0, 0.0));
            s.set_flag("game.hero.mana_shown", mana_max > 0.0);
            s.set_number("game.hero.mana", mana);
            s.set_number("game.hero.mana_max", mana_max.max(1.0));
            let doc = self.level.document.clone().unwrap_or_default();
            s.set_flag("game.doc.shown", self.level.document.is_some());
            s.set_text("game.doc.title", &doc.title);
            s.set_text("game.doc.text", &doc.text);
            s.set_text("game.doc.kind", &doc.kind);
            s.set_flag("game.doc.back", doc.back);
            s.set_count("game.doc.links", doc.links.len());
            for (i, (id, title)) in doc.links.iter().enumerate() {
                s.set_text(&format!("game.doc.links.{i}.id"), id);
                s.set_text(&format!("game.doc.links.{i}.title"), title);
            }
            let now = self.started.elapsed().as_secs_f32();
            if let Some(g) = &self.level.growth {
                let (was, _) = self.growth_seen;
                // С нуля (первый кадр игры, загрузка) — не подъём, а просто начало.
                if was > 0 && g.level > was {
                    self.growth_seen.1 = now + LEVEL_UP_SHOWN;
                }
                self.growth_seen.0 = g.level;
            }
            s.set_flag("game.hero.level_up", now < self.growth_seen.1);
            show_map(s, &self.level.map);
            let p = self.level.puzzle.unwrap_or_default();
            s.set_flag("game.puzzle.shown", self.level.puzzle.is_some());
            s.set_number("game.puzzle.moves", f64::from(p.moves));
            s.set_number("game.puzzle.par", f64::from(p.par));
            s.set_number("game.puzzle.stars", f64::from(p.stars));
            s.set_number("game.puzzle.time", f64::from(p.time));
            s.set_number("game.puzzle.seconds", f64::from(p.seconds));
        }
        if let Some(s) = self.pause.host.as_mut().map(ScreenHost::ui_mut) {
            show_things(s, &self.level.items, &self.things_note);
            show_abilities(s, &self.level.abilities);
            show_growth(s, self.level.growth.as_ref());
            show_map(s, &self.level.map);
        }
        let story_on = match self.talk.take() {
            Some(slots) => {
                if let Some(s) = self.story.host.as_mut().map(ScreenHost::ui_mut) {
                    show_story(s, &slots, self.speaker, !self.talk_open);
                }
                true
            }
            None => false,
        };
        self.talk_open = story_on;
        if let Some(p) = pause
            && let Some(s) = self.pause.host.as_mut().map(ScreenHost::ui_mut)
        {
            show_pause(s, p, !self.pause_open);
            show_saves(s, &self.saves);
            s.set_flag("game.menu", self.main_menu.is_some());
        }
        self.pause_open = pause.is_some();
        let mut commands = self.space.logic(space_on);
        commands.extend(self.hud.logic(hero.is_some()));
        commands.extend(self.story.logic(story_on));
        commands.extend(self.demo.logic(self.shown));
        commands.extend(self.pause.logic(pause.is_some()));
        self.host_commands(commands);
        // Стопка слоёв (И.4а): снизу значки над станками и полоска здоровья, над ними
        // разговор (МС.2) и меню F3; меню паузы — выше всех: пока оно открыто, мир стоит.
        let mut layers = Vec::new();
        for (on, page) in [
            (space_on, &mut self.space),
            (hero.is_some(), &mut self.hud),
            (story_on, &mut self.story),
            (self.shown, &mut self.demo),
            (pause.is_some(), &mut self.pause),
        ] {
            if on {
                layers.extend(page.frame(&self.dir, viewport, &self.choice));
            }
        }
        layers.extend(self.fx_lab.frame(viewport));
        layers
    }
}

impl RuiDemo {
    /// Экраны интерфейса в мире (И.7), которые просит сцена: имя и размер картинки.
    /// Каждый — файл `ui/<имя>.rui` со слежкой за правкой; рисуется под размер своей
    /// картинки. Экраны, которых сцена больше не просит, забываются.
    pub(crate) fn world_frame(&mut self, wanted: &[(String, [u32; 2])]) -> Vec<WorldLayer<'_>> {
        self.world
            .retain(|(name, px, _)| wanted.iter().any(|(n, p)| n == name && p == px));
        for (name, pixels) in wanted {
            if !self.world.iter().any(|(n, _, _)| n == name) {
                // Свой номер атласа у каждого экрана: после меню, полоски и паузы.
                let slot = 6 + self.world.len() as u64;
                // Свой экран у каждого монитора (`menu#2`), файл у них общий.
                let file = reyvec_space::screen_file(name);
                let mut page = Page::new(&format!("{file}.rui"), slot)
                    .with_project(self.project_ui.as_deref());
                page.load(&self.dir, &self.choice);
                self.world.push((name.clone(), *pixels, page));
            }
        }
        // Скрипты экранов в мире (ЛЭ.3): экран виден, пока сцена его просит.
        let mut commands = Vec::new();
        for (_, _, page) in &mut self.world {
            commands.extend(page.logic(true));
        }
        self.host_commands(commands);
        let (dir, choice) = (&self.dir, &self.choice);
        self.world
            .iter_mut()
            .filter_map(|(name, pixels, page)| {
                let viewport = [pixels[0] as f32, pixels[1] as f32];
                page.frame(dir, viewport, choice)
                    .map(|layer| (name.as_str(), *pixels, layer))
            })
            .collect()
    }
}

/// Что сделал набор в поле ввода экрана.
enum Typed {
    /// В поле не пишут: событие разбирает экран как обычно.
    No,
    /// Событие съедено набором (`true`) или отдано игре (`false`).
    Took(bool),
    /// Enter в поле: его действия.
    Event(UiEvent),
}

/// Набор в поле ввода (И.10в): IME и клавиши, пока в поле пишут. Общий для меню F3 и
/// экрана разговора (строка ввода живого разговора, Рч.2).
fn typing(screen: &mut UiScreen, event: &WindowEvent, shift: bool) -> Typed {
    let e = match event {
        // Набор через IME (И.10в): японский, китайский — слово видно в поле, пока
        // его набирают, а готовое пишется в поле.
        WindowEvent::Ime(ime) => {
            match ime {
                Ime::Preedit(text, cursor) => {
                    screen.set_preedit(text, cursor.map(|c| c.0));
                }
                Ime::Commit(text) => {
                    screen.type_text(text);
                }
                Ime::Disabled => screen.set_preedit("", None),
                Ime::Enabled => {}
            }
            return Typed::Took(screen.typing());
        }
        // Пишут в поле: клавиши — его, игре и камере ничего (И.10в).
        WindowEvent::KeyboardInput { event: key, .. } if screen.typing() => {
            if key.state != ElementState::Pressed {
                return Typed::Took(true);
            }
            let k = match &key.logical_key {
                // Esc — ввод закончен, экран остаётся.
                Key::Named(NamedKey::Escape) => {
                    screen.stop_typing();
                    return Typed::Took(true);
                }
                Key::Named(NamedKey::Tab) if shift => UiKey::Prev,
                Key::Named(NamedKey::Tab | NamedKey::ArrowDown) => UiKey::Next,
                Key::Named(NamedKey::ArrowUp) => UiKey::Prev,
                Key::Named(NamedKey::ArrowLeft) => UiKey::Left,
                Key::Named(NamedKey::ArrowRight) => UiKey::Right,
                Key::Named(NamedKey::Enter) => UiKey::Activate,
                Key::Named(NamedKey::Backspace) => UiKey::Backspace,
                Key::Named(NamedKey::Delete) => UiKey::Delete,
                Key::Named(NamedKey::Home) => UiKey::Home,
                Key::Named(NamedKey::End) => UiKey::End,
                // F1–F12 — песочнице (F3 прячет меню), ввод закончен.
                Key::Named(
                    NamedKey::F1
                    | NamedKey::F2
                    | NamedKey::F3
                    | NamedKey::F4
                    | NamedKey::F5
                    | NamedKey::F6
                    | NamedKey::F7
                    | NamedKey::F8
                    | NamedKey::F9
                    | NamedKey::F10
                    | NamedKey::F11
                    | NamedKey::F12,
                ) => {
                    screen.stop_typing();
                    return Typed::Took(false);
                }
                _ => {
                    if let Some(text) = &key.text {
                        screen.type_text(text);
                    }
                    return Typed::Took(true);
                }
            };
            match screen.key(k) {
                Some(e) => e,
                None => return Typed::Took(true),
            }
        }
        _ => return Typed::No,
    };
    Typed::Event(e)
}

impl RuiDemo {
    /// Пишут ли в поле ввода меню F3 и где его курсор, пиксели картинки (И.10в): игра
    /// включает IME и ставит окно подсказок IME рядом с курсором.
    pub(crate) fn ime(&self) -> (bool, Option<[f32; 4]>) {
        match self.demo.host.as_ref().map(ScreenHost::ui) {
            Some(s) if self.shown && s.typing() => (true, s.caret_rect()),
            // Строка ввода живого разговора (Рч.2).
            _ => match self.story.host.as_ref().map(ScreenHost::ui) {
                Some(s) if self.talk_open && s.typing() => (true, s.caret_rect()),
                _ => (false, None),
            },
        }
    }

    /// Где мышь в окне (пиксели), если она над окном. По ней игра ищет экран в мире под
    /// мышью ([`Self::world_pointer`]).
    pub(crate) fn cursor(&self) -> Option<[f32; 2]> {
        // Над меню F3 мышь принадлежит меню, а не экранам за ним.
        let over_menu = self.shown
            && self
                .demo
                .host
                .as_ref()
                .is_some_and(|h| h.ui().pointer_over());
        if over_menu { None } else { self.cursor }
    }

    /// Мышь над экраном в мире `hit` (имя и точка на его картинке в пикселях) или ни над
    /// каким (И.7б). Звать каждый кадр: экран мог уехать из-под неподвижной мыши.
    pub(crate) fn world_pointer(&mut self, hit: Option<(String, [f32; 2])>) {
        let name = hit.as_ref().map(|(n, _)| n.as_str());
        for (n, _, page) in &mut self.world {
            let Some(screen) = page.host.as_mut().map(ScreenHost::ui_mut) else {
                continue;
            };
            match &hit {
                Some((to, p)) if to == n => {
                    screen.pointer_move(*p);
                }
                // Ползунок тянется и когда мышь сошла с экрана.
                _ if self.world_pressed.as_deref() == Some(n.as_str()) => {}
                _ if self.world_hover.as_deref() == Some(n.as_str()) => screen.pointer_leave(),
                _ => {}
            }
        }
        self.world_hover = name.map(ToOwned::to_owned);
    }

    /// Кнопки мыши и клавиши для экранов в мире (И.7б). Левая кнопка над экраном —
    /// его (камера в этот раз не смотрит вокруг), и экран получает Tab, Shift+Tab и
    /// Enter, пока не щёлкнут мимо или не нажмут Esc. Стрелки остаются полёту.
    fn world_event(&mut self, event: &WindowEvent, shift: bool) -> bool {
        match event {
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => self.world_button(*state == ElementState::Pressed),
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed && self.world_focus.is_some() =>
            {
                match &key.logical_key {
                    Key::Named(NamedKey::Escape) => {
                        self.world_focus = None;
                        true
                    }
                    Key::Named(NamedKey::Tab) if shift => self.world_key(UiKey::Prev),
                    Key::Named(NamedKey::Tab) => self.world_key(UiKey::Next),
                    Key::Named(NamedKey::Enter) => self.world_key(UiKey::Activate),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// Левая кнопка мыши нажата (`down`) или отпущена. `true` — это нажатие экрана в
    /// мире, не камеры.
    fn world_button(&mut self, down: bool) -> bool {
        if down {
            self.world_focus = None;
            let Some(name) = self.world_hover.clone() else {
                return false;
            };
            let Some(screen) = self.world_screen(&name) else {
                return false;
            };
            screen.pointer_down();
            self.world_focus = Some(name.clone());
            self.world_pressed = Some(name);
            return true;
        }
        let Some(name) = self.world_pressed.take() else {
            return false;
        };
        let hover = self.world_hover.as_deref() == Some(name.as_str());
        let Some(screen) = self.world_screen(&name) else {
            return true;
        };
        let e = screen.pointer_up();
        if !hover {
            screen.pointer_leave();
        }
        self.world_click(&name, e);
        true
    }

    /// Клавиша экрану в мире, по которому щёлкнули последним.
    fn world_key(&mut self, key: UiKey) -> bool {
        let Some(name) = self.world_focus.clone() else {
            return false;
        };
        let Some(screen) = self.world_screen(&name) else {
            return false;
        };
        let e = screen.key(key);
        self.world_click(&name, e);
        true
    }

    /// Действия нажатой на экране в мире кнопки.
    fn world_click(&mut self, name: &str, event: Option<UiEvent>) {
        let Some(UiEvent::Click {
            name: button,
            actions,
        }) = event
        else {
            return;
        };
        tracing::info!("интерфейс: на экране «{name}» в мире нажата кнопка «{button}»");
        let at = self.world.iter().position(|(n, _, _)| n == name);
        self.run(&actions, at);
    }

    /// Экран в мире по имени, если он прочитан без ошибок.
    fn world_screen(&mut self, name: &str) -> Option<&mut UiScreen> {
        self.world
            .iter_mut()
            .find(|(n, _, page)| n == name && page.ready())
            .and_then(|(_, _, page)| page.host.as_mut().map(ScreenHost::ui_mut))
    }
}

/// Экран в мире для видеокарты: имя, размер картинки и слой.
pub(crate) type WorldLayer<'a> = (&'a str, [u32; 2], Layer<'a>);

/// Меню паузы показывает то, что знает игра: экран, клавиши, настройки, строки
/// под ними. `opened` — меню только что открыли: с первого экрана и с въездом.
fn show_pause(s: &mut UiScreen, p: &PauseData, opened: bool) {
    if opened {
        while s.back() {}
        s.show(PAUSE_SCREENS[0]);
        s.restart_enter();
    }
    if s.current() != p.screen {
        // Esc из «Управления» — назад; иначе открыть экран так, чтобы back() вернул.
        if !(s.can_go_back() && s.back() && s.current() == p.screen) {
            s.open(p.screen);
        }
    }
    s.set_flag("game.story.on", p.story);
    let (note, bad) = p.story_note.clone().unwrap_or_default();
    s.set_text("game.story.note", &note);
    s.set_flag("game.story.bad", bad);
    for a in &p.actions {
        let id = action_id(a.action);
        s.set_text(&format!("settings.controls.{id}"), &a.keys);
        s.set_number(&format!("settings.controls.{id}_count"), a.count as f64);
        s.set_flag(&format!("settings.controls.{id}_wait"), a.waiting);
    }
    for (id, choice) in OPTION_IDS.iter().zip(&p.options) {
        s.set_text(&format!("settings.controls.{id}"), choice);
    }
    s.set_text(
        "settings.controls.waiting",
        p.waiting.as_deref().unwrap_or(""),
    );
    s.set_text("settings.controls.unbound", &p.unbound);
    let (note, bad) = p.note.clone().unwrap_or_default();
    s.set_text("settings.controls.note", &note);
    s.set_flag("settings.controls.bad", bad);
}

/// Схема данных движка, вшитая в программу: на случай, когда папки `ui` движка нет.
const ENGINE_SCHEMA: &str = include_str!("../../../engine-content/ui/dannye.ruid");

/// Схема данных игры для экранов (стабилизация UI, шаг 5): движка (файл в папке `ui`
/// движка или вшитый) и свои пути проекта из его `ui/dannye.ruid`. Ошибка в файле
/// проекта — второй строкой ответа.
fn data_schema(engine: &Path, own: Option<&Path>) -> (Schema, Option<String>) {
    let text = std::fs::read_to_string(engine.join(schema::FILE))
        .unwrap_or_else(|_| ENGINE_SCHEMA.to_owned());
    let mut out = Schema::parse(&text).unwrap_or_default();
    let mut bad = None;
    if let Some(dir) = own
        && let Ok(text) = std::fs::read_to_string(dir.join(schema::FILE))
    {
        match Schema::parse(&text) {
            Ok(own) => out.merge(own),
            Err(e) => bad = Some(format!("ui/{}: {e}", schema::FILE)),
        }
    }
    (out, bad)
}

/// Пути данных экрана `file`, которых нет в схеме, и старые слова языка: строки
/// «где: что» для панели F1.
fn data_problems(screen: &UiScreen, engine: &Path, own: Option<&Path>, file: &str) -> Vec<String> {
    let (schema, bad) = data_schema(engine, own);
    bad.into_iter()
        .chain(
            screen
                .data_problems(&schema)
                .into_iter()
                .map(|(pos, m)| format!("ui/{file}, строка {}: {m}", pos.line)),
        )
        // Старые слова языка (Ст.6): экран работает, но файл стоит открыть в редакторе —
        // он перепишет их по-новому.
        .chain(
            screen
                .old_word_problems()
                .into_iter()
                .map(|m| format!("ui/{file}: {m}")),
        )
        .collect()
}

/// Значение из скобок кнопки для Luau: числа, строки, да/нет.
fn to_script(v: &Value) -> ScriptValue {
    match v {
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => ScriptValue::Int(*n as i64),
        Value::Number(n) | Value::Percent(n) => ScriptValue::Float(f64::from(*n)),
        Value::Name(n) if n == "true" => ScriptValue::Bool(true),
        Value::Name(n) if n == "false" => ScriptValue::Bool(false),
        Value::Text(t) | Value::Name(t) => ScriptValue::Text(t.clone()),
        other => ScriptValue::Text(other.kind().to_owned()),
    }
}

fn script_text(v: &ScriptValue) -> String {
    match v {
        ScriptValue::Bool(b) => b.to_string(),
        ScriptValue::Int(i) => i.to_string(),
        ScriptValue::Float(f) => f.to_string(),
        ScriptValue::Text(t) => t.clone(),
    }
}

/// Языки из `ui/lang`, а если папки нет — вшитые в программу.
fn texts(dir: &Path) -> Result<Texts, UiError> {
    let dir = dir.join("lang");
    if dir.is_dir() {
        return Texts::load(&dir, MAIN_LANG);
    }
    built_in_texts()
}

/// Путь сцены для `start_scene`: файл `.rscene` внутри папки проекта (без `..` и
/// без начала с диска). Диск `C:` и `\` запрещены на любой системе: на Linux
/// `Path` считает `C:/x` обычным относительным путём, а игра та же.
fn scene_path_ok(path: &str) -> bool {
    if path.contains(':') || path.contains('\\') {
        return false;
    }
    let p = std::path::Path::new(path);
    // Этаж по зерну (Жн.10) — тоже уровень: `floors/x.rfloor`.
    // Объём 3D (Жн.23) — тоже: `scenes/bashnya.rspace`.
    (path.ends_with(".rscene") || path.ends_with(".rfloor") || path.ends_with(".rspace"))
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

/// Номер ячейки сохранения из аргумента кнопки: целое от 1 до `SLOTS`.
fn slot_number(args: &[Value]) -> Option<usize> {
    match args.first() {
        Some(Value::Number(n))
            if n.fract() == 0.0 && *n >= 1.0 && *n <= crate::save_slots::SLOTS as f32 =>
        {
            Some(*n as usize)
        }
        _ => None,
    }
}

/// Ячейки сохранений в данные экрана: `game.saves` и у каждой `used`, `picture`,
/// `text`, `when`, `number`.
/// Раздел «Дополнительно» главного меню (Нв.5).
#[derive(Clone, Copy)]
enum Extra {
    Picture,
    Music,
    Chapter,
}

/// «Дополнительно» в данные экрана: `game.extras.on` (есть что показать), списки
/// `pictures`, `endings`, `chapters`, `music` (у каждого `open`, `number`, `name`, у
/// картинок полный путь `picture`, у музыки `playing`) и `view` — картинка на весь экран.
fn show_extras(
    s: &mut UiScreen,
    extras: Option<&(reyvec_story::extras::Extras, reyvec_story::extras::Unlocked)>,
    project: Option<&Path>,
    playing: Option<&str>,
    viewing: Option<usize>,
) {
    let empty = Default::default();
    let (x, u) = extras.unwrap_or(&empty);
    let full = |p: &str| {
        project
            .map(|d| {
                reyvec_files::path_of(Some(d), p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_default()
    };
    // Имя для списка: файл без папки и без расширения.
    let short = |p: &str| {
        Path::new(p)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    s.set_flag("game.extras.on", x.any());
    let mut list = |name: &str, items: Vec<(String, bool, String)>| {
        s.set_count(&format!("game.extras.{name}"), items.len());
        for (i, (title, open, picture)) in items.into_iter().enumerate() {
            let k = format!("game.extras.{name}.{i}");
            s.set_text(&format!("{k}.name"), &title);
            s.set_flag(&format!("{k}.open"), open);
            s.set_number(&format!("{k}.number"), (i + 1) as f64);
            s.set_text(&format!("{k}.picture"), &picture);
        }
    };
    list(
        "pictures",
        x.pictures
            .iter()
            .map(|p| {
                let open = u.pictures.contains(p);
                (short(p), open, if open { full(p) } else { String::new() })
            })
            .collect(),
    );
    list(
        "endings",
        x.endings
            .iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    x.ending_name(i).to_owned(),
                    u.endings.contains(e),
                    String::new(),
                )
            })
            .collect(),
    );
    list(
        "chapters",
        x.chapters
            .iter()
            .map(|c| {
                (
                    c.title.clone(),
                    u.chapters.contains(&c.dialog),
                    String::new(),
                )
            })
            .collect(),
    );
    list(
        "music",
        x.music
            .iter()
            .map(|m| (short(m), u.music.contains(m), String::new()))
            .collect(),
    );
    for (i, m) in x.music.iter().enumerate() {
        s.set_flag(
            &format!("game.extras.music.{i}.playing"),
            playing == Some(m.as_str()),
        );
    }
    s.set_flag("game.extras.playing", playing.is_some());
    s.set_number(
        "game.extras.endings_open",
        x.endings.iter().filter(|e| u.endings.contains(*e)).count() as f64,
    );
    let view = viewing
        .and_then(|n| x.pictures.get(n.wrapping_sub(1)))
        .map(|p| full(p))
        .unwrap_or_default();
    s.set_text("game.extras.view", &view);
}

fn show_saves(s: &mut UiScreen, saves: &[crate::save_slots::SlotInfo]) {
    s.set_count("game.saves", saves.len());
    for (i, slot) in saves.iter().enumerate() {
        s.set_flag(&format!("game.saves.{i}.used"), slot.used);
        s.set_text(&format!("game.saves.{i}.picture"), &slot.picture);
        s.set_text(&format!("game.saves.{i}.text"), &slot.text);
        s.set_text(&format!("game.saves.{i}.when"), &slot.when);
        s.set_number(&format!("game.saves.{i}.number"), (i + 1) as f64);
    }
}

fn wheel_lines(delta: winit::event::MouseScrollDelta) -> f32 {
    match delta {
        winit::event::MouseScrollDelta::LineDelta(_, y) => -y,
        // Сенсорная панель: пиксели, примерно 40 на щелчок.
        winit::event::MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / 40.0,
    }
}

/// Плашки целей в данные экрана: число, здоровье каждой и её точка для `.follow`.
fn show_plates(s: &mut UiScreen, plates: &[Plate]) {
    s.set_count("game.targets", plates.len());
    for (i, p) in plates.iter().enumerate() {
        s.set_number(&format!("game.targets.{i}.hp"), f64::from(p.hp));
        s.set_number(
            &format!("game.targets.{i}.hp_max"),
            f64::from(p.hp_max.max(1)),
        );
        s.set_point(&format!("game.targets.{i}"), p.at);
    }
}

/// Станки в данные экрана (И.9б): число, имя, уголь и заказ каждого и его точка для
/// `.follow`. Уголь и заказ — пример песочницы: идут по часам `time`, у каждого станка
/// со своим сдвигом.
fn show_machines(s: &mut UiScreen, machines: &[Machine], time: f32) {
    s.set_count("game.machines", machines.len());
    for (i, m) in machines.iter().enumerate() {
        let phase = (time / MACHINE_CYCLE + i as f32 * 0.37).fract();
        let coal = phase < MACHINE_NO_COAL;
        // Заказ шагами по 5 %: экран перерисовывается, только когда полоска меняется.
        let work = ((phase - MACHINE_NO_COAL) / (1.0 - MACHINE_NO_COAL)).clamp(0.0, 1.0);
        let work = (work * 20.0).floor() / 20.0;
        s.set_text(&format!("game.machines.{i}.name"), &m.name);
        s.set_flag(&format!("game.machines.{i}.coal"), coal);
        s.set_number(&format!("game.machines.{i}.work"), f64::from(work));
        s.set_point_seen(&format!("game.machines.{i}"), m.at, m.seen);
    }
}

/// Сумка в данные экрана: число предметов и имя с числом каждого.
/// Ключи разговора — в экран. `opened` — разговор только начался: с первого экрана
/// файла (история закрыта) и с въездом.
fn show_story(s: &mut UiScreen, slots: &[(String, Slot)], speaker: Option<[f32; 2]>, opened: bool) {
    if opened {
        while s.back() {}
        s.restart_enter();
    }
    for (path, slot) in slots {
        match slot {
            Slot::Text(t) => s.set_text(path, t),
            Slot::Number(n) => s.set_number(path, *n),
            Slot::Flag(f) => s.set_flag(path, *f),
            Slot::Count(n) => s.set_count(path, *n),
        }
    }
    s.set_point(SPEAKER_POINT, speaker);
    if let Some(name) = story_screen_for(s, slots, speaker.is_some())
        && s.current() != name
    {
        s.show(&name);
    }
}

/// Путь точки над говорящим для `.follow(story.say)` (МС.4).
const SPEAKER_POINT: &str = "story.say";

/// Какой экран файла берёт эту реплику (МС.4): экран с ролью из `story.role`
/// (`.role(bubble)`, своя роль…). Нет такого экрана, роль пуста или у реплики есть
/// варианты ответа (на пузыре и субтитре кнопок нет) — экран с ролью `say`. Открытую
/// историю не закрываем. `None` — менять нечего (в файле нет ролей).
fn story_screen_for(s: &UiScreen, slots: &[(String, Slot)], speaker: bool) -> Option<String> {
    if s.screen_with_role("history") == Some(s.current()) {
        return None;
    }
    let find = |key: &str| slots.iter().find(|(k, _)| k == key).map(|(_, v)| v);
    let role = match find("story.role") {
        Some(Slot::Text(r)) => r.as_str(),
        _ => "",
    };
    let choices = matches!(find("story.choices"), Some(Slot::Count(n)) if *n > 0);
    // Пузырю нужен говорящий в сцене: без него реплика идёт в окно.
    let placed = role != "bubble" || speaker;
    let own = (!role.is_empty() && !choices && placed)
        .then(|| s.screen_with_role(role))
        .flatten();
    own.or_else(|| s.screen_with_role("say")).map(str::to_owned)
}

fn show_bag(s: &mut UiScreen, bag: &[(String, u32)]) {
    s.set_count("game.inventory.items", bag.len());
    for (i, (name, n)) in bag.iter().enumerate() {
        s.set_text(&format!("game.inventory.items.{i}.name"), name);
        s.set_number(&format!("game.inventory.items.{i}.count"), f64::from(*n));
    }
}

fn built_in_texts() -> Result<Texts, UiError> {
    let mut texts = Texts::default();
    for (code, src) in BUILT_IN_LANGS {
        texts.add(code, src, &format!("lang/{code}.ron"))?;
    }
    Ok(texts)
}

/// Файлы языков в папке, даже если какой-то не читается: исправят — перечитаем.
fn lang_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir.join("lang"))
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "ron"))
                .collect()
        })
        .unwrap_or_default()
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Плашка с текстом ошибки вверху окна.
fn error_screen(message: &str) -> String {
    let escape = |s: &str| {
        s.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
    };
    format!(
        "screen Error {{\n\
         Column(spacing: 8) {{\n\
         Text(\"Ошибка в файлах интерфейса (папка ui)\").text_size(22).color(#FFB4B4)\n\
         Text(\"{}\").text_size(20)\n\
         }}\n\
         .padding(16, 24).background(#3A1418F0).radius(10).border(#E5484D, 2)\n\
         .anchor(top, margin: 24)\n\
         }}\n",
        escape(message)
    )
}

/// Открывает адрес в браузере игрока (ТК.8). Только `http://` и `https://` без пробелов
/// и кавычек: адрес уходит программе системы отдельным значением, не через оболочку.
fn open_url(url: &str) {
    if !web_address(url) {
        tracing::warn!("интерфейс: url — не адрес сайта: {url}");
        return;
    }
    #[cfg(windows)]
    let run = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let run = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let run = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = run {
        tracing::warn!("интерфейс: не открыть {url}: {e}");
    }
}

/// Адрес сайта, который можно отдать браузеру: `http(s)://`, без пробелов, кавычек и
/// управляющих знаков.
fn web_address(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() > "https://".len()
        && !url.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '^' | '|')
        })
}
#[cfg(test)]
mod tests {
    /// Итог игры (Дм.8х): уровни складываются.
    #[test]
    fn game_total_adds_levels() {
        let t = super::GameTotal::default()
            .with_level([3, 7], 60.0)
            .with_level([5, 5], 30.5);
        assert_eq!(t.coins, [8, 12]);
        assert_eq!(super::minutes(t.time), "1:30");
    }

    /// Время уровня (Дм.8т): минуты и секунды с нулём.
    #[test]
    fn level_time_reads_as_minutes() {
        assert_eq!(super::minutes(0.0), "0:00");
        assert_eq!(super::minutes(65.9), "1:05");
        assert_eq!(super::minutes(600.0), "10:00");
    }

    /// Ссылки на сайт (ТК.8): только http(s) без пробелов и кавычек.
    #[test]
    fn only_web_addresses_are_opened() {
        assert!(super::web_address("https://example.com/a?b=1"));
        assert!(!super::web_address("file:///C:/Windows"));
        assert!(!super::web_address("https://a b"));
        assert!(!super::web_address("https://a\"&calc"));
        assert!(!super::web_address("https://"));
    }

    use super::*;

    fn built_in(file: &str) -> UiScreen {
        let src = BUILT_IN.iter().find(|(f, _)| *f == file).unwrap().1;
        let mut s = UiScreen::parse_with(src, file, &mut |path| {
            BUILT_IN_FILES
                .iter()
                .find(|(p, _)| *p == path)
                .map(|(_, t)| (*t).to_owned())
                .ok_or_else(|| path.to_owned())
        })
        .expect("пример разбирается");
        add_built_in_images(&mut s);
        let texts = built_in_texts().expect("языки читаются");
        assert!(texts.gaps().is_empty(), "{:?}", texts.gaps());
        s.set_texts(texts).expect("все ключи на месте");
        s
    }

    #[test]
    fn built_in_demo_parses() {
        let mut s = built_in("demo.rui");
        let draw = s.draw([1920.0, 1080.0]);
        assert!(!draw.quads.is_empty());
        // Значок и кнопки-пластины (И.6б): все вшитые картинки на месте.
        assert!(draw.images.len() >= 2, "картинок {}", draw.images.len());
        let parts = draw
            .quads
            .iter()
            .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Image { .. }))
            .count();
        assert!(parts > 9 * 5 + 1, "частей картинок {parts}"); // значок, разделитель и пять пластин
        // Живой фон на весь экран — первым, под меню.
        let draw = s.draw([1920.0, 1080.0]);
        assert_eq!(draw.effects.len(), 1);
        let fx = draw
            .quads
            .iter()
            .position(|q| matches!(q.kind, reyvec_ui::QuadKind::Effect { .. }))
            .expect("живой фон");
        assert_eq!(fx, 0);
        assert_eq!(draw.quads[0].rect, [0.0, 0.0, 1920.0, 1080.0]);
        assert!(s.themes().len() >= 2);
        s.set_lang("en").expect("английский");
        assert!(!s.draw([1920.0, 1080.0]).quads.is_empty());
    }

    /// Плашки над целями (И.9): над каждой видимой — своя, у разбитой нет.
    #[test]
    fn built_in_hud_hangs_plates_over_targets() {
        let mut s = built_in("hud.rui");
        s.set_number("game.hero.hp", 3.0);
        s.set_number("game.hero.hp_max", 5.0);
        s.set_number("game.hero.coins", 0.0);
        s.set_flag("game.hero.hurt", false);
        s.set_flag("game.travel", false);
        let count = |s: &mut UiScreen| {
            s.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Block { .. }))
                .count()
        };
        let alone = count(&mut s);
        let plates = [
            Plate {
                at: Some([500.0, 600.0]),
                hp: 2,
                hp_max: 3,
            },
            Plate {
                at: None,
                hp: 0,
                hp_max: 3,
            },
        ];
        show_plates(&mut s, &plates);
        // Одна видимая плашка: пустая полоска и заполненная.
        assert_eq!(count(&mut s), alone + 2);
        assert!(s.problem().is_none(), "{:?}", s.problem());
        let bar = *s
            .draw([1920.0, 1080.0])
            .quads
            .iter()
            // Последний блок — затемнение перехода во весь экран (Пр.2), плашка перед ним.
            .rfind(|q| matches!(q.kind, reyvec_ui::QuadKind::Block { .. }) && q.rect[2] < 1920.0)
            .unwrap();
        // Над точкой, посередине.
        assert!(bar.rect[3] < 600.0 && bar.rect[3] > 560.0, "{:?}", bar.rect);
        assert!(
            ((bar.rect[0] + bar.rect[2]) / 2.0 - 500.0).abs() < 30.0,
            "{:?}",
            bar.rect
        );
    }

    #[test]
    fn built_in_screens_fit_in_every_language() {
        // Длинные переводы (И.10б): на каждом экране примера и на каждом языке тексты
        // влезают в свои места. Японский — из запасного шрифта.
        let mut problems = Vec::new();
        for file in [
            "demo.rui",
            "hud.rui",
            "menu.rui",
            "pause.rui",
            "space.rui",
            "phone.rui",
        ] {
            for lang in ["ru", "en", "ja"] {
                let mut s = built_in(file);
                for f in BUILT_IN_FONTS {
                    s.add_fallback_font(std::sync::Arc::new(f.to_vec()))
                        .unwrap();
                }
                s.set_lang(lang).unwrap();
                let names: Vec<String> = s.names().map(str::to_owned).collect();
                for name in names {
                    s.show(&name);
                    s.advance(10.0);
                    s.draw([1920.0, 1080.0]);
                    s.advance(10.0);
                    s.draw([1920.0, 1080.0]);
                    for o in s.overflowing() {
                        problems.push(format!("{file} {name} {lang}: {o}"));
                    }
                }
            }
        }
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn built_in_space_hangs_icons_over_machines_and_hides_walled() {
        let mut s = built_in("space.rui");
        let blocks = |s: &mut UiScreen| -> Vec<[f32; 4]> {
            s.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Block { .. }))
                .map(|q| q.rect)
                .collect()
        };
        let machine = |at, seen| Machine {
            name: "станок".into(),
            at,
            seen,
        };
        // В момент 0 у первого станка нет угля, у второго идёт заказ.
        let mut machines = vec![
            machine(Some([400.0, 300.0]), true),
            machine(Some([900.0, 500.0]), true),
            machine(None, true),
        ];
        show_machines(&mut s, &machines, 0.0);
        let b = blocks(&mut s);
        assert!(s.problem().is_none(), "{:?}", s.problem());
        // Красная плашка «нет угля» у первого, полоска заказа (фон и заполнение) у второго.
        assert_eq!(b.len(), 3, "{b:?}");
        assert!(
            b[0][3] <= 300.0 && b[0][0] < 400.0 && b[0][2] > 400.0,
            "{b:?}"
        );
        assert!(
            b[1][3] <= 500.0 && b[1][0] < 900.0 && b[1][2] > 900.0,
            "{b:?}"
        );
        // Второй станок за стеной — его значка нет.
        machines[1].seen = false;
        show_machines(&mut s, &machines, 0.0);
        assert_eq!(blocks(&mut s).len(), 1);
    }

    /// Темы примера — полный набор стилей (раунд 9): каждый экран примера рисуется в
    /// каждой теме без ошибок, а у темы есть базовый стиль каждого вида блока.
    #[test]
    fn every_screen_draws_in_every_theme() {
        let doc = reyvec_ui::syntax::parse_file(include_str!("../../../ui/themes/base.rui"), 0)
            .expect("темы разбираются");
        for t in &doc.themes {
            for kind in reyvec_ui::block_kinds() {
                assert!(
                    t.styles
                        .iter()
                        .any(|r| r.selector.kind.as_deref() == Some(*kind)),
                    "в теме {} нет базового стиля {kind}",
                    t.name
                );
            }
        }
        for (file, _) in BUILT_IN {
            let mut s = built_in(file);
            for t in s
                .themes()
                .iter()
                .map(|t| (*t).to_owned())
                .collect::<Vec<_>>()
            {
                s.set_theme(&t)
                    .unwrap_or_else(|e| panic!("{file}, {t}: {e}"));
                s.draw([1920.0, 1080.0]);
                assert!(s.problem().is_none(), "{file}, {t}: {:?}", s.problem());
            }
        }
    }

    #[test]
    fn built_in_hud_follows_the_hero() {
        let mut s = built_in("hud.rui");
        s.set_number("game.hero.hp", 3.0);
        s.set_number("game.hero.hp_max", 5.0);
        s.set_number("game.hero.coins", 2.0);
        s.set_flag("game.hero.hurt", false);
        s.set_flag("game.travel", false);
        let quads = |s: &mut UiScreen| {
            let draw = s.draw([1920.0, 1080.0]);
            let pick = |image: bool| -> Vec<[f32; 4]> {
                draw.quads
                    .iter()
                    .filter(|q| match q.kind {
                        reyvec_ui::QuadKind::Image { .. } => image,
                        reyvec_ui::QuadKind::Block { .. } => !image,
                        _ => false,
                    })
                    .map(|q| q.rect)
                    .collect()
            };
            (pick(false), pick(true))
        };
        let (blocks, icons) = quads(&mut s);
        // Плашка и затемнение перехода во весь экран (Пр.2; пока перехода нет, оно
        // прозрачное).
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!(blocks[1], [0.0, 0.0, 1920.0, 1080.0]);
        // Пять сердец (по одному на единицу здоровья) и монета; ключей нет — значка нет.
        assert_eq!(icons.len(), 6, "{icons:?}");
        let plate = blocks[0];
        assert!(
            plate[0] < 100.0 && plate[1] < 100.0,
            "слева сверху: {plate:?}"
        );
        assert!(icons[..5].windows(2).all(|w| w[1][0] > w[0][2]), "в ряд");
        s.set_number("game.hero.keys", 2.0);
        assert_eq!(quads(&mut s).1.len(), 7, "ключ появился");
        s.set_number("game.hero.hp_max", 7.0);
        assert_eq!(quads(&mut s).1.len(), 9, "больше здоровья — больше сердец");
        assert!(s.problem().is_none(), "{:?}", s.problem());
        s.set_number("game.hero.hp", 1.0);
        s.set_flag("game.hero.hurt", true);
        assert!(!s.draw([1920.0, 1080.0]).quads.is_empty());
        assert!(s.problem().is_none(), "{:?}", s.problem());
        for t in s
            .themes()
            .iter()
            .map(|t| (*t).to_owned())
            .collect::<Vec<_>>()
        {
            s.set_theme(&t).expect("тема подходит полоске");
        }
    }

    /// Экраны в мире (И.7а): телефон читается из файла и рисуется под размер своей
    /// картинки; экран, которого сцена больше не просит, забывается.
    #[test]
    fn world_screens_draw_into_their_pictures() {
        let mut demo = RuiDemo::new();
        let wanted = vec![("phone".to_owned(), [540, 1170])];
        let world = demo.world_frame(&wanted);
        assert_eq!(world.len(), 1);
        let (name, pixels, (draw, _, _)) = &world[0];
        assert_eq!((*name, *pixels), ("phone", [540, 1170]));
        assert_eq!(draw.viewport, [540.0, 1170.0]);
        assert!(!draw.quads.is_empty());
        assert_eq!(draw.targets.len(), 2, "две кнопки телефона");
        let (_, _, page) = &demo.world[0];
        assert!(page.ready(), "ui/phone.rui без ошибок");
        assert!(demo.world_frame(&[]).is_empty());
        assert!(demo.world.is_empty());
        // Встроенная копия тоже разбирается.
        let s = built_in("phone.rui");
        assert_eq!(s.current(), "Phone");
    }

    /// Мышь по экрану телефона в мире (И.7б): кнопка открывает звонок, «Положить
    /// трубку» возвращает; Tab и Enter — после щелчка по экрану.
    #[test]
    fn world_screen_buttons_press_with_the_mouse() {
        let wanted = vec![("phone".to_owned(), [540, 1170])];
        let mut demo = RuiDemo::new();
        let button = |demo: &mut RuiDemo, label: &str| {
            for _ in 0..3 {
                demo.world_frame(&wanted);
                demo.world[0]
                    .2
                    .host
                    .as_mut()
                    .map(ScreenHost::ui_mut)
                    .unwrap()
                    .advance(1.0);
            }
            let world = demo.world_frame(&wanted);
            let (_, _, (draw, _, _)) = &world[0];
            let t = draw.targets.iter().find(|t| t.name == label).unwrap();
            [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5]
        };
        let current = |demo: &RuiDemo| {
            demo.world[0]
                .2
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current()
                .to_owned()
        };
        let at = button(&mut demo, "Позвонить кузнецу");
        // Мимо экрана нажатие — камере.
        demo.world_pointer(None);
        assert!(!demo.world_button(true));
        assert!(!demo.world_button(false));
        demo.world_pointer(Some(("phone".to_owned(), at)));
        assert!(demo.world_button(true));
        assert!(demo.world_button(false));
        assert_eq!(current(&demo), "Call");
        let at = button(&mut demo, "Положить трубку");
        demo.world_pointer(Some(("phone".to_owned(), at)));
        assert!(demo.world_button(true));
        // Мышь съехала с кнопки, пока зажата: не нажатие.
        demo.world_pointer(Some(("phone".to_owned(), [5.0, 5.0])));
        assert!(demo.world_button(false));
        assert_eq!(current(&demo), "Call");
        demo.world_pointer(Some(("phone".to_owned(), at)));
        demo.world_button(true);
        demo.world_button(false);
        assert_eq!(current(&demo), "Phone");
        // Клавиши: экран получил фокус щелчком.
        button(&mut demo, "Карта кузницы");
        demo.world_pointer(None);
        assert!(demo.world_key(UiKey::Next));
        assert!(demo.world_key(UiKey::Next));
        assert!(demo.world_key(UiKey::Activate));
        assert_eq!(current(&demo), "Map");
        // Щелчок мимо отпускает фокус.
        assert!(!demo.world_button(true));
        assert!(!demo.world_key(UiKey::Next));
    }

    /// Два телефона с одним `ui/phone.rui` (`phone` и `phone#2`, как монитор у каждого
    /// свой): звонок на одном второй не трогает.
    #[test]
    fn two_world_screens_from_one_file_live_apart() {
        let wanted = vec![
            ("phone".to_owned(), [540, 1170]),
            ("phone#2".to_owned(), [540, 1170]),
        ];
        let mut demo = RuiDemo::new();
        for _ in 0..3 {
            demo.world_frame(&wanted);
            for (_, _, page) in &mut demo.world {
                page.host
                    .as_mut()
                    .map(ScreenHost::ui_mut)
                    .unwrap()
                    .advance(1.0);
            }
        }
        let world = demo.world_frame(&wanted);
        assert_eq!(world.len(), 2, "оба из ui/phone.rui");
        let (_, _, (draw, _, _)) = &world[1];
        let t = draw
            .targets
            .iter()
            .find(|t| t.name == "Позвонить кузнецу")
            .unwrap();
        let at = [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5];
        demo.world_pointer(Some(("phone#2".to_owned(), at)));
        assert!(demo.world_button(true));
        assert!(demo.world_button(false));
        let current = |demo: &RuiDemo, i: usize| {
            demo.world[i]
                .2
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current()
                .to_owned()
        };
        assert_eq!(current(&demo, 1), "Call");
        assert_eq!(
            current(&demo, 0),
            "Phone",
            "первый телефон живёт сам по себе"
        );
    }

    fn sound_now() -> SoundSettings {
        SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: true,
        }
    }

    /// Щелчок по блоку меню F3 с именем `id` (строка списка `row`, с нуля) и кадр: шаг
    /// скрипта экрана и его команды игре.
    fn tap(demo: &mut RuiDemo, id: &str, row: Option<usize>) {
        demo.frame([1920.0, 1080.0], None, sound_now(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        for _ in 0..3 {
            s.advance(1.0);
        }
        let t = s
            .draw([1920.0, 1080.0])
            .targets
            .iter()
            .find(|t| t.id.as_deref() == Some(id) && t.row == row)
            .unwrap_or_else(|| panic!("нет блока {id} {row:?}"))
            .rect;
        s.pointer_move([(t[0] + t[2]) * 0.5, (t[1] + t[3]) * 0.5]);
        assert!(s.pointer_down());
        let actions = match s.pointer_up() {
            Some(UiEvent::Click { actions, .. }) => actions,
            None => Vec::new(),
        };
        demo.run(&actions, None);
        demo.frame([1920.0, 1080.0], None, sound_now(), None);
        assert_eq!(demo.demo.script_error, None);
    }

    /// Сумка (И.8а, ЛЭ.3): ячейка на каждый предмет; «Взять», «Выбросить» и «+100»
    /// решает скрипт экрана `ui/demo.luau`, игра только держит предметы.
    #[test]
    fn built_in_inventory_has_a_cell_per_item() {
        let mut demo = RuiDemo::new();
        assert!(demo.demo.has_logic(), "{:?}", demo.demo.problem);
        demo.toggle();
        demo.frame([1920.0, 1080.0], None, sound_now(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(s.open("Inventory"));
        let cells = |demo: &mut RuiDemo| {
            demo.frame([1920.0, 1080.0], None, sound_now(), None);
            let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            for _ in 0..3 {
                s.advance(1.0);
            }
            let n = s
                .draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Block { .. }))
                .count();
            assert_eq!(s.problem(), None);
            n
        };
        let three = cells(&mut demo);
        assert_eq!(demo.bag.len(), 3);
        tap(&mut demo, "take_item", None);
        assert_eq!(demo.bag.len(), 4);
        assert_eq!(cells(&mut demo), three + 1);
        for _ in 0..4 {
            tap(&mut demo, "drop_item", None);
        }
        // Пустая сумка: ячеек нет, есть подсказка.
        assert!(demo.bag.is_empty());
        assert!(cells(&mut demo) < three);
        // Сто предметов: прокрутка, рисуются не все ячейки.
        tap(&mut demo, "fill_bag", None);
        assert_eq!(demo.bag.len(), 100);
        let many = cells(&mut demo);
        assert!(many > 6 && many < 60, "ячеек нарисовано {many}");
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert_eq!(s.draw([1920.0, 1080.0]).scrolls.len(), 1);
        // Команды сумки (их зовёт скрипт): местами, забрать часть, забрать всё.
        let (a, b) = (demo.bag[0].clone(), demo.bag[1].clone());
        let n = ScriptValue::Int;
        let t = |s: &str| ScriptValue::Text(s.to_owned());
        assert!(demo.command("move", &[n(1), n(2)]));
        assert_eq!((&demo.bag[0], &demo.bag[1]), (&b, &a));
        demo.command("move", &[n(1), n(500)]);
        assert_eq!(demo.bag.len(), 100, "ячейки с таким номером нет");
        demo.command("give", &[t(&b.0), n(2)]);
        assert_eq!(demo.bag[0].1, b.1 + 2);
        demo.command("take", &[t(&b.0), n(1)]);
        assert_eq!(demo.bag[0].1, b.1 + 1);
        demo.command("take", &[t(&b.0), n(1000)]);
        assert_eq!(demo.bag.len(), 99);
        assert_eq!(demo.bag[0], a);
    }

    /// Перетаскивание (И.8в, ЛЭ.3): ячейку бросили на другую — скрипт просит поменять
    /// их местами; на «Выбросить» — забрать предмет.
    #[test]
    fn dragging_a_cell_goes_through_the_screen_script() {
        let mut demo = RuiDemo::new();
        demo.toggle();
        demo.frame([1920.0, 1080.0], None, sound_now(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(s.open("Inventory"));
        let drag = |demo: &mut RuiDemo, from: (&str, Option<usize>), to: (&str, Option<usize>)| {
            demo.frame([1920.0, 1080.0], None, sound_now(), None);
            let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            for _ in 0..3 {
                s.advance(1.0);
            }
            let draw = s.draw([1920.0, 1080.0]);
            let mid = |(id, row): (&str, Option<usize>)| {
                let t = draw
                    .targets
                    .iter()
                    .find(|t| t.id.as_deref() == Some(id) && t.row == row)
                    .unwrap_or_else(|| panic!("нет блока {id} {row:?}"))
                    .rect;
                [(t[0] + t[2]) * 0.5, (t[1] + t[3]) * 0.5]
            };
            let (a, b) = (mid(from), mid(to));
            s.pointer_move(a);
            s.pointer_down();
            s.pointer_move([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]);
            s.pointer_move(b);
            let actions = match s.pointer_up() {
                Some(UiEvent::Click { actions, .. }) => actions,
                None => Vec::new(),
            };
            demo.run(&actions, None);
            demo.frame([1920.0, 1080.0], None, sound_now(), None);
            assert_eq!(demo.demo.script_error, None);
            assert!(demo.demo.error.is_none(), "{:?}", demo.demo.problem);
        };
        let (a, b) = (demo.bag[0].clone(), demo.bag[1].clone());
        drag(&mut demo, ("cell", Some(0)), ("cell", Some(1)));
        assert_eq!((&demo.bag[0], &demo.bag[1]), (&b, &a));
        drag(&mut demo, ("cell", Some(0)), ("drop_item", None));
        assert_eq!(demo.bag.len(), 2);
        assert_eq!(demo.bag[0], a);
    }

    #[test]
    fn built_in_settings_open_and_go_back() {
        let mut s = built_in("demo.rui");
        assert_eq!(s.current(), "Demo");
        assert!(s.open("Settings"));
        s.set_text("settings.lang", "Русский");
        s.set_text("settings.theme", "Forge");
        s.set_number("settings.audio.volume", 0.4);
        for path in BUS_PATHS {
            s.set_number(path, 1.0);
        }
        s.set_flag("settings.audio.music", true);
        s.set_number("settings.ui.scale", 1.0);
        s.set_number("settings.text.speed", 40.0);
        s.set_flag("settings.text.voice", false);
        // Меню уходит вниз, «Настройки» въезжают справа (И.6д).
        assert!(s.draw([1920.0, 1080.0]).targets.is_empty());
        for _ in 0..3 {
            s.advance(1.0);
        }
        let draw = s.draw([1920.0, 1080.0]);
        assert!(!draw.quads.is_empty());
        let bound: Vec<&str> = draw
            .targets
            .iter()
            .filter_map(|t| t.bind.as_ref().map(|b| b.path.as_str()))
            .collect();
        assert_eq!(
            bound,
            [
                "settings.audio.volume",
                "settings.audio.sfx",
                "settings.audio.music_volume",
                "settings.audio.voice",
                "settings.ui.scale",
                "settings.text.speed",
                "settings.text.voice",
                "settings.player.name",
                "settings.audio.music"
            ]
        );
        // Строки с ползунком и переключателем не вылезают за окно: кнопки во всю ширину.
        let right = |name: &str| {
            draw.targets
                .iter()
                .find(|t| t.name == name)
                .map(|t| t.rect[2])
                .unwrap()
        };
        let edge = right("Назад");
        for t in draw.targets.iter().filter(|t| t.bind.is_some()) {
            assert!(t.rect[2] <= edge + 0.5, "{:?} за краем {edge}", t.rect);
        }
        assert!(s.problem().is_none(), "{:?}", s.problem());
        // Две стрелки вправо у ползунка громкости: 0.4 → 0.5, это просьба к звуку.
        while s.focused().is_none_or(|f| !f.is_empty()) {
            s.key(reyvec_ui::UiKey::Next);
        }
        s.key(reyvec_ui::UiKey::Right);
        s.key(reyvec_ui::UiKey::Right);
        let last = s.take_changes().pop().unwrap();
        assert_eq!(last.value, Value::Number(0.5));
        assert!(s.back());
        assert_eq!(s.current(), "Demo");
    }

    /// Каталог `ui`/`game` (ЛА.1) — один список с тем, что песочница умеет: каждая команда
    /// из каталога исполняется, а не падает в «неизвестная команда».
    #[test]
    fn catalog_ui_and_game_commands_are_handled() {
        let mut demo = RuiDemo::new();
        for c in reyvec_script::catalog::UI
            .iter()
            .chain(reyvec_script::catalog::GAME)
        {
            // `open` и `back` листают экран (drain), остальные — команды.
            if matches!(c.name, "open" | "back") {
                continue;
            }
            let args = match c.name {
                _ if c.params.is_empty() => Vec::new(),
                "give" | "take" => vec![ScriptValue::Text("Меч".into()), ScriptValue::Int(1)],
                "move" => vec![ScriptValue::Int(1), ScriptValue::Int(2)],
                _ => vec![ScriptValue::Int(3)],
            };
            assert!(demo.command(c.name, &args), "{}", c.name);
        }
        assert!(!demo.command("nonexistent", &[]));
    }

    /// Дм.5: игра ждёт выбора игрока, только если экран проекта показывает ключ.
    #[test]
    fn waiting_needs_a_screen_that_shows_it() {
        let project =
            std::env::temp_dir().join(format!("reyvec-project-end-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(ui.join("end.rui"), "// game.hero.dead\n").unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        assert!(demo.hud_shows("game.hero.dead"));
        assert!(!demo.hud_shows("нет.такого.ключа"));
        let _ = std::fs::remove_dir_all(&project);
    }

    /// Дм.1: свой файл экрана у проекта заменяет общий, остальные экраны — общие.
    #[test]
    fn project_ui_file_replaces_the_shared_one() {
        let project =
            std::env::temp_dir().join(format!("reyvec-project-ui-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(
            ui.join("menu.rui"),
            "screen Main {\n    text(\"Своё меню\")\n}\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        demo.set_main_menu("Проба");
        assert_eq!(demo.demo.own_dir.as_deref(), Some(ui.as_path()));
        assert!(demo.hud.own_dir.is_none(), "hud.rui у проекта нет — общий");
        assert!(demo.hud.ready());
        let _ = std::fs::remove_dir_all(&project);
    }

    /// Витрина UI: приложение открывается своим экраном со скриптом, спрятать его нельзя
    /// (`close()`, F3), клавиша доходит до `ui.on_key`.
    #[test]
    fn app_opens_its_screen_and_keeps_it() {
        let project =
            std::env::temp_dir().join(format!("reyvec-app-screen-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(
            ui.join("kalk.rui"),
            "head {\n    script(\"ui/kalk.luau\")\n}\n\nscreen Main {\n    Text(\"\\(screen.shown)\")\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui.join("kalk.luau"),
            "ui.on_open(\"Main\", function() screen.shown = \"0\" end)\n\
             ui.on_key(\"1\", function() screen.shown = \"1\" end)\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        demo.set_app("kalk.rui", "Калькулятор");
        assert!(demo.demo.has_logic(), "{:?}", demo.demo.problem);
        assert!(
            demo.main_menu_shown() && demo.modal_open(),
            "мир за приложением стоит"
        );
        let sound = SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: true,
        };
        let shown = |demo: &RuiDemo| {
            demo.demo
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .and_then(|s| s.data().get("screen.shown").cloned())
        };
        demo.frame([360.0, 560.0], None, sound, None);
        assert_eq!(
            shown(&demo),
            Some(reyvec_ui::syntax::Value::Text("0".into()))
        );
        let screen = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(screen.press_key("1"), "свой ui.on_key забирает клавишу");
        demo.frame([360.0, 560.0], None, sound, None);
        assert_eq!(
            shown(&demo),
            Some(reyvec_ui::syntax::Value::Text("1".into()))
        );
        demo.toggle();
        demo.run(
            &[UiAction {
                name: "close".into(),
                args: Vec::new(),
                pos: Default::default(),
            }],
            None,
        );
        assert!(demo.main_menu_shown(), "приложение не прячется");
        let _ = std::fs::remove_dir_all(&project);
    }

    /// Витрина UI: `open("файл.rui")` открывает экран другого файла на том же месте,
    /// `back()` с его первого экрана возвращает; скрипт нового файла узнаёт `on_open`.
    #[test]
    fn open_goes_to_another_screen_file_and_back() {
        let project = std::env::temp_dir().join(format!("reyvec-app-files-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(ui.join("apps")).unwrap();
        std::fs::write(
            ui.join("main.rui"),
            "screen Main {\n    Button(\"Калькулятор\") { open(\"apps/kalk.rui#Second\") }\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui.join("apps/kalk.rui"),
            "head {\n    script(\"ui/apps/kalk.luau\")\n}\n\nscreen First {\n}\n\nscreen Second {\n    Text(\"\\(screen.shown)\")\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui.join("apps/kalk.luau"),
            "ui.on_open(\"Second\", function() screen.shown = \"открыт\" end)\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        demo.set_app("main.rui", "Витрина");
        let sound = SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: true,
        };
        demo.frame([800.0, 600.0], None, sound, None);
        fn ui_of(demo: &mut RuiDemo) -> &mut UiScreen {
            demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap()
        }
        assert!(!ui_of(&mut demo).back(), "с первого файла назад некуда");
        // Как кнопка: действие `open("…")`.
        ui_of(&mut demo).draw([800.0, 600.0]);
        let t = ui_of(&mut demo).draw([800.0, 600.0]).targets[0].rect;
        let s = ui_of(&mut demo);
        s.pointer_move([(t[0] + t[2]) / 2.0, (t[1] + t[3]) / 2.0]);
        s.pointer_down();
        s.pointer_up();
        for _ in 0..2 {
            demo.frame([800.0, 600.0], None, sound, None);
        }
        assert_eq!(demo.demo.file, "apps/kalk.rui");
        assert_eq!(ui_of(&mut demo).current(), "Second");
        let errors = demo.demo.host.as_ref().map(ScreenHost::errors);
        assert_eq!(
            ui_of(&mut demo).data().get("screen.shown").cloned(),
            Some(reyvec_ui::syntax::Value::Text("открыт".into())),
            "{errors:?}"
        );
        assert!(ui_of(&mut demo).back(), "назад — в прежний файл");
        demo.frame([800.0, 600.0], None, sound, None);
        assert_eq!(demo.demo.file, "main.rui");
        assert!(!ui_of(&mut demo).back());
        // Нет файла — переход не случается, строка для F1.
        ui_of(&mut demo).open("nety.rui");
        demo.frame([800.0, 600.0], None, sound, None);
        assert_eq!(demo.demo.file, "main.rui");
        assert!(
            demo.problems().iter().any(|p| p.contains("nety.rui")),
            "{:?}",
            demo.problems()
        );
        let _ = std::fs::remove_dir_all(&project);
    }

    /// Ст.2: ошибка по данным игры (нет пути) не заменяет HUD плашкой: экран рисуется,
    /// ошибка — в `problems` для панели F1.
    #[test]
    fn a_data_error_keeps_the_screen_drawn() {
        let project =
            std::env::temp_dir().join(format!("reyvec-data-error-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(
            ui.join("hud.rui"),
            "layer Hud {\n    Text(\"Монет: \\(game.hero.coins)\")\n    Text(\"\\(game.nope)\")\n}\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        let hero = HeroData {
            hp: 3,
            hp_max: 5,
            coins: 1,
            keys: 0,
            hurt: false,
            dead: false,
        };
        let sound = SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: true,
        };
        for _ in 0..2 {
            demo.frame([1920.0, 1080.0], Some(hero), sound, None);
        }
        let problems = demo.problems();
        assert!(
            problems.iter().any(|p| p.contains("game.nope")),
            "{problems:?}"
        );
        assert!(demo.hud.error.is_none(), "плашки вместо HUD нет");
        assert!(demo.hud.ready());
        let _ = std::fs::remove_dir_all(&project);
    }

    /// Пр.4: главное меню нельзя спрятать до «Новой игры»; она просит первую сцену и
    /// прячет меню, из паузы в меню возвращает `main_menu()`.
    #[test]
    fn main_menu_starts_the_game_and_comes_back_from_pause() {
        let action = |name: &str| UiAction {
            name: name.into(),
            args: Vec::new(),
            pos: Default::default(),
        };
        let mut demo = RuiDemo::new();
        demo.set_main_menu("Проба");
        assert!(demo.demo.ready(), "ui/menu.rui читается");
        assert!(demo.main_menu_shown());
        // Ни F3, ни close(), ни «Продолжить» меню до начала игры не прячут.
        demo.toggle();
        demo.run(&[action("close"), action("continue_game")], None);
        assert!(demo.main_menu_shown());
        assert!(demo.take_requests().is_empty());

        demo.run(&[action("start_game")], None);
        assert!(!demo.main_menu_shown());
        assert_eq!(demo.take_requests(), [Request::NewGame]);

        // Жн: плитка «Витрины» начинает игру со своей сцены, путь — только в проекте.
        let mut shelf = RuiDemo::new();
        shelf.set_main_menu("Проба");
        let scene = |path: &str| UiAction {
            name: "start_scene".into(),
            args: vec![Value::Text(path.into())],
            pos: Default::default(),
        };
        shelf.run(&[scene("../chuzhoe.rscene"), scene("C:/x.rscene")], None);
        assert!(shelf.main_menu_shown() && shelf.take_requests().is_empty());
        shelf.run(&[scene("floors/x.rlogic")], None);
        assert!(shelf.main_menu_shown() && shelf.take_requests().is_empty());
        shelf.run(&[scene("scenes/vitrina/kladovaya.rscene")], None);
        assert!(!shelf.main_menu_shown());
        assert_eq!(
            shelf.take_requests(),
            [Request::StartScene(
                "scenes/vitrina/kladovaya.rscene".into()
            )]
        );

        // Пр.5: есть сохранение — «Продолжить» до начала игры загружает его.
        let mut saved = RuiDemo::new();
        saved.set_main_menu("Проба");
        saved.set_saved(true);
        saved.run(&[action("continue_game")], None);
        assert!(!saved.main_menu_shown());
        assert_eq!(saved.take_requests(), [Request::LoadGame]);

        // Из паузы — в главное меню: пауза закрывается, «Продолжить» возвращает в игру.
        demo.run_pause(&[action("main_menu")]);
        assert!(demo.main_menu_shown());
        assert!(
            demo.take_requests()
                .contains(&Request::Pause(PauseCommand::Resume))
        );
        demo.run(&[action("continue_game")], None);
        assert!(!demo.main_menu_shown());

        // Без проекта этих кнопок нет: меню F3 остаётся примером.
        let mut plain = RuiDemo::new();
        assert!(!plain.menu_action("start_game", &[]));
    }

    /// МЭ.6: ввод идёт экранам сверху вниз по слоям. Главное меню — модальное и первое;
    /// меню F3 из примера не модальное и стоит под разговором; кнопка B и Esc на первом
    /// экране главного меню его не закрывают, а из «Настроек» возвращают назад.
    #[test]
    fn input_goes_top_down_by_layers_and_back_respects_the_main_menu() {
        let mut plain = RuiDemo::new();
        assert!(!plain.modal_open());
        plain.toggle();
        assert!(
            plain.shown() && !plain.modal_open(),
            "меню F3 мир не останавливает"
        );
        plain.talk_open = plain.story.ready();
        let order = plain.input_order(false);
        if plain.talk_open {
            assert_eq!(
                order,
                [InputPage::Story, InputPage::Demo, InputPage::World],
                "разговор выше экранов слоя hud"
            );
        }

        let mut menu = RuiDemo::new();
        menu.set_main_menu("Проба");
        assert!(menu.modal_open(), "главное меню модальное: мир стоит");
        assert_eq!(menu.input_order(false)[0], InputPage::Demo);
        // B на первом экране: меню остаётся.
        menu.pad(PadMenu::Back);
        assert!(menu.main_menu_shown());
        // Из «Настроек» B возвращает на первый экран.
        let screen = menu.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(screen.open("Settings"));
        assert_eq!(screen.current(), "Settings");
        menu.pad(PadMenu::Back);
        assert_eq!(
            menu.demo
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "Main"
        );
        assert!(menu.main_menu_shown());

        // Пауза — меню: она выше разговора.
        menu.run(
            &[UiAction {
                name: "start_game".into(),
                args: Vec::new(),
                pos: Default::default(),
            }],
            None,
        );
        menu.pause_open = menu.pause.ready();
        menu.talk_open = menu.story.ready();
        if menu.pause_open && menu.talk_open {
            assert_eq!(
                menu.input_order(true),
                [InputPage::Pause, InputPage::Story, InputPage::World]
            );
        }
    }

    /// ЛЭ.3: «Новая игра» в меню F3 — блок с именем `new_game`, его слушает скрипт
    /// экрана: герой в начало уровня, меню закрыто.
    #[test]
    fn new_game_button_respawns_the_hero_and_closes_the_menu() {
        let mut demo = RuiDemo::new();
        assert!(demo.demo.has_logic(), "{:?}", demo.demo.problem);
        // Встроенная копия скрипта — тот же файл, что лежит в ui/.
        assert!(BUILT_IN_SCRIPT.contains("ui.on_click(\"new_game\""));
        demo.toggle();
        tap(&mut demo, "new_game", None);
        assert_eq!(
            demo.take_requests(),
            vec![Request::World(DebugCommand::Respawn)]
        );
        assert!(!demo.shown, "меню закрылось");
        let action = |name: &str, args: Vec<Value>| UiAction {
            name: name.into(),
            args,
            pos: Default::default(),
        };
        demo.run(&[action("quit", Vec::new())], None);
        assert_eq!(demo.take_requests(), vec![Request::Quit]);
    }

    #[test]
    fn hud_stays_under_the_menu() {
        let mut demo = RuiDemo::new();
        let hero = HeroData {
            hp: 3,
            hp_max: 5,
            coins: 1,
            keys: 0,
            hurt: false,
            dead: false,
        };
        let sound = SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: true,
        };
        assert_eq!(
            demo.frame([1920.0, 1080.0], Some(hero), sound, None).len(),
            1
        );
        assert!(demo.frame([1920.0, 1080.0], None, sound, None).is_empty());
        demo.toggle();
        // Меню F3 рисуется над полоской здоровья, а не вместо неё.
        let layers = demo.frame([1920.0, 1080.0], Some(hero), sound, None);
        assert_eq!(layers.len(), 2);
        assert_eq!(layers[0].2 >> 60, 2, "снизу полоска здоровья");
        assert_eq!(layers[1].2 >> 60, 1, "сверху меню");
        // Пауза — выше всех.
        let layers = demo.frame([1920.0, 1080.0], Some(hero), sound, Some(&pause_data()));
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[2].2 >> 60, 3, "сверху меню паузы");
    }

    /// Экраны демо (Дм.5): герой повержен — HUD проекта показывает «С флажка» и «В
    /// меню», мышь и клавиши достаются им; уровень пройден — «Дальше».
    #[test]
    fn demo_end_screens_take_the_mouse() {
        let mut demo = RuiDemo::new();
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        assert!(demo.hud_shows("game.hero.dead"));
        assert!(demo.hud_shows("game.level.done"));
        let mut hero = HeroData {
            hp: 0,
            hp_max: 5,
            coins: 4,
            keys: 0,
            hurt: false,
            dead: true,
        };
        let press = |demo: &mut RuiDemo, hero: HeroData, id: &str| {
            for _ in 0..3 {
                demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
                demo.hud
                    .host
                    .as_mut()
                    .map(ScreenHost::ui_mut)
                    .unwrap()
                    .advance(1.0);
            }
            assert!(demo.hud.ready(), "экран героя проекта не собрался");
            assert_eq!(demo.input_order(false)[0], InputPage::Hud);
            let screen = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            assert!(screen.problem().is_none(), "{:?}", screen.problem());
            let draw = screen.draw([1920.0, 1080.0]);
            let t = draw
                .targets
                .iter()
                .find(|t| t.name == id)
                .unwrap_or_else(|| panic!("нет кнопки .id({id})"));
            let at = [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5];
            screen.pointer_move(at);
            assert!(screen.pointer_down());
            let UiEvent::Click { actions, .. } = screen.pointer_up().expect("нажатие");
            demo.run_hud(&actions);
            demo.take_requests()
        };
        assert!(!demo.hud_waiting(), "до первого кадра экран пуст");
        assert_eq!(
            press(&mut demo, hero, "retry"),
            vec![Request::LoadCheckpoint]
        );
        assert!(demo.hud_waiting());
        // «В меню» открывает главное меню игры; тогда мышь у него, а не у HUD.
        demo.main_menu = Some("Лес и мастерская".to_owned());
        demo.game_started = true;
        assert_eq!(
            press(&mut demo, hero, "menu"),
            vec![Request::Pause(PauseCommand::Resume)]
        );
        assert!(demo.main_menu_shown());
        assert!(!demo.hud_waiting());
        demo.toggle();
        assert!(!demo.main_menu_shown());
        // Уровень пройден: «Дальше».
        hero.dead = false;
        hero.hp = 3;
        demo.set_level(LevelData {
            name: "Лес".to_owned(),
            coins: 4,
            coins_total: 6,
            done: true,
            finished: false,
            boss: None,
            hint: None,
            items: Vec::new(),
            abilities: Vec::new(),
            growth: None,
            mana: None,
            document: None,
            map: MapView::default(),
            puzzle: None,
            time: 65.4,
            total: GameTotal::default(),
        });
        assert_eq!(press(&mut demo, hero, "next"), vec![Request::NextLevel]);
        // С клавиатуры, как в hud_event: Enter без выбранной кнопки жмёт первую.
        let screen = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        screen.pointer_leave();
        if screen.focused().is_none() {
            screen.take_key(UiKey::Next);
        }
        let (_, Some(UiEvent::Click { actions, .. })) = screen.take_key(UiKey::Activate) else {
            panic!("Enter не нажал «Дальше»");
        };
        demo.run_hud(&actions);
        assert_eq!(demo.take_requests(), vec![Request::NextLevel]);
        // Игра пройдена (game.finished ставит игра после последнего «Дальше»): титры,
        // «В меню» нажимается.
        demo.set_level(LevelData::default());
        demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
        demo.hud
            .host
            .as_mut()
            .map(ScreenHost::ui_mut)
            .unwrap()
            .set_flag("game.finished", true);
        assert!(demo.hud_shows("game.finished"));
        let screen = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        for _ in 0..3 {
            screen.advance(1.0);
        }
        let draw = screen.draw([1920.0, 1080.0]);
        let t = draw
            .targets
            .iter()
            .find(|t| t.name == "credits_menu")
            .expect("кнопка «В меню» на титрах");
        let at = [(t.rect[0] + t.rect[2]) * 0.5, (t.rect[1] + t.rect[3]) * 0.5];
        assert!(screen.problem().is_none(), "{:?}", screen.problem());
        assert!(demo.hud_waiting());
        let screen = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        screen.pointer_move(at);
        assert!(screen.pointer_down());
        let UiEvent::Click { actions, .. } = screen.pointer_up().expect("нажатие");
        demo.run_hud(&actions);
        assert!(demo.main_menu_shown(), "титры → главное меню");
        demo.toggle();
        demo.hud
            .host
            .as_mut()
            .map(ScreenHost::ui_mut)
            .unwrap()
            .set_flag("game.finished", false);
        // Игра идёт — HUD снова не берёт мышь.
        demo.set_level(LevelData::default());
        demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
        assert!(!demo.hud_waiting());
        assert!(!demo.input_order(false).contains(&InputPage::Hud));
    }

    /// Клавиша действия (Вз.3) нажимает кнопку экрана героя и во время игры, хотя мышь
    /// ему не достаётся; в паузе и в разговоре эта клавиша не его.
    #[test]
    fn hotkey_presses_the_hud_while_playing() {
        let dir = std::env::temp_dir().join(format!("reyvec-hud-key-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Hud { Button(\"Карта\") { load_checkpoint() }.hotkey(\"карта\") }",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&dir);
        let hero = HeroData {
            hp: 3,
            hp_max: 5,
            coins: 0,
            keys: 0,
            hurt: false,
            dead: false,
        };
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
        }
        assert!(demo.hud.ready(), "экран героя не собрался");
        demo.hud
            .host
            .as_mut()
            .map(ScreenHost::ui_mut)
            .unwrap()
            .draw([1920.0, 1080.0]);
        let names = ["карта".to_owned()];
        assert!(!demo.hud_waiting(), "мышь не у HUD");
        assert!(!demo.hotkey(&["прыжок".to_owned()], false), "чужая клавиша");
        assert!(demo.hotkey(&names, false), "клавиша нажала кнопку HUD");
        assert_eq!(demo.take_requests(), vec![Request::LoadCheckpoint]);
        assert!(!demo.hotkey(&names, true), "в паузе экран героя молчит");
        demo.talk_open = true;
        assert!(!demo.hotkey(&names, false), "в разговоре тоже");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// Иг.6: HUD демо показывает уровень героя и полоску опыта, только когда в проекте
    /// есть таблица уровней; ключи `game.hero.xp*` считаются из лестницы.
    #[test]
    fn demo_hud_shows_the_hero_level() {
        let quads = |growth: Option<reyvec_scene::progression::Growth>| {
            let mut demo = RuiDemo::new();
            demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
            demo.set_level(LevelData {
                name: "Тренировка".into(),
                growth,
                ..LevelData::default()
            });
            let hero = HeroData {
                hp: 3,
                hp_max: 3,
                coins: 0,
                keys: 0,
                hurt: false,
                dead: false,
            };
            for _ in 0..3 {
                demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
            }
            assert!(demo.hud.own_dir.is_some(), "HUD — из games/demo/ui");
            let s = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            assert!(s.problem().is_none(), "{:?}", s.problem());
            let part = match s.data().get("game.hero.xp_part") {
                Some(reyvec_ui::syntax::Value::Number(n)) => Some(f64::from(*n)),
                _ => None,
            };
            (s.draw([1920.0, 1080.0]).quads.len(), part)
        };
        let (without, _) = quads(None);
        let (with, part) = quads(Some(reyvec_scene::progression::Growth {
            level: 2,
            name: "Ученик".into(),
            xp: 15.0,
            from: 10.0,
            next: Some(25.0),
        }));
        assert!(
            with > without,
            "ряд уровня рисуется: {with} против {without}"
        );
        assert!((part.unwrap() - 1.0 / 3.0).abs() < 1e-6, "{part:?}");
    }

    /// Сц.6: HUD демо показывает открытый документ листом посередине, без ошибок экрана.
    #[test]
    fn demo_hud_shows_an_open_document() {
        let quads = |doc: Option<OpenDocument>| {
            let mut demo = RuiDemo::new();
            demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
            demo.set_level(LevelData {
                name: "Сарай".into(),
                document: doc,
                ..LevelData::default()
            });
            let hero = HeroData {
                hp: 3,
                hp_max: 3,
                coins: 0,
                keys: 0,
                hurt: false,
                dead: false,
            };
            for _ in 0..3 {
                demo.frame([1920.0, 1080.0], Some(hero), sound_now(), None);
            }
            let s = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            assert!(s.problem().is_none(), "{:?}", s.problem());
            s.draw([1920.0, 1080.0]).quads.len()
        };
        let without = quads(None);
        let with = quads(Some(OpenDocument {
            title: "Вестник долины".into(),
            text: "ПОЖАР! Сгорела баррикада.\nПогода: сухо.".into(),
            kind: "gazeta".into(),
            ..OpenDocument::default()
        }));
        assert!(with > without, "лист рисуется: {with} против {without}");
        // Ин.1: страница сайта с двумя ссылками и «Назад» — ещё три кнопки.
        let site = quads(Some(OpenDocument {
            title: "Форум долины".into(),
            text: "Темы:".into(),
            kind: "sajt".into(),
            links: vec![
                ("forum_novosti".into(), "Новости сарая".into()),
                ("forum_pravila".into(), "Правила".into()),
            ],
            back: true,
        }));
        let plain = quads(Some(OpenDocument {
            title: "Форум долины".into(),
            text: "Темы:".into(),
            kind: "sajt".into(),
            ..OpenDocument::default()
        }));
        assert!(site > plain, "ссылки рисуются: {site} против {plain}");
    }

    /// Главное меню демо (Дм.5): своё у проекта, читается без ошибок, кнопки со
    /// значками; «Настройки» открываются.
    #[test]
    fn demo_main_menu_is_its_own() {
        let mut demo = RuiDemo::new();
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        demo.set_main_menu("Лес и мастерская");
        assert!(demo.demo.own_dir.is_some(), "меню — из games/demo/ui");
        for screen in ["Main", "Settings", "Credits"] {
            for _ in 0..3 {
                demo.frame([1920.0, 1080.0], None, sound_now(), None);
            }
            let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            assert!(demo.demo.error.is_none(), "{screen}: {:?}", s.problem());
            assert_eq!(s.current(), screen);
            assert!(s.problem().is_none(), "{screen}: {:?}", s.problem());
            let draw = s.draw([1920.0, 1080.0]);
            let icons = draw
                .quads
                .iter()
                .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Image { .. }))
                .count();
            let least = if screen == "Credits" { 1 } else { 3 };
            assert!(icons >= least, "{screen}: значки кнопок, {icons}");
            match screen {
                "Main" => assert!(s.open("Settings")),
                "Settings" => assert!(s.open("Credits")),
                _ => {}
            }
        }
        // Пауза демо — тоже своя: окно со значками на кнопках.
        assert!(demo.pause.own_dir.is_some(), "пауза — из games/demo/ui");
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], None, sound_now(), Some(&pause_data()));
        }
        assert!(demo.pause.ready());
        let s = demo.pause.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(s.problem().is_none(), "{:?}", s.problem());
        let icons = s
            .draw([1920.0, 1080.0])
            .quads
            .iter()
            .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Image { .. }))
            .count();
        assert!(icons >= 3, "значки кнопок паузы: {icons}");
    }

    /// Вещи игрока (Жн.6): в паузе демо кнопка «Вещи», только когда что-то есть; на
    /// экране «Вещи» кнопка на каждую, щелчок — `Request::Hold`, видно, что в руке.
    #[test]
    fn demo_pause_shows_things_and_holds_one() {
        let mut demo = RuiDemo::new();
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        demo.pause_open = true;
        let names = |demo: &mut RuiDemo| -> Vec<String> {
            pause_buttons(demo).into_iter().map(|b| b.0).collect()
        };
        let mut p = pause_data();
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        }
        assert!(
            !names(&mut demo).contains(&"Вещи".to_owned()),
            "вещей нет — кнопки нет"
        );
        let level = LevelData {
            items: vec![
                Thing {
                    id: "pero".into(),
                    name: "Перо".into(),
                    count: 1,
                    ..Thing::default()
                },
                Thing {
                    id: "klyuch".into(),
                    name: "Ключ".into(),
                    count: 2,
                    held: true,
                    ..Thing::default()
                },
            ],
            ..LevelData::default()
        };
        demo.set_level(level);
        demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        assert!(names(&mut demo).contains(&"Вещи".to_owned()));
        p.screen = "Things";
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        }
        let s = demo.pause.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert_eq!(s.current(), "Things");
        assert!(s.problem().is_none(), "{:?}", s.problem());
        let buttons = names(&mut demo);
        // Ячейки сетки (Жн.6) нажимаются и называются по вещи.
        assert_eq!(buttons, ["Перо", "Ключ", "Назад"], "{buttons:?}");
        demo.take_requests();
        demo.pause_key(MenuAction::Down);
        demo.pause_key(MenuAction::Select);
        assert!(
            demo.take_requests().contains(&Request::Hold("pero".into())),
            "первая кнопка — перо в руку"
        );
        let s = demo.pause.host.as_ref().map(ScreenHost::ui).unwrap();
        assert!(
            matches!(s.data().get("game.hand.name"), Some(Value::Text(t)) if t == "Ключ"),
            "что в руке"
        );
    }

    /// Карта мира (Жн.8): кнопка «Карта» в паузе демо — только в комнате карты; экран
    /// `Map` читается без ошибок и рисует по прямоугольнику на комнату и точку героя.
    #[test]
    fn demo_pause_map_draws_the_rooms() {
        let mut demo = RuiDemo::new();
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        demo.pause_open = true;
        let names = |demo: &mut RuiDemo| -> Vec<String> {
            pause_buttons(demo).into_iter().map(|b| b.0).collect()
        };
        let mut p = pause_data();
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        }
        assert!(!names(&mut demo).contains(&"Карта".to_owned()));
        let cell = |x: f64, seen: bool, here: bool| MapCell {
            name: format!("комната {x}"),
            at: [x, 0.0, 200.0, 100.0],
            mini: [x / 3.0, 0.0, 60.0, 30.0],
            seen,
            here,
            path: format!("scenes/{x}.rscene"),
            marked: x < 0.0,
        };
        demo.set_level(LevelData {
            map: MapView {
                rooms: vec![
                    cell(-200.0, true, false),
                    cell(0.0, true, true),
                    cell(200.0, false, false),
                ],
                hero: [10.0, 5.0],
                mini_hero: [3.0, 1.0],
                here: true,
                seen: 2,
                stations: vec![
                    MapPin {
                        name: "А".into(),
                        at: [0.0, 0.0],
                        open: true,
                        here: true,
                        hub: false,
                    },
                    MapPin {
                        name: "Б".into(),
                        at: [-200.0, 0.0],
                        open: true,
                        here: false,
                        hub: false,
                    },
                    MapPin {
                        name: "В".into(),
                        at: [200.0, 0.0],
                        open: false,
                        here: false,
                        hub: false,
                    },
                ],
                at_station: true,
                doors: vec![([-100.0, 0.0], true, true), ([100.0, 0.0], true, false)],
            },
            ..LevelData::default()
        });
        demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        assert!(names(&mut demo).contains(&"Карта".to_owned()));
        p.screen = "Map";
        for _ in 0..3 {
            demo.frame([1920.0, 1080.0], None, sound_now(), Some(&p));
        }
        let s = demo.pause.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert_eq!(s.current(), "Map");
        assert!(s.problem().is_none(), "{:?}", s.problem());
        for _ in 0..3 {
            s.advance(1.0);
        }
        s.draw([1920.0, 1080.0]);
        let labels = s.labels();
        let texts: Vec<&str> = labels.iter().map(|t| t.text.as_str()).collect();
        assert!(
            texts.contains(&"комната 0"),
            "{:?}",
            labels.iter().map(|l| (&l.text, l.rect)).collect::<Vec<_>>()
        );
        assert!(texts.contains(&"?"), "неоткрытая — в тумане: {texts:?}");
        assert!(!texts.contains(&"комната 200"), "{texts:?}");
        // Переход (Жн.9): только к другой открытой станции.
        assert!(texts.contains(&"Перейти к станции «Б»"), "{texts:?}");
        assert!(
            !texts.iter().any(|t| t.contains("«А»") || t.contains("«В»")),
            "{texts:?}"
        );
        let hud = demo.hud.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert!(hud.problem().is_none(), "{:?}", hud.problem());
    }

    /// Разговор демо (Дм.5): свой экран у проекта, с портретом говорящего; ответы
    /// щёлкаются мышью и уходят сюжету.
    #[test]
    fn engine_story_screen_draws_the_novel_shot() {
        let mut demo = RuiDemo::new();
        assert!(demo.story_ready(), "{:?}", demo.story.problem);
        let demo_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/ui/portrets");
        let file = |n: &str| demo_dir.join(n).to_string_lossy().into_owned();
        let shot = |on: bool| {
            let mut t = talk(&[]);
            for (path, slot) in &mut t {
                *slot = match path.as_str() {
                    "story.scene.on" => Slot::Flag(on),
                    "story.scene.picture" if on => Slot::Text(file("kto.png")),
                    "story.scene.left.picture" if on => Slot::Text(file("lesnik.png")),
                    "story.scene.right.picture" if on => Slot::Text(file("geroy.png")),
                    _ => continue,
                };
            }
            t
        };
        let pictures = |demo: &mut RuiDemo| {
            let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            let mut out = Vec::new();
            for _ in 0..3 {
                s.advance(1.0);
                let d = s.draw([1920.0, 1080.0]);
                out = d
                    .quads
                    .iter()
                    .filter(|q| {
                        matches!(q.kind, reyvec_ui::QuadKind::Image { image, .. }
                            if d.images[image as usize].size[0] >= 64)
                    })
                    .map(|q| q.rect)
                    .collect::<Vec<_>>();
            }
            assert!(s.problem().is_none(), "{:?}", s.problem());
            out
        };
        demo.set_story(Some(shot(false)));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        assert!(
            pictures(&mut demo).is_empty(),
            "карточки «Сцена» не было: кадра нет"
        );
        demo.set_story(Some(shot(true)));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let got = pictures(&mut demo);
        assert_eq!(got.len(), 3, "фон и двое: {got:?}");
        // Фон — на весь экран, персонажи стоят на нижнем краю: слева и справа; дыхание
        // (Нв.7) приподнимает их на пару точек (в данных слева 2, справа 1).
        assert_eq!(got[0], [0.0, 0.0, 1920.0, 1080.0]);
        assert!(got[1][3] == 1078.0 && got[1][0] < 200.0, "{:?}", got[1]);
        assert!(got[2][3] == 1079.0 && got[2][2] > 1720.0, "{:?}", got[2]);
    }

    /// Жн.11: экран выбора задачек демо — открытая задачка кнопкой, закрытая с замком.
    #[test]
    fn demo_puzzles_screen_locks_the_next_one() {
        let mut demo = RuiDemo::new();
        demo.set_main_menu("Демо");
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        let card = |name: &str, stars, open| crate::puzzles::PuzzleCard {
            name: name.into(),
            scene: format!("scenes/{name}.rscene"),
            stars,
            open,
            puzzle: true,
            done: stars > 0,
        };
        demo.set_puzzles(vec![card("первая", 2, true), card("вторая", 0, false)]);
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        s.open("Puzzles");
        for _ in 0..3 {
            s.advance(1.0);
            s.draw([1920.0, 1080.0]);
        }
        assert!(s.problem().is_none(), "{:?}", s.problem());
        let labels = s.labels();
        let has = |t: &str, button: bool| labels.iter().any(|l| l.text == t && l.button == button);
        assert!(has("первая", true), "{labels:?}");
        assert!(!has("вторая", true), "{labels:?}");
        assert!(has("вторая — сначала реши прошлую", false), "{labels:?}");
    }

    /// Нв.3в: «Загрузить» главного меню показывает ячейки с картинкой кадра, кнопка
    /// занятой ячейки просит игру загрузить её, пустой — ничего.
    #[test]
    fn main_menu_load_shows_slots_with_pictures() {
        let mut demo = RuiDemo::new();
        demo.set_main_menu("Проба");
        let pic = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../games/demo/ui/portrets/kto.png")
            .to_string_lossy()
            .into_owned();
        let mut saves = vec![crate::save_slots::SlotInfo::default(); crate::save_slots::SLOTS];
        saves[1] = crate::save_slots::SlotInfo {
            used: true,
            picture: pic,
            text: "Тише. Слышишь?".into(),
            when: "только что".into(),
        };
        demo.set_saves(saves);
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        s.open("Load");
        let mut pictures = 0;
        for _ in 0..3 {
            s.advance(1.0);
            let d = s.draw([1920.0, 1080.0]);
            pictures = d
                .quads
                .iter()
                .filter(|q| {
                    matches!(q.kind, reyvec_ui::QuadKind::Image { image, .. }
                        if d.images[image as usize].size[0] >= 64)
                })
                .count();
        }
        assert!(s.problem().is_none(), "{:?}", s.problem());
        assert_eq!(pictures, 1, "картинка у занятой ячейки");
        let load = |n: f32| UiAction {
            name: "load_slot".into(),
            args: vec![Value::Number(n)],
            pos: Default::default(),
        };
        demo.run(&[load(1.0)], None);
        assert!(demo.take_requests().is_empty(), "пустая ячейка");
        demo.run(&[load(2.0)], None);
        assert_eq!(demo.take_requests(), [Request::LoadSlot(2)]);
    }

    /// Нв.5: «Дополнительно» показывает открытое, закрытое не смотрится и не играет,
    /// открытая глава начинает новую игру с себя.
    #[test]
    fn main_menu_extras_open_only_what_was_seen() {
        use reyvec_story::extras::{Chapter, Extras, Unlocked};
        let mut demo = RuiDemo::new();
        demo.set_main_menu("Проба");
        // Встроенное меню; картинки — от папки демо (её меню своё, без «Дополнительно»).
        demo.project_ui = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/ui"));
        let pic = "ui/portrets/kto.png".to_string();
        let x = Extras {
            pictures: vec![pic.clone(), "ui/portrets/geroy.png".into()],
            music: vec!["les.ogg".into(), "noch.ogg".into()],
            endings: vec!["Ручей".into(), "Бор".into()],
            chapters: vec![
                Chapter {
                    dialog: "glava1".into(),
                    title: "Глава 1".into(),
                },
                Chapter {
                    dialog: "glava2".into(),
                    title: "Глава 2".into(),
                },
            ],
            ..Extras::default()
        };
        let mut u = Unlocked::default();
        u.pictures.insert(pic);
        u.music.insert("les.ogg".into());
        u.endings.insert("Бор".into());
        u.chapters.insert("glava1".into());
        demo.set_extras(Some((x, u)));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let s = demo.demo.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        s.open("Gallery");
        let mut pictures = 0;
        for _ in 0..3 {
            s.advance(1.0);
            let d = s.draw([1920.0, 1080.0]);
            pictures = d
                .quads
                .iter()
                .filter(|q| {
                    matches!(q.kind, reyvec_ui::QuadKind::Image { image, .. }
                        if d.images[image as usize].size[0] >= 64)
                })
                .count();
        }
        assert!(s.problem().is_none(), "{:?}", s.problem());
        assert_eq!(pictures, 1, "открыта одна картинка из двух");
        for screen in ["Extras", "Endings", "Chapters", "Music", "Picture"] {
            s.open(screen);
            s.advance(1.0);
            s.draw([1920.0, 1080.0]);
            assert!(s.problem().is_none(), "{screen}: {:?}", s.problem());
        }
        let act = |name: &str, n: f32| UiAction {
            name: name.into(),
            args: vec![Value::Number(n)],
            pos: Default::default(),
        };
        demo.run(&[act("view_picture", 2.0)], None);
        assert_eq!(demo.viewing, None, "закрытая не смотрится");
        demo.run(&[act("view_picture", 1.0)], None);
        assert_eq!(demo.viewing, Some(1));
        demo.run(&[act("play_music", 2.0)], None);
        assert_eq!(demo.room_music(), None, "закрытая не играет");
        demo.run(&[act("play_music", 1.0)], None);
        assert_eq!(demo.room_music(), Some("les.ogg"));
        demo.run(&[act("start_chapter", 2.0)], None);
        assert!(demo.take_requests().is_empty(), "закрытая глава");
        demo.run(&[act("start_chapter", 1.0)], None);
        assert_eq!(
            demo.take_requests(),
            [Request::StartChapter("glava1".into())]
        );
        assert_eq!(
            demo.room_music(),
            None,
            "игра началась — музыка комнаты молчит"
        );
    }

    #[test]
    fn demo_story_is_its_own() {
        let mut demo = RuiDemo::new();
        demo.set_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo"));
        assert!(demo.story.own_dir.is_some(), "разговор — из games/demo/ui");
        assert!(demo.story_ready(), "{:?}", demo.story.problem);
        let images = |demo: &mut RuiDemo| {
            let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            assert!(s.problem().is_none(), "{:?}", s.problem());
            s.draw([1920.0, 1080.0])
                .quads
                .iter()
                .filter(|q| matches!(q.kind, reyvec_ui::QuadKind::Image { .. }))
                .count()
        };
        // Рассказчик (без id персонажа) — без портрета, только значки кнопок.
        demo.set_story(Some(talk(&[])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let plain = images(&mut demo);
        // Лесник — с портретом: на одну картинку больше.
        let lesnik = |choices: &[&str]| {
            let mut t = talk(choices);
            for (path, slot) in &mut t {
                if path == "story.say.who" {
                    *slot = Slot::Text("lesnik".to_owned());
                }
            }
            t
        };
        demo.set_story(Some(lesnik(&[])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        assert_eq!(images(&mut demo), plain + 1, "портрет лесника");
        demo.set_story(Some(lesnik(&["Иду к кузне.", "Подожду."])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let buttons = story_buttons(&mut demo);
        for (name, r) in &buttons {
            assert!(
                r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= 1920.0 && r[3] <= 1080.0,
                "«{name}» за краем окна: {r:?}"
            );
        }
        let names: Vec<&str> = buttons.iter().map(|b| b.0.as_str()).collect();
        assert!(names.contains(&"1. Иду к кузне."), "{names:?}");
        assert!(
            !names.contains(&"Дальше"),
            "на выборе «Дальше» нет: {names:?}"
        );
        story_click(&mut demo, "2. Подожду.");
        assert_eq!(
            demo.take_requests(),
            [Request::Story(StoryAction::Choose(1))]
        );
    }

    /// Ст.5: всё, что игра кладёт в экраны (HUD с хозяином и подсказкой, пауза с
    /// управлением, сумка, мишени, станки, главное меню, ключи разговора), есть в схеме
    /// движка `engine-content/ui/dannye.ruid`. Новый путь в коде без строки в схеме
    /// роняет тест с готовыми строками для файла.
    #[test]
    fn the_game_writes_only_paths_from_the_schema() {
        let engine = Schema::parse(ENGINE_SCHEMA).expect("схема движка разбирается");
        let mut demo = RuiDemo::new();
        demo.set_main_menu("Демо");
        demo.set_level(LevelData {
            name: "Опушка".into(),
            coins: 2,
            coins_total: 5,
            boss: Some(BossData {
                name: "Хозяин горна".into(),
                hp: 3,
                hp_max: 5,
            }),
            time: 65.0,
            hint: Some("Прыжок — пробел".into()),
            items: Vec::new(),
            map: MapView::default(),
            puzzle: None,
            ..LevelData::default()
        });
        demo.bag = vec![("меч".into(), 1), ("хлеб".into(), 3)];
        demo.set_plates(&[Plate {
            at: Some([10.0, 20.0]),
            hp: 2,
            hp_max: 3,
        }]);
        demo.set_machines(Some(vec![Machine {
            name: "станок 1".into(),
            at: Some([30.0, 40.0]),
            seen: true,
        }]));
        let hero = HeroData {
            hp: 3,
            hp_max: 5,
            coins: 1,
            keys: 1,
            hurt: false,
            dead: false,
        };
        let pause = pause_data();
        for _ in 0..2 {
            demo.frame([1920.0, 1080.0], Some(hero), sound(), Some(&pause));
        }
        let mut missing = Vec::new();
        let pages = [&demo.demo, &demo.hud, &demo.pause, &demo.space, &demo.story];
        let mut seen = 0;
        for page in pages {
            let Some(host) = &page.host else { continue };
            let ui = host.ui();
            let learned = Schema::learn(ui.data(), ui.point_paths());
            seen += learned.entries().count();
            missing.extend(engine.missing(&learned));
        }
        // Ключи разговора: их список ведёт сам сюжет.
        for k in reyvec_story::bridge::KEYS {
            let path = k.path.replace(".N", ".0");
            if engine.kind(&path).is_none() {
                missing.push(k.path.replace(".N", "[]"));
            }
        }
        missing.sort();
        missing.dedup();
        assert!(seen > 40, "игра дала экранам путей: {seen}");
        assert!(
            missing.is_empty(),
            "дописать в engine-content/ui/dannye.ruid:\n{}",
            missing.join("\n")
        );
    }

    /// Ст.5: опечатка в пути данных видна в панели F1 сразу после чтения экрана, со
    /// словом-подсказкой; свои пути проекта из его `ui/dannye.ruid` ошибкой не считаются.
    #[test]
    fn a_typo_in_a_data_path_is_reported_on_load() {
        let project =
            std::env::temp_dir().join(format!("reyvec-data-schema-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(
            ui.join("hud.rui"),
            "layer Hud {\n    Text(\"\\(game.hero.coinz)\")\n    Text(\"\\(game.farm.wheat)\")\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui.join(schema::FILE),
            "game.farm.wheat: число  // пшеница\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        let problems = demo.problems();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("строка 2") && p.contains("Может, game.hero.coins?")),
            "{problems:?}"
        );
        assert!(
            !problems.iter().any(|p| p.contains("wheat")),
            "{problems:?}"
        );
        // `layer Hud` — старое слово (Ст.6): экран работает, F1 подсказывает новое.
        assert!(
            problems
                .iter()
                .any(|p| p.contains("строка 1") && p.contains("overlay Имя")),
            "{problems:?}"
        );
        let _ = std::fs::remove_dir_all(&project);
    }

    /// ЛЭ.7: опечатка в имени обработчика скрипта экрана — в панели F1 с подсказкой;
    /// встроенные экраны песочницы (меню F3 со скриптом) ошибок имён не дают.
    #[test]
    fn a_typo_in_a_handler_name_is_reported() {
        let demo = RuiDemo::new();
        let builtin: Vec<String> = demo.problems();
        assert!(!builtin.iter().any(|p| p.contains("ui.on_")), "{builtin:?}");
        let project =
            std::env::temp_dir().join(format!("reyvec-handler-names-{}", std::process::id()));
        let ui = project.join("ui");
        std::fs::create_dir_all(&ui).unwrap();
        std::fs::write(
            ui.join("hud.rui"),
            "head { script(\"ui/hud.luau\") }\nlayer Hud {\n    Button(\"Купить\").id(buy)\n}\n",
        )
        .unwrap();
        std::fs::write(
            ui.join("hud.luau"),
            "ui.on_click(\"bye\", function() end)\n",
        )
        .unwrap();
        let mut demo = RuiDemo::new();
        demo.set_project(&project);
        let problems = demo.problems();
        assert!(
            problems
                .iter()
                .any(|p| p.contains("ui/hud.luau") && p.contains("Может, buy?")),
            "{problems:?}"
        );
        let _ = std::fs::remove_dir_all(&project);
    }

    fn pause_data() -> PauseData {
        PauseData {
            screen: "Pause",
            story: false,
            story_note: None,
            actions: Action::ALL
                .into_iter()
                .map(|action| crate::game_ui::ActionKeys {
                    action,
                    keys: "A  /  ←".into(),
                    count: if action == Action::Jump { 4 } else { 2 },
                    waiting: false,
                })
                .collect(),
            options: vec!["в сторону курсора", "средняя кнопка"],
            waiting: None,
            unbound: String::new(),
            note: None,
        }
    }

    fn sound() -> SoundSettings {
        SoundSettings {
            volume: 1.0,
            buses: [1.0; 3],
            music: false,
        }
    }

    /// Имена кнопок меню паузы в кадре.
    fn pause_buttons(demo: &mut RuiDemo) -> Vec<(String, [f32; 4])> {
        let s = demo.pause.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        // Прежний экран успевает уйти, новый — въехать (И.6д).
        for _ in 0..3 {
            s.advance(1.0);
        }
        s.draw([1920.0, 1080.0])
            .targets
            .iter()
            .map(|t| (t.name.clone(), t.rect))
            .collect()
    }

    /// Ключи разговора, как их даёт сюжет: реплика и варианты.
    fn talk(choices: &[&str]) -> Vec<(String, Slot)> {
        let text = |p: &str, t: &str| (p.to_owned(), Slot::Text(t.to_owned()));
        let mut out = vec![
            ("story.talking".to_owned(), Slot::Flag(true)),
            text("story.say.name", "Кузнец"),
            text("story.say.who", ""),
            text("story.say.color", "#E07A5F"),
            text("story.say.text", "Что тебе нужно?"),
            text("story.say.shown", "Что тебе нужно?"),
            ("story.say.waiting".to_owned(), Slot::Flag(true)),
            ("story.skip".to_owned(), Slot::Flag(false)),
            ("story.auto".to_owned(), Slot::Flag(false)),
            ("story.back".to_owned(), Slot::Flag(false)),
            ("story.choices".to_owned(), Slot::Count(choices.len())),
            text("story.problem", ""),
            ("story.heard".to_owned(), Slot::Count(0)),
            ("story.journal".to_owned(), Slot::Flag(false)),
            ("story.quests".to_owned(), Slot::Count(0)),
            ("story.history".to_owned(), Slot::Count(1)),
            text("story.history.0.name", "Кузнец"),
            text("story.history.0.text", "Что тебе нужно?"),
            ("story.history.0.chosen".to_owned(), Slot::Flag(false)),
            // Кадра новеллы нет (карточки «Сцена» не было).
            ("story.scene.on".to_owned(), Slot::Flag(false)),
            text("story.scene.picture", ""),
            text("story.scene.left.picture", ""),
            text("story.scene.center.picture", ""),
            text("story.scene.right.picture", ""),
            text("story.scene.old_picture", ""),
            ("story.scene.live".to_owned(), Slot::Flag(false)),
        ];
        // Постановка (Нв.4): переходы кончились, все стоят на местах.
        for (k, v) in [
            ("old_alpha", 0.0),
            ("dark", 0.0),
            ("flash", 0.0),
            ("shake_x", 0.0),
            ("shake_y", 0.0),
            ("zoom", 1.0),
            ("left.alpha", 1.0),
            ("left.x", 0.0),
            ("center.alpha", 1.0),
            ("center.x", 0.0),
            ("right.alpha", 1.0),
            ("right.x", 0.0),
            // Живые портреты (Нв.7): дыхание приподнимает на пару точек.
            ("left.breath", 2.0),
            ("center.breath", 0.0),
            ("right.breath", 1.0),
        ] {
            out.push((format!("story.scene.{k}"), Slot::Number(v)));
        }
        for (i, c) in choices.iter().enumerate() {
            out.push(text(&format!("story.choices.{i}.text"), c));
            out.push((format!("story.choices.{i}.seen"), Slot::Flag(i == 0)));
        }
        out
    }

    fn story_buttons(demo: &mut RuiDemo) -> Vec<(String, [f32; 4])> {
        let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        for _ in 0..3 {
            s.advance(1.0);
        }
        assert!(s.problem().is_none(), "{:?}", s.problem());
        s.draw([1920.0, 1080.0])
            .targets
            .iter()
            .map(|t| (t.name.clone(), t.rect))
            .collect()
    }

    /// Щелчок мышью по кнопке экрана разговора.
    fn story_click(demo: &mut RuiDemo, name: &str) {
        let buttons = story_buttons(demo);
        let r = buttons
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("нет кнопки «{name}»: {buttons:?}"))
            .1;
        let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        s.pointer_move([(r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5]);
        assert!(s.pointer_down());
        let UiEvent::Click { actions, .. } = s.pointer_up().expect("щелчок по кнопке");
        demo.run_story(&actions);
    }

    /// Рч.2: в живом разговоре под вариантами — строка ввода; набранное уходит сюжету
    /// просьбой `StorySay`, поле пустеет. Без живого разговора строки нет.
    #[test]
    fn live_talk_has_a_text_field_that_says() {
        let mut demo = RuiDemo::new();
        demo.set_story(Some(talk(&["Попрощаться"])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let names: Vec<String> = story_buttons(&mut demo).into_iter().map(|b| b.0).collect();
        assert!(!names.iter().any(|n| n == "Сказать"), "{names:?}");
        let mut slots = talk(&["Попрощаться"]);
        slots.push(("story.live".to_owned(), Slot::Flag(true)));
        demo.set_story(Some(slots));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let buttons = story_buttons(&mut demo);
        assert!(buttons.iter().any(|b| b.0 == "Сказать"), "{buttons:?}");
        // Щелчок по полю — пишем; буквы идут через IME-событие окна, как у игрока.
        let field = buttons
            .iter()
            .find(|b| b.0.contains("Спросить"))
            .unwrap_or_else(|| panic!("нет поля: {buttons:?}"))
            .1;
        {
            let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
            s.pointer_move([(field[0] + field[2]) * 0.5, (field[1] + field[3]) * 0.5]);
            assert!(s.pointer_down());
            assert!(s.pointer_up().is_none());
            assert!(s.typing(), "щелчок по полю — можно писать");
        }
        assert!(demo.ime().0, "IME включается для строки разговора");
        let commit = WindowEvent::Ime(Ime::Commit("где барон?".to_owned()));
        assert!(
            demo.story_event(&commit, [0.0, 0.0], false),
            "буквы съедены полем"
        );
        story_click(&mut demo, "Сказать");
        assert_eq!(
            demo.take_requests(),
            [Request::StorySay("где барон?".to_owned())]
        );
        let s = demo.story.host.as_mut().map(ScreenHost::ui_mut).unwrap();
        assert_eq!(
            s.data().get("story.input"),
            Some(&Value::Text(String::new()))
        );
        // Пустое поле ничего не отправляет.
        story_click(&mut demo, "Сказать");
        assert!(demo.take_requests().is_empty());
    }

    #[test]
    fn story_screen_shows_the_talk_and_answers() {
        let mut demo = RuiDemo::new();
        assert!(demo.story_ready(), "{:?}", demo.story.problem);
        // Разговора нет — экрана нет.
        assert!(demo.frame([1920.0, 1080.0], None, sound(), None).is_empty());
        demo.set_story(Some(talk(&[])));
        assert_eq!(demo.frame([1920.0, 1080.0], None, sound(), None).len(), 1);
        let names: Vec<String> = story_buttons(&mut demo).into_iter().map(|b| b.0).collect();
        assert_eq!(
            names,
            ["Назад", "История", "Журнал", "Пропуск", "Авто", "Дальше"]
        );
        story_click(&mut demo, "Дальше");
        story_click(&mut demo, "Пропуск");
        story_click(&mut demo, "Авто");
        assert_eq!(
            demo.take_requests(),
            [
                Request::Story(StoryAction::Next),
                Request::Story(StoryAction::Skip),
                Request::Story(StoryAction::Auto)
            ]
        );
        // Варианты: кнопка на каждый, «Дальше» прячется; номер уходит сюжету с 0.
        demo.set_story(Some(talk(&["Мне нужен меч.", "Просто смотрю."])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        let buttons = story_buttons(&mut demo);
        let names: Vec<&str> = buttons.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(
            names,
            [
                "1. Мне нужен меч.",
                "2. Просто смотрю.",
                "Назад",
                "История",
                "Журнал",
                "Пропуск",
                "Авто"
            ]
        );
        for (name, r) in &buttons {
            assert!(
                r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= 1920.0 && r[3] <= 1080.0,
                "«{name}» за краем окна: {r:?}"
            );
        }
        story_click(&mut demo, "2. Просто смотрю.");
        assert_eq!(
            demo.take_requests(),
            [Request::Story(StoryAction::Choose(1))]
        );
        // История открывается и закрывается самим экраном, сюжету не уходит.
        story_click(&mut demo, "История");
        assert_eq!(
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "History"
        );
        demo.set_story(Some(talk(&[])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        story_click(&mut demo, "Закрыть");
        assert_eq!(
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "Say"
        );
        assert!(demo.take_requests().is_empty());
        // Разговор кончился и начался снова: опять с реплики, а не с истории.
        story_click(&mut demo, "История");
        demo.set_story(None);
        demo.frame([1920.0, 1080.0], None, sound(), None);
        demo.set_story(Some(talk(&[])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        assert_eq!(
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "Say"
        );
    }

    /// Реплику берёт экран её роли (МС.4); с вариантами ответа и без своего экрана —
    /// обычное окно.
    #[test]
    fn story_line_goes_to_the_screen_of_its_role() {
        let mut demo = RuiDemo::new();
        let with_role = |role: &str, choices: &[&str]| {
            let mut t = talk(choices);
            t.push(("story.role".to_owned(), Slot::Text(role.to_owned())));
            t
        };
        let shown = |demo: &mut RuiDemo, t: Vec<(String, Slot)>| {
            demo.set_story(Some(t));
            demo.frame([1920.0, 1080.0], None, sound(), None);
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current()
                .to_owned()
        };
        assert_eq!(shown(&mut demo, with_role("say", &[])), "Say");
        // Говорящего в сцене нет — пузырю негде встать, реплика в окне.
        assert_eq!(shown(&mut demo, with_role("bubble", &[])), "Say");
        demo.set_speaker(Some([600.0, 300.0]));
        assert_eq!(shown(&mut demo, with_role("bubble", &[])), "Bubble");
        assert_eq!(shown(&mut demo, with_role("voiceover", &[])), "Voiceover");
        // На пузыре кнопок нет: варианты ответа — в окне.
        assert_eq!(shown(&mut demo, with_role("bubble", &["Да", "Нет"])), "Say");
        assert_eq!(shown(&mut demo, with_role("bubble", &[])), "Bubble");
        // Своей роли в файле нет — обычное окно.
        assert_eq!(shown(&mut demo, with_role("phone", &[])), "Say");
        // История, открытая с пузыря, не закрывается следующим кадром.
        assert_eq!(shown(&mut demo, with_role("bubble", &[])), "Bubble");
        demo.story
            .host
            .as_mut()
            .map(ScreenHost::ui_mut)
            .unwrap()
            .open("History");
        demo.set_story(Some(with_role("bubble", &[])));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        assert_eq!(
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "History"
        );
    }

    /// Журнал заданий и подслушанные реплики — на том же экране, и без разговора.
    #[test]
    fn story_screen_shows_journal_and_overheard_lines() {
        let mut demo = RuiDemo::new();
        let text = |p: &str, t: &str| (p.to_owned(), Slot::Text(t.to_owned()));
        let mut slots: Vec<(String, Slot)> = talk(&[])
            .into_iter()
            .filter(|(p, _)| {
                !matches!(
                    p.as_str(),
                    "story.talking" | "story.heard" | "story.journal" | "story.quests"
                )
            })
            .collect();
        slots.extend([
            ("story.talking".to_owned(), Slot::Flag(false)),
            ("story.heard".to_owned(), Slot::Count(1)),
            text("story.heard.0.name", "Ученик"),
            text("story.heard.0.color", "#81B29A"),
            text("story.heard.0.text", "Мастер, уголь кончился."),
            ("story.journal".to_owned(), Slot::Flag(true)),
            ("story.quests".to_owned(), Slot::Count(1)),
            text("story.quests.0.title", "Меч"),
            text("story.quests.0.text", "Принести кузнецу руду"),
            text("story.quests.0.status", "active"),
            ("story.quests.0.goals".to_owned(), Slot::Count(1)),
            text("story.quests.0.goals.0.text", "Руда"),
            ("story.quests.0.goals.0.done".to_owned(), Slot::Number(1.0)),
            ("story.quests.0.goals.0.need".to_owned(), Slot::Number(3.0)),
        ]);
        demo.set_story(Some(slots));
        assert_eq!(demo.frame([1920.0, 1080.0], None, sound(), None).len(), 1);
        // Разговора нет: из кнопок — только «Закрыть» журнала.
        let names: Vec<String> = story_buttons(&mut demo).into_iter().map(|b| b.0).collect();
        assert_eq!(names, ["Закрыть"]);
        fn texts(el: &reyvec_ui::model::Element, out: &mut Vec<String>) {
            if let reyvec_ui::model::Kind::Text(t) = &el.kind {
                out.push(t.text.clone());
            }
            for c in &el.children {
                texts(c, out);
            }
        }
        let mut words = Vec::new();
        texts(
            demo.story
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .root()
                .unwrap(),
            &mut words,
        );
        let words = words.join("|");
        for part in [
            "Ученик:",
            "Мастер, уголь кончился.",
            "Меч",
            "• Руда: 1 из 3",
        ] {
            assert!(words.contains(part), "нет «{part}» в {words}");
        }
        story_click(&mut demo, "Закрыть");
        assert_eq!(demo.take_requests(), [Request::Story(StoryAction::Journal)]);
    }

    #[test]
    fn story_screen_actions_need_known_names() {
        let mut demo = RuiDemo::new();
        demo.run_story(&[UiAction {
            name: "story_jump".into(),
            args: Vec::new(),
            pos: Default::default(),
        }]);
        assert!(demo.story.error.is_some(), "плашка с подсказкой");
        assert!(demo.take_requests().is_empty());
    }

    #[test]
    fn pause_menu_from_file_asks_the_game() {
        let mut demo = RuiDemo::new();
        assert!(demo.pause_ready(), "ui/pause.rui читается");
        let mut p = pause_data();
        assert_eq!(
            demo.frame([1920.0, 1080.0], None, sound(), Some(&p)).len(),
            1
        );
        let names: Vec<String> = pause_buttons(&mut demo).into_iter().map(|b| b.0).collect();
        assert_eq!(names, ["Продолжить", "Управление", "Выйти из программы"]);
        // Сюжет есть — видны его кнопки.
        p.story = true;
        demo.frame([1920.0, 1080.0], None, sound(), Some(&p));
        assert_eq!(pause_buttons(&mut demo).len(), 5);
        // Стрелка вниз выбирает первую кнопку, Enter нажимает: «Продолжить».
        demo.pause_key(MenuAction::Down);
        demo.pause_key(MenuAction::Select);
        assert_eq!(
            demo.take_requests(),
            [
                Request::Pause(PauseCommand::Resume),
                Request::PauseScreen("Pause")
            ]
        );
        // «Управление»: экран перешёл сам, игра узнаёт об этом.
        demo.pause_key(MenuAction::Down);
        demo.pause_key(MenuAction::Select);
        assert_eq!(demo.take_requests(), [Request::PauseScreen("Controls")]);
        p.screen = "Controls";
        demo.frame([1920.0, 1080.0], None, sound(), Some(&p));
        let s = demo.pause.host.as_ref().map(ScreenHost::ui).unwrap();
        assert_eq!(s.current(), "Controls");
        assert!(s.problem().is_none(), "{:?}", s.problem());
        let buttons = pause_buttons(&mut demo);
        // 9 «Заменить», 9 «Добавить», 2 настройки, 2 внизу.
        assert_eq!(buttons.len(), 9 + 9 + 2 + 2, "{buttons:?}");
        for (name, r) in &buttons {
            assert!(
                r[0] >= 0.0 && r[1] >= 0.0 && r[2] <= 1920.0 && r[3] <= 1080.0,
                "«{name}» за краем окна: {r:?}"
            );
        }
        // Первая кнопка — «Заменить» у «Влево».
        demo.pause_key(MenuAction::Down);
        demo.pause_key(MenuAction::Select);
        assert_eq!(
            demo.take_requests(),
            [
                Request::Pause(PauseCommand::Bind(Action::Left)),
                Request::PauseScreen("Controls")
            ]
        );
        // Esc в игре вернул меню на первый экран: экран файла идёт следом.
        p.screen = "Pause";
        demo.frame([1920.0, 1080.0], None, sound(), Some(&p));
        assert_eq!(
            demo.pause
                .host
                .as_ref()
                .map(ScreenHost::ui)
                .unwrap()
                .current(),
            "Pause"
        );
        // Меню закрыли и открыли из «Управления»: снова с первого экрана.
        p.screen = "Controls";
        demo.frame([1920.0, 1080.0], None, sound(), Some(&p));
        demo.frame([1920.0, 1080.0], None, sound(), None);
        demo.pause
            .host
            .as_mut()
            .map(ScreenHost::ui_mut)
            .unwrap()
            .open("Controls");
        p.screen = "Pause";
        demo.frame([1920.0, 1080.0], None, sound(), Some(&p));
        let s = demo.pause.host.as_ref().map(ScreenHost::ui).unwrap();
        assert_eq!(s.current(), "Pause");
        assert!(!s.can_go_back());
    }

    #[test]
    fn pause_menu_actions_need_known_names() {
        let mut demo = RuiDemo::new();
        let action = |name: &str, arg: &str| UiAction {
            name: name.into(),
            args: vec![Value::Name(arg.into())],
            pos: Default::default(),
        };
        demo.run_pause(&[action("add_key", "grab"), action("next_option", "camera")]);
        let got = demo.take_requests();
        assert_eq!(got[0], Request::Pause(PauseCommand::AddKey(Action::Grab)));
        assert_eq!(got[1], Request::Pause(PauseCommand::NextOption(1)));
        demo.run_pause(&[action("bind", "fly")]);
        assert!(
            demo.pause.error.is_some(),
            "неизвестное действие — плашка ошибки"
        );
    }

    #[test]
    fn built_in_pause_parses_in_both_languages() {
        let mut s = built_in("pause.rui");
        assert!(!s.draw([1920.0, 1080.0]).quads.is_empty());
        s.set_lang("en").expect("английский");
        assert!(s.open("Controls"));
        assert!(!s.draw([1280.0, 720.0]).quads.is_empty());
    }

    #[test]
    fn error_screen_parses_any_message() {
        let src = error_screen("строка 3: \"плохо\" \\ и\nдальше");
        let mut s = UiScreen::parse(&src).expect("плашка ошибки разбирается");
        assert!(!s.draw([1280.0, 720.0]).quads.is_empty());
    }
}
