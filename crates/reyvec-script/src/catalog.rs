//! Каталог возможностей (ЛА.1, `docs/logic-modes.md`): всё, что логика уровня умеет,
//! описано здесь один раз — поля `me` и `hero`, функции `scene`, `input`, `story`,
//! `quest`, `npc`, обработчики событий скрипта, сигналы предметов и действия проводов.
//!
//! У каждой возможности есть имя (как в Luau или в файле уровня), короткое русское
//! название, подсказка, аргументы с видами значений и признак, где она работает: на листе
//! (2D), в объёме (3D) или в обоих. Из каталога берут подсказки редактор кода, списки
//! проводов, а дальше — узлы «Логики», проверка типов Luau и режим разработчика.
//!
//! Каталог — единственный источник: тесты сверяют его с тем, что скрипту на самом деле
//! кладёт движок (`me`, `hero`, `scene`, `input`, `story`, `quest`, `npc`), а тест в
//! `reyvec-scene` — с сигналами и действиями проводов (`reyvec_frame::Signal`,
//! `reyvec_frame::WireAction`) и с тем, что из них принимает файл объёма. Новая функция
//! или поле без строки здесь — красный тест.

/// Что это за возможность.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Поле таблицы (`me.x`, `hero.striking`).
    Field,
    /// Функция (`scene.open`, `story.talk`, `wait`).
    Function,
    /// Функция, которую пишет скрипт, а зовёт движок (`on_touch`).
    Handler,
    /// Сигнал предмета (`Pressed`): «когда» у провода.
    Signal,
    /// Действие провода (`Open`): «что» у провода.
    Action,
}

/// Вид значения: аргумента, поля или ответа функции. По нему узлы «Логики» решают, что
/// куда можно подключить, а проверка Luau — что подчеркнуть.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ty {
    /// Ничего (функция ничего не отдаёт).
    Nothing,
    /// Да или нет.
    Bool,
    /// Число.
    Number,
    /// Число секунд.
    Seconds,
    /// Текст.
    Text,
    /// Предмет уровня: имя или таблица из `scene.find`.
    Thing,
    /// Таблица (предмет `scene.find`, ответ луча, блок персонажа).
    Table,
    /// Список таблиц.
    List,
    /// Да/нет, число или текст (свойство, переменная мира).
    Value,
    /// Функция (передать в другую функцию).
    Func,
}

/// Где возможность работает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worlds {
    /// Лист (2D) и объём (3D).
    Both,
    /// Только лист (2D).
    Sheet,
    /// Только объём (3D).
    Volume,
}

impl Worlds {
    pub fn sheet(self) -> bool {
        matches!(self, Self::Both | Self::Sheet)
    }

    pub fn volume(self) -> bool {
        matches!(self, Self::Both | Self::Volume)
    }
}

/// Аргумент функции.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arg {
    /// Русское имя, как в подсказке («предмет», «секунды»).
    pub name: &'static str,
    pub ty: Ty,
    /// Можно не писать.
    pub optional: bool,
}

const fn arg(name: &'static str, ty: Ty) -> Arg {
    Arg {
        name,
        ty,
        optional: false,
    }
}

const fn opt(name: &'static str, ty: Ty) -> Arg {
    Arg {
        name,
        ty,
        optional: true,
    }
}

/// Одна возможность каталога. Поля `name`, `args`, `about`, `by_script` — те же, что
/// были у прежних `Field` и `Func` (это теперь одно и то же).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    /// Имя, как в Luau (`open`, `x`, `on_touch`) или в файле уровня (`Pressed`, `Open`).
    pub name: &'static str,
    /// Короткое русское название: заголовок узла, пункт списка.
    pub title: &'static str,
    /// Аргументы для показа: `(предмет, секунды)`; у полей, сигналов и действий пусто.
    pub args: &'static str,
    /// Подсказка.
    pub about: &'static str,
    pub kind: Kind,
    /// Поле пишет скрипт (движок читает после вызова); иначе его даёт движок.
    pub by_script: bool,
    /// Аргументы по видам (для узлов и проверки). Пусто — у полей, сигналов, действий
    /// и у функций без аргументов.
    pub params: &'static [Arg],
    /// Вид поля или ответа функции.
    pub returns: Ty,
    pub worlds: Worlds,
    /// Что действие провода требует у цели: имя поля в файле (`door`, `counter`).
    pub needs: Option<&'static str>,
}

/// Прежнее имя: поле таблицы `me` или `hero`.
pub type Field = Cap;
/// Прежнее имя: функция таблицы (`story`, `quest`, `npc`, `scene`).
pub type Func = Cap;

const BASE: Cap = Cap {
    name: "",
    title: "",
    args: "",
    about: "",
    kind: Kind::Field,
    by_script: false,
    params: &[],
    returns: Ty::Nothing,
    worlds: Worlds::Both,
    needs: None,
};

/// Поле, которое даёт движок.
const fn given(name: &'static str, title: &'static str, ty: Ty, about: &'static str) -> Cap {
    Cap {
        name,
        title,
        about,
        returns: ty,
        ..BASE
    }
}

/// Поле, которое пишет скрипт.
const fn written(name: &'static str, title: &'static str, ty: Ty, about: &'static str) -> Cap {
    Cap {
        name,
        title,
        about,
        returns: ty,
        by_script: true,
        ..BASE
    }
}

const fn func(
    name: &'static str,
    title: &'static str,
    args: &'static str,
    params: &'static [Arg],
    returns: Ty,
    about: &'static str,
) -> Cap {
    Cap {
        name,
        title,
        args,
        about,
        kind: Kind::Function,
        params,
        returns,
        ..BASE
    }
}

const fn handler(
    name: &'static str,
    title: &'static str,
    args: &'static str,
    about: &'static str,
) -> Cap {
    Cap {
        name,
        title,
        args,
        about,
        kind: Kind::Handler,
        ..BASE
    }
}

const fn signal(name: &'static str, title: &'static str, about: &'static str) -> Cap {
    Cap {
        name,
        title,
        about,
        kind: Kind::Signal,
        worlds: Worlds::Sheet,
        ..BASE
    }
}

const fn action(
    name: &'static str,
    title: &'static str,
    needs: Option<&'static str>,
    about: &'static str,
) -> Cap {
    Cap {
        name,
        title,
        about,
        kind: Kind::Action,
        needs,
        worlds: Worlds::Sheet,
        ..BASE
    }
}

