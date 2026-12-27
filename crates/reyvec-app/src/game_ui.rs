//! Игровой интерфейс (6.10б): здоровье героя, монеты, числа урона над целями и меню
//! паузы с настройкой клавиш. Рисуется через egui поверх кадра, только в сцене с героем.
//!
//! Esc открывает и закрывает меню; пока оно открыто, мир стоит на паузе. В меню
//! «Управление» у каждого действия можно заменить клавишу или добавить ещё одну;
//! настройки сразу сохраняются в файл ([`crate::controls`]).
//!
//! С И.4в меню рисует файл `ui/pause.rui` ([`crate::rui_demo`]): здесь остаётся его
//! состояние ([`GameUi::pause_data`], [`GameUi::pause_command`]), а окно egui — запасное,
//! пока в файле ошибка.

use std::path::PathBuf;
use std::time::Instant;

use egui::{Align2, Color32, FontId, LayerId, Pos2, Rect, RichText, Stroke, Vec2};
use reyvec_scene::game::Action;
use reyvec_scene::{GameEvent, PlayerView};
use winit::keyboard::KeyCode;

use crate::console::{Console, ConsoleView};
use crate::controls::{Controls, Input, MAX_KEYS, MenuAction, OPTIONS, controls_path};
use crate::story_screen::StoryScreen;
use crate::story_window::StoryWindow;
use reyvec_story::bridge::{Action as StoryAction, Slot};

/// Сколько живёт число урона, секунды, и на сколько поднимается (единиц сцены).
/// Сколько секунд видна надпись поверх игры.
const TOAST_LIFE: f32 = 2.5;
const FLOAT_LIFE: f32 = 0.9;
const FLOAT_RISE: f32 = 0.22;
/// Сколько видна надпись «Герой повержен», секунды.
const BANNER_LIFE: f32 = 2.0;

const RED: Color32 = Color32::from_rgb(235, 70, 60);
const GOLD: Color32 = Color32::from_rgb(255, 205, 70);

/// Число над целью: где в сцене, текст, цвет и сколько ему уже секунд.
struct Float {
    at: [f32; 2],
    text: String,
    color: Color32,
    age: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Closed,
    Main,
    Controls,
    /// Ячейки сохранений (Нв.3в): только экраном `ui/pause.rui`, у старого меню их нет.
    SaveGame,
    LoadGame,
    /// Вещи игрока (Жн.6): только экраном `ui/pause.rui`.
    Things,
    /// Карта мира (Жн.8).
    Map,
}

/// Ждём клавишу для действия: заменить его клавиши или добавить ещё одну.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Capture {
    action: Action,
    replace: bool,
}

/// Что нужно окну для кадра интерфейса.
pub(crate) struct GameView {
    pub player: Option<PlayerView>,
    /// Камера: середина и приближение.
    pub center: [f64; 2],
    pub zoom: f64,
    /// Твёрдое сцены (только пока консоль показывает столкновения).
    pub solids: Vec<reyvec_scene::game::Collider>,
    /// Сюжет сцены (Сю.7), если у проекта есть папка `story/`.
    pub story: Option<reyvec_scene::SharedStory>,
}

/// Строка главного меню паузы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MainRow {
    Resume,
    Controls,
    SaveStory,
    LoadStory,
    Quit,
}

impl MainRow {
    fn label(self) -> &'static str {
        match self {
            Self::Resume => "Продолжить",
            Self::Controls => "Управление",
            Self::SaveStory => "Сохранить сюжет",
            Self::LoadStory => "Загрузить сюжет",
            Self::Quit => "Выйти из программы",
        }
    }
}

/// Кнопка меню паузы из файла `ui/pause.rui` (И.4в).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PauseCommand {
    /// Вернуться в игру (`close()`).
    Resume,
    /// Ждать клавишу и заменить ею клавиши действия (`bind(jump)`).
    Bind(Action),
    /// Ждать клавишу и добавить её действию (`add_key(jump)`).
    AddKey(Action),
    /// Следующий вариант настройки поведения номер `i` (`next_option(aim)`).
    NextOption(usize),
    ResetControls,
    SaveStory,
    LoadStory,
}

/// Клавиши одного действия для меню из файла.
pub(crate) struct ActionKeys {
    pub action: Action,
    /// Клавиши текстом, «нет клавиши» или «нажмите клавишу…».
    pub keys: String,
    pub count: usize,
    /// Ждём клавишу для этого действия.
    pub waiting: bool,
}

/// Что меню паузы из файла показывает в кадре.
pub(crate) struct PauseData {
    /// Какой экран файла виден: `Pause` или `Controls`.
    pub screen: &'static str,
    /// У сцены есть сюжет: видны «Сохранить» и «Загрузить сюжет».
    pub story: bool,
    pub story_note: Option<(String, bool)>,
    pub actions: Vec<ActionKeys>,
    /// Выбранный вариант каждой настройки поведения, по порядку [`OPTIONS`].
    pub options: Vec<&'static str>,
    /// Подсказка, пока ждём клавишу.
    pub waiting: Option<String>,
    /// Действия без клавиши через запятую (пусто — таких нет).
    pub unbound: String,
    /// Куда сохранены настройки или что не так; `true` — ошибка.
    pub note: Option<(String, bool)>,
}

