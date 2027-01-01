//! Всё, что редактор (`apps/editor`) берёт из `reyvec-app` сверх общего (`run`, снимки
//! кадров, логи). Редактор живёт отдельно и к внутренностям движка не ходит: если
//! правка песочницы или графики меняет что-то из этого списка, это видно сразу, и
//! править надо только здесь и в местах вызова в редакторе (decisions/0024).

pub use crate::app::{input_of, to_screen};
pub use crate::console::{GOLD, RED, take_log};
pub use crate::controls::{Controls, Input, MouseKey, Wheel, controls_path};
/// Отладочный показ физики и логики (9.19): что нарисовать и как. Сам показ дают
/// `reyvec_scene::SceneWorld::debug_view` и `reyvec_scene::space_physics::SpacePhysics::debug_view`.
pub use crate::debug_view::{DebugFrame, color as debug_color, draw as draw_debug_view};
/// Часы игры (Бп.1): ровный шаг для быстрых прогонов. После `clock::set_fixed(60)`
/// каждый `clock::tick()` (раз в кадр) двигает `clock::now()` ровно на 1/60 с, сколько бы
/// кадр ни рисовался; без него `now()` — обычное время. Редактор берёт их для
/// «Симуляции» и сценариев с `--fast` (Бп.4).
pub mod clock {
    pub use crate::clock::{fixed_fps, frames, now, set_fixed, since, tick};
}
/// Окно сценария — на другой рабочий стол Windows (`REYVEC_DESKTOP`).
pub use crate::desktop::send_away as send_to_desktop;
/// Игра (Д.3в): мир сцен у программы. Графика игру не видит (Д.7г, Д.7в): файлы сцен,
/// взрыв, человечек и мир к кадру (`GameHost::feed`) идут через `GameHost`.
pub use crate::game_host::GameHost;
pub use crate::panel::fonts;
/// Семейство заголовков (Inter SemiBold) в шрифтах [`fonts`]: `FontFamily::Name(HEADING_FONT.into())`.
pub use crate::panel::fonts::HEADING as HEADING_FONT;
/// Звуки по рецепту (Зф.3, Зф.4): рецепт `.rsound`, его текст для файла и сборка в
/// отсчёты (`Recipe::render`) — ручки и «Послушать» в «Ассетах».
pub use reyvec_audio::recipe as sound_recipe;
/// Какие файлы звука играет игра (Зв.1): стенд поведения в «Логике» (ЛК.8) кладёт их
/// в вид сцены скриптов, как движок, чтобы `scene.sound("a.wav", …)` работал и там.
pub use reyvec_frame::SOUND_EXTENSIONS;
/// Каталог возможностей логики (ЛА.1): поля, функции, сигналы и действия проводов с
/// русскими названиями и подсказками — для подсказок кода, проводов и узлов «Логики».
pub use reyvec_script::catalog;

/// Окончания файлов игры (внутри — RON): редактор создаёт, ищет и переименовывает файлы
/// по этим именам. Старое окончание — [`ext::OLD`] (`ron`), у поз и моделей свои
/// ([`ext::OLD_ANIM`], [`ext::OLD_SHAPE`]); движок читает и новые, и старые.
pub mod ext {
    /// Сцена 2D, уровень, деталь, позы, таблица и старые окончания.
    pub use reyvec_scene::ext::{ANIM, LEVEL, OLD, OLD_ANIM, PART, SCENE, TABLE};
    /// Модель формы, с точкой: `.rshape`.
    pub use reyvec_sdf::shape_model::EXTENSION as SHAPE;
    /// Прежнее окончание модели формы, с точкой: `.shape.ron`.
    pub use reyvec_sdf::shape_model::OLD_EXTENSION as OLD_SHAPE;
    /// Сцена 3D: `rspace`.
    pub use reyvec_space::EXT as SPACE;
    /// Сюжет: переменные, персонаж, диалог, задание, место, перевод.
    pub use reyvec_story::ext::{
        CHARACTER, DIALOG, LANG, OLD_VARS_FILE, PLACE, QUEST, VARS, VARS_FILE,
    };
}
/// Правка земли 3D (10.17): кисти «поднять, опустить, сгладить, выкопать, насыпать» и
/// воронка. Применяют `GameHost::space_edit_terrain` (у копии для рисования) и `Game3d::edit_terrain` (в потоке физики).
pub use reyvec_space::{Brush as TerrainBrush, TerrainEdit};

/// Клавиши и кнопки мыши, которые можно назначить своему действию сцены (Л.6), — их
/// имена для поля `keys` в файле сцены (как в меню управления: «F», «Пробел»).
pub fn scene_key_names() -> Vec<&'static str> {
    crate::controls::KEYS
        .iter()
        .map(|(_, n)| *n)
        .chain(MouseKey::ALL.iter().map(|m| m.label()))
        .collect()
}

/// Встроенные действия героя и их клавиши в настройках игрока (Л.6): название действия
/// и имена клавиш.
pub fn builtin_keys(c: &Controls) -> Vec<(&'static str, Vec<&'static str>)> {
    reyvec_scene::game::Action::ALL
        .iter()
        .map(|a| {
            (
                a.label(),
                c.inputs(*a).iter().filter_map(|i| i.label()).collect(),
            )
        })
        .collect()
}

/// Какое встроенное действие уже держит клавишу `name` из файла сцены (Л.6): её своему
/// действию не дадут. `None` — свободна (или такой клавиши нет).
pub fn key_taken_by(c: &Controls, name: &str) -> Option<&'static str> {
    let input = crate::controls::parse_scene_key(name)?;
    c.action_of(input).map(reyvec_scene::game::Action::label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_sees_scene_keys_and_who_holds_them() {
        let c = Controls::default();
        let names = scene_key_names();
        assert!(names.contains(&"F") && names.contains(&"Пробел"));
        assert!(names.contains(&"Левая кнопка мыши"));
        assert_eq!(key_taken_by(&c, "Пробел"), Some("Прыжок"));
        assert_eq!(key_taken_by(&c, "F"), None);
        assert_eq!(key_taken_by(&c, "нет такой"), None);
        // Каждое имя из списка понимает разбор клавиш сцены.
        for n in names {
            assert!(crate::controls::parse_scene_key(n).is_some(), "{n}");
        }
        let built = builtin_keys(&c);
        assert!(
            built
                .iter()
                .any(|(a, keys)| *a == "Прыжок" && keys == &["Пробел"])
        );
    }
}