/// Только на листе.
const fn sheet(c: Cap) -> Cap {
    Cap {
        worlds: Worlds::Sheet,
        ..c
    }
}

/// И на листе, и в объёме.
const fn both(c: Cap) -> Cap {
    Cap {
        worlds: Worlds::Both,
        ..c
    }
}

/// Поля `me`: что движок пишет перед вызовом скрипта и что читает после.
pub const ME: &[Cap] = &[
    given(
        "x",
        "место X",
        Ty::Number,
        "где предмет по X, метры; скрипт предмета может записать новое место",
    ),
    given(
        "y",
        "место Y",
        Ty::Number,
        "где предмет по Y, метры; можно записать новое место",
    ),
    given(
        "z",
        "место Z",
        Ty::Number,
        "где предмет по Z, метры (10.4: в 3D-сцене; в 2D всегда 0); в 3D можно записать",
    ),
    given("vx", "скорость X", Ty::Number, "скорость по X, м/с"),
    given("vy", "скорость Y", Ty::Number, "скорость по Y, м/с"),
    given(
        "vz",
        "скорость Z",
        Ty::Number,
        "скорость по Z, м/с (в 3D-сцене)",
    ),
    sheet(given("on_ground", "стоит", Ty::Bool, "стоит на земле")),
    sheet(given(
        "wall",
        "стена сбоку",
        Ty::Number,
        "стена сбоку: -1 слева, 1 справа, 0 нет",
    )),
    sheet(given(
        "edge",
        "обрыв",
        Ty::Number,
        "обрыв у ног: -1 слева, 1 справа, 0 нет (обрыв с обеих сторон — куда идёт)",
    )),
    sheet(given(
        "arrived",
        "пришёл",
        Ty::Bool,
        "дошёл до места go_x, go_y",
    )),
    sheet(given(
        "no_path",
        "нет пути",
        Ty::Bool,
        "до места go_x, go_y не дойти: высоко, далеко или под ним нет опоры",
    )),
    sheet(given(
        "face",
        "смотрит",
        Ty::Number,
        "куда смотрит: -1 влево, 1 вправо; можно записать, чтобы повернуться",
    )),
    sheet(given("hp", "здоровье", Ty::Number, "здоровье")),
    given("alive", "цел", Ty::Bool, "цел (не разбит)"),
    sheet(given(
        "touching",
        "касается героя",
        Ty::Bool,
        "касается героя",
    )),
    given("time", "время", Ty::Seconds, "время сцены, секунды"),
    given(
        "name",
        "имя",
        Ty::Text,
        "имя предмета из файла сцены (9.10); есть, когда скрипт стоит у предмета сцены",
    ),
    given(
        "id",
        "номер",
        Ty::Number,
        "номер предмета (9.10): me можно передать в scene.*, например scene.signal(me, …)",
    ),
    given(
        "props",
        "свойства",
        Ty::Table,
        "свойства предмета из файла сцены (9.8): me.props.damage, русское имя — me.props[\"цвет\"]",
    ),
    given(
        "tags",
        "метки",
        Ty::Table,
        "метки предмета (9.8): if me.tags[\"дверь\"] then … end",
    ),
    given(
        "params",
        "параметры",
        Ty::Table,
        "параметры поведения (ЛА.2): объявлены в params { } вверху файла, значения — из уровня; только читать: me.params.delay",
    ),
    sheet(written(
        "move",
        "бежать",
        Ty::Number,
        "бег: от -1 (влево) до 1 (вправо)",
    )),
    sheet(written(
        "jump",
        "прыгнуть",
        Ty::Bool,
        "прыгнуть в этом шаге",
    )),
    sheet(written(
        "go_x",
        "идти к x",
        Ty::Number,
        "идти по платформам к месту (go_x, go_y): движок сам бежит, прыгает и спрыгивает; nil — стоять",
    )),
    sheet(written(
        "go_y",
        "идти к y",
        Ty::Number,
        "высота места, куда идти (вместе с go_x)",
    )),
    sheet(written(
        "move_y",
        "лететь вверх",
        Ty::Number,
        "летун (dummy с fly: true): от -1 (вниз) до 1 (вверх)",
    )),
    sheet(written(
        "hurt_hero",
        "ранить героя",
        Ty::Number,
        "ранить героя на столько в этом шаге (отбрасывает от врага); 0 — нет",
    )),
    sheet(written("hidden", "спрятан", Ty::Bool, "не виден")),
    sheet(written(
        "collected",
        "подобран",
        Ty::Bool,
        "подобран: движок один раз даёт звон и блёстки",
    )),
];

/// Поля `hero` (только для чтения).
pub const HERO: &[Cap] = &[
    given("x", "герой X", Ty::Number, "где герой по X, метры"),
    given("y", "герой Y", Ty::Number, "где герой по Y, метры"),
    given(
        "z",
        "герой Z",
        Ty::Number,
        "где герой по Z, метры (в 3D — человечек, ступни; в 2D всегда 0)",
    ),
    given("vx", "скорость героя X", Ty::Number, "скорость героя по X"),
    given("vy", "скорость героя Y", Ty::Number, "скорость героя по Y"),
    given(
        "vz",
        "скорость героя Z",
        Ty::Number,
        "скорость героя по Z (в 3D)",
    ),
    sheet(given("striking", "герой бьёт", Ty::Bool, "герой бьёт")),
    func(
        "give",
        "Дать умение",
        "(умение)",
        &[arg("умение", Ty::Text)],
        Ty::Nothing,
        "hero:give(\"dash\") — открыть умение (dash, double_jump, wall_jump, ledge или по-русски: «рывок»); запись ability.<имя> в памяти игры",
    ),
    func(
        "take",
        "Забрать умение",
        "(умение)",
        &[arg("умение", Ty::Text)],
        Ty::Nothing,
        "hero:take(\"dash\") — снова закрыть умение",
    ),
    func(
        "has",
        "Есть умение",
        "(умение)",
        &[arg("умение", Ty::Text)],
        Ty::Bool,
        "hero:has(\"рывок\") — открыто ли умение",
    ),
    func(
        "upgrade",
        "Улучшить умение",
        "(умение)",
        &[arg("умение", Ty::Text)],
        Ty::Nothing,
        "hero:upgrade(\"dash\") — умение на уровень выше (закрытое открывается): рывок длиннее, прыжков в воздухе больше, прыжок от стены сильнее",
    ),
    func(
        "level",
        "Уровень умения",
        "(умение)",
        &[arg("умение", Ty::Text)],
        Ty::Number,
        "hero:level(\"dash\") — уровень умения, 0 — не открыто",
    ),
];

