//! Мост «диалог → интерфейс» (шаг МС.1, план «Мост диалог → интерфейс»).
//!
//! Сюжет не рисует окна сам. Он выкладывает идущий разговор ключами `story.*`, а экраны
//! интерфейса (`.rui`) показывают их, как любые данные игры: `Text(story.say.text)`,
//! `repeat story.choices { … }`. Какой экран берёт реплику, решает **роль**: у экрана
//! `role(say)`, `role(choice)`, `role(bubble)` или своя, например `role(phone)`, а у
//! реплики — вид (окно, пузырь, голос) или свой экран в настройках.
//!
//! Здесь только модель: [`Stage`] запоминает, что сейчас на экране, и отдаёт пары
//! «ключ → значение» ([`Stage::slots`]). Хозяин игры перекладывает их в экран; сюжет не
//! знает об интерфейсе (карта слоёв). Список ключей [`KEYS`] — единственное место, где
//! они перечислены: по нему же редактор проверяет экраны и подсказывает имена.
//!
//! Старые ключи `game.story.on`, `game.story.note`, `game.story.bad` — это другое:
//! сохранение сюжета в меню паузы. Они остаются как есть.

use crate::format::{LineSettings, Shot, Spot, View};
use crate::play::Shown;
use crate::typing::{self, Timeline};

/// С чего начинаются ключи разговора.
pub const ROOT: &str = "story";

/// Сколько последних реплик помнит история (`story.history`).
pub const HISTORY_MAX: usize = 200;

/// Что лежит по ключу.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Number,
    /// Да или нет.
    Flag,
    /// Список: по ключу — сколько элементов (`story.choices.count`), поля элементов —
    /// `story.choices.0.text`, `story.choices.1.text`…
    Count,
}

/// Ключ разговора в списке [`KEYS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Путь; `N` — номер элемента списка.
    pub path: &'static str,
    pub kind: Kind,
    /// Что значит, по-русски (подсказка в редакторе).
    pub about: &'static str,
}

const fn key(path: &'static str, kind: Kind, about: &'static str) -> Key {
    Key { path, kind, about }
}