pub(crate) struct GameUi {
    controls: Controls,
    path: PathBuf,
    menu: Menu,
    /// Строка меню, выбранная с клавиатуры (6.12).
    selected: usize,
    capture: Option<Capture>,
    floats: Vec<Float>,
    banner: f32,
    coins: u32,
    /// Полоска здоровья из файла `ui/hud.rui` (И.3а) готова: свою не рисовать.
    pub file_hud: bool,
    /// Меню паузы из файла `ui/pause.rui` (И.4в) готово: окно egui не рисовать.
    pub file_menu: bool,
    /// Экран разговора из файла `ui/story.rui` (МС.2) готов: окно egui не рисовать.
    pub file_story: bool,
    /// Запуск с `REYVEC_OLD_STORY=1`: разговор рисует прежнее окно egui.
    old_story: bool,
    /// Строка под настройками: куда сохранено или что не так.
    note: Option<(String, bool)>,
    /// Надпись поверх игры (9.12: «Сохранено»): текст, ошибка ли, сколько ещё видна.
    toast: Option<(String, bool, f32)>,
    quit: bool,
    last: Instant,
    /// Консоль разработчика (6.11).
    pub console: Console,
    /// Окно диалога и журнал (Сю.7).
    story: StoryWindow,
    /// Что разговор показывает экранам интерфейса (МС.2).
    talk: StoryScreen,
    /// Сюжет сцены из последнего кадра.
    host: Option<reyvec_scene::SharedStory>,
}

impl GameUi {
    /// Клавиши из файла настроек рядом с программой.
    pub(crate) fn new() -> Self {
        let path = controls_path();
        Self {
            controls: Controls::load(&path),
            path,
            menu: Menu::Closed,
            selected: 0,
            capture: None,
            floats: Vec::new(),
            banner: 0.0,
            coins: 0,
            file_hud: false,
            file_menu: false,
            file_story: false,
            old_story: std::env::var_os("REYVEC_OLD_STORY").is_some_and(|v| v == "1"),
            note: None,
            toast: None,
            quit: false,
            last: crate::clock::now(),
            console: Console::new(),
            story: StoryWindow::new(),
            talk: StoryScreen::typing(),
            host: None,
        }
    }

    /// Показать надпись поверх игры на пару секунд (9.12).
    pub(crate) fn toast(&mut self, text: &str, error: bool) {
        self.toast = Some((text.to_owned(), error, TOAST_LIFE));
    }

    /// Строки главного меню: сохранение сюжета — только если сюжет есть.
    fn main_rows(&self) -> Vec<MainRow> {
        let mut rows = vec![MainRow::Resume, MainRow::Controls];
        if self.host.is_some() {
            rows.extend([MainRow::SaveStory, MainRow::LoadStory]);
        }
        rows.push(MainRow::Quit);
        rows
    }

    /// Нажатие в игре для сюжета (Сю.7): ответ в разговоре, журнал. `true` — забрано.
    pub(crate) fn story_key(&mut self, input: Input, down: bool) -> bool {
        match &self.host {
            Some(h) if !self.menu_open() && !self.console.is_open() => {
                let h = h.clone();
                self.story.key(&h, &mut self.talk, input, down)
            }
            _ => false,
        }
    }

    /// Разговор показывает экран `ui/story.rui`, а не окно egui.
    fn story_on_screen(&self) -> bool {
        self.file_story && !self.old_story
    }

    /// Ключи `story.*` для экрана разговора (МС.2); `None` — разговора на экране нет
    /// (его нет, открыто меню или разговор рисует прежнее окно).
    pub(crate) fn story_slots(&self) -> Option<Vec<(String, Slot)>> {
        (self.host.is_some() && self.talk.visible() && self.story_on_screen() && !self.menu_open())
            .then(|| self.talk.slots())
    }

    /// Кто говорит реплику на экране (МС.4): игра ищет его предмет в сцене.
    pub(crate) fn story_speaker(&self) -> Option<&crate::story_screen::Speaker> {
        self.talk.speaker()
    }

    /// Звучит ли ещё голос реплики (Зв.5): «Авто» разговора ждёт его конца.
    pub(crate) fn set_voice_playing(&mut self, on: bool) {
        self.talk.set_voice_playing(on);
    }

    /// Голос реплики на экране (Зв.5): номер и файл от папки проекта.
    pub(crate) fn story_voice(&self) -> (u64, &str) {
        self.talk.voice()
    }

    /// Музыка сцены новеллы (Нв.1), пока идёт разговор с кадром; пусто — нет своей.
    /// Для ячейки сохранения (Нв.3в): реплика на экране и кадр новеллы — фон и портреты
    /// слева, в середине, справа (полные пути; пусто — нет).
    pub(crate) fn story_for_slot(&self) -> (String, String, [String; 3]) {
        if self.host.is_none() || !self.talk.talking() {
            return Default::default();
        }
        let t = |k: &str| self.talk.text_of(k);
        (
            t("story.say.text"),
            t("story.scene.picture"),
            [
                t("story.scene.left.picture"),
                t("story.scene.center.picture"),
                t("story.scene.right.picture"),
            ],
        )
    }

    /// Живой фон кадра новеллы (Нв.6): сцена от папки проекта.
    /// Сцена, которую сюжет хочет видеть миром: игровая вставка (Нв.8) или живой фон
    /// кадра (Нв.6).
    pub(crate) fn story_live_scene(&self) -> Option<String> {
        let host = self.host.as_ref()?;
        if let Some(play) = reyvec_script::lock_story(host).play.clone() {
            return Some(play);
        }
        self.talk.live_scene().map(str::to_owned)
    }