/// Функции `scene` (9.10): найти предметы и что-то с ними сделать.
pub const SCENE: &[Cap] = &[
    func(
        "find",
        "Найти",
        "(\"имя\")",
        &[arg("имя", Ty::Text)],
        Ty::Table,
        "предмет по имени: { id, name, x, y } или nil",
    ),
    func(
        "light",
        "Свет в точке",
        "(x, y)",
        &[arg("x", Ty::Number), arg("y", Ty::Number)],
        Ty::Number,
        "сколько света ламп в точке (0 — темно, 1 — как у лампы рядом); тени учтены",
    ),
    func(
        "tagged",
        "Все с меткой",
        "(\"метка\")",
        &[arg("метка", Ty::Text)],
        Ty::List,
        "список предметов с меткой",
    ),
    func(
        "get",
        "Свойство",
        "(предмет, \"свойство\")",
        &[arg("предмет", Ty::Thing), arg("свойство", Ty::Text)],
        Ty::Value,
        "значение свойства или nil",
    ),
    func(
        "set",
        "Задать свойство",
        "(предмет, \"свойство\", значение)",
        &[
            arg("предмет", Ty::Thing),
            arg("свойство", Ty::Text),
            arg("значение", Ty::Value),
        ],
        Ty::Nothing,
        "damage, burns, hidden, grab действуют сразу",
    ),
    func(
        "open",
        "Открыть",
        "(дверь)",
        &[arg("дверь", Ty::Thing)],
        Ty::Nothing,
        "открыть дверь (в объёме — включить ленту или мотор)",
    ),
    func(
        "close",
        "Закрыть",
        "(дверь)",
        &[arg("дверь", Ty::Thing)],
        Ty::Nothing,
        "закрыть дверь (в объёме — выключить ленту или мотор)",
    ),
    func(
        "toggle",
        "Переключить",
        "(дверь)",
        &[arg("дверь", Ty::Thing)],
        Ty::Nothing,
        "открыть закрытую дверь, закрыть открытую",
    ),
    func(
        "go",
        "Поехать",
        "(платформа)",
        &[arg("платформа", Ty::Thing)],
        Ty::Nothing,
        "платформа поехала по своему пути (в объёме — лента или мотор включились)",
    ),
    func(
        "halt",
        "Встать",
        "(платформа)",
        &[arg("платформа", Ty::Thing)],
        Ty::Nothing,
        "платформа встала, где была (в объёме — лента или мотор выключились)",
    ),
    func(
        "show",
        "Показать",
        "(предмет)",
        &[arg("предмет", Ty::Thing)],
        Ty::Nothing,
        "показать спрятанный предмет: виден, твёрдый, светит",
    ),
    func(
        "hide",
        "Спрятать",
        "(предмет)",
        &[arg("предмет", Ty::Thing)],
        Ty::Nothing,
        "спрятать: не виден и не твёрдый",
    ),
    func(
        "push",
        "Толкнуть",
        "(тело, vx, vy [, vz])",
        &[
            arg("тело", Ty::Thing),
            arg("vx", Ty::Number),
            arg("vy", Ty::Number),
            opt("vz", Ty::Number),
        ],
        Ty::Nothing,
        "толкнуть: добавить скорость (vz — в 3D, можно не писать)",
    ),
    func(
        "signal",
        "Сигнал скрипту",
        "(предмет, \"имя\")",
        &[arg("предмет", Ty::Thing), arg("имя", Ty::Text)],
        Ty::Nothing,
        "сказать скрипту предмета: его on_signal(me, имя, от кого)",
    ),
    func(
        "spawn",
        "Создать",
        "(\"образец\", x, y [, vx, vy])",
        &[
            arg("образец", Ty::Text),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            opt("vx", Ty::Number),
            opt("vy", Ty::Number),
        ],
        Ty::Nothing,
        "новое тело образца с spawn в файле сцены; в 3D — scene.spawn(\"образец\", x, y, z, vx, vy, vz)",
    ),
    func(
        "place",
        "Поставить блок",
        "(\"метка\", x, y, z)",
        &[
            arg("метка", Ty::Text),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("z", Ty::Number),
        ],
        Ty::Nothing,
        "уровень 3D из блоков: метка (имя или буква) в клетку под точкой; соседние детали перестроятся сами",
    ),
    func(
        "remove",
        "Убрать блок",
        "(x, y, z)",
        &[
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("z", Ty::Number),
        ],
        Ty::Nothing,
        "уровень 3D из блоков: клетка под точкой пустеет, соседние детали перестроятся сами",
    ),
    sheet(func(
        "shoot",
        "Выстрелить",
        "(x, y, vx, vy [, урон])",
        &[
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("vx", Ty::Number),
            arg("vy", Ty::Number),
            opt("урон", Ty::Number),
        ],
        Ty::Nothing,
        "снаряд: летит прямо, ранит героя касанием (урон 1, если не сказано), гаснет о стену или через 3 с",
    )),
    func(
        "sound",
        "Звук",
        "(\"отклик\", x, y [, сила])",
        &[
            arg("отклик", Ty::Text),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            opt("сила", Ty::Number),
        ],
        Ty::Nothing,
        "звук: step, pickup, jump, land, dash, swing, hit, hurt, puff, wood, metal, stone, rubber — или файл от папки сцены: scene.sound(\"sounds/clack.wav\", x, y)",
    ),
    sheet(func(
        "burst",
        "Частицы",
        "(\"отклик\", x, y [, сила, куда])",
        &[
            arg("отклик", Ty::Text),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            opt("сила", Ty::Number),
            opt("куда", Ty::Number),
        ],
        Ty::Nothing,
        "частицы тех же откликов (куда: -1, 0, 1)",
    )),
    func(
        "travel",
        "На другой уровень",
        "(уровень [, точка])",
        &[arg("уровень", Ty::Text), opt("точка", Ty::Text)],
        Ty::Nothing,
        "герой уходит на другой уровень: файл от папки проекта и имя предмета, у которого появится",
    ),
    func(
        "music",
        "Музыка",
        "([файл])",
        &[opt("файл", Ty::Text)],
        Ty::Nothing,
        "сменить музыку уровня на файл WAV или OGG (путь от папки сцены); без файла — встроенная музыка",
    ),
    func(
        "acoustics",
        "Акустика",
        "([заготовка [, поправки]])",
        &[opt("заготовка", Ty::Text), opt("поправки", Ty::Table)],
        Ty::Nothing,
        "эхо и глухота звуков игры: \"open\", \"room\", \"hall\", \"cave\", \"underwater\" и поправки {echo, room, time, muffle}; без заготовки — как в файле уровня",
    ),
    func(
        "shake",
        "Тряска",
        "(размах [, секунды])",
        &[arg("размах", Ty::Number), opt("секунды", Ty::Seconds)],
        Ty::Nothing,
        "тряска камеры",
    ),
    func(
        "camera",
        "Камера",
        "([имя [, секунды]])",
        &[opt("имя", Ty::Text), opt("секунды", Ty::Seconds)],
        Ty::Nothing,
        "показывать уровень камерой с этим именем (сцена 3D, Кам.1); без имени — снова камера героя",
    ),
    func(
        "menu",
        "В главное меню",
        "()",
        &[],
        Ty::Nothing,
        "открыть главное меню игры, мир стоит за ним (новелла кончила главу, Нв.2)",
    ),
    func(
        "dig",
        "Выкопать",
        "(x, y, радиус)",
        &[
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("радиус", Ty::Number),
        ],
        Ty::Nothing,
        "выкопать круг земли (2D-сцена с earth); в 3D — scene.dig(x, y, z, радиус): яма шаром",
    ),
    func(
        "fill",
        "Засыпать",
        "(x, y, радиус [, \"earth\"])",
        &[
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("радиус", Ty::Number),
            opt("материал", Ty::Text),
        ],
        Ty::Nothing,
        "заполнить круг: earth, stone, sand; в 3D — scene.fill(x, y, z, радиус): насыпь шаром",
    ),
    func(
        "ray",
        "Луч",
        "(x, y, dx, dy, длина)",
        &[
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("dx", Ty::Number),
            arg("dy", Ty::Number),
            arg("длина", Ty::Number),
        ],
        Ty::Table,
        "луч: { x, y, nx, ny, dist, name, id } или nil; в 3D — scene.ray(x, y, z, dx, dy, dz, длина)",
    ),
    func(
        "hole",
        "Дырка от пули",
        "(предмет, x, y, z, размер [, дешёвая])",
        &[
            arg("предмет", Ty::Thing),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("z", Ty::Number),
            arg("размер", Ty::Number),
            opt("дешёвая", Ty::Bool),
        ],
        Ty::Nothing,
        "дырка в предмете 3D со сплошным материалом в точке мира (обычно из scene.ray): выемка с подпалиной; дешёвая — только след",
    ),
    func(
        "stain",
        "Пятно",
        "(предмет, x, y, z, размер [, \"blood\" [, густота]])",
        &[
            arg("предмет", Ty::Thing),
            arg("x", Ty::Number),
            arg("y", Ty::Number),
            arg("z", Ty::Number),
            arg("размер", Ty::Number),
            opt("вид", Ty::Text),
            opt("густота", Ty::Number),
        ],
        Ty::Nothing,
        "пятно на предмете 3D со сплошным материалом: blood, dirt, soot, water, scorch; густота 0…1",
    ),
];

