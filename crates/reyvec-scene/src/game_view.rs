//! Состояние игры рядом с кадром (Ар.3б): что видит окно и интерфейс игры, но не
//! видеокарта. Раньше эти типы лежали в договоре кадра `reyvec-frame`; правило
//! `ARCHITECTURE.md` — в договоре только то, что нужно для рисования.

use std::sync::Arc;

use reyvec_frame::Scene;
use serde::Deserialize;

/// Снимок мира на шаге логики: кадр для рисования и состояние игры для окна. Кадр
/// уходит в графику (`Arc<Scene>`), состояние игры остаётся у хозяина. Поля кадра
/// читаются прямо со снимка (`snap.items`), состояние игры — `snap.game`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorldFrame {
    /// Кадр для рисования.
    pub draw: Scene,
    /// Состояние игры для окна и интерфейса.
    pub game: GameView,
}

impl std::ops::Deref for WorldFrame {
    type Target = Scene;
    fn deref(&self) -> &Scene {
        &self.draw
    }
}

impl std::ops::DerefMut for WorldFrame {
    fn deref_mut(&mut self) -> &mut Scene {
        &mut self.draw
    }
}

impl WorldFrame {
    /// Снимок между двумя шагами логики: кадр дорисовывается ([`Scene::lerp`]),
    /// состояние игры берётся у нового шага.
    pub fn lerp(prev: &WorldFrame, cur: &WorldFrame, t: f32) -> WorldFrame {
        WorldFrame {
            draw: Scene::lerp(&prev.draw, &cur.draw, t),
            game: cur.game.clone(),
        }
    }
}

/// Состояние игры для окна и интерфейса (Ар.3а, Ар.3б): то, что хозяин показывает
/// поверх кадра и по чему решает, что делать дальше. Видеокарте для рисования не нужно,
/// поэтому его нет в договоре кадра `reyvec_frame::Scene`: мир отдаёт его рядом с
/// кадром в [`WorldFrame`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameView {
    /// Цели и враги сцены (И.9): где они и сколько у них здоровья — для плашек над
    /// ними в интерфейсе игры.
    pub targets: Vec<TargetView>,
    /// Предметы с разговором (поле `talk`, МС.4): над кем рисовать пузырь реплики.
    pub talkers: Vec<TalkerView>,
    /// «Места», подсвеченные по Пробелу у героя по щелчку (Жн.5): подписи над ними.
    pub spots: Vec<SpotView>,
    /// Курсор над готовым «Местом» у героя по щелчку (Жн.14): окно показывает руку.
    pub cursor_on_spot: bool,
    /// Хозяин уровня (Дм.8, `boss: true` у врага): первый целый — для большой полоски
    /// здоровья; разбит или его нет — `None`.
    pub boss: Option<BossView>,
    /// Подсказка (Дм.8с, поле `hint`): текст предмета, в касании которого стоит
    /// управляемый герой; имена действий в `{}` ещё не заменены клавишами.
    pub hint: Option<String>,
    /// Монеты уровня (Дм.8): сколько взято и сколько всего (поле `coin` у предметов).
    /// Считает мир, поэтому после загрузки сохранения счёт верный.
    pub coins: [u32; 2],
    /// Герой уходит на другой уровень (Пр.2): куда. Просьба стоит, пока хозяин не
    /// откроет тот уровень; тот же `Arc` — та же просьба.
    pub travel: Option<Arc<Travel>>,
    /// Сколько раз скрипты мира просили главное меню (`scene.menu`, Нв.2): хозяин
    /// открывает меню, когда число выросло.
    pub menu: u32,
    /// Свои действия игры из файла сцены (9.13в): окно назначает им клавиши.
    pub actions: Arc<Vec<GameActionDesc>>,
}

/// Цель или враг в снимке сцены (И.9).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TargetView {
    /// Середина прямоугольника столкновений и его размер, единицы сцены.
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub hp: u32,
    pub max_hp: u32,
    /// Цел (разбитый не виден и ждёт появления снова).
    pub alive: bool,
}

/// Хозяин уровня в снимке сцены (Дм.8): имя предмета, где он и здоровье.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BossView {
    pub name: String,
    pub target: TargetView,
}

/// Предмет с разговором (поле `talk` в файле сцены) для пузыря реплики над ним (МС.4).
#[derive(Clone, Debug, PartialEq)]
pub struct TalkerView {
    /// Имя предмета в сцене.
    pub name: String,
    /// Его диалог (`uchenik.privet`).
    pub dialog: String,
    /// Точка над предметом: середина верхнего края области касания, единицы сцены.
    pub at: [f32; 2],
}

/// «Место» (Жн.5) с подписью над ним: что с ним сделать и где.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotView {
    /// «открыть сундук».
    pub text: String,
    /// Середина верхнего края области касания, единицы сцены.
    pub at: [f32; 2],
}

/// Переход на другой уровень (Пр.2): файл уровня (путь от папки проекта) и имя предмета
/// в нём, у которого герой появится (пусто — на точке появления уровня).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Travel {
    pub level: String,
    pub point: String,
    /// Финиш уровня (Дм.5): перед переходом игра показывает «Уровень пройден» и ждёт
    /// кнопку «Дальше» (`game.next_level()`).
    pub finish: bool,
}

/// Своё действие игры (9.13в): `(name: "фонарь", keys: ["F"])`. Клавиши — как в файле
/// настроек управления (`"F"`, `"Space"`, `"Mouse4"`…); встроенные действия главнее.
#[derive(Clone, Debug, PartialEq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameActionDesc {
    pub name: String,
    #[serde(default)]
    pub keys: Vec<String>,
}