/// Все ключи разговора.
pub const KEYS: &[Key] = &[
    key(
        "story.talking",
        Kind::Flag,
        "Идёт главный разговор с игроком",
    ),
    key(
        "story.role",
        Kind::Text,
        "Роль экрана, который показывает реплику: say, bubble, voiceover или своя",
    ),
    key(
        "story.say.who",
        Kind::Text,
        "Кто говорит: имя персонажа в файлах",
    ),
    key("story.say.name", Kind::Text, "Как его зовут на экране"),
    key("story.say.color", Kind::Text, "Цвет имени"),
    key("story.say.text", Kind::Text, "Текст реплики"),
    key(
        "story.say.shown",
        Kind::Text,
        "Текст реплики для печати по буквам: ненапечатанное спрятано за `{typed}`, слова уже на своих строках (без печати — весь текст)",
    ),
    key(
        "story.say.typing",
        Kind::Flag,
        "Реплика ещё печатается: «Далее» допечатает её сразу",
    ),
    key(
        "story.say.mood",
        Kind::Text,
        "Настроение: какой портрет показать",
    ),
    key("story.say.voice", Kind::Text, "Звук голоса реплики"),
    key(
        "story.say.waiting",
        Kind::Flag,
        "Реплика ждёт игрока: «Далее» или выбор",
    ),
    key(
        "story.say.read",
        Kind::Flag,
        "Игрок эту реплику уже видел: «пропустить прочитанное» её пролистает",
    ),
    key("story.skip", Kind::Flag, "Пропуск включён"),
    key("story.auto", Kind::Flag, "Авто включено"),
    key(
        "story.back",
        Kind::Flag,
        "Можно откатиться на реплику назад (колесо мыши вверх или story_back)",
    ),
    key(
        "story.live",
        Kind::Flag,
        "Идёт живой разговор (Рч.2): персонаж отвечает сам, можно писать свою реплику",
    ),
    key(
        "story.input",
        Kind::Text,
        "Строка ввода живого разговора: поле `TextField($story.input)`, `story_say()` отправляет",
    ),
    key(
        "story.problem",
        Kind::Text,
        "Последняя ошибка разговора (пусто — ошибок нет)",
    ),
    key(
        "story.heard",
        Kind::Count,
        "Что герой слышит от персонажей, говорящих между собой",
    ),
    key("story.heard.N.name", Kind::Text, "Кто говорит"),
    key("story.heard.N.color", Kind::Text, "Цвет говорящего"),
    key("story.heard.N.text", Kind::Text, "Что говорит"),
    key("story.journal", Kind::Flag, "Журнал заданий открыт"),
    key("story.quests", Kind::Count, "Начатые задания"),
    key("story.quests.N.title", Kind::Text, "Название задания"),
    key("story.quests.N.text", Kind::Text, "Запись журнала"),
    key(
        "story.quests.N.status",
        Kind::Text,
        "Состояние: active, done или failed",
    ),
    key("story.quests.N.goals", Kind::Count, "Цели задания"),
    key("story.quests.N.goals.N.text", Kind::Text, "Текст цели"),
    key(
        "story.quests.N.goals.N.done",
        Kind::Number,
        "Сколько сделано",
    ),
    key("story.quests.N.goals.N.need", Kind::Number, "Сколько нужно"),
    key("story.choices", Kind::Count, "Варианты ответа"),
    key("story.choices.N.text", Kind::Text, "Текст варианта"),
    key(
        "story.choices.N.seen",
        Kind::Flag,
        "Игрок уже выбирал этот вариант",
    ),
    key(
        "story.history",
        Kind::Count,
        "Прошлые реплики, старые сначала",
    ),
    key("story.history.N.who", Kind::Text, "Кто говорил"),
    key(
        "story.history.N.name",
        Kind::Text,
        "Как его зовут на экране",
    ),
    key(
        "story.history.N.text",
        Kind::Text,
        "Что сказал или что выбрал игрок",
    ),
    key(
        "story.history.N.chosen",
        Kind::Flag,
        "Это выбор игрока, а не реплика",
    ),
    key(
        "story.scene.on",
        Kind::Flag,
        "Идёт сцена визуальной новеллы (была карточка «Сцена»)",
    ),
    key("story.scene.background", Kind::Text, "Картинка фона сцены"),
    key(
        "story.scene.picture",
        Kind::Text,
        "Полный путь картинки фона: для image(\"\\(story.scene.picture)\")",
    ),
    key(
        "story.say.picture",
        Kind::Text,
        "Полный путь портрета говорящего с настроением реплики",
    ),
    key("story.scene.music", Kind::Text, "Музыка сцены"),
    key(
        "story.scene.fade",
        Kind::Number,
        "Переход затемнением, секунды",
    ),
    key(
        "story.scene.live",
        Kind::Flag,
        "Фон — живая сцена .rscene (Нв.6): мир виден за кадром, подложка прозрачна",
    ),
    key(
        "story.scene.old_picture",
        Kind::Text,
        "Старый фон, который растворяется поверх нового (Нв.4)",
    ),
    key(
        "story.scene.old_alpha",
        Kind::Number,
        "Насколько старый фон ещё виден, 0…1",
    ),
    key(
        "story.scene.dark",
        Kind::Number,
        "Затемнение кадра сейчас, 0…1: чёрный слой поверх",
    ),
    key(
        "story.scene.flash",
        Kind::Number,
        "Вспышка сейчас, 0…1: белый слой поверх",
    ),
    key(
        "story.scene.shake_x",
        Kind::Number,
        "Сдвиг тряски по ширине, пикселей",
    ),
    key(
        "story.scene.shake_y",
        Kind::Number,
        "Сдвиг тряски по высоте, пикселей",
    ),
    key(
        "story.scene.zoom",
        Kind::Number,
        "Приближение кадра сейчас: 1 — как есть",
    ),
    key("story.scene.left.who", Kind::Text, "Кто стоит слева"),
    key(
        "story.scene.left.mood",
        Kind::Text,
        "Его настроение (портрет)",
    ),
    key(
        "story.scene.left.picture",
        Kind::Text,
        "Полный путь портрета того, кто слева",
    ),
    key(
        "story.scene.left.speaking",
        Kind::Flag,
        "Тот, кто слева, сейчас говорит",
    ),
    key(
        "story.scene.left.alpha",
        Kind::Number,
        "Насколько виден тот, кто слева, 0…1: входит и уходит плавно (Нв.4)",
    ),
    key(
        "story.scene.left.x",
        Kind::Number,
        "Сдвиг того, кто слева, по ширине, пикселей: своё место и въезд",
    ),
    key(
        "story.scene.left.breath",
        Kind::Number,
        "Насколько тот, кто слева, приподнят дыханием, пикселей вверх (Нв.7)",
    ),
    key("story.scene.center.who", Kind::Text, "Кто стоит в центре"),
    key(
        "story.scene.center.mood",
        Kind::Text,
        "Его настроение (портрет)",
    ),
    key(
        "story.scene.center.picture",
        Kind::Text,
        "Полный путь портрета того, кто в центре",
    ),
    key(
        "story.scene.center.speaking",
        Kind::Flag,
        "Тот, кто в центре, сейчас говорит",
    ),
    key(
        "story.scene.center.alpha",
        Kind::Number,
        "Насколько виден тот, кто в центре, 0…1: входит и уходит плавно (Нв.4)",
    ),
    key(
        "story.scene.center.x",
        Kind::Number,
        "Сдвиг того, кто в центре, по ширине, пикселей: своё место и въезд",
    ),
    key(
        "story.scene.center.breath",
        Kind::Number,
        "Насколько тот, кто в центре, приподнят дыханием, пикселей вверх (Нв.7)",
    ),
    key("story.scene.right.who", Kind::Text, "Кто стоит справа"),
    key(
        "story.scene.right.mood",
        Kind::Text,
        "Его настроение (портрет)",
    ),
    key(
        "story.scene.right.picture",
        Kind::Text,
        "Полный путь портрета того, кто справа",
    ),
    key(
        "story.scene.right.speaking",
        Kind::Flag,
        "Тот, кто справа, сейчас говорит",
    ),
    key(
        "story.scene.right.alpha",
        Kind::Number,
        "Насколько виден тот, кто справа, 0…1: входит и уходит плавно (Нв.4)",
    ),
    key(
        "story.scene.right.x",
        Kind::Number,
        "Сдвиг того, кто справа, по ширине, пикселей: своё место и въезд",
    ),
    key(
        "story.scene.right.breath",
        Kind::Number,
        "Насколько тот, кто справа, приподнят дыханием, пикселей вверх (Нв.7)",
    ),
];

/// Что игрок или скрипт может сделать с разговором. Одинаково для кнопки экрана,
/// клавиши и скрипта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Дальше: следующая реплика.
    Next,
    /// Выбрать вариант (номер с 0).
    Choose(usize),
    /// Пропускать реплики до выбора.
    Skip,
    /// Листать само, с паузой на чтение.
    Auto,
    /// Открыть или закрыть историю.
    History,
    /// Открыть или закрыть журнал заданий.
    Journal,
    /// Откат на реплику назад (Нв.3).
    Back,
}

impl Action {
    /// Имена действий в экране: `Button("Далее") { story_next }`.
    pub const NAMES: [&'static str; 7] = [
        "story_next",
        "story_choose",
        "story_skip",
        "story_auto",
        "story_history",
        "story_journal",
        "story_back",
    ];

    /// Действие по имени; `story_choose` берёт номер варианта из `arg`.
    pub fn parse(name: &str, arg: Option<f64>) -> Option<Action> {
        Some(match name {
            "story_next" => Action::Next,
            "story_choose" => {
                let n = arg?;
                if n < 0.0 || n.fract() != 0.0 {
                    return None;
                }
                Action::Choose(n as usize)
            }
            "story_skip" => Action::Skip,
            "story_auto" => Action::Auto,
            "story_history" => Action::History,
            "story_journal" => Action::Journal,
            "story_back" => Action::Back,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Action::Next => Self::NAMES[0],
            Action::Choose(_) => Self::NAMES[1],
            Action::Skip => Self::NAMES[2],
            Action::Auto => Self::NAMES[3],
            Action::History => Self::NAMES[4],
            Action::Journal => Self::NAMES[5],
            Action::Back => Self::NAMES[6],
        }
    }
}

/// Роль экрана: какую часть разговора он показывает.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    /// Окно реплики (как в Ren'Py `say`).
    Say,
    /// Варианты ответа.
    Choice,
    /// Пузырь над говорящим.
    Bubble,
    /// Голос за кадром: субтитр.
    Voiceover,
    /// История реплик.
    History,
    /// Весь текст на экране, как страница книги (NVL).
    Nvl,
    /// Своя роль проекта: `phone`, `letter`…
    Own(String),
}