/// Функции `input` (9.13в): действия игрока.
pub const INPUT: &[Cap] = &[
    sheet(func(
        "held",
        "Зажато",
        "(\"действие\")",
        &[arg("действие", Ty::Text)],
        Ty::Bool,
        "input.held(\"фонарь\") — зажато ли действие игрока (встроенное или из actions сцены)",
    )),
    sheet(func(
        "pressed",
        "Нажато",
        "(\"действие\")",
        &[arg("действие", Ty::Text)],
        Ty::Bool,
        "input.pressed(\"фонарь\") — нажато ли действие с прошлого шага",
    )),
];

/// `story.*` (Сю.5).
pub const STORY: &[Cap] = &[
    func(
        "talk",
        "Начать разговор",
        "(диалог)",
        &[arg("диалог", Ty::Text)],
        Ty::Bool,
        "начать разговор; false — уже идёт другой",
    ),
    func(
        "busy",
        "Идёт разговор",
        "()",
        &[],
        Ty::Bool,
        "идёт ли разговор",
    ),
    func(
        "resume",
        "Вернуться в сюжет",
        "()",
        &[],
        Ty::Bool,
        "закончить игровую вставку новеллы: сюжет идёт дальше; false — вставки не было",
    ),
    func(
        "playing",
        "Идёт вставка",
        "()",
        &[],
        Ty::Bool,
        "идёт ли игровая вставка новеллы (карточка «Игра»)",
    ),
    func(
        "get",
        "Переменная мира",
        "(переменная)",
        &[arg("переменная", Ty::Text)],
        Ty::Value,
        "значение переменной мира",
    ),
    func(
        "set",
        "Записать переменную",
        "(переменная, значение)",
        &[arg("переменная", Ty::Text), arg("значение", Ty::Value)],
        Ty::Nothing,
        "записать переменную мира",
    ),
    func(
        "seen",
        "Разговор был",
        "(диалог)",
        &[arg("диалог", Ty::Text)],
        Ty::Bool,
        "был ли уже этот разговор",
    ),
    func(
        "hour",
        "Час игры",
        "()",
        &[],
        Ty::Number,
        "час игры, 0–24 (с долями): день идёт 24 минуты",
    ),
];

/// `quest.*` (Сю.5).
pub const QUEST: &[Cap] = &[
    func(
        "start",
        "Взять задание",
        "(задание)",
        &[arg("задание", Ty::Text)],
        Ty::Nothing,
        "взять задание: первая стадия",
    ),
    func(
        "add",
        "Продвинуть цель",
        "(задание, цель, сколько)",
        &[
            arg("задание", Ty::Text),
            arg("цель", Ty::Text),
            opt("сколько", Ty::Number),
        ],
        Ty::Nothing,
        "продвинуть цель текущей стадии (сколько — по умолчанию 1)",
    ),
    func(
        "stage",
        "Стадия задания",
        "(задание [, стадия])",
        &[arg("задание", Ty::Text), opt("стадия", Ty::Text)],
        Ty::Text,
        "текущая стадия; со вторым аргументом — перейти на стадию",
    ),
    func(
        "state",
        "Состояние задания",
        "(задание)",
        &[arg("задание", Ty::Text)],
        Ty::Text,
        "\"none\", \"active\", \"done\" или \"failed\"",
    ),
    func(
        "complete",
        "Задание выполнено",
        "(задание)",
        &[arg("задание", Ty::Text)],
        Ty::Nothing,
        "задание выполнено",
    ),
    func(
        "fail",
        "Задание провалено",
        "(задание)",
        &[arg("задание", Ty::Text)],
        Ty::Nothing,
        "задание провалено",
    ),
];