    /// Язык сюжета вслед за языком интерфейса (Нв.10): реплики и варианты — из
    /// `story/lang/<код>.rlang`, пусто — основной текст. Языка, которого у сюжета нет,
    /// не ставим: реплики остаются основными.
    pub(crate) fn set_story_lang(&mut self, code: &str) {
        let Some(host) = self.host.as_ref() else {
            return;
        };
        let mut h = reyvec_script::lock_story(host);
        let want = if code.is_empty() || h.story.lang.contains_key(code) {
            code
        } else {
            ""
        };
        if h.state.lang != want {
            tracing::info!("сюжет: язык «{want}»");
            h.state.lang = want.to_owned();
        }
    }

    /// Идёт ли разговор сюжета (Нв.6: его конец у новеллы открывает главное меню).
    pub(crate) fn story_busy(&self) -> bool {
        self.host
            .as_ref()
            .is_some_and(|h| reyvec_script::lock_story(h).busy())
    }

    /// Открытое прошлых игр (Нв.5) из файла.
    pub(crate) fn set_unlocked(&mut self, u: reyvec_story::extras::Unlocked) {
        self.talk.set_unlocked(u);
    }

    /// Открылось новое (Нв.5): что открыто теперь.
    pub(crate) fn take_unlocked(&mut self) -> Option<reyvec_story::extras::Unlocked> {
        self.talk.take_unlocked()
    }

    /// Что есть в истории и что игрок открыл (Нв.5); `None` — сюжета нет.
    pub(crate) fn extras(
        &self,
    ) -> Option<(reyvec_story::extras::Extras, reyvec_story::extras::Unlocked)> {
        let h = self.host.as_ref()?;
        let h = reyvec_script::lock_story(h);
        let mut x = reyvec_story::extras::Extras::of(&h.story);
        x.translate(&h.story, &h.state);
        Some((x, self.talk.unlocked().clone()))
    }

    pub(crate) fn story_music(&self) -> &str {
        if self.host.is_some() {
            self.talk.music()
        } else {
            ""
        }
    }

    /// Кнопка экрана разговора: «дальше», выбор, пропуск, авто, журнал.
    /// Своя реплика игрока в живом разговоре (Рч.2).
    pub(crate) fn story_say(&mut self, text: &str) {
        if let Some(h) = self.host.clone() {
            self.talk.say(&h, text);
        }
    }

    pub(crate) fn story_action(&mut self, action: StoryAction) {
        if action == StoryAction::Journal {
            self.story.journal = !self.story.journal;
            return;
        }
        if let Some(h) = self.host.clone() {
            self.talk.act(&h, action);
        }
    }

    /// Сколько монет подобрано в этой сцене.
    pub(crate) fn coins(&self) -> u32 {
        self.coins
    }

    /// Новая игра (Пр.4) — монеты с нуля; загрузка игры (Пр.5) — сколько было.
    pub(crate) fn set_coins(&mut self, coins: u32) {
        self.coins = coins;
    }

    /// Привязки и поведение управления.
    pub(crate) fn controls(&self) -> &Controls {
        &self.controls
    }

    /// Привязки для правки (свои действия игры, 9.13в).
    pub(crate) fn controls_mut(&mut self) -> &mut Controls {
        &mut self.controls
    }

    pub(crate) fn menu_open(&self) -> bool {
        self.menu != Menu::Closed
    }

    /// Esc: назад по меню, из игры — открыть меню.
    pub(crate) fn escape(&mut self) {
        self.menu = match self.menu {
            Menu::Closed => Menu::Main,
            Menu::Main => Menu::Closed,
            Menu::Controls | Menu::SaveGame | Menu::LoadGame | Menu::Things | Menu::Map => {
                Menu::Main
            }
        };
        self.selected = 0;
        self.capture = None;
    }

    /// Сколько строк в меню (для выбора с клавиатуры).
    fn rows(&self) -> usize {
        match self.menu {
            Menu::Closed => 0,
            Menu::Main => self.main_rows().len(),
            // Действия, настройки поведения, «По умолчанию», «Назад».
            Menu::Controls => Action::ALL.len() + OPTIONS.len() + 2,
            Menu::SaveGame | Menu::LoadGame | Menu::Things | Menu::Map => 0,
        }
    }

    /// Клавиша меню: вверх и вниз по строкам, выбрать, назад.
    pub(crate) fn menu_key(&mut self, key: MenuAction) {
        let n = self.rows().max(1);
        match key {
            MenuAction::Up => self.selected = (self.selected + n - 1) % n,
            MenuAction::Down => self.selected = (self.selected + 1) % n,
            MenuAction::Back => self.escape(),
            MenuAction::Select => self.select(self.selected),
        }
    }

