//! Файлы сюжета (RON): персонаж, диалог, задание, переменные мира, перевод.
//!
//! Имена (`id`) — латиница в нижнем регистре, цифры, `_` и `.`: на них ссылаются код Luau
//! и условия. Заголовки и тексты — на любом языке.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Версия форматов сюжета. Новые поля добавляются с значением по умолчанию, поэтому
/// старые файлы читаются без правки.
pub const VERSION: u32 = 1;

/// Значение переменной мира: да/нет, целое, дробное или текст.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

impl Value {
    /// Название типа для сообщений об ошибках.
    pub fn kind(&self) -> &'static str {
        match self {
            Value::Bool(_) => "да/нет",
            Value::Int(_) => "целое",
            Value::Float(_) => "дробное",
            Value::Text(_) => "текст",
        }
    }

    /// Уровень умения (Жн.3) в записи `ability.<имя>`: да — 1, число — оно (не меньше 0),
    /// остальное — 0 (не открыто).
    pub fn level(&self) -> u32 {
        match self {
            Value::Bool(true) => 1,
            Value::Int(i) => (*i).clamp(0, i64::from(u32::MAX)) as u32,
            Value::Float(f) => f.max(0.0) as u32,
            _ => 0,
        }
    }

    /// Число, если значение числовое.
    pub fn number(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Float(f) => Some(*f),
            _ => None,
        }
    }

    /// Можно ли записать `other` в переменную с таким значением (целое и дробное
    /// взаимозаменяемы).
    pub fn same_kind(&self, other: &Value) -> bool {
        self.number().is_some() && other.number().is_some()
            || std::mem::discriminant(self) == std::mem::discriminant(other)
    }

    /// Текст для подстановки в реплику.
    pub fn show(&self) -> String {
        match self {
            Value::Bool(b) => if *b { "да" } else { "нет" }.into(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => f.to_string(),
            Value::Text(t) => t.clone(),
        }
    }
}

/// Переменные мира: `story/vars.rvars`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VarsFile {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    /// Имя переменной (`kuznec.znakom`) → значение в начале игры. Тип берётся из него.
    pub vars: BTreeMap<String, Value>,
}

/// Как показывается реплика.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum View {
    /// Окно диалога внизу экрана.
    #[default]
    Window,
    /// Фраза над головой говорящего, игра не останавливается.
    Bubble,
    /// Голос за кадром.
    Voiceover,
}

/// Настройки реплики. Пустое поле берётся из диалога, затем из персонажа (ответ Романа:
/// настройки у каждой реплики).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LineSettings {
    pub view: Option<View>,
    /// Портрет: настроение (`"zloy"`), картинка выбирается из папки персонажа.
    pub mood: Option<String>,
    /// Звук голоса (путь к файлу в проекте).
    pub voice: Option<String>,
    /// Камера плавно едет к говорящему.
    pub camera: Option<bool>,
    /// Пауза после реплики, секунды.
    pub pause: Option<f32>,
    /// Свой экран: роль экрана интерфейса (`phone`), которая покажет реплику вместо
    /// окна или пузыря (мост «диалог → интерфейс», [`crate::bridge::Role`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<String>,
}

impl LineSettings {
    /// Заполняет пустые поля из `under`.
    pub fn over(&self, under: &LineSettings) -> LineSettings {
        LineSettings {
            view: self.view.or(under.view),
            mood: self.mood.clone().or_else(|| under.mood.clone()),
            voice: self.voice.clone().or_else(|| under.voice.clone()),
            camera: self.camera.or(under.camera),
            pause: self.pause.or(under.pause),
            screen: self.screen.clone().or_else(|| under.screen.clone()),
        }
    }
}