/// `npc.*` (Сю.9): память и отношения персонажей.
pub const NPC: &[Cap] = &[
    func(
        "block",
        "Блок персонажа",
        "(персонаж, блок)",
        &[arg("персонаж", Ty::Text), arg("блок", Ty::Text)],
        Ty::Table,
        "блок персонажа (Бл.1): npc.block(\"kuznec\", \"harakteristiki\").sila; nil — блока нет",
    ),
    func(
        "remember",
        "Запомнить",
        "(персонаж, факт, текст [, важность])",
        &[
            arg("персонаж", Ty::Text),
            arg("факт", Ty::Text),
            arg("текст", Ty::Text),
            opt("важность", Ty::Number),
        ],
        Ty::Nothing,
        "персонаж запомнил (важность 1–10, по умолчанию 5; 10 — навсегда)",
    ),
    func(
        "knows",
        "Помнит",
        "(персонаж, факт)",
        &[arg("персонаж", Ty::Text), arg("факт", Ty::Text)],
        Ty::Bool,
        "помнит ли персонаж факт",
    ),
    func(
        "forget",
        "Забыть",
        "(персонаж, факт)",
        &[arg("персонаж", Ty::Text), arg("факт", Ty::Text)],
        Ty::Nothing,
        "персонаж забыл факт",
    ),
    func(
        "relation",
        "Отношение",
        "(персонаж, к кому [, прибавить])",
        &[
            arg("персонаж", Ty::Text),
            arg("к кому", Ty::Text),
            opt("прибавить", Ty::Number),
        ],
        Ty::Number,
        "отношение (число); с третьим аргументом — сначала прибавить",
    ),
    func(
        "place",
        "Где персонаж",
        "(персонаж)",
        &[arg("персонаж", Ty::Text)],
        Ty::Text,
        "где персонаж сейчас по распорядку дня (имя места) или nil",
    ),
    func(
        "doing",
        "Чем занят",
        "(персонаж)",
        &[arg("персонаж", Ty::Text)],
        Ty::Text,
        "чем занят по распорядку (\"rabotaet\", \"spit\"…) или nil",
    ),
    func(
        "near",
        "Персонаж рядом",
        "(персонаж, метры)",
        &[arg("персонаж", Ty::Text), arg("метры", Ty::Number)],
        Ty::Nothing,
        "сказать сюжету, как далеко персонаж от героя: ближних считают чаще и слышат",
    ),
];

/// Общие функции скрипта (без таблицы).
pub const GLOBAL: &[Cap] = &[
    func(
        "ease",
        "Плавность",
        "(имя, доля времени)",
        &[arg("имя", Ty::Text), arg("доля времени", Ty::Number)],
        Ty::Number,
        "ease(\"out_back\", t) — доля пути 0…1 на доле времени t по кривой движка (как на easings.net: in_sine, out_cubic, in_out_bounce…)",
    ),
    func(
        "wait",
        "Ждать",
        "(секунды)",
        &[arg("секунды", Ty::Seconds)],
        Ty::Nothing,
        "wait(секунды) — подождать внутри update или обработчика, потом продолжить",
    ),
    func(
        "params",
        "Параметры поведения",
        "({ имя = значение, … })",
        &[arg("таблица", Ty::Table)],
        Ty::Table,
        "params { delay = seconds(0.5, \"Задержка\") } — вверху файла: что можно настроить у предмета в уровне; значения — в me.params",
    ),
    func(
        "emits",
        "Сигналы поведения",
        "({ \"имя\", … })",
        &[arg("имена", Ty::List)],
        Ty::Nothing,
        "emits { \"сработала\" } — вверху файла: какие сигналы шлёт поведение (для проводов и узлов)",
    ),
    func(
        "seconds",
        "Параметр: секунды",
        "(число, подпись)",
        &[arg("число", Ty::Seconds), opt("подпись", Ty::Text)],
        Ty::Table,
        "seconds(0.5, \"Задержка\") — параметр-время в params { }",
    ),
    func(
        "number",
        "Параметр: число",
        "(число, подпись, от, до)",
        &[
            arg("число", Ty::Number),
            opt("подпись", Ty::Text),
            opt("от", Ty::Number),
            opt("до", Ty::Number),
        ],
        Ty::Table,
        "number(1, \"Урон\", 0, 10) — параметр-число в params { }, можно с пределами",
    ),
    func(
        "flag",
        "Параметр: да/нет",
        "(да/нет, подпись)",
        &[arg("да/нет", Ty::Bool), opt("подпись", Ty::Text)],
        Ty::Table,
        "flag(true, \"Включено\") — параметр-переключатель в params { }",
    ),
    func(
        "text",
        "Параметр: текст",
        "(текст, подпись)",
        &[arg("текст", Ty::Text), opt("подпись", Ty::Text)],
        Ty::Table,
        "text(\"\", \"Надпись\") — параметр-текст в params { }",
    ),
    func(
        "thing",
        "Параметр: предмет",
        "(имя, подпись)",
        &[arg("имя", Ty::Thing), opt("подпись", Ty::Text)],
        Ty::Table,
        "thing(\"\", \"Цель\") — параметр: имя предмета уровня в params { }",
    ),
    func(
        "sound",
        "Параметр: звук",
        "(путь, подпись)",
        &[arg("путь", Ty::Text), opt("подпись", Ty::Text)],
        Ty::Table,
        "sound(\"sounds/clack.wav\", \"Звук\") — параметр: звук в params { }",
    ),
];

/// Функции из `GLOBAL`, которые есть только у файла скрипта (ставятся при загрузке), а
/// не у всего Luau.
pub const PER_FILE: &[&str] = &["params", "emits"];