    /// Нажата строка меню `row` (мышью или клавишей выбора).
    fn select(&mut self, row: usize) {
        match self.menu {
            Menu::Closed => {}
            Menu::Main => match self.main_rows().get(row).copied() {
                Some(MainRow::Resume) => self.menu = Menu::Closed,
                Some(MainRow::Controls) => {
                    self.menu = Menu::Controls;
                    self.selected = 0;
                    self.note = None;
                }
                Some(MainRow::SaveStory) => {
                    if let Some(h) = self.host.clone() {
                        self.story.save(&h);
                    }
                }
                Some(MainRow::LoadStory) => {
                    if let Some(h) = self.host.clone() {
                        self.story.load(&h);
                        self.talk.clear();
                    }
                }
                Some(MainRow::Quit) | None => self.quit = true,
            },
            Menu::SaveGame | Menu::LoadGame | Menu::Things | Menu::Map => {}
            Menu::Controls => {
                let actions = Action::ALL.len();
                if row < actions {
                    self.capture = Some(Capture {
                        action: Action::ALL[row],
                        replace: true,
                    });
                } else if row < actions + OPTIONS.len() {
                    let i = row - actions;
                    let next = (self.controls.option(i) + 1) % OPTIONS[i].choices.len();
                    self.controls.set_option(i, next);
                    self.save();
                } else if row == actions + OPTIONS.len() {
                    self.controls.reset_keys();
                    self.capture = None;
                    self.save();
                } else {
                    self.menu = Menu::Main;
                    self.selected = 1;
                    self.capture = None;
                }
            }
        }
    }

    /// Меню ждёт клавишу для назначения.
    pub(crate) fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Нажатая клавиша, пока меню ждёт её. Esc — отмена.
    #[cfg(test)]
    pub(crate) fn capture_key(&mut self, code: KeyCode) {
        self.capture_input(Input::Key(code));
    }

    /// Нажатая клавиша, кнопка мыши или щелчок колеса, пока меню ждёт назначения.
    pub(crate) fn capture_input(&mut self, input: Input) {
        let Some(c) = self.capture.take() else {
            return;
        };
        if input == Input::Key(KeyCode::Escape) {
            return;
        }
        if self.controls.bind(c.action, input, c.replace) {
            self.save();
        } else {
            self.note = Some(("Эту клавишу назначить нельзя".into(), true));
        }
    }

    /// Нажали «Выйти» в меню.
    pub(crate) fn take_quit(&mut self) -> bool {
        std::mem::take(&mut self.quit)
    }

    /// Событие игры: число урона, монета, надпись.
    pub(crate) fn on_event(&mut self, event: &GameEvent) {
        self.console.on_event(event);
        match *event {
            GameEvent::Damage { at, amount, left } => self.floats.push(Float {
                at,
                text: if left == 0 {
                    format!("−{amount}  разбит!")
                } else {
                    format!("−{amount}")
                },
                color: Color32::WHITE,
                age: 0.0,
            }),
            GameEvent::Hurt { at, amount, .. } => self.floats.push(Float {
                at: [at[0], at[1] + 0.2],
                text: format!("−{amount}"),
                color: RED,
                age: 0.0,
            }),
            GameEvent::Died { .. } => self.banner = BANNER_LIFE,
            GameEvent::Pickup { at } => {
                self.coins += 1;
                self.floats.push(Float {
                    at: [at[0], at[1] + 0.08],
                    text: "+1".into(),
                    color: GOLD,
                    age: 0.0,
                });
            }
            _ => {}
        }
    }

    fn save(&mut self) {
        self.note = Some(match self.controls.save(&self.path) {
            Ok(()) => (format!("Сохранено: {}", self.path.display()), false),
            Err(e) => (format!("Не сохранить {}: {e}", self.path.display()), true),
        });
    }

