//! Рабочие пространства редактора, описанные данными.
//!
//! Каждое пространство («Сцена», «Анимация», …) — это набор вкладок в трёх областях вокруг
//! живой сцены: слева, справа и снизу. Что где лежит, записано здесь таблицей, а не в коде
//! рисования: так раскладку потом можно читать из файла, давать её менять мышью или
//! перерисовать интерфейс другим способом, не трогая сами инструменты.

/// Вкладка панели.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tab {
    /// Дерево предметов сцены.
    Hierarchy,
    /// Свойства выбранного предмета или всей сцены.
    Inspector,
    /// Файлы проекта.
    Assets,
    /// Журнал программы.
    Console,
    /// Счётчики кадра.
    Profiler,
    /// Файлы и блоки экранов интерфейса игры (И.5а).
    UiScreens,
    /// Свойства выбранного блока экрана и откуда они взялись (И.5а).
    UiProps,
    UiLogic,
    /// Отладчик экрана: кнопки без действия, тексты, что не влезли, и другие
    /// проблемы открытого экрана (И.11г).
    UiDebug,
    /// Свои действия сцены и клавиши встроенных (Л.6).
    Controls,
    /// Проблемы уровня одним списком: провода, поведения, скрипты (ЛК.4).
    Problems,
    /// Инструмент, который ещё не сделан: название и что в нём будет.
    Soon {
        title: &'static str,
        text: &'static str,
    },
}

impl Tab {
    /// Название вкладки.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Hierarchy => "Иерархия",
            Tab::Inspector => "Инспектор",
            Tab::Assets => "Ассеты",
            Tab::Console => "Консоль",
            Tab::Profiler => "Профайлер",
            Tab::UiScreens => "Экран",
            Tab::UiProps => "Стиль",
            Tab::UiLogic => "Поведение",
            Tab::UiDebug => "Отладчик экрана",
            Tab::Controls => "Управление",
            Tab::Problems => "Проблемы",
            Tab::Soon { title, .. } => title,
        }
    }
}

/// Область вокруг сцены.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Left,
    Right,
    Bottom,
}

impl Side {
    #[cfg(test)]
    pub(crate) const ALL: [Side; 3] = [Side::Left, Side::Right, Side::Bottom];
}

/// Рабочее пространство: вкладка верхней полосы, к какому этапу работы над игрой она
/// относится, и вкладки трёх областей — с них начинается раскладка панелей (`ui/docks.rs`),
/// дальше вкладки можно перетаскивать мышью.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Workspace {
    pub name: &'static str,
    /// Что в этом пространстве делают (подсказка над вкладкой).
    pub hint: &'static str,
    pub left: &'static [Tab],
    pub right: &'static [Tab],
    pub bottom: &'static [Tab],
}

impl Workspace {
    pub(crate) fn tabs(&self, side: Side) -> &'static [Tab] {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
        }
    }
}

const fn soon(title: &'static str, text: &'static str) -> Tab {
    Tab::Soon { title, text }
}