/// Команды экрана для скриптов экранов (`ui/*.luau`): кнопка зовёт функцию, функция —
/// `ui.close()`. Их кладёт хозяин экрана (песочница и «Симуляция» редактора) через
/// `Scripts::add_commands("ui", &names(UI), …)`; у скриптов предметов их нет.
pub const UI: &[Cap] = &[
    func(
        "open",
        "Открыть экран",
        "(экран)",
        &[arg("экран", Ty::Text)],
        Ty::Nothing,
        "ui.open(\"Settings\") — показать экран этого файла поверх текущего",
    ),
    func(
        "back",
        "Назад",
        "()",
        &[],
        Ty::Nothing,
        "ui.back() — вернуться к прошлому экрану",
    ),
    func(
        "close",
        "Закрыть",
        "()",
        &[],
        Ty::Nothing,
        "ui.close() — спрятать интерфейс, вернуться в игру",
    ),
    func(
        "quit",
        "Выйти из игры",
        "()",
        &[],
        Ty::Nothing,
        "ui.quit() — закрыть игру",
    ),
    func(
        "log",
        "В журнал",
        "(текст…)",
        &[arg("текст", Ty::Value)],
        Ty::Nothing,
        "ui.log(\"текст\") — строка в журнал движка (для проверки кнопок)",
    ),
    func(
        "next_lang",
        "Следующий язык",
        "()",
        &[],
        Ty::Nothing,
        "ui.next_lang() — переключить язык интерфейса по кругу",
    ),
    func(
        "next_theme",
        "Следующая тема",
        "()",
        &[],
        Ty::Nothing,
        "ui.next_theme() — переключить оформление по кругу",
    ),
];

/// Память игры, слой «игра» (Жн.1): `progress.get`, `progress.set`… — то же в двух
/// других слоях.
pub const PROGRESS: &[Cap] = &[
    func(
        "get",
        "Взять из памяти",
        "(имя [, иначе])",
        &[arg("имя", Ty::Text), opt("иначе", Ty::Value)],
        Ty::Value,
        "progress.get(\"most_open\", false) — записанное значение; записи нет — второе (или nil)",
    ),
    func(
        "has",
        "Есть в памяти",
        "(имя)",
        &[arg("имя", Ty::Text)],
        Ty::Bool,
        "progress.has(\"most_open\") — записано ли такое имя",
    ),
    func(
        "set",
        "Записать в память",
        "(имя, значение)",
        &[arg("имя", Ty::Text), arg("значение", Ty::Value)],
        Ty::Nothing,
        "progress.set(\"most_open\", true) — да/нет, число или текст; nil — стереть",
    ),
    func(
        "add",
        "Прибавить в памяти",
        "(имя [, сколько])",
        &[arg("имя", Ty::Text), opt("сколько", Ty::Number)],
        Ty::Number,
        "progress.add(\"most_open\", 1) — прибавить к числу (записи не было — от нуля), ответ — новое",
    ),
];

/// Память игры, слой «забег» (Жн.1): `run.get`, `run.set`… — то же в двух
/// других слоях.
pub const RUN: &[Cap] = &[
    func(
        "get",
        "Взять из памяти",
        "(имя [, иначе])",
        &[arg("имя", Ty::Text), opt("иначе", Ty::Value)],
        Ty::Value,
        "run.get(\"kills\", false) — записанное значение; записи нет — второе (или nil)",
    ),
    func(
        "has",
        "Есть в памяти",
        "(имя)",
        &[arg("имя", Ty::Text)],
        Ty::Bool,
        "run.has(\"kills\") — записано ли такое имя",
    ),
    func(
        "set",
        "Записать в память",
        "(имя, значение)",
        &[arg("имя", Ty::Text), arg("значение", Ty::Value)],
        Ty::Nothing,
        "run.set(\"kills\", true) — да/нет, число или текст; nil — стереть",
    ),
    func(
        "add",
        "Прибавить в памяти",
        "(имя [, сколько])",
        &[arg("имя", Ty::Text), opt("сколько", Ty::Number)],
        Ty::Number,
        "run.add(\"kills\", 1) — прибавить к числу (записи не было — от нуля), ответ — новое",
    ),
    func(
        "reset",
        "Новый забег",
        "()",
        &[],
        Ty::Nothing,
        "run.reset() — забыть забег (герой погиб, начался новый круг); игра и профиль остаются",
    ),
];

/// Память игры, слой «профиль» (Жн.1): `profile.get`, `profile.set`… — то же в двух
/// других слоях.
pub const PROFILE: &[Cap] = &[
    func(
        "get",
        "Взять из памяти",
        "(имя [, иначе])",
        &[arg("имя", Ty::Text), opt("иначе", Ty::Value)],
        Ty::Value,
        "profile.get(\"best_time\", false) — записанное значение; записи нет — второе (или nil)",
    ),
    func(
        "has",
        "Есть в памяти",
        "(имя)",
        &[arg("имя", Ty::Text)],
        Ty::Bool,
        "profile.has(\"best_time\") — записано ли такое имя",
    ),
    func(
        "set",
        "Записать в память",
        "(имя, значение)",
        &[arg("имя", Ty::Text), arg("значение", Ty::Value)],
        Ty::Nothing,
        "profile.set(\"best_time\", true) — да/нет, число или текст; nil — стереть",
    ),
    func(
        "add",
        "Прибавить в памяти",
        "(имя [, сколько])",
        &[arg("имя", Ty::Text), opt("сколько", Ty::Number)],
        Ty::Number,
        "profile.add(\"best_time\", 1) — прибавить к числу (записи не было — от нуля), ответ — новое",
    ),
];