    /// Рисует интерфейс кадра.
    pub(crate) fn draw(&mut self, ctx: &egui::Context, view: &GameView) {
        let now = crate::clock::now();
        // На паузе числа не летят и надпись не гаснет.
        let dt = if self.menu_open() {
            0.0
        } else {
            now.duration_since(self.last).as_secs_f32().min(0.1)
        };
        self.last = now;
        for f in &mut self.floats {
            f.age += dt;
        }
        self.floats.retain(|f| f.age < FLOAT_LIFE);
        self.banner = (self.banner - dt).max(0.0);
        if let Some(t) = &mut self.toast {
            t.2 -= dt;
        }
        self.toast.take_if(|t| t.2 <= 0.0);

        let screen = ctx.content_rect();
        let painter = ctx.layer_painter(LayerId::background());
        if let Some(p) = &view.player
            && !self.file_hud
        {
            hud(&painter, screen, p, self.coins);
        }
        let project = |at: [f32; 2]| {
            let h = screen.height();
            let sx = (f64::from(at[0]) - view.center[0]) * view.zoom;
            let sy = (f64::from(at[1]) - view.center[1]) * view.zoom;
            Pos2::new(
                screen.center().x + sx as f32 * h * 0.5,
                screen.center().y - sy as f32 * h * 0.5,
            )
        };
        for f in &self.floats {
            let k = f.age / FLOAT_LIFE;
            let pos = project([f.at[0], f.at[1] + FLOAT_RISE * (1.0 - (1.0 - k).powi(2))]);
            let alpha = ((1.0 - k) / 0.45).min(1.0);
            let size = 24.0 + 8.0 * (1.0 - (k * 5.0).min(1.0));
            outlined(&painter, pos, &f.text, size, f.color.gamma_multiply(alpha));
        }
        if self.banner > 0.0 {
            let alpha = (self.banner / 0.5).min(1.0);
            outlined(
                &painter,
                screen.center() - Vec2::new(0.0, screen.height() * 0.2),
                "Герой повержен",
                44.0,
                RED.gamma_multiply(alpha),
            );
        }
        if let Some((text, error, left)) = &self.toast {
            let alpha = (left / 0.5).min(1.0);
            let color = if *error {
                RED
            } else {
                Color32::from_rgb(230, 240, 255)
            };
            outlined(
                &painter,
                screen.center_top() + Vec2::new(0.0, screen.height() * 0.08),
                text,
                28.0,
                color.gamma_multiply(alpha),
            );
        }
        self.host.clone_from(&view.story);
        match &view.story {
            Some(h) => {
                self.talk.set_journal(self.story.journal);
                self.talk.sync(h);
                // Экран `ui/story.rui` показывает и реплику, и журнал, и подслушанное:
                // окно egui рисует их, только когда экрана нет.
                if !self.menu_open() && !self.story_on_screen() {
                    self.story.draw(ctx, h, &mut self.talk, true);
                }
            }
            None => self.talk.clear(),
        }
        self.console.draw(
            ctx,
            &ConsoleView {
                center: view.center,
                zoom: view.zoom,
                player: view.player.as_ref(),
                solids: &view.solids,
            },
        );
        if self.menu_open() && !self.file_menu {
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(150));
            self.menu_window(ctx);
        }
    }

    /// Экран файла `ui/pause.rui`, который сейчас должен быть виден (И.4в).
    pub(crate) fn menu_screen(&self) -> Option<&'static str> {
        match self.menu {
            Menu::Closed => None,
            Menu::Main => Some("Pause"),
            Menu::Controls => Some("Controls"),
            Menu::SaveGame => Some("SaveGame"),
            Menu::Things => Some("Things"),
            Menu::Map => Some("Map"),
            Menu::LoadGame => Some("LoadGame"),
        }
    }

    /// Экран меню сменили кнопкой (`open(Controls)`, `back()`).
    /// Закрытое меню так не открыть: после «Продолжить» экран тоже называет свою страницу.
    pub(crate) fn set_menu_screen(&mut self, name: &str) {
        let menu = match name {
            "Pause" => Menu::Main,
            "Controls" => Menu::Controls,
            "SaveGame" => Menu::SaveGame,
            "Things" => Menu::Things,
            "Map" => Menu::Map,
            "LoadGame" => Menu::LoadGame,
            _ => return,
        };
        if self.menu_open() && menu != self.menu {
            self.menu = menu;
            self.selected = 0;
            self.capture = None;
            self.note = None;
        }
    }

    /// Кнопка меню паузы из файла (И.4в).
    pub(crate) fn pause_command(&mut self, cmd: PauseCommand) {
        match cmd {
            PauseCommand::Resume => {
                self.menu = Menu::Closed;
                self.capture = None;
            }
            PauseCommand::Bind(action) => {
                self.capture = Some(Capture {
                    action,
                    replace: true,
                });
            }
            PauseCommand::AddKey(action) => {
                if self.controls.inputs(action).len() < MAX_KEYS {
                    self.capture = Some(Capture {
                        action,
                        replace: false,
                    });
                }
            }
            PauseCommand::NextOption(i) => {
                if let Some(o) = OPTIONS.get(i) {
                    let next = (self.controls.option(i) + 1) % o.choices.len();
                    self.controls.set_option(i, next);
                    self.save();
                }
            }
            PauseCommand::ResetControls => {
                self.controls.reset_keys();
                self.capture = None;
                self.save();
            }
            PauseCommand::SaveStory => {
                if let Some(h) = self.host.clone() {
                    self.story.save(&h);
                }
            }
            PauseCommand::LoadStory => {
                if let Some(h) = self.host.clone() {
                    self.story.load(&h);
                    self.talk.clear();
                }
            }
        }
    }

    /// Скорость печати реплик по буквам (ТК.6) — из «Настроек» игрока.
    /// Настройки новеллы из «Настроек» (Нв.3г): пропускать и непрочитанное, пауза «Авто».
    pub(crate) fn set_story_prefs(&mut self, skip_all: bool, auto_seconds: f32) {
        self.talk.set_prefs(skip_all, auto_seconds);
    }

    pub(crate) fn set_text_speed(&mut self, letters_per_second: f32) {
        self.talk.set_type_speed(letters_per_second);
    }

    /// Названия клавиш действий для `{key=…}` в текстах экранов (ТК.5): действие по
    /// имени из настроек (`прыжок`) и по-английски (`jump`), свои действия игры — по
    /// своему имени; значение — первая привязка («Пробел»).
    pub(crate) fn key_names(&self) -> std::collections::BTreeMap<String, String> {
        let mut out = std::collections::BTreeMap::new();
        for a in Action::ALL {
            if let Some(label) = self.controls.inputs(a).iter().find_map(|k| k.label()) {
                out.insert(a.key().to_owned(), label.to_owned());
                out.insert(format!("{a:?}").to_lowercase(), label.to_owned());
            }
        }
        for (name, inputs) in self.controls.own_actions() {
            if let Some(label) = inputs.iter().find_map(|k| k.label()) {
                out.insert(name.clone(), label.to_owned());
            }
        }
        out
    }

    /// Имена действия, которому назначен источник `input` (Вз.3, для `.hotkey`): как у
    /// [`Self::key_names`] — из настроек (`прыжок`), по-английски (`jump`) и свои.
    pub(crate) fn action_names_of(&self, input: Input) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(a) = self.controls.action_of(input) {
            out.push(a.key().to_owned());
            out.push(format!("{a:?}").to_lowercase());
        }
        for (name, inputs) in self.controls.own_actions() {
            if inputs.contains(&input) {
                out.push(name.clone());
            }
        }
        out
    }

    /// Что показывает меню паузы из файла: клавиши, настройки, строки под ними.
    pub(crate) fn pause_data(&self) -> PauseData {
        let actions = Action::ALL
            .into_iter()
            .map(|a| {
                let inputs = self.controls.inputs(a);
                let waiting = self.capture.is_some_and(|c| c.action == a);
                let keys = if waiting {
                    "нажмите клавишу или кнопку мыши…".to_owned()
                } else if inputs.is_empty() {
                    "нет клавиши".to_owned()
                } else {
                    let names: Vec<&str> = inputs.iter().filter_map(|k| k.label()).collect();
                    names.join("  /  ")
                };
                ActionKeys {
                    action: a,
                    keys,
                    count: inputs.len(),
                    waiting,
                }
            })
            .collect();
        let options = OPTIONS
            .iter()
            .enumerate()
            .map(|(i, o)| o.choices[self.controls.option(i)].label)
            .collect();
        let unbound: Vec<&str> = self.controls.unbound().iter().map(|a| a.label()).collect();
        PauseData {
            screen: self.menu_screen().unwrap_or("Pause"),
            story: self.host.is_some(),
            story_note: self.story.note.clone(),
            actions,
            options,
            waiting: self.capture.map(|c| {
                format!(
                    "Нажмите клавишу или кнопку мыши для «{}». Esc — отмена.",
                    c.action.label()
                )
            }),
            unbound: unbound.join(", "),
            note: self.note.clone(),
        }
    }

    fn menu_window(&mut self, ctx: &egui::Context) {
        egui::Window::new("Пауза")
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| match self.menu {
                Menu::Main
                | Menu::Closed
                | Menu::SaveGame
                | Menu::LoadGame
                | Menu::Things
                | Menu::Map => self.main_menu(ui),
                Menu::Controls => self.controls_menu(ui),
            });
    }

    fn main_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(260.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("Пауза").size(28.0).strong());
            ui.add_space(12.0);
            let selected = self.selected;
            let big = |t: &str, row: usize| {
                egui::Button::new(RichText::new(t).size(18.0))
                    .min_size([220.0, 36.0].into())
                    .selected(row == selected)
            };
            let mut clicked = None;
            for (row, item) in self.main_rows().into_iter().enumerate() {
                if ui.add(big(item.label(), row)).clicked() {
                    clicked = Some(row);
                }
            }
            if let Some(row) = clicked {
                self.select(row);
            }
            if let Some((text, bad)) = &self.story.note {
                ui.add_space(6.0);
                let color = if *bad {
                    RED
                } else {
                    ui.visuals().weak_text_color()
                };
                ui.label(RichText::new(text).small().color(color));
            }
            ui.add_space(8.0);
            ui.label(RichText::new("Esc — вернуться в игру, ↑ ↓ и Enter — выбор").weak());
        });
    }

    fn controls_menu(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Управление").size(24.0).strong());
        ui.add_space(8.0);
        egui::Grid::new("клавиши")
            .num_columns(4)
            .spacing([16.0, 8.0])
            .show(ui, |ui| {
                for (row, a) in Action::ALL.into_iter().enumerate() {
                    let mut name = RichText::new(a.label()).size(17.0);
                    if row == self.selected {
                        name = name.color(GOLD).strong();
                    }
                    ui.label(name);
                    let keys = self.controls.inputs(a);
                    let waiting = self.capture.filter(|c| c.action == a);
                    if waiting.is_some() {
                        ui.label(
                            RichText::new("нажмите клавишу или кнопку мыши…")
                                .color(GOLD)
                                .size(17.0),
                        );
                    } else if keys.is_empty() {
                        ui.label(RichText::new("нет клавиши").color(RED).size(17.0));
                    } else {
                        let names: Vec<&str> = keys.iter().filter_map(|k| k.label()).collect();
                        ui.label(RichText::new(names.join("  /  ")).size(17.0));
                    }
                    if ui.button("Заменить").clicked() {
                        self.capture = Some(Capture {
                            action: a,
                            replace: true,
                        });
                    }
                    let full = keys.len() >= MAX_KEYS;
                    if ui
                        .add_enabled(!full, egui::Button::new("Добавить"))
                        .clicked()
                    {
                        self.capture = Some(Capture {
                            action: a,
                            replace: false,
                        });
                    }
                    ui.end_row();
                }
            });
        ui.add_space(10.0);
        ui.label(RichText::new("Поведение").size(20.0).strong());
        egui::Grid::new("поведение")
            .num_columns(2)
            .spacing([16.0, 6.0])
            .show(ui, |ui| {
                for (i, o) in OPTIONS.iter().enumerate() {
                    let row = Action::ALL.len() + i;
                    let mut name = RichText::new(o.label).size(17.0);
                    if row == self.selected {
                        name = name.color(GOLD).strong();
                    }
                    ui.label(name).on_hover_text(o.hint);
                    let mut choice = self.controls.option(i);
                    egui::ComboBox::from_id_salt(o.file)
                        .selected_text(o.choices[choice].label)
                        .show_ui(ui, |ui| {
                            for (c, ch) in o.choices.iter().enumerate() {
                                ui.selectable_value(&mut choice, c, ch.label);
                            }
                        });
                    if choice != self.controls.option(i) {
                        self.controls.set_option(i, choice);
                        self.save();
                    }
                    ui.end_row();
                }
            });
        ui.add_space(6.0);
        if let Some(c) = self.capture {
            ui.label(
                RichText::new(format!(
                    "Нажмите клавишу или кнопку мыши для «{}». Esc — отмена.",
                    c.action.label()
                ))
                .color(GOLD),
            );
        }
        let unbound = self.controls.unbound();
        if !unbound.is_empty() {
            let names: Vec<&str> = unbound.iter().map(|a| a.label()).collect();
            ui.label(RichText::new(format!("Без клавиши: {}", names.join(", "))).color(RED));
        }
        ui.label(
            RichText::new(
                "Геймпад: стик или крестовина — бег, A (крест) — прыжок, \
                 X (квадрат) или курок — рывок, Y (треугольник) — удар. \
                 Настройка кнопок геймпада — позже.",
            )
            .weak(),
        );
        if let Some((text, bad)) = &self.note {
            let t = RichText::new(text.as_str()).small();
            ui.label(if *bad { t.color(RED) } else { t.weak() });
        }
        ui.add_space(6.0);
        let base = Action::ALL.len() + OPTIONS.len();
        let selected = self.selected;
        let mut clicked = None;
        ui.horizontal(|ui| {
            for (k, text) in ["По умолчанию", "Назад"].into_iter().enumerate() {
                if ui
                    .add(egui::Button::new(text).selected(selected == base + k))
                    .clicked()
                {
                    clicked = Some(base + k);
                }
            }
        });
        if let Some(row) = clicked {
            self.select(row);
        }
    }
}