/// Персонаж: `story/characters/<id>.ron`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Character {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    pub id: String,
    /// Имя в окне диалога.
    pub name: String,
    /// Цвет имени, `#RRGGBB`.
    #[serde(default)]
    pub color: String,
    /// Характер, манера речи, цели — для автора и позже для модели (Сю.10).
    #[serde(default)]
    pub about: String,
    /// Настройки реплик этого персонажа по умолчанию.
    #[serde(default)]
    pub lines: LineSettings,
    /// Отношения в начале игры (Сю.9): к кому (`hero`) → число, больше — лучше.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relations: BTreeMap<String, i64>,
    /// Распорядок дня (Сю.12): с какого часа где и чем занят.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub day: Vec<crate::life::Routine>,
    /// Разговоры с другими персонажами, когда оба в одном месте (Сю.12).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<crate::life::Chat>,
    /// Блоки персонажа (Бл.1): вид блока (`data/bloki/<вид>.ron`) → поле → значение.
    /// Какие поля бывают, описывает вид блока; здесь только заполненные.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocks: BTreeMap<String, BTreeMap<String, reyvec_data::Value>>,
    /// Какие блоки на листе персонажа и в каком порядке (Сю.34, только для редактора):
    /// разделы сюжета (`harakter`, `rech`, `portrety`, `otnosheniya`, `rasporyadok`,
    /// `razgovory`, `pamyat`) и виды блоков из `data/bloki`. Пусто — лист сам берёт
    /// заполненное. Игра это поле не читает.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    /// Когда персонажа в сюжете уже нет (Сц.4): условие Luau (`marta_umerla`,
    /// `glava >= 3 and not marta_zhiva`). Умная проверка ищет реплики персонажа, перед
    /// которыми условие не проверяется. Пусто — персонаж есть всегда.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub gone: String,
}

/// Место (Сю.16): `story/places/<id>.ron`. Распорядок дня персонажей ссылается на место
/// по `id`; игра пока знает только имя (двигать персонажа к месту — дело скриптов).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    pub id: String,
    /// Название для автора и игрока.
    pub name: String,
    /// Цвет места на полосе суток, `#RRGGBB`.
    #[serde(default)]
    pub color: String,
    /// Что это за место — для автора и позже для модели.
    #[serde(default)]
    pub about: String,
}

/// Вариант ответа игрока у реплики.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub text: String,
    /// Условие Luau: вариант виден, только если оно истинно. Пусто — виден всегда.
    #[serde(default)]
    pub when: String,
    pub next: String,
    /// Ключ перевода. Пусто — `<диалог>.<карточка>.<номер>`.
    #[serde(default)]
    pub key: String,
}

/// Изменение переменной: `to` — записать, `add` — прибавить к числу.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub var: String,
    #[serde(default)]
    pub to: Option<Value>,
    #[serde(default)]
    pub add: Option<f64>,
}

fn words() -> u32 {
    40
}

/// Место карточки на схеме редактора.
pub type At = (f32, f32);

