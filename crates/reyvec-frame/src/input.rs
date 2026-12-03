//! Действия игрока (шаг Д.3в): словарь ввода, общий для окна, мира и графики. Как
//! нажатия доходят до мира, — `reyvec-game` (`InputShared`, `InputFrame`).

/// Действие игрока.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Left,
    Right,
    Up,
    Down,
    Jump,
    Dash,
    /// Удар (6.5).
    Attack,
    /// Взять, бросить (9.6в): поднять лёгкий предмет и бросить его, тяжёлый тянуть.
    Grab,
    /// Сменить героя (9.13б): управление переходит к следующему герою сцены.
    Switch,
}

impl Action {
    pub const ALL: [Self; 9] = [
        Self::Left,
        Self::Right,
        Self::Up,
        Self::Down,
        Self::Jump,
        Self::Dash,
        Self::Attack,
        Self::Grab,
        Self::Switch,
    ];

    /// Название для меню.
    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Влево",
            Self::Right => "Вправо",
            Self::Up => "Вверх",
            Self::Down => "Вниз",
            Self::Jump => "Прыжок",
            Self::Dash => "Рывок",
            Self::Attack => "Удар",
            Self::Grab => "Взять",
            Self::Switch => "Сменить героя",
        }
    }

    /// Имя в файле настроек управления.
    pub fn key(self) -> &'static str {
        match self {
            Self::Left => "влево",
            Self::Right => "вправо",
            Self::Up => "вверх",
            Self::Down => "вниз",
            Self::Jump => "прыжок",
            Self::Dash => "рывок",
            Self::Attack => "удар",
            Self::Grab => "взять",
            Self::Switch => "сменить героя",
        }
    }

    /// Действие по имени из файла настроек.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == name)
    }
}

/// Сколько своих действий может объявить игра (9.13в, `actions` в файле сцены).
pub const GAME_ACTIONS: usize = 16;