impl Role {
    /// Встроенные роли по порядку.
    pub const BUILT_IN: [&'static str; 6] =
        ["say", "choice", "bubble", "voiceover", "history", "nvl"];

    /// Роль по имени из экрана. Незнакомое имя — своя роль.
    pub fn parse(name: &str) -> Role {
        match name.trim() {
            "say" => Role::Say,
            "choice" => Role::Choice,
            "bubble" => Role::Bubble,
            "voiceover" => Role::Voiceover,
            "history" => Role::History,
            "nvl" => Role::Nvl,
            other => Role::Own(other.to_string()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Role::Say => "say",
            Role::Choice => "choice",
            Role::Bubble => "bubble",
            Role::Voiceover => "voiceover",
            Role::History => "history",
            Role::Nvl => "nvl",
            Role::Own(name) => name,
        }
    }

    /// Какой экран берёт реплику: свой экран из настроек, иначе по виду.
    pub fn of_line(settings: &LineSettings) -> Role {
        if let Some(screen) = settings.screen.as_deref().map(str::trim)
            && !screen.is_empty()
        {
            return Role::parse(screen);
        }
        match settings.view.unwrap_or_default() {
            View::Window => Role::Say,
            View::Bubble => Role::Bubble,
            View::Voiceover => Role::Voiceover,
        }
    }

    /// Куда идёт реплика, если в игре нет экрана её роли: в обычное окно. Варианты
    /// и история без своего экрана не показываются вовсе — им нужен свой.
    pub fn fallback(&self) -> Option<Role> {
        match self {
            Role::Say | Role::Choice | Role::History => None,
            _ => Some(Role::Say),
        }
    }
}

/// Уровень разговора (ответ Романа: фоновые реплики могут идти поверх главного
/// разговора, но не важнее его).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Разговор с игроком: держит клавиши и окно, ждёт ответа.
    #[default]
    Main,
    /// Спутник рядом: пузырём поверх главного; когда главный начинается, договаривает
    /// фразу и ждёт.
    Companion,
    /// Фон: прохожие, торговцы. Во время главного разговора прячется или ждёт.
    Background,
}

/// Откат реплик назад (настройка игры).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rollback {
    /// Нет: только история текущего разговора.
    Off,
    /// В пределах разговора, пока он не тронул мир (не выдал предмет, не запустил сцену).
    #[default]
    Talk,
    /// Полный, для визуальных новелл: откатывает и переменные, и задания.
    Full,
}

/// Значение по ключу.
#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Text(String),
    Number(f64),
    Flag(bool),
    /// Длина списка: хозяин кладёт её как `путь.count`.
    Count(usize),
}

/// Строка истории.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub who: String,
    pub name: String,
    pub text: String,
    /// Выбор игрока, а не реплика.
    pub chosen: bool,
}

/// Что разговор сейчас показывает экранам.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// Текущая реплика (`None` — разговора нет или он между репликами).
    line: Option<Shown>,
    /// Реплика ждёт игрока.
    waiting: bool,
    history: Vec<Said>,
    /// Кадр визуальной новеллы.
    shot: Option<Shot>,
    /// Как кадр сменяется во времени (Нв.4): затемнение, вход персонажей и другое.
    staging: crate::staging::Staging,
    /// Папка проекта (Нв.1): от неё пути картинок кадра и папка `story/` с портретами.
    /// `None` — ключей `…picture` нет (пустые).
    project: Option<std::path::PathBuf>,
    /// Портреты персонажей, прочитанные из папки (`кто` → настроения): папку читаем раз.
    faces: std::cell::RefCell<std::collections::HashMap<String, Vec<crate::portraits::Mood>>>,
    /// Печать по буквам (МС.6): букв в секунду, 0 — сразу весь текст.
    speed: f32,
    /// Когда какая буква реплики появляется (ТК.6).
    timeline: Timeline,
    /// Отрезок реплики между нажатиями `{w}` и секунды от его начала.
    seg: usize,
    time: f32,
    /// Часы живых портретов (Нв.7): дыхание и моргание, секунды кадра.
    alive: f32,
    /// Картинки жизни портретов (`<портрет>` и вид → файл или пусто): диск смотрим раз.
    variants: std::cell::RefCell<std::collections::HashMap<(String, &'static str), String>>,
}

impl Stage {
    pub fn new() -> Stage {
        Stage::default()
    }

    /// Показать реплику: она же уходит в историю.
    pub fn show(&mut self, shown: &Shown) {
        self.push(Said {
            who: shown.who.clone(),
            name: shown.name.clone(),
            text: shown.text.clone(),
            chosen: false,
        });
        self.line = Some(shown.clone());
        self.waiting = true;
        self.restart_typing();
    }

    /// Печать текущей реплики с начала.
    fn restart_typing(&mut self) {
        self.timeline = self
            .line
            .as_ref()
            .map(|l| Timeline::new(&l.text, self.speed))
            .unwrap_or_default();
        (self.seg, self.time) = (0, 0.0);
    }

    /// Скорость печати по буквам, букв в секунду; 0 — текст появляется сразу (так по
    /// умолчанию). Хозяин берёт её из настроек игрока.
    pub fn set_speed(&mut self, letters_per_second: f32) {
        let speed = letters_per_second.max(0.0);
        if speed != self.speed {
            let was = std::mem::replace(&mut self.speed, speed);
            // Скорость сменилась посреди реплики: уже напечатанное остаётся видным. Без
            // скорости ничего не печаталось — печать начнётся с первой буквы.
            let shown = if was > 0.0 {
                self.timeline.shown(self.seg, self.time)
            } else {
                0
            };
            let seg = if was > 0.0 { self.seg } else { 0 };
            self.restart_typing();
            self.seg = seg.min(self.timeline.last());
            while self.timeline.shown(self.seg, self.time) < shown && self.typing() {
                self.time += 0.01;
            }
        }
    }