/// Карточка диалога.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Node {
    /// Реплика. С вариантами — ждёт выбора игрока, без них идёт в `next`.
    Line {
        id: String,
        #[serde(default)]
        at: At,
        who: String,
        /// Текст с подстановками `{hero.name}`.
        text: String,
        #[serde(default)]
        settings: LineSettings,
        #[serde(default)]
        choices: Vec<Choice>,
        #[serde(default)]
        next: String,
        /// Ключ перевода. Пусто — `<диалог>.<карточка>`.
        #[serde(default)]
        key: String,
    },
    /// Реплика, которую пишет модель (Сю.10): задача, рамки и запасной текст. Модели нет,
    /// она молчит или ответила не по правилам — звучит запасной текст.
    Generate {
        id: String,
        #[serde(default)]
        at: At,
        who: String,
        /// Что сказать — задача для модели («пожаловаться на погоду и намекнуть про руду»).
        task: String,
        /// Запасной текст (с подстановками `{hero.name}`), его же переводят.
        fallback: String,
        /// Не длиннее стольких слов.
        #[serde(default = "words")]
        words: u32,
        /// Что модель может сделать, кроме слов: имена событий (`relation.add`,
        /// `memory.add`, `quest.start`). Остальное отбрасывается.
        #[serde(default)]
        allowed: Vec<String>,
        #[serde(default)]
        settings: LineSettings,
        #[serde(default)]
        next: String,
        /// Ключ перевода запасного текста. Пусто — `<диалог>.<карточка>`.
        #[serde(default)]
        key: String,
    },
    /// Развилка по условию Luau.
    Check {
        id: String,
        #[serde(default)]
        at: At,
        when: String,
        yes: String,
        no: String,
    },
    /// Изменить переменные мира.
    Set {
        id: String,
        #[serde(default)]
        at: At,
        changes: Vec<Change>,
        next: String,
    },
    /// Событие. `quest.start`, `quest.add`, `quest.stage`, `quest.complete`, `quest.fail`
    /// выполняет сам сюжет, остальные получает игра.
    Event {
        id: String,
        #[serde(default)]
        at: At,
        name: String,
        #[serde(default)]
        args: Vec<Value>,
        next: String,
    },
    /// Позвать функцию скрипта Luau.
    Run {
        id: String,
        #[serde(default)]
        at: At,
        func: String,
        #[serde(default)]
        args: Vec<Value>,
        next: String,
    },
    /// Перейти в другой диалог (с начала или с карточки `node`).
    Jump {
        id: String,
        #[serde(default)]
        at: At,
        dialog: String,
        #[serde(default)]
        node: String,
    },
    /// Наугад одна из стрелок.
    Random {
        id: String,
        #[serde(default)]
        at: At,
        next: Vec<String>,
    },
    /// С вероятностью `percent` — `yes`, иначе `no`.
    Chance {
        id: String,
        #[serde(default)]
        at: At,
        percent: f32,
        yes: String,
        no: String,
    },
    /// Пауза: секунды или до нажатия (`seconds: None`).
    Wait {
        id: String,
        #[serde(default)]
        at: At,
        #[serde(default)]
        seconds: Option<f32>,
        next: String,
    },
    /// Игровая вставка (Нв.8): открыть сцену проекта `scene` (`scenes/les-1.rscene`) и дать
    /// игроку поиграть. Окно новеллы прячется, сюжет ждёт, пока скрипт сцены не позовёт
    /// `story.resume()`, и идёт в `next`.
    Play {
        id: String,
        #[serde(default)]
        at: At,
        scene: String,
        next: String,
    },
    /// Кадр визуальной новеллы (Сю.24): фон, кто стоит слева, в центре, справа, музыка.
    /// Тихая карточка: игрок видит кадр со следующей репликой.
    Scene {
        id: String,
        #[serde(default)]
        at: At,
        #[serde(default)]
        shot: Shot,
        next: String,
    },
    /// Конец разговора. С названием концовки (Сю.25) — одна из концовок истории: игра
    /// запоминает, что игрок до неё дошёл.
    End {
        id: String,
        #[serde(default)]
        at: At,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        ending: String,
    },
}

/// Кадр визуальной новеллы (Сю.24). Карточка «Сцена» задаёт кадр целиком: пустое место —
/// там никого, пустой фон — без фона.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shot {
    /// Картинка фона (путь в проекте).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center: Option<Actor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Actor>,
    /// Музыка (путь в проекте). Пусто — тишина.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub music: String,
    /// Переход затемнением, секунды. 0 — сразу.
    #[serde(skip_serializing_if = "is_zero")]
    pub fade: f32,
    /// Старый фон растворяется в новом, секунды (Нв.4). 0 — сразу.
    #[serde(skip_serializing_if = "is_zero")]
    pub dissolve: f32,
    /// Кадр трясётся, секунды (Нв.4).
    #[serde(skip_serializing_if = "is_zero")]
    pub shake: f32,
    /// Белая вспышка гаснет за столько секунд (Нв.4).
    #[serde(skip_serializing_if = "is_zero")]
    pub flash: f32,
    /// Приближение кадра: 1.3 — на 30 % крупнее; 0 и 1 — как есть (Нв.4).
    #[serde(skip_serializing_if = "is_zero")]
    pub zoom: f32,
}