/// Здоровье сверху посередине: сердечки-плашки, под ними монеты.
fn hud(painter: &egui::Painter, screen: Rect, p: &PlayerView, coins: u32) {
    let n = p.max_hp.max(1) as f32;
    let (w, gap, h) = (28.0, 6.0, 18.0);
    let total = n * w + (n - 1.0) * gap;
    let left = screen.center().x - total * 0.5;
    let top = screen.top() + 16.0;
    painter.rect_filled(
        Rect::from_min_size(
            Pos2::new(left - 10.0, top - 8.0),
            Vec2::new(total + 20.0, h + 42.0),
        ),
        8.0,
        Color32::from_black_alpha(110),
    );
    // Неуязвимый — плашки мигают вместе с героем.
    let blink = p.invulnerable;
    for i in 0..p.max_hp {
        let r = Rect::from_min_size(Pos2::new(left + i as f32 * (w + gap), top), Vec2::new(w, h));
        if i < p.hp {
            let c = if blink {
                Color32::from_rgb(255, 140, 120)
            } else {
                RED
            };
            painter.rect_filled(r, 5.0, c);
        } else {
            painter.rect_stroke(
                r,
                5.0,
                Stroke::new(2.0, Color32::from_gray(120)),
                egui::StrokeKind::Inside,
            );
        }
    }
    let line = top + h + 14.0;
    painter.circle_filled(Pos2::new(screen.center().x - 34.0, line), 7.0, GOLD);
    painter.text(
        Pos2::new(screen.center().x - 22.0, line),
        Align2::LEFT_CENTER,
        format!("Монеты: {coins}"),
        FontId::proportional(16.0),
        Color32::WHITE,
    );
}