    /// Прошло `seconds`: печать идёт дальше.
    pub fn tick(&mut self, seconds: f32) {
        self.staging.tick(seconds);
        self.alive += seconds.max(0.0);
        // В затемнении (Нв.4) реплика не печатается: начнёт, когда кадр проявится.
        if self.typing() && !self.staging.fading() {
            self.time = (self.time + seconds.max(0.0)).min(self.timeline.end_of(self.seg));
        }
    }

    /// Отрезок реплики ещё печатается. «Далее» в это время должно допечатать его
    /// ([`Stage::finish_typing`]), а не листать; «Авто» ждёт конца печати.
    pub fn typing(&self) -> bool {
        self.line.is_some() && self.time < self.timeline.end_of(self.seg)
    }

    /// Печать стоит на `{w}` / `{p}` (ТК.6): следующее нажатие её продолжит
    /// ([`Stage::go_on`]), а не листает.
    pub fn paused(&self) -> bool {
        self.line.is_some() && !self.typing() && self.seg < self.timeline.last()
    }

    /// Продолжить печать после `{w}`; `false` — печать не стояла.
    pub fn go_on(&mut self) -> bool {
        if !self.paused() {
            return false;
        }
        (self.seg, self.time) = (self.seg + 1, 0.0);
        true
    }

    /// Допечатать отрезок до ближайшего `{w}` (или до конца реплики).
    pub fn finish_typing(&mut self) {
        self.time = self.timeline.end_of(self.seg);
    }

    /// Допечатать реплику целиком, мимо всех `{w}` («Пропуск», выбор).
    pub fn finish_all(&mut self) {
        self.seg = self.timeline.last();
        self.finish_typing();
    }

    /// `{nw}` (ТК.6): допечатанная реплика листается сама.
    pub fn no_wait(&self) -> bool {
        self.timeline.no_wait
    }

    /// Напечатанная часть текста реплики. Пока печать идёт, за ней `{typed}` и весь
    /// остальной текст: раскладка ставит слова сразу на их строки, а ненапечатанное
    /// не рисует (ТК.6).
    pub fn shown_text(&self) -> String {
        let Some(l) = &self.line else {
            return String::new();
        };
        let n = self.timeline.shown(self.seg, self.time);
        if n >= self.timeline.len() {
            return l.text.clone();
        }
        let head = typing::prefix(&l.text, n);
        format!("{head}{{typed}}{}", &l.text[head.len()..])
    }

    /// Игрок выбрал вариант `index`: выбор уходит в историю, варианты прячутся.
    /// Неверный номер — ничего (`false`).
    pub fn choose(&mut self, index: usize) -> bool {
        let Some(line) = &mut self.line else {
            return false;
        };
        let Some(choice) = line.choices.get(index) else {
            return false;
        };
        let said = Said {
            who: String::new(),
            name: String::new(),
            text: choice.text.clone(),
            chosen: true,
        };
        line.choices.clear();
        self.waiting = false;
        self.finish_all();
        self.push(said);
        true
    }

    /// Кадр визуальной новеллы (Сю.24): хозяин кладёт сюда `Talk::shot` после шага.
    /// `None` — сцены нет.
    pub fn set_shot(&mut self, shot: Option<&Shot>) {
        self.shot = shot.cloned();
        self.staging.set(shot);
    }

    /// Переходы кадра — сразу к концу (Нв.4): «Пропуск», откат, загрузка.
    pub fn finish_staging(&mut self) {
        self.staging.finish();
    }

    /// Идёт затемнение кадра: реплика ждёт его конца.
    pub fn staging_fading(&self) -> bool {
        self.staging.fading()
    }

    /// Кадр ещё сменяется (затемнение, вход персонажей…).
    pub fn staging_busy(&self) -> bool {
        self.staging.busy()
    }

    pub fn shot(&self) -> Option<&Shot> {
        self.shot.as_ref()
    }

    /// Папка проекта (Нв.1): по ней ключи `story.scene.picture`, `story.scene.<место>.picture`
    /// и `story.say.picture` дают полные пути картинок — экрану `.rui` они годятся как есть,
    /// где бы ни лежал сам экран (в `ui/` проекта или на полке движка).
    pub fn set_project(&mut self, dir: Option<&std::path::Path>) {
        let dir = dir.map(std::path::Path::to_path_buf);
        if dir != self.project {
            self.project = dir;
            self.faces.borrow_mut().clear();
        }
    }