/// Путь фона — сцена, а не картинка (Нв.6).
pub fn is_live(background: &str) -> bool {
    background.trim().to_lowercase().ends_with(".rscene")
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// Кто стоит в кадре и с каким настроением (портрет из папки персонажа).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Actor {
    pub who: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub mood: String,
    /// Своё место по ширине экрана (Нв.4): 0 — левый край, 1 — правый, середина
    /// портрета. `None` — как у места (слева, в центре, справа).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<f32>,
}

/// Место в кадре.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Left,
    Center,
    Right,
}

impl Spot {
    pub const ALL: [Spot; 3] = [Spot::Left, Spot::Center, Spot::Right];

    /// Имя в ключах и тексте: `left`, `center`, `right`.
    pub fn name(self) -> &'static str {
        match self {
            Spot::Left => "left",
            Spot::Center => "center",
            Spot::Right => "right",
        }
    }

    /// Подпись по-русски.
    pub fn word(self) -> &'static str {
        match self {
            Spot::Left => "слева",
            Spot::Center => "в центре",
            Spot::Right => "справа",
        }
    }
}

/// Слово места в текстовом виде.
fn spot_key(spot: Spot) -> &'static str {
    match spot {
        Spot::Left => "слева",
        Spot::Center => "центр",
        Spot::Right => "справа",
    }
}

impl Shot {
    /// Живой фон (Нв.6): вместо картинки — сцена `.rscene` проекта, игра открывает её
    /// миром за кадром.
    pub fn live(&self) -> Option<&str> {
        is_live(&self.background).then_some(self.background.as_str())
    }

    pub fn actor(&self, spot: Spot) -> Option<&Actor> {
        match spot {
            Spot::Left => self.left.as_ref(),
            Spot::Center => self.center.as_ref(),
            Spot::Right => self.right.as_ref(),
        }
    }

    pub fn actor_mut(&mut self, spot: Spot) -> &mut Option<Actor> {
        match spot {
            Spot::Left => &mut self.left,
            Spot::Center => &mut self.center,
            Spot::Right => &mut self.right,
        }
    }

    /// Кадр одной строкой текстового вида: `фон=… слева=kuznec:zloy@0.3 музыка=…
    /// затемнение=0.5 растворение=1 тряска=0.4 вспышка=0.3 приближение=1.2`.
    /// Пустой кадр — пустая строка.
    pub fn to_line(&self) -> String {
        let mut parts = Vec::new();
        if !self.background.is_empty() {
            parts.push(format!("фон={}", self.background));
        }
        for (spot, a) in self.actors() {
            let key = spot_key(spot);
            let at = a.at.map(|x| format!("@{x}")).unwrap_or_default();
            if a.mood.is_empty() {
                parts.push(format!("{key}={}{at}", a.who));
            } else {
                parts.push(format!("{key}={}:{}{at}", a.who, a.mood));
            }
        }
        if !self.music.is_empty() {
            parts.push(format!("музыка={}", self.music));
        }
        for (word, v) in self.numbers() {
            if v != 0.0 {
                parts.push(format!("{word}={v}"));
            }
        }
        parts.join(" ")
    }