/// Команды игры из скриптов экранов: `game.respawn()` (работает в сцене с героем).
pub const GAME: &[Cap] = &[
    func(
        "respawn",
        "Герой в начало",
        "()",
        &[],
        Ty::Nothing,
        "game.respawn() — герой в начало уровня с полным здоровьем",
    ),
    func(
        "heal",
        "Здоровье",
        "(сколько)",
        &[arg("сколько", Ty::Number)],
        Ty::Nothing,
        "game.heal(3) — здоровье героя: от 1 до наибольшего",
    ),
    func(
        "give",
        "Положить в сумку",
        "(предмет, сколько)",
        &[arg("предмет", Ty::Text), opt("сколько", Ty::Number)],
        Ty::Nothing,
        "game.give(\"Меч\", 1) — положить в сумку; такой уже есть — к нему",
    ),
    func(
        "take",
        "Забрать из сумки",
        "(предмет, сколько)",
        &[arg("предмет", Ty::Text), opt("сколько", Ty::Number)],
        Ty::Nothing,
        "game.take(\"Меч\", 1) — забрать из сумки; кончился — ячейки нет",
    ),
    func(
        "move",
        "Переложить в сумке",
        "(откуда, куда)",
        &[arg("откуда", Ty::Number), arg("куда", Ty::Number)],
        Ty::Nothing,
        "game.move(1, 3) — поменять местами ячейки сумки (номера с 1)",
    ),
    func(
        "spend",
        "Потратить монеты",
        "(сколько)",
        &[arg("сколько", Ty::Number)],
        Ty::Nothing,
        "game.spend(5) — потратить монеты героя; не хватает — ничего не тратится",
    ),
    func(
        "next_level",
        "Дальше",
        "()",
        &[],
        Ty::Nothing,
        "game.next_level() — после «Уровень пройден»: перейти на следующий уровень",
    ),
    func(
        "load_checkpoint",
        "С флажка",
        "()",
        &[],
        Ty::Nothing,
        "game.load_checkpoint() — после «Герой повержен»: вернуться к последнему сохранению",
    ),
    func(
        "main_menu",
        "В главное меню",
        "()",
        &[],
        Ty::Nothing,
        "game.main_menu() — открыть главное меню игры (мир стоит за ним)",
    ),
];

/// Имена возможностей: для `Scripts::add_commands`.
pub fn names(caps: &[Cap]) -> Vec<&'static str> {
    caps.iter().map(|c| c.name).collect()
}

/// Функции, которые пишет скрипт, а зовёт движок.
pub const HANDLERS: &[Cap] = &[
    handler(
        "update",
        "Каждый шаг",
        "(me, hero, dt)",
        "function update(me, hero, dt) — каждый шаг логики, 60 раз в секунду",
    ),
    sheet(handler(
        "on_touch",
        "Когда коснулся",
        "(me, hero)",
        "function on_touch(me, hero) — герой коснулся предмета",
    )),
    sheet(handler(
        "on_enter",
        "Когда вошёл",
        "(me, hero)",
        "function on_enter(me, hero) — герой вошёл в зону предмета",
    )),
    sheet(handler(
        "on_leave",
        "Когда вышел",
        "(me, hero)",
        "function on_leave(me, hero) — герой вышел из зоны",
    )),
    handler(
        "on_signal",
        "Когда сигнал",
        "(me, name, from)",
        "function on_signal(me, name, from) — сигнал провода (do: Signal) или scene.signal",
    ),
];

/// Сигналы предметов (9.9): «когда» у провода. Как в файле уровня.
pub const SIGNALS: &[Cap] = &[
    both(signal("Pressed", "нажата", "кнопку нажали")),
    both(signal("Released", "отпущена", "кнопку отпустили")),
    signal(
        "Touched",
        "коснулся",
        "герой начал касаться предмета (прямоугольник touch или фигур)",
    ),
    both(signal("Entered", "вошёл", "герой вошёл в зону предмета")),
    both(signal("Left", "вышел", "герой вышел из зоны")),
    both(signal("Broken", "разбит", "враг разбит")),
    signal("Timer", "таймер", "сработал таймер"),
    signal("Arrived", "доехала", "платформа по пути доехала до точки"),
    both(signal(
        "Reached",
        "точка взята",
        "герой коснулся контрольной точки, и она стала текущей",
    )),
    signal("Unlocked", "набрано", "счётчик набрал сколько нужно"),
    signal("Locked", "не набрано", "счётчик снова меньше нужного"),
    both(signal("Opened", "открылась", "дверь открылась до конца")),
    both(signal("Closed", "закрылась", "дверь закрылась до конца")),
    signal(
        "Taken",
        "взят",
        "герой поднял предмет или взялся его тянуть",
    ),
    signal("Flooded", "залило", "датчик залило водой"),
    signal("Drained", "осушено", "вода с датчика ушла"),
    both(signal(
        "Used",
        "сделали",
        "герой сделал действие «Места» (spot): подошёл и нажал «взять»",
    )),
    signal("Lit", "освещён", "на датчик света упало достаточно света"),
    signal("Dark", "в тени", "датчик света в тени"),
    signal("Ignited", "загорелся", "предмет с материалом загорелся"),
    signal("Burnt", "сгорел", "предмет с материалом сгорел и пропал"),
    signal("Melted", "растаял", "предмет с материалом растаял и пропал"),
    signal("Frozen", "замёрз", "предмет с материалом замёрз"),
    signal("Soaked", "намок", "предмет с материалом намок"),
    signal("Powered", "под током", "по предмету с материалом пошёл ток"),
    signal(
        "Unpowered",
        "без тока",
        "ток по предмету с материалом пропал",
    ),
];

/// Действия проводов (9.9): «что» у провода. Как в файле уровня.
pub const ACTIONS: &[Cap] = &[
    both(action("Open", "открыть", Some("door"), "открыть дверь")),
    both(action("Close", "закрыть", Some("door"), "закрыть дверь")),
    both(action(
        "Toggle",
        "переключить",
        Some("door"),
        "открыть закрытую, закрыть открытую",
    )),
    both(action(
        "Show",
        "показать",
        None,
        "показать предмет (и его твёрдое)",
    )),
    both(action(
        "Hide",
        "спрятать",
        None,
        "спрятать предмет: не виден и не твёрдый",
    )),
    both(action(
        "Signal",
        "сигнал скрипту",
        Some("script"),
        "сказать скрипту предмета: его on_signal(me, сигнал, от кого)",
    )),
    both(action(
        "Start",
        "поехать",
        Some("path"),
        "платформа по пути поехала (в объёме — лента или мотор включились)",
    )),
    both(action(
        "Stop",
        "встать",
        Some("path"),
        "платформа по пути встала, где была (в объёме — лента или мотор выключились)",
    )),
    action("Count", "плюс один", Some("counter"), "счётчику плюс один"),
    action(
        "Uncount",
        "минус один",
        Some("counter"),
        "счётчику минус один",
    ),
    action(
        "Reset",
        "сбросить",
        Some("counter"),
        "счётчик снова с начального числа",
    ),
    action(
        "Talk",
        "заговорить",
        Some("talk"),
        "начать разговор предмета: его диалог из talk",
    ),
    action(
        "Enter",
        "войти",
        None,
        "герой входит: появляется у предмета-цели; цель на другом листе — игра переходит на тот лист",
    ),
    action(
        "Travel",
        "перейти",
        Some("exit"),
        "перейти на другой уровень: тот, куда ведёт выход (exit) предмета-цели",
    ),
    action(
        "Play",
        "сыграть звук",
        Some("sound"),
        "сыграть звук предмета-цели (файл из его sound) из его места",
    ),
];