/// Все рабочие пространства в порядке работы над игрой: замысел и сюжет, ассеты, мир,
/// логика, интерфейс игры, сборка.
pub(crate) const WORKSPACES: &[Workspace] = &[
    // «Сюжет» рисует себя сам на всё место (Сю.2, `story_ui.rs`), как Obsidian: панели
    // ниже не видны.
    Workspace {
        name: STORY_WORKSPACE,
        hint: "Сюжет: персонажи, диалоги, задания, переменные мира, переводы (папка story)",
        left: &[],
        right: &[],
        bottom: &[Tab::Console],
    },
    // «Данные» (Д.1, docs/game-data.md) тоже рисуют себя сами на всё место: таблицы
    // предметов, еды, врагов — как CastleDB.
    Workspace {
        name: DATA_WORKSPACE,
        hint: "Данные игры: таблицы предметов, еды, врагов (папка data)",
        left: &[],
        right: &[],
        bottom: &[Tab::Console],
    },
    // «Речь» (Рч.3, решение 0027) тоже на всё место: мастерская диалоговой системы — проверка
    // набора, превью разговора с разбором, кто что знает, формы слов (`speech_ui.rs`).
    Workspace {
        name: SPEECH_WORKSPACE,
        hint: "Речь: жители, которые отвечают из своих знаний, — проверка набора, превью разговора \
               с разбором «почему так», кто что знает, формы слов (папка dialog)",
        left: &[],
        right: &[],
        bottom: &[Tab::Console],
    },
    // «Ассеты» — всегда проводник на всё окно (Э.1): файлы, перенос, конвертация,
    // предпросмотр. Редакторы живут во вкладках по делу: модели — в «Формах», скрипты —
    // в «Логике» (решение Романа 2026-12-06).
    Workspace {
        name: ASSETS_WORKSPACE,
        hint: "Файлы проекта, как в проводнике Windows: двойной щелчок открывает файл во вкладке, \
               где его правят",
        left: &[],
        right: &[],
        bottom: &[Tab::Console],
    },
    Workspace {
        name: "Мир",
        hint: "Уровни и сцены: что где стоит",
        left: &[Tab::Hierarchy],
        right: &[Tab::Inspector],
        bottom: &[Tab::Assets, Tab::Console, Tab::Profiler],
    },
    // Редактор моделей формы (М.2): одна модель на подставке, глина и лепка. Без открытой
    // модели — список моделей проекта на всё место.
    Workspace {
        name: SHAPES_WORKSPACE,
        hint: "Модели формы: детали, глина, лепка (файлы .rshape)",
        left: &[Tab::Hierarchy],
        right: &[Tab::Inspector],
        bottom: &[Tab::Assets, Tab::Console, Tab::Profiler],
    },
    Workspace {
        name: LOGIC_WORKSPACE,
        // Страница «Уровень» (ЛК.1); «Поведения» и «Журнал игры» рисуются на всё место
        // (`logic_ui/pages.rs`).
        hint: "Поведение: провода, детали, поведения предметов, управление",
        left: &[Tab::Hierarchy],
        right: &[
            Tab::Inspector,
            soon(
                "Физика",
                "Тело, коллайдер и сочленения выбранного предмета (Rapier).",
            ),
        ],
        bottom: &[Tab::Problems, Tab::Controls, Tab::Console],
    },
    Workspace {
        name: "Интерфейс",
        hint: "Меню, здоровье и другие экраны игры (файлы .rui папки ui)",
        left: &[Tab::UiScreens],
        right: &[Tab::UiProps, Tab::UiLogic],
        // Внизу свёрнуто с начала: экрану нужно место, а проблемы видно числом на
        // вкладке «Отладчик экрана».
        bottom: &[Tab::UiDebug, Tab::Console],
    },
    // «Сборка» (Сб.1, `build_ui.rs`) тоже на всё место: слева категории настроек и кнопки
    // «Проверить» и «Собрать», справа — настройки категории.
    Workspace {
        name: BUILD_WORKSPACE,
        hint: "Настройки проекта, проверка и сборка игры для игроков",
        left: &[],
        right: &[],
        bottom: &[Tab::Console],
    },
];

/// Имя пространства «Сборка».
pub(crate) const BUILD_WORKSPACE: &str = "Сборка";

/// Имя пространства «Сюжет».
pub(crate) const STORY_WORKSPACE: &str = "Сюжет";

/// Имя пространства «Данные».
pub(crate) const DATA_WORKSPACE: &str = "Данные";

/// Имя пространства «Речь» (Рч.3).
pub(crate) const SPEECH_WORKSPACE: &str = "Речь";

/// Пространство с проводником файлов проекта.
pub(crate) const ASSETS_WORKSPACE: &str = "Ассеты";

/// Пространство редактора моделей формы.
pub(crate) const SHAPES_WORKSPACE: &str = "Формы";

/// Пространство поведения: свойства, детали, провода, скрипты (Л.1).
pub(crate) const LOGIC_WORKSPACE: &str = "Логика";

/// Пространство с экранами интерфейса игры (И.5а).
pub(crate) const UI_WORKSPACE: &str = "Интерфейс";

/// С какого пространства редактор открывается: «Мир».
pub(crate) const START_WORKSPACE: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_workspace_has_tabs_everywhere() {
        assert!(!WORKSPACES.is_empty());
        // «Сюжет», «Данные», «Речь», «Сборка» и проводник «Ассетов» рисуют себя сами, без
        // общих панелей.
        for w in WORKSPACES.iter().filter(|w| {
            ![
                BUILD_WORKSPACE,
                STORY_WORKSPACE,
                DATA_WORKSPACE,
                SPEECH_WORKSPACE,
                ASSETS_WORKSPACE,
            ]
            .contains(&w.name)
        }) {
            for side in Side::ALL {
                assert!(!w.tabs(side).is_empty(), "{}: пустая область", w.name);
            }
        }
    }

    #[test]
    fn starts_in_world() {
        assert_eq!(WORKSPACES[START_WORKSPACE].name, "Мир");
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = WORKSPACES.iter().map(|w| w.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), WORKSPACES.len());
    }
}