    /// Обратно из строки [`Shot::to_line`]. Пути без пробелов.
    pub fn parse_line(line: &str) -> Result<Shot, String> {
        let mut shot = Shot::default();
        for part in line.split_whitespace() {
            let (k, v) = part
                .split_once('=')
                .ok_or(format!("«{part}»: ждали слово=значение"))?;
            match k {
                "фон" => shot.background = v.into(),
                "музыка" => shot.music = v.into(),
                "затемнение" | "растворение" | "тряска" | "вспышка" | "приближение" =>
                {
                    let n: f32 = v
                        .replace(',', ".")
                        .parse()
                        .map_err(|_| format!("{k}: «{v}» — не число"))?;
                    match k {
                        "затемнение" => shot.fade = n,
                        "растворение" => shot.dissolve = n,
                        "тряска" => shot.shake = n,
                        "вспышка" => shot.flash = n,
                        _ => shot.zoom = n,
                    }
                }
                _ => {
                    let spot = Spot::ALL
                        .into_iter()
                        .find(|s| spot_key(*s) == k)
                        .ok_or(format!(
                            "«{k}»: знаем фон, слева, центр, справа, музыка, затемнение, \
                             растворение, тряска, вспышка, приближение"
                        ))?;
                    let (v, at) = match v.split_once('@') {
                        Some((v, at)) => (
                            v,
                            Some(at.replace(',', ".").parse::<f32>().map_err(|_| {
                                format!("{}: место «{at}» — не число", spot.word())
                            })?),
                        ),
                        None => (v, None),
                    };
                    let (who, mood) = v.split_once(':').unwrap_or((v, ""));
                    if who.is_empty() {
                        return Err(format!("{}: не сказано, кто", spot.word()));
                    }
                    *shot.actor_mut(spot) = Some(Actor {
                        who: who.into(),
                        mood: mood.into(),
                        at,
                    });
                }
            }
        }
        Ok(shot)
    }

    /// Числа постановки (Нв.4) со словами текстового вида.
    pub fn numbers(&self) -> [(&'static str, f32); 5] {
        [
            ("затемнение", self.fade),
            ("растворение", self.dissolve),
            ("тряска", self.shake),
            ("вспышка", self.flash),
            ("приближение", self.zoom),
        ]
    }

    /// Кто стоит в кадре: (место, актёр).
    pub fn actors(&self) -> impl Iterator<Item = (Spot, &Actor)> {
        Spot::ALL
            .into_iter()
            .filter_map(|s| self.actor(s).map(|a| (s, a)))
    }
}

impl Node {
    pub fn id(&self) -> &str {
        match self {
            Node::Line { id, .. }
            | Node::Generate { id, .. }
            | Node::Check { id, .. }
            | Node::Set { id, .. }
            | Node::Event { id, .. }
            | Node::Run { id, .. }
            | Node::Jump { id, .. }
            | Node::Random { id, .. }
            | Node::Chance { id, .. }
            | Node::Wait { id, .. }
            | Node::Play { id, .. }
            | Node::Scene { id, .. }
            | Node::End { id, .. } => id,
        }
    }

    /// Куда ведут стрелки из карточки (внутри диалога).
    pub fn targets(&self) -> Vec<&str> {
        match self {
            Node::Line { choices, next, .. } => {
                let mut v: Vec<&str> = choices.iter().map(|c| c.next.as_str()).collect();
                if !next.is_empty() {
                    v.push(next);
                }
                v
            }
            Node::Check { yes, no, .. } | Node::Chance { yes, no, .. } => vec![yes, no],
            Node::Generate { next, .. } => {
                if next.is_empty() {
                    Vec::new()
                } else {
                    vec![next]
                }
            }
            Node::Set { next, .. }
            | Node::Event { next, .. }
            | Node::Run { next, .. }
            | Node::Wait { next, .. }
            | Node::Play { next, .. }
            | Node::Scene { next, .. } => vec![next],
            Node::Random { next, .. } => next.iter().map(String::as_str).collect(),
            Node::Jump { .. } | Node::End { .. } => Vec::new(),
        }
    }
}

/// Диалог: `story/dialogs/<id>.ron`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dialog {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    pub id: String,
    /// Заголовок в дереве редактора.
    #[serde(default)]
    pub title: String,
    /// Кто участвует (для поиска «все диалоги кузнеца»).
    #[serde(default)]
    pub with: Vec<String>,
    /// Что происходит в сцене, одной строкой (доска глав, Сю.27). Игра не читает.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
    /// Где идёт сцена: имя места в коде (`kuznya`). Пусто — не важно.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// Первая карточка. Пусто — первая в списке.
    #[serde(default)]
    pub start: String,
    /// Настройки реплик этого диалога по умолчанию.
    #[serde(default)]
    pub lines: LineSettings,
    pub nodes: Vec<Node>,
    /// Пометки автора из текстового вида (строки `//`): имя карточки → строки. Под
    /// пустым именем — пометки над первой карточкой, про весь диалог.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notes: BTreeMap<String, Vec<String>>,
    /// Рамки-группы на схеме (Сю.21): подпись и карточки внутри. Игра не читает.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
}