/// Раздел каталога: таблица Luau или список слов провода.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    /// Имя таблицы Luau (`scene`), пусто — общие функции; для проводов — `wire.on`,
    /// `wire.do`, для обработчиков — `handlers`.
    pub table: &'static str,
    /// Как назвать раздел в подсказке.
    pub title: &'static str,
    pub caps: &'static [Cap],
}

/// Весь каталог по разделам.
pub const SECTIONS: &[Section] = &[
    Section {
        table: "me",
        title: "me — этот предмет",
        caps: ME,
    },
    Section {
        table: "hero",
        title: "hero — герой",
        caps: HERO,
    },
    Section {
        table: "scene",
        title: "scene — предметы уровня",
        caps: SCENE,
    },
    Section {
        table: "input",
        title: "input — действия игрока",
        caps: INPUT,
    },
    Section {
        table: "story",
        title: "story — сюжет",
        caps: STORY,
    },
    Section {
        table: "quest",
        title: "quest — задания",
        caps: QUEST,
    },
    Section {
        table: "npc",
        title: "npc — память и отношения",
        caps: NPC,
    },
    Section {
        table: "progress",
        title: "progress — память игры (в сохранении, идёт по уровням)",
        caps: PROGRESS,
    },
    Section {
        table: "run",
        title: "run — память забега (до run.reset)",
        caps: RUN,
    },
    Section {
        table: "profile",
        title: "profile — профиль игрока (переживает новую игру)",
        caps: PROFILE,
    },
    Section {
        table: "ui",
        title: "ui — экраны (только скрипты экранов)",
        caps: UI,
    },
    Section {
        table: "game",
        title: "game — игра из экрана (только скрипты экранов)",
        caps: GAME,
    },
    Section {
        table: "",
        title: "общие функции",
        caps: GLOBAL,
    },
    Section {
        table: "handlers",
        title: "события скрипта",
        caps: HANDLERS,
    },
    Section {
        table: "wire.on",
        title: "сигналы предметов",
        caps: SIGNALS,
    },
    Section {
        table: "wire.do",
        title: "действия проводов",
        caps: ACTIONS,
    },
];

/// Раздел по имени таблицы.
pub fn section(table: &str) -> Option<&'static Section> {
    SECTIONS.iter().find(|s| s.table == table)
}

/// Возможность по пути: `scene.open`, `me.x`, `wait`, `handlers.on_touch`,
/// `wire.on.Pressed`, `wire.do.Open`.
pub fn find(path: &str) -> Option<&'static Cap> {
    if let Some(c) = section("").and_then(|s| s.caps.iter().find(|c| c.name == path)) {
        return Some(c);
    }
    let (table, name) = path.rsplit_once('.')?;
    section(table)?.caps.iter().find(|c| c.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_described() {
        for s in SECTIONS {
            let mut names: Vec<&str> = s.caps.iter().map(|c| c.name).collect();
            names.sort_unstable();
            let len = names.len();
            names.dedup();
            assert_eq!(names.len(), len, "повтор имени в разделе «{}»", s.table);
            for c in s.caps {
                assert!(!c.title.is_empty(), "{}.{}: нет названия", s.table, c.name);
                assert!(!c.about.is_empty(), "{}.{}: нет подсказки", s.table, c.name);
                if c.kind == Kind::Function {
                    let required = c.params.iter().filter(|a| !a.optional).count();
                    // Необязательные — только в конце.
                    assert!(
                        c.params[..required].iter().all(|a| !a.optional),
                        "{}.{}: необязательный аргумент раньше обязательного",
                        s.table,
                        c.name
                    );
                }
            }
        }
    }

    /// Что движок кладёт в Luau — ровно то, что описано в каталоге (`me` и `hero`
    /// сверяет `described_fields_match_engine`, `story`/`quest`/`npc` —
    /// `story_functions_match_engine`).
    #[test]
    fn scene_and_input_tables_match_engine() {
        let s = crate::Scripts::new();
        for table in ["scene", "input"] {
            let t: mlua::Table = s.lua.globals().get(table).unwrap();
            let mut got: Vec<String> = t
                .pairs::<String, mlua::Value>()
                .map(|p| p.unwrap().0)
                .collect();
            got.sort();
            let mut described: Vec<String> = section(table)
                .unwrap()
                .caps
                .iter()
                .map(|c| c.name.to_owned())
                .collect();
            described.sort();
            assert_eq!(got, described, "{table}");
        }
        for c in GLOBAL.iter().filter(|c| !PER_FILE.contains(&c.name)) {
            let f: mlua::Value = s.lua.globals().get(c.name).unwrap();
            assert!(f.is_function(), "{} не функция в Luau", c.name);
        }
        // `params` и `emits` — у каждого файла свои.
        let mut s = crate::Scripts::new();
        let checks: String = PER_FILE
            .iter()
            .map(|n| format!("assert(type({n}) == 'function', '{n}')\n"))
            .collect();
        let id = s.load_text("per-file.luau", &format!("{checks}function update() end"));
        let _ = id;
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    /// Обработчики, которые зовёт движок, описаны; `update` зовётся всегда.
    #[test]
    fn handlers_match_engine() {
        use crate::ScriptEvent;
        let events = [
            ScriptEvent::Touch,
            ScriptEvent::Enter,
            ScriptEvent::Leave,
            ScriptEvent::Signal {
                name: String::new(),
                from: String::new(),
            },
        ];
        let mut got: Vec<&str> = events.iter().map(ScriptEvent::handler).collect();
        got.push("update");
        got.sort_unstable();
        let mut described: Vec<&str> = HANDLERS.iter().map(|c| c.name).collect();
        described.sort_unstable();
        assert_eq!(got, described);
    }

    #[test]
    fn finds_by_path() {
        assert_eq!(find("scene.open").unwrap().title, "Открыть");
        assert_eq!(find("wait").unwrap().params[0].ty, Ty::Seconds);
        assert_eq!(find("wire.do.Open").unwrap().needs, Some("door"));
        assert_eq!(find("wire.on.Pressed").unwrap().kind, Kind::Signal);
        assert!(find("scene.burst").unwrap().worlds == Worlds::Sheet);
        assert!(find("scene.nope").is_none());
    }
}