/// Текст с тёмной обводкой: читается на любом фоне.
fn outlined(painter: &egui::Painter, pos: Pos2, text: &str, size: f32, color: Color32) {
    let font = FontId::proportional(size);
    let shadow = Color32::from_black_alpha(color.a());
    for d in [[-2.0, 0.0], [2.0, 0.0], [0.0, -2.0], [0.0, 2.0]] {
        painter.text(
            pos + Vec2::new(d[0], d[1]),
            Align2::CENTER_CENTER,
            text,
            font.clone(),
            shadow,
        );
    }
    painter.text(pos, Align2::CENTER_CENTER, text, font, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Route, schemes};

    fn ui() -> GameUi {
        GameUi {
            controls: Controls::default(),
            path: std::env::temp_dir().join("reyvec-test-controls.ron"),
            menu: Menu::Closed,
            selected: 0,
            capture: None,
            floats: Vec::new(),
            banner: 0.0,
            coins: 0,
            file_hud: false,
            file_menu: false,
            file_story: false,
            old_story: false,
            note: None,
            toast: None,
            quit: false,
            last: Instant::now(),
            console: Console::new(),
            story: StoryWindow::at(std::env::temp_dir().join("reyvec-test-story.ron")),
            talk: StoryScreen::typing(),
            host: None,
        }
    }

    #[test]
    fn escape_walks_the_menu_and_menu_blocks_game_keys() {
        let mut g = ui();
        let space = Input::Key(KeyCode::Space);
        let route = |g: &GameUi| {
            g.controls
                .route(&schemes(true, g.menu_open(), false), space)
        };
        assert_eq!(route(&g), Route::Game(Action::Jump));
        g.escape();
        assert!(g.menu_open());
        assert_eq!(
            route(&g),
            Route::Menu(MenuAction::Select),
            "в меню клавиши не идут в игру"
        );
        g.menu = Menu::Controls;
        g.escape();
        assert_eq!(g.menu, Menu::Main);
        g.escape();
        assert!(!g.menu_open());
    }

    #[test]
    fn pause_menu_from_file_drives_the_same_state() {
        let mut g = ui();
        g.escape();
        assert_eq!(g.menu_screen(), Some("Pause"));
        g.set_menu_screen("Controls");
        assert_eq!(g.pause_data().screen, "Controls");
        let names = g.key_names();
        assert_eq!(names.get("прыжок").map(String::as_str), Some("Пробел"));
        assert_eq!(names.get("jump"), names.get("прыжок"));
        // «Заменить» у прыжка: меню ждёт клавишу, строка прыжка это показывает.
        g.pause_command(PauseCommand::Bind(Action::Jump));
        assert!(g.capturing());
        let d = g.pause_data();
        let jump = d.actions.iter().find(|a| a.action == Action::Jump).unwrap();
        assert!(jump.waiting && jump.keys.starts_with("нажмите"));
        assert!(d.waiting.is_some_and(|w| w.contains("Прыжок")));
        g.capture_key(KeyCode::KeyK);
        assert_eq!(g.controls().action(KeyCode::KeyK), Some(Action::Jump));
        // Настройка поведения листается по кругу.
        let before = g.pause_data().options[1];
        g.pause_command(PauseCommand::NextOption(1));
        assert_ne!(g.pause_data().options[1], before);
        g.pause_command(PauseCommand::ResetControls);
        assert_eq!(g.pause_data().options[1], before);
        // «Назад» в файле ведёт на первый экран, «Продолжить» — в игру.
        g.set_menu_screen("Pause");
        assert_eq!(g.menu_screen(), Some("Pause"));
        g.pause_command(PauseCommand::Resume);
        assert!(!g.menu_open());
        // Следом экран говорит, какая его страница открыта: закрытое меню это не открывает.
        g.set_menu_screen("Pause");
        assert!(!g.menu_open(), "«Продолжить» закрывает меню насовсем");
    }

    #[test]
    fn capture_binds_the_next_key_and_escape_cancels() {
        let mut g = ui();
        g.capture = Some(Capture {
            action: Action::Jump,
            replace: true,
        });
        assert!(g.capturing());
        g.capture_key(KeyCode::Escape);
        assert!(!g.capturing());
        assert_eq!(g.controls.keys(Action::Jump), &[KeyCode::Space]);
        g.capture = Some(Capture {
            action: Action::Jump,
            replace: true,
        });
        g.capture_key(KeyCode::KeyW);
        assert_eq!(g.controls.keys(Action::Jump), &[KeyCode::KeyW]);
        let _ = std::fs::remove_file(&g.path);
    }

    #[test]
    fn menu_works_from_the_keyboard_and_binds_the_mouse() {
        use crate::controls::{MouseKey, Wheel};
        let mut g = ui();
        g.escape();
        assert_eq!(g.menu, Menu::Main);
        // Вверх с первой строки — на последнюю («Выйти»), вниз — снова на первую.
        g.menu_key(MenuAction::Up);
        assert_eq!(g.selected, 2);
        g.menu_key(MenuAction::Down);
        g.menu_key(MenuAction::Down);
        g.menu_key(MenuAction::Select);
        assert_eq!(g.menu, Menu::Controls);
        assert_eq!(g.selected, 0);
        // Выбор строки действия — ждём клавишу или кнопку мыши.
        g.menu_key(MenuAction::Down);
        g.menu_key(MenuAction::Select);
        assert!(g.capturing());
        g.capture_input(Input::Mouse(MouseKey::Back));
        assert_eq!(
            g.controls.inputs(Action::Right),
            &[Input::Mouse(MouseKey::Back)]
        );
        g.capture = Some(Capture {
            action: Action::Jump,
            replace: false,
        });
        g.capture_input(Input::Wheel(Wheel::Down));
        assert_eq!(
            g.controls.action_of(Input::Wheel(Wheel::Down)),
            Some(Action::Jump)
        );
        // Строка настройки поведения: выбор переключает вариант.
        g.selected = Action::ALL.len();
        g.menu_key(MenuAction::Select);
        assert!(!g.controls.attack_toward_cursor());
        // «По умолчанию» и «Назад».
        g.selected = Action::ALL.len() + OPTIONS.len();
        g.menu_key(MenuAction::Select);
        assert_eq!(g.controls, Controls::default());
        g.menu_key(MenuAction::Down);
        g.menu_key(MenuAction::Select);
        assert_eq!(g.menu, Menu::Main);
        g.menu_key(MenuAction::Back);
        assert!(!g.menu_open());
        let _ = std::fs::remove_file(&g.path);
    }

    #[test]
    fn events_make_numbers_coins_and_banner() {
        let mut g = ui();
        g.on_event(&GameEvent::Damage {
            at: [0.0, 0.0],
            amount: 1,
            left: 0,
        });
        g.on_event(&GameEvent::Pickup { at: [0.0, 0.0] });
        g.on_event(&GameEvent::Died { at: [0.0, 0.0] });
        assert_eq!(g.floats.len(), 2);
        assert!(g.floats[0].text.contains("разбит"));
        assert_eq!(g.coins, 1);
        assert!(g.banner > 0.0);
    }

    #[test]
    fn draws_hud_numbers_and_both_menus_without_a_window() {
        let _turn = crate::console::DRAWING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut g = ui();
        g.on_event(&GameEvent::Hurt {
            at: [0.1, 0.0],
            amount: 1,
            dir: 1.0,
        });
        let view = GameView {
            player: Some(PlayerView {
                hp: 3,
                max_hp: 5,
                ..Default::default()
            }),
            center: [0.0, 0.0],
            zoom: 1.0,
            solids: Vec::new(),
            story: None,
        };
        let ctx = egui::Context::default();
        for menu in [Menu::Closed, Menu::Main, Menu::Controls] {
            g.menu = menu;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| g.draw(ui.ctx(), &view));
            assert!(!out.shapes.is_empty(), "{menu:?}");
            out.textures_delta.clear();
        }
    }
}