/// Рамка-группа карточек на схеме диалога (Сю.21).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub title: String,
    /// Имена карточек внутри рамки.
    pub nodes: Vec<String>,
}

impl Dialog {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id() == id)
    }

    pub fn start_node(&self) -> Option<&str> {
        if self.start.is_empty() {
            self.nodes.first().map(Node::id)
        } else {
            Some(&self.start)
        }
    }
}

/// Цель стадии задания: «руда, 0 из 3».
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Goal {
    pub id: String,
    pub text: String,
    #[serde(default = "one")]
    pub count: u32,
    /// Событие сцены (9.14), которое прибавляет к цели единицу: `on: (signal: "Opened",
    /// from: "дверь")`. Нет — цель двигает скрипт (`quest.add`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<SceneEvent>,
}

/// Событие сцены, которое слышит сюжет (9.14): сигнал предмета по имени, как у проводов
/// сцены (`Pressed`, `Entered`, `Opened`, `Taken`, …). Имена сигналов проверяет сцена.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneEvent {
    pub signal: String,
    pub from: String,
}

impl SceneEvent {
    pub fn is(&self, signal: &str, from: &str) -> bool {
        self.signal == signal && self.from == from
    }
}

/// Стадия задания.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub id: String,
    /// Запись в журнале игрока.
    pub journal: String,
    /// Цели. Все выполнены — задание идёт в `next`. Без целей стадия ждёт
    /// `quest.stage` или `quest.complete`.
    #[serde(default)]
    pub goals: Vec<Goal>,
    /// Следующая стадия. Пусто — задание выполнено.
    #[serde(default)]
    pub next: String,
    /// Условие Luau, без которого стадия не закончится (вместе с целями, если они есть):
    /// `hero.ruda >= 3`. Пусто — хватает целей.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub done_when: String,
}

/// Задание: `story/quests/<id>.ron`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quest {
    pub format: String,
    #[serde(default = "version")]
    pub version: u32,
    pub id: String,
    pub title: String,
    /// Описание для журнала: о чём задание в целом.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub stages: Vec<Stage>,
    /// Награда: что меняется в мире, когда задание выполнено.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rewards: Vec<Change>,
    /// Условие Luau провала: стало верным, пока задание идёт, — задание провалено.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fail_when: String,
    /// Событие сцены, которое начинает задание (9.14). Нет — задание начинает скрипт или
    /// карточка диалога.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_on: Option<SceneEvent>,
}

impl Quest {
    pub fn stage(&self, id: &str) -> Option<&Stage> {
        self.stages.iter().find(|s| s.id == id)
    }
}

fn version() -> u32 {
    VERSION
}

fn one() -> u32 {
    1
}

/// Читает RON с расширением «Some можно не писать».
pub(crate) fn parse<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, String> {
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .map_err(|e| e.to_string())
}

/// Пишет RON в читаемом виде.
pub fn write<T: Serialize>(value: &T) -> String {
    let cfg = ron::ser::PrettyConfig::new()
        .struct_names(false)
        .indentor("    ".to_string());
    ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .to_string_pretty(value, cfg)
        .unwrap_or_default()
}