    /// Файл портрета `who` с настроением `mood` (пусто — обычное), или пустая строка.
    fn face(&self, who: &str, mood: &str) -> String {
        let Some(project) = &self.project else {
            return String::new();
        };
        if who.is_empty() {
            return String::new();
        }
        let mut faces = self.faces.borrow_mut();
        let moods = faces
            .entry(who.to_owned())
            .or_insert_with(|| crate::portraits::moods(&project.join("story"), who));
        let mood = (!mood.is_empty()).then_some(mood);
        crate::portraits::pick(moods, mood)
            .map(|m| m.file.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Картинка жизни портрета `face` (Нв.7: `glaza`, `rot`), или пустая строка.
    fn variant(&self, face: &str, kind: &'static str) -> String {
        if face.is_empty() {
            return String::new();
        }
        self.variants
            .borrow_mut()
            .entry((face.to_owned(), kind))
            .or_insert_with(|| {
                crate::alive::variant(std::path::Path::new(face), kind)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            })
            .clone()
    }

    /// Полный путь файла проекта `rel`, или пустая строка.
    fn project_file(&self, rel: &str) -> String {
        match &self.project {
            Some(p) if !rel.is_empty() => p.join(rel).to_string_lossy().into_owned(),
            _ => String::new(),
        }
    }

    /// Игрок нажал «Далее»: реплика больше не ждёт.
    pub fn next(&mut self) {
        self.waiting = false;
        self.finish_all();
    }

    /// Разговор кончился: окно пустеет, история остаётся.
    pub fn end(&mut self) {
        self.line = None;
        self.waiting = false;
    }

    /// Забыть историю (новая игра, загрузка). Скорость печати остаётся.
    pub fn clear(&mut self) {
        *self = Stage {
            speed: self.speed,
            ..Stage::default()
        };
    }

    /// Идёт ли разговор.
    pub fn talking(&self) -> bool {
        self.line.is_some()
    }

    /// Реплика на экране.
    pub fn line(&self) -> Option<&Shown> {
        self.line.as_ref()
    }

    pub fn history(&self) -> &[Said] {
        &self.history
    }

    /// Роль экрана для текущей реплики.
    pub fn role(&self) -> Option<Role> {
        self.line.as_ref().map(|l| Role::of_line(&l.settings))
    }

    /// Откат (Нв.3): сюжет вернул на экран прошлую реплику. История теряет всё, что
    /// было после неё (и её саму: [`Stage::show`] положит её снова).
    pub fn back_to(&mut self, shown: &Shown) {
        if let Some(i) = self
            .history
            .iter()
            .rposition(|s| !s.chosen && s.who == shown.who && s.text == shown.text)
        {
            self.history.truncate(i);
        }
        self.show(shown);
    }

    fn push(&mut self, said: Said) {
        self.history.push(said);
        if self.history.len() > HISTORY_MAX {
            let extra = self.history.len() - HISTORY_MAX;
            self.history.drain(..extra);
        }
    }

    /// Все ключи и их значения сейчас. Ключи без реплики (пустой разговор) тоже
    /// выкладываются, пустыми, чтобы экран не показывал прошлую реплику.
    pub fn slots(&self) -> Vec<(String, Slot)> {
        let text = |s: &str| Slot::Text(s.to_string());
        let mut out: Vec<(String, Slot)> = Vec::new();
        let mut put = |path: &str, slot: Slot| out.push((path.to_string(), slot));
        let line = self.line.as_ref();
        let get = |f: fn(&Shown) -> &str| line.map(f).unwrap_or_default();
        put("story.talking", Slot::Flag(self.talking()));
        put(
            "story.role",
            Slot::Text(
                self.role()
                    .map(|r| r.name().to_string())
                    .unwrap_or_default(),
            ),
        );
        put("story.say.who", text(get(|l| &l.who)));
        put("story.say.name", text(get(|l| &l.name)));
        put("story.say.color", text(get(|l| &l.color)));
        put("story.say.text", text(get(|l| &l.text)));
        put("story.say.shown", Slot::Text(self.shown_text()));
        put("story.say.typing", Slot::Flag(self.typing()));
        put(
            "story.say.mood",
            text(get(|l| l.settings.mood.as_deref().unwrap_or_default())),
        );
        put(
            "story.say.voice",
            text(get(|l| l.settings.voice.as_deref().unwrap_or_default())),
        );
        put("story.say.waiting", Slot::Flag(self.waiting));
        put("story.say.read", Slot::Flag(line.is_some_and(|l| l.read)));
        let choices = line.map(|l| l.choices.as_slice()).unwrap_or_default();
        put("story.choices", Slot::Count(choices.len()));
        for (i, c) in choices.iter().enumerate() {
            put(&format!("story.choices.{i}.text"), text(&c.text));
            put(&format!("story.choices.{i}.seen"), Slot::Flag(c.seen));
        }
        put("story.history", Slot::Count(self.history.len()));
        for (i, s) in self.history.iter().enumerate() {
            put(&format!("story.history.{i}.who"), text(&s.who));
            put(&format!("story.history.{i}.name"), text(&s.name));
            put(&format!("story.history.{i}.text"), text(&s.text));
            put(&format!("story.history.{i}.chosen"), Slot::Flag(s.chosen));
        }
        let shot = self.shot.clone().unwrap_or_default();
        // Что видно в этот миг (Нв.4): во время затемнения — старый кадр до середины,
        // уходящий персонаж ещё виден.
        let look = self.staging.look();
        let seen = look.shot.clone().unwrap_or_default();
        let speaker = get(|l| &l.who);
        let speaker_mood = get(|l| l.settings.mood.as_deref().unwrap_or_default());
        put("story.say.picture", text(&self.face(speaker, speaker_mood)));
        put(
            "story.scene.on",
            Slot::Flag(self.shot.is_some() || look.shot.is_some()),
        );
        put("story.scene.background", text(&shot.background));
        // Живой фон (Нв.6): сцена идёт миром за кадром, картинки нет.
        let picture = |bg: &str| {
            if crate::format::is_live(bg) {
                String::new()
            } else {
                self.project_file(bg)
            }
        };
        put("story.scene.live", Slot::Flag(seen.live().is_some()));
        put("story.scene.picture", text(&picture(&seen.background)));
        put(
            "story.scene.old_picture",
            text(&picture(&look.old_background)),
        );
        let num = |v: f32| Slot::Number(f64::from(v));
        put("story.scene.old_alpha", num(look.old_alpha));
        put("story.scene.music", text(&shot.music));
        put("story.scene.fade", num(shot.fade));
        put("story.scene.dark", num(look.dark));
        put("story.scene.flash", num(look.flash));
        put("story.scene.shake_x", num(look.shake[0]));
        put("story.scene.shake_y", num(look.shake[1]));
        put("story.scene.zoom", num(look.zoom));
        for (i, spot) in Spot::ALL.into_iter().enumerate() {
            let a = shot.actor(spot);
            let n = spot.name();
            put(
                &format!("story.scene.{n}.who"),
                text(a.map(|a| a.who.as_str()).unwrap_or_default()),
            );
            put(
                &format!("story.scene.{n}.mood"),
                text(a.map(|a| a.mood.as_str()).unwrap_or_default()),
            );
            let (visible, alpha, x) = &look.figures[i];
            put(&format!("story.scene.{n}.alpha"), num(*alpha));
            put(&format!("story.scene.{n}.x"), num(*x));
            let a = visible.as_ref();
            // Говорящий в кадре показывает настроение своей реплики, если оно задано.
            let who = a.map(|a| a.who.as_str()).unwrap_or_default();
            let speaking = !who.is_empty() && who == speaker;
            let mood = match a {
                Some(_) if speaking && !speaker_mood.is_empty() => speaker_mood,
                Some(a) => a.mood.as_str(),
                None => "",
            };
            // Живой портрет (Нв.7): говорящий шевелит губами, пока печатается реплика,
            // остальные моргают; все дышат.
            let face = self.face(who, mood);
            let talking = speaking && self.typing() && crate::alive::mouth_open(self.time);
            let kind = if talking {
                Some(crate::alive::MOUTH)
            } else if crate::alive::blinking(self.alive, i) {
                Some(crate::alive::BLINK)
            } else {
                None
            };
            let picture = kind
                .map(|k| self.variant(&face, k))
                .filter(|v| !v.is_empty())
                .unwrap_or(face);
            put(&format!("story.scene.{n}.picture"), text(&picture));
            put(
                &format!("story.scene.{n}.breath"),
                num(if who.is_empty() {
                    0.0
                } else {
                    crate::alive::breath(self.alive, i)
                }),
            );
            put(&format!("story.scene.{n}.speaking"), Slot::Flag(speaking));
        }
        out
    }
}

/// Что не так с именем своего экрана реплики (`LineSettings::screen`), или `None`.
pub fn screen_problem(screen: &str) -> Option<String> {
    let name = screen.trim();
    if name.is_empty() {
        return None;
    }
    if !crate::valid_id(name) {
        return Some(format!(
            "свой экран «{name}»: имя роли пишется маленькими латинскими буквами, цифрами и _"
        ));
    }
    match Role::parse(name) {
        Role::Choice | Role::History => Some(format!(
            "свой экран «{name}»: это роль вариантов или истории, реплику туда не отправить"
        )),
        _ => None,
    }
}

/// Ключ из [`KEYS`] для пути (`story.choices.3.text` → `story.choices.N.text`).
pub fn key_of(path: &str) -> Option<&'static Key> {
    let general: Vec<&str> = path
        .split('.')
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                "N"
            } else {
                part
            }
        })
        .collect();
    let general = general.join(".");
    let general = general.strip_suffix(".count").unwrap_or(&general);
    KEYS.iter().find(|k| k.path == general)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::ShownChoice;

    fn line(text: &str, choices: &[&str]) -> Shown {
        Shown {
            who: "kuznec".into(),
            name: "Кузнец".into(),
            color: "#c08040".into(),
            text: text.into(),
            key: String::new(),
            settings: LineSettings {
                mood: Some("dobryi".into()),
                ..LineSettings::default()
            },
            choices: choices
                .iter()
                .map(|c| ShownChoice {
                    text: (*c).into(),
                    key: String::new(),
                    seen: false,
                })
                .collect(),
            generated: None,
            read: false,
        }
    }

    fn slot<'a>(slots: &'a [(String, Slot)], path: &str) -> &'a Slot {
        &slots
            .iter()
            .find(|(p, _)| p == path)
            .unwrap_or_else(|| panic!("нет ключа {path}"))
            .1
    }

    /// МС.6 печать по буквам: без скорости текст сразу весь; со скоростью растёт с
    /// временем, «допечатать» и «Далее» показывают всё, новая реплика печатается снова.
    #[test]
    fn typewriter_reveals_letters_over_time() {
        let mut st = Stage::new();
        st.show(&line("Привет, путник", &[]));
        assert!(!st.typing());
        assert_eq!(
            slot(&st.slots(), "story.say.shown"),
            &Slot::Text("Привет, путник".into())
        );
        st.set_speed(10.0);
        st.show(&line("Привет, путник", &[]));
        assert!(st.typing());
        assert_eq!(st.shown_text(), "{typed}Привет, путник");
        st.tick(0.35);
        assert_eq!(st.shown_text(), "При{typed}вет, путник");
        assert_eq!(slot(&st.slots(), "story.say.typing"), &Slot::Flag(true));
        st.finish_typing();
        assert!(!st.typing());
        assert_eq!(st.shown_text(), "Привет, путник");
        st.show(&line("Ещё", &[]));
        st.tick(0.1);
        assert_eq!(st.shown_text(), "Е{typed}щё");
        st.tick(5.0);
        assert!(!st.typing() && st.shown_text() == "Ещё");
        st.clear();
        st.show(&line("Снова", &[]));
        assert!(st.typing(), "скорость переживает clear");
        st.next();
        assert_eq!(
            slot(&st.slots(), "story.say.shown"),
            &Slot::Text("Снова".into())
        );
    }

    /// ТК.6: `{w}` останавливает печать — «допечатать» доводит до него, `go_on` идёт
    /// дальше; `{nw}` видно хозяину; выбор и «Далее» допечатывают всё.
    #[test]
    fn typing_stops_at_waits() {
        let mut st = Stage::new();
        st.set_speed(10.0);
        st.show(&line("Ну{w} и вот{nw}", &[]));
        assert!(st.no_wait());
        st.tick(0.15);
        assert_eq!(st.shown_text(), "Н{typed}у{w} и вот{nw}");
        st.finish_typing();
        assert!(!st.typing() && st.paused());
        assert_eq!(st.shown_text(), "Ну{w}{typed} и вот{nw}");
        st.tick(5.0);
        assert!(st.paused(), "без нажатия печать стоит");
        assert!(st.go_on() && st.typing() && !st.paused());
        st.tick(5.0);
        assert!(!st.typing() && !st.paused() && !st.go_on());
        assert_eq!(st.shown_text(), "Ну{w} и вот{nw}");
        st.show(&line("а{w}б{w}в", &[]));
        st.next();
        assert_eq!(st.shown_text(), "а{w}б{w}в");
    }

    #[test]
    fn every_published_key_is_in_the_list() {
        let mut stage = Stage::new();
        stage.show(&line("Привет", &["Да", "Нет"]));
        stage.choose(1);
        stage.show(&line("Ну ладно", &["Пока"]));
        for (path, value) in stage.slots() {
            let k = key_of(&path).unwrap_or_else(|| panic!("{path} нет в KEYS"));
            let kind = match value {
                Slot::Text(_) => Kind::Text,
                Slot::Number(_) => Kind::Number,
                Slot::Flag(_) => Kind::Flag,
                Slot::Count(_) => Kind::Count,
            };
            assert_eq!(k.kind, kind, "{path}");
        }
        for k in KEYS {
            assert!(k.path.starts_with(ROOT), "{}", k.path);
        }
    }

    /// Нв.4: затемнение видно в ключах, реплика в темноте не печатается, вошедший
    /// персонаж проявляется.
    #[test]
    fn staging_reaches_the_keys_and_holds_the_text_in_the_dark() {
        let num = |s: &[(String, Slot)], k: &str| match slot(s, k) {
            Slot::Number(n) => *n as f32,
            other => panic!("{k}: {other:?}"),
        };
        let mut stage = Stage::new();
        stage.set_speed(40.0);
        stage.set_shot(Some(&Shot::parse_line("фон=les.png слева=asya").unwrap()));
        assert_eq!(num(&stage.slots(), "story.scene.left.alpha"), 0.0);
        stage.tick(0.1);
        stage.tick(0.1);
        stage.tick(0.1);
        assert_eq!(num(&stage.slots(), "story.scene.left.alpha"), 1.0);
        stage.set_shot(Some(
            &Shot::parse_line("фон=noch.png слева=asya затемнение=1").unwrap(),
        ));
        stage.show(&line("Темнеет.", &[]));
        for _ in 0..4 {
            stage.tick(0.1);
        }
        let s = stage.slots();
        assert!(num(&s, "story.scene.dark") > 0.5);
        assert!(stage.staging_fading());
        assert_eq!(
            stage.shown_text(),
            "{typed}Темнеет.",
            "в темноте не печатаем"
        );
        for _ in 0..7 {
            stage.tick(0.1);
        }
        assert!(!stage.staging_fading());
        assert_eq!(num(&stage.slots(), "story.scene.dark"), 0.0);
        stage.tick(0.1);
        assert_ne!(
            stage.shown_text(),
            "{typed}Темнеет.",
            "проявилось — печатаем"
        );
    }

    /// Нв.6: фон-сцена — флаг `live`, картинки нет; обычный фон — картинка, флага нет.
    #[test]
    fn live_background_is_a_scene_not_a_picture() {
        let mut stage = Stage::new();
        stage.set_project(Some(std::path::Path::new("proekt")));
        let shot = Shot::parse_line("фон=scenes/les.rscene слева=asya").unwrap();
        assert_eq!(shot.live(), Some("scenes/les.rscene"));
        stage.set_shot(Some(&shot));
        let s = stage.slots();
        assert_eq!(slot(&s, "story.scene.live"), &Slot::Flag(true));
        assert_eq!(slot(&s, "story.scene.picture"), &Slot::Text(String::new()));
        stage.set_shot(Some(&Shot::parse_line("фон=les.png").unwrap()));
        stage.finish_staging();
        let s = stage.slots();
        assert_eq!(slot(&s, "story.scene.live"), &Slot::Flag(false));
        assert_ne!(slot(&s, "story.scene.picture"), &Slot::Text(String::new()));
    }

    /// Нв.7: говорящий открывает рот, пока печатается реплика; молчащий моргает; оба
    /// дышат. Картинки «глаза» и «рот» — рядом с портретом, настроениями не считаются.
    #[test]
    fn portraits_blink_breathe_and_talk_while_the_line_types() {
        let dir = std::env::temp_dir().join(format!("reyvec-story-alive-{}", std::process::id()));
        let faces = dir.join("story/characters/kuznec");
        let other = dir.join("story/characters/master");
        std::fs::create_dir_all(&faces).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        for f in ["obychno.png", "obychno.rot.png", "obychno.glaza.png"] {
            std::fs::write(faces.join(f), b"png").unwrap();
        }
        for f in ["obychno.png", "obychno.glaza.png"] {
            std::fs::write(other.join(f), b"png").unwrap();
        }
        let moods = crate::portraits::moods(&dir.join("story"), "kuznec");
        assert_eq!(moods.len(), 1, "«глаза» и «рот» — не настроения: {moods:?}");
        let mut stage = Stage::new();
        stage.set_project(Some(&dir));
        stage.set_speed(20.0);
        stage.set_shot(Some(
            &Shot::parse_line("слева=kuznec справа=master").unwrap(),
        ));
        stage.finish_staging();
        stage.show(&line("Долгая-долгая реплика кузнеца про подковы.", &[]));
        let pic = |stage: &Stage, k: &str| match slot(&stage.slots(), k) {
            Slot::Text(t) => t.replace('\\', "/"),
            other => panic!("{other:?}"),
        };
        let mut talk = 0;
        let mut blink = 0;
        let mut rises = Vec::new();
        for _ in 0..240 {
            stage.tick(1.0 / 60.0 * 2.0);
            let left = pic(&stage, "story.scene.left.picture");
            if stage.typing() && left.ends_with("obychno.rot.png") {
                talk += 1;
            }
            if pic(&stage, "story.scene.right.picture").ends_with("obychno.glaza.png") {
                blink += 1;
            }
            if let Slot::Number(n) = slot(&stage.slots(), "story.scene.left.breath") {
                rises.push(*n);
            }
        }
        assert!(talk > 5, "кузнец говорит: рот открывается ({talk})");
        assert!(blink > 0, "мастер моргнул за 8 секунд ({blink})");
        let (lo, hi) = rises
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(hi - lo > 1.0, "дышит: {lo}..{hi}");
        stage.finish_typing();
        assert!(
            !pic(&stage, "story.scene.left.picture").ends_with("rot.png"),
            "допечатал — рот закрыт"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scene_pictures_are_full_paths_and_the_speaker_shows_his_mood() {
        let dir = std::env::temp_dir().join(format!("reyvec-story-faces-{}", std::process::id()));
        let faces = dir.join("story/characters/kuznec");
        std::fs::create_dir_all(&faces).unwrap();
        for f in ["obychno.png", "zloy.png", "dobryi.png"] {
            std::fs::write(faces.join(f), b"png").unwrap();
        }
        let mut stage = Stage::new();
        let shot =
            Shot::parse_line("фон=assets/pictures/kuznya.png слева=kuznec:zloy справа=master")
                .unwrap();
        stage.set_shot(Some(&shot));
        assert_eq!(
            slot(&stage.slots(), "story.scene.picture"),
            &Slot::Text(String::new()),
            "без папки проекта путей нет"
        );
        stage.set_project(Some(&dir));
        let s = stage.slots();
        let picture = |s: &[(String, Slot)], k: &str| match slot(s, k) {
            Slot::Text(t) => t.replace('\\', "/"),
            other => panic!("{other:?}"),
        };
        assert!(picture(&s, "story.scene.picture").ends_with("assets/pictures/kuznya.png"));
        assert!(std::path::Path::new(&picture(&s, "story.scene.picture")).is_absolute());
        assert!(picture(&s, "story.scene.left.picture").ends_with("kuznec/zloy.png"));
        assert_eq!(
            picture(&s, "story.scene.right.picture"),
            "",
            "у мастера нет картинок"
        );
        assert_eq!(slot(&s, "story.scene.left.speaking"), &Slot::Flag(false));
        // Кузнец заговорил с настроением реплики «dobryi»: в кадре он теперь такой.
        stage.show(&line("Здравствуй", &[]));
        let s = stage.slots();
        assert!(picture(&s, "story.scene.left.picture").ends_with("kuznec/dobryi.png"));
        assert_eq!(slot(&s, "story.scene.left.speaking"), &Slot::Flag(true));
        assert!(picture(&s, "story.say.picture").ends_with("kuznec/dobryi.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scene_shot_reaches_the_keys() {
        let mut stage = Stage::new();
        assert_eq!(slot(&stage.slots(), "story.scene.on"), &Slot::Flag(false));
        let shot = Shot::parse_line("фон=assets/pictures/kuznya.png слева=kuznec:zloy").unwrap();
        stage.set_shot(Some(&shot));
        let s = stage.slots();
        assert_eq!(slot(&s, "story.scene.on"), &Slot::Flag(true));
        assert_eq!(
            slot(&s, "story.scene.background"),
            &Slot::Text("assets/pictures/kuznya.png".into())
        );
        assert_eq!(
            slot(&s, "story.scene.left.who"),
            &Slot::Text("kuznec".into())
        );
        assert_eq!(
            slot(&s, "story.scene.left.mood"),
            &Slot::Text("zloy".into())
        );
        assert_eq!(
            slot(&s, "story.scene.right.who"),
            &Slot::Text(String::new())
        );
        for (path, _) in s {
            assert!(key_of(&path).is_some(), "{path} нет в KEYS");
        }
    }

    #[test]
    fn line_and_choices_reach_the_keys() {
        let mut stage = Stage::new();
        stage.show(&line("Меч готов?", &["Да", "Ещё нет"]));
        let s = stage.slots();
        assert_eq!(slot(&s, "story.talking"), &Slot::Flag(true));
        assert_eq!(slot(&s, "story.role"), &Slot::Text("say".into()));
        assert_eq!(slot(&s, "story.say.name"), &Slot::Text("Кузнец".into()));
        assert_eq!(slot(&s, "story.say.text"), &Slot::Text("Меч готов?".into()));
        assert_eq!(slot(&s, "story.say.mood"), &Slot::Text("dobryi".into()));
        assert_eq!(slot(&s, "story.choices"), &Slot::Count(2));
        assert_eq!(
            slot(&s, "story.choices.1.text"),
            &Slot::Text("Ещё нет".into())
        );
        assert_eq!(slot(&s, "story.say.waiting"), &Slot::Flag(true));
    }

    #[test]
    fn choice_goes_to_history_and_choices_hide() {
        let mut stage = Stage::new();
        stage.show(&line("Меч готов?", &["Да", "Ещё нет"]));
        assert!(!stage.choose(5));
        assert!(stage.choose(0));
        let s = stage.slots();
        assert_eq!(slot(&s, "story.choices"), &Slot::Count(0));
        assert_eq!(slot(&s, "story.history"), &Slot::Count(2));
        assert_eq!(slot(&s, "story.history.1.text"), &Slot::Text("Да".into()));
        assert_eq!(slot(&s, "story.history.1.chosen"), &Slot::Flag(true));
    }

    #[test]
    fn end_empties_the_window_but_keeps_history() {
        let mut stage = Stage::new();
        stage.show(&line("Пока", &[]));
        stage.end();
        let s = stage.slots();
        assert_eq!(slot(&s, "story.talking"), &Slot::Flag(false));
        assert_eq!(slot(&s, "story.say.text"), &Slot::Text(String::new()));
        assert_eq!(slot(&s, "story.history"), &Slot::Count(1));
    }

    #[test]
    fn history_keeps_only_the_last_lines() {
        let mut stage = Stage::new();
        for i in 0..HISTORY_MAX + 5 {
            stage.show(&line(&format!("{i}"), &[]));
        }
        assert_eq!(stage.history().len(), HISTORY_MAX);
        assert_eq!(stage.history()[0].text, "5");
    }

    #[test]
    fn role_follows_view_and_own_screen() {
        let mut s = LineSettings::default();
        assert_eq!(Role::of_line(&s), Role::Say);
        s.view = Some(View::Bubble);
        assert_eq!(Role::of_line(&s), Role::Bubble);
        s.screen = Some("phone".into());
        assert_eq!(Role::of_line(&s), Role::Own("phone".into()));
        assert_eq!(Role::Own("phone".into()).fallback(), Some(Role::Say));
        assert_eq!(Role::Choice.fallback(), None);
        for name in Role::BUILT_IN {
            assert_eq!(Role::parse(name).name(), name);
        }
    }

    #[test]
    fn screen_names_are_checked() {
        assert_eq!(screen_problem(""), None);
        assert_eq!(screen_problem("phone"), None);
        assert_eq!(screen_problem("bubble"), None);
        assert!(screen_problem("мой телефон").is_some());
        assert!(screen_problem("choice").is_some());
    }

    #[test]
    fn actions_parse_by_name() {
        assert_eq!(Action::parse("story_next", None), Some(Action::Next));
        assert_eq!(
            Action::parse("story_choose", Some(2.0)),
            Some(Action::Choose(2))
        );
        assert_eq!(Action::parse("story_choose", None), None);
        assert_eq!(Action::parse("story_choose", Some(-1.0)), None);
        assert_eq!(Action::parse("jump", None), None);
        for name in Action::NAMES {
            let a = Action::parse(name, Some(0.0)).unwrap();
            assert_eq!(a.name(), name);
        }
    }

    #[test]
    fn screen_setting_reads_from_ron_and_layers() {
        let s: LineSettings = crate::format::parse("(screen: \"phone\")").unwrap();
        assert_eq!(s.screen.as_deref(), Some("phone"));
        let top = LineSettings::default();
        assert_eq!(top.over(&s).screen.as_deref(), Some("phone"));
    }
}
