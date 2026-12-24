//! Заготовки жанров (Жн.22): «Новый проект» с готовым уровнем своего жанра. Уровни взяты
//! из витрин демо (`games/demo/scenes/vitrina`), проверенных тестами и на видеокарте:
//! заготовка — их копия с путями внутри нового проекта. Поменялась витрина — поменялась и
//! заготовка, а тест ниже следит, что каждая читается и что в ней есть герой.

use std::path::Path;

/// Жанр заготовки.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Genre {
    /// Две комнаты: находки открывают умения (двойной прыжок, рывок), ключ — решётку.
    Metroidvania,
    /// Комната, как в квесте: герой ходит по щелчку в обход мебели, «Места» по щелчку.
    Quest,
    /// Задачка: ящик на плиту, ходы, отмена хода, звёзды.
    Puzzle,
    /// Вид сверху, арена с волнами врагов и награда на выбор, оружие из таблицы.
    Roguelike,
}

impl Genre {
    pub(crate) const ALL: [Genre; 4] = [
        Genre::Metroidvania,
        Genre::Quest,
        Genre::Puzzle,
        Genre::Roguelike,
    ];

    /// Имя на карточке и что внутри.
    pub(crate) fn title(self) -> (&'static str, &'static str) {
        match self {
            Genre::Metroidvania => ("Метроидвания", "Находки дают умения, ключ — решётку"),
            Genre::Quest => ("Квест", "Ходьба по щелчку, сундук и лампа"),
            Genre::Puzzle => ("Головоломка", "Ящик на плиту: ходы, отмена, звёзды"),
            Genre::Roguelike => ("Рогалик", "Вид сверху, арена, награда на выбор"),
        }
    }

    /// Первая сцена: заголовок и текст файла.
    pub(crate) fn first_scene(self) -> String {
        match self {
            Genre::Metroidvania => scene(
                "Метроидвания: первая комната. Перо даёт двойной прыжок, кристалл — рывок\n\
                 (умения — строки таблицы data/predmety.rtable). Ключ открывает решётку у\n\
                 двери во вторую комнату. Лампы горят по числу заходов (scripts/lampy.luau).",
                KLADOVAYA_1,
            ),
            Genre::Quest => scene(
                "Квест: герой ходит туда, куда щёлкнули (player: (view: Click)), по полу walk\n\
                 в обход стола и бочек. Щелчок по сундуку или лампе — герой подходит и делает\n\
                 действие сам. Кот ходит следом (steer: Follow).",
                TROPA,
            ),
            Genre::Puzzle => scene(
                "Головоломка: дотолкай ящик на плиту — ворота откроются, пока на ней что-то\n\
                 лежит. Счёт ходов сверху, R — сначала, Z — отменить ход; три звезды — за par\n\
                 ходов (puzzle: (id, par)).",
                &MASTERSKAYA.replace("\"masterskaya-2\"", "\"zadachka-1\""),
            ),
            Genre::Roguelike => scene(
                "Рогалик: вид сверху (player: (view: Top)), удар по прицелу мыши, рывок —\n\
                 уворот. Арена (arena): вошёл — двери закрылись, две волны слизней, победил —\n\
                 три награды, взять можно одну. Оружие — строки data/predmety.rtable.",
                ARENA,
            ),
        }
    }

    /// Прочие файлы заготовки: путь от папки проекта и текст.
    pub(crate) fn extra_files(self) -> Vec<(&'static str, String)> {
        match self {
            Genre::Metroidvania => vec![
                (
                    "scenes/вторая комната.rscene",
                    scene(
                        "Метроидвания: вторая комната. Дверь слева ведёт обратно, выход справа\n\
                         кончает уровень.",
                        KLADOVAYA_2,
                    ),
                ),
                ("data/predmety.rtable", ITEMS.to_owned()),
                ("scenes/scripts/lampy.luau", LAMPS.to_owned()),
            ],
            Genre::Roguelike => vec![("data/predmety.rtable", ITEMS.to_owned())],
            Genre::Quest | Genre::Puzzle => Vec::new(),
        }
    }

    /// Пишет прочие файлы в папку проекта `dir`.
    pub(crate) fn write(self, dir: &Path) -> std::io::Result<()> {
        for (rel, text) in self.extra_files() {
            crate::editor::disk::write(dir.join(rel), text)?;
        }
        Ok(())
    }
}

const KLADOVAYA_1: &str = include_str!("../../../../games/demo/scenes/vitrina/kladovaya-1.rscene");
const KLADOVAYA_2: &str = include_str!("../../../../games/demo/scenes/vitrina/kladovaya-2.rscene");
const TROPA: &str = include_str!("../../../../games/demo/scenes/vitrina/tropa-1.rscene");
const MASTERSKAYA: &str =
    include_str!("../../../../games/demo/scenes/vitrina/masterskaya-2.rscene");
const ARENA: &str = include_str!("../../../../games/demo/scenes/vitrina/arena-1.rscene");
const ITEMS: &str = include_str!("../../../../games/demo/data/predmety.rtable");
const LAMPS: &str = include_str!("../../../../games/demo/scripts/vitrina-lampy.luau");

/// Сцена витрины в новом проекте: свой заголовок вместо шапки витрины, пути — внутри
/// проекта.
fn scene(about: &str, text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let body = text.find("\n(").map_or(text.as_str(), |i| &text[i + 1..]);
    let body = body
        .replace(
            "scenes/vitrina/kladovaya-1.rscene",
            &format!("scenes/{}", super::project::FIRST_SCENE),
        )
        .replace(
            "scenes/vitrina/kladovaya-2.rscene",
            "scenes/вторая комната.rscene",
        )
        .replace("../../scripts/vitrina-lampy.luau", "scripts/lampy.luau");
    let head: String = about
        .lines()
        .map(|l| format!("// {}\n", l.trim()))
        .collect();
    format!(
        "{head}// Сцену можно править в редакторе («Мир») или здесь, в блокноте. F5 — играть.\n{body}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_scene::SceneFile;

    /// Каждая заготовка — настоящая сцена с героем, пути витрины заменены.
    #[test]
    fn genre_scenes_read_and_have_a_hero() {
        for g in Genre::ALL {
            let mut all = vec![("первая".to_owned(), g.first_scene())];
            all.extend(
                g.extra_files()
                    .into_iter()
                    .filter(|(p, _)| p.ends_with(".rscene"))
                    .map(|(p, t)| (p.to_owned(), t)),
            );
            for (name, text) in all {
                assert!(!text.contains("vitrina"), "{g:?} {name}: путь витрины");
                let file = SceneFile::parse(&text).unwrap_or_else(|e| panic!("{g:?} {name}: {e}"));
                assert!(
                    file.nodes.iter().any(|n| n.player.is_some()),
                    "{g:?} {name}: нет героя"
                );
            }
        }
    }
}
