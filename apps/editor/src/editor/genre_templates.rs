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
    /// 3D-приключение (Жн.22, волна 3D): герой за плечом, башня с лестницей, уступы,
    /// лиса идёт следом.
    Adventure3d,
}

impl Genre {
    pub(crate) const ALL: [Genre; 5] = [
        Genre::Metroidvania,
        Genre::Quest,
        Genre::Puzzle,
        Genre::Roguelike,
        Genre::Adventure3d,
    ];

    /// Имя на карточке и что внутри.
    pub(crate) fn title(self) -> (&'static str, &'static str) {
        match self {
            Genre::Metroidvania => ("Метроидвания", "Находки дают умения, ключ — решётку"),
            Genre::Quest => ("Квест", "Ходьба по щелчку, сундук и лампа"),
            Genre::Puzzle => ("Головоломка", "Ящик на плиту: ходы, отмена, звёзды"),
            Genre::Roguelike => ("Рогалик", "Вид сверху, арена, награда на выбор"),
            Genre::Adventure3d => ("3D-приключение", "Герой за плечом, башня, лиса"),
        }
    }

    /// Имя файла первой сцены в `scenes`: у 3D-приключения — сцена 3D.
    pub(crate) fn first_file(self) -> &'static str {
        match self {
            Genre::Adventure3d => "первая сцена.rspace",
            _ => super::project::FIRST_SCENE,
        }
    }

    /// Первая сцена: заголовок и текст файла.
    pub(crate) fn first_scene(self) -> String {
        match self {
            Genre::Metroidvania => scene(
                "Метроидвания: первая комната. Перо даёт двойной прыжок, кристалл — рывок\n\
                 (умения — строки таблицы data/predmety.rtable). Ключ открывает решётку у\n\
                 двери во вторую комнату. Лампы горят по числу заходов (scripts/lampy.luau).\n\
                 Обе комнаты — на карте мира (поле map): пауза → «Карта».",
                &on_map(KLADOVAYA_1, "Кладовая: находки", "(0, 0)", "Первая комната"),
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
                 три награды, взять можно одну. Оружие — строки data/predmety.rtable.\n\
                 Выход ведёт на этаж по зерну (floors/etazh.rfloor): 8–12 комнат из кусочков\n\
                 scenes/etazh, каждый заход новый; пауза → «Карта» показывает этаж.",
                &ARENA.replace(
                    "exit: (finish: true, size: (0.3, 0.5)),",
                    "exit: (to: \"floors/etazh.rfloor\", size: (0.3, 0.5)),",
                ),
            ),
            Genre::Adventure3d => scene(
                "3D-приключение: герой виден со стороны, камера за плечом (hero: (body,\n\
                 distance, height)). W A S D — идти, Shift — бегом, пробел — прыжок, мышь —\n\
                 оглядеться. Уступы до climb м герой берёт сам, по предмету с меткой\n\
                 «лестница» лезет вверх. Руки и ноги качаются на ходу (hero.limbs), лиса\n\
                 идёт следом в обход бревна (npc: (act: Follow)). Стражи — модель glTF со\n\
                 скелетом (modeli/strazh.glb), play — какая анимация играет. В редакторе F5\n\
                 ставит героя под камерой.",
                &BASHNYA.replace("../../modeli/", "../modeli/").replace(
                    "../../scripts/vitrina-flag-kamera.luau",
                    "../scripts/flag-kamera.luau",
                ),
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
                        &on_map(KLADOVAYA_2, "Кладовая: память", "(2, 0)", "Вторая комната"),
                    ),
                ),
                ("data/predmety.rtable", ITEMS.to_owned()),
                ("scenes/scripts/lampy.luau", LAMPS.to_owned()),
            ],
            Genre::Roguelike => {
                let mut out = vec![
                    ("data/predmety.rtable", ITEMS.to_owned()),
                    (
                        "floors/etazh.rfloor",
                        FLOOR
                            .replace("\r\n", "\n")
                            .replace("scenes/vitrina/etazh/", "scenes/etazh/")
                            .replace("Этаж витрины «Подземные ходы»", "Этаж рогалика"),
                    ),
                ];
                for (rel, text) in FLOOR_ROOMS {
                    out.push((
                        *rel,
                        scene(
                            "Комната этажа (Жн.10): двери ведут в сторону (to: \"@справа\"),\n\
                             этаж подставляет соседа, дверь без соседа спрятана.",
                            text,
                        ),
                    ));
                }
                out
            }
            // Скрипт флажка (Кам.1): сундук показывает флажок камерой уровня.
            // Шкаф с состояниями (Сс.4) и слитки для его полок — модели сцены.
            Genre::Adventure3d => vec![
                ("scripts/flag-kamera.luau", FLAG_KAMERA.to_owned()),
                ("scenes/models/мебель/шкаф.rshape", SHKAF.to_owned()),
                ("scenes/models/кузница/слитки.rshape", SLITKI.to_owned()),
            ],
            Genre::Quest | Genre::Puzzle => Vec::new(),
        }
    }

    /// Картинки заготовки: герой из листов кадров (Дм.1в) в `geroy/` у заготовок 2D, значки.
    pub(crate) fn binary_files(self) -> Vec<(&'static str, &'static [u8])> {
        match self {
            // Модель со скелетом (Жн.25): стражи у башни.
            Genre::Adventure3d => vec![("modeli/strazh.glb", STRAZH)],
            // Значок кристалла (Жн.2): кристалл в первой комнате рисуется им.
            Genre::Metroidvania => {
                let mut out = HERO.to_vec();
                out.push(("ikonki/kristall.png", KRISTALL));
                out
            }
            _ => HERO.to_vec(),
        }
    }

    /// Пишет прочие файлы в папку проекта `dir`.
    pub(crate) fn write(self, dir: &Path) -> std::io::Result<()> {
        let files = self
            .extra_files()
            .into_iter()
            .map(|(rel, t)| (rel, t.into_bytes()));
        let hero = self
            .binary_files()
            .into_iter()
            .map(|(rel, b)| (rel, b.to_vec()));
        for (rel, bytes) in files.chain(hero) {
            let at = dir.join(rel);
            if let Some(up) = at.parent() {
                std::fs::create_dir_all(up)?;
            }
            crate::editor::disk::write(at, bytes)?;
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
const BASHNYA: &str = include_str!("../../../../games/demo/scenes/vitrina/bashnya-1.rspace");
const ITEMS: &str = include_str!("../../../../games/demo/data/predmety.rtable");
const FLAG_KAMERA: &str = include_str!("../../../../games/demo/scripts/vitrina-flag-kamera.luau");
const SHKAF: &str = include_str!("../../../../games/demo/scenes/vitrina/models/мебель/шкаф.rshape");
const SLITKI: &str =
    include_str!("../../../../games/demo/scenes/vitrina/models/кузница/слитки.rshape");
const STRAZH: &[u8] = include_bytes!("../../../../games/demo/modeli/strazh.glb");
/// Герой демо: описание и листы кадров. Сцены витрины ссылаются на `../../geroy/…`,
/// в проекте он лежит в `geroy/` рядом с `scenes/`.
const HERO: &[(&str, &[u8])] = &[
    (
        "geroy/geroy.rsprite",
        include_bytes!("../../../../games/demo/geroy/geroy.rsprite"),
    ),
    (
        "geroy/stoit.png",
        include_bytes!("../../../../games/demo/geroy/stoit.png"),
    ),
    (
        "geroy/bezhit.png",
        include_bytes!("../../../../games/demo/geroy/bezhit.png"),
    ),
    (
        "geroy/pryzhok.png",
        include_bytes!("../../../../games/demo/geroy/pryzhok.png"),
    ),
    (
        "geroy/padaet.png",
        include_bytes!("../../../../games/demo/geroy/padaet.png"),
    ),
    (
        "geroy/ryvok.png",
        include_bytes!("../../../../games/demo/geroy/ryvok.png"),
    ),
    (
        "geroy/byot.png",
        include_bytes!("../../../../games/demo/geroy/byot.png"),
    ),
    (
        "geroy/uron.png",
        include_bytes!("../../../../games/demo/geroy/uron.png"),
    ),
    (
        "geroy/povergen.png",
        include_bytes!("../../../../games/demo/geroy/povergen.png"),
    ),
];
const KRISTALL: &[u8] = include_bytes!("../../../../games/demo/ikonki/kristall.png");
const LAMPS: &str = include_str!("../../../../games/demo/scripts/vitrina-lampy.luau");
/// Этаж по зерну (Жн.10) для рогалика: файл этажа и его комнаты из витрины «Подземные ходы».
const FLOOR: &str = include_str!("../../../../games/demo/floors/hody.rfloor");
const FLOOR_ROOMS: &[(&str, &str)] = &[
    (
        "scenes/etazh/nachalo.rscene",
        include_str!("../../../../games/demo/scenes/vitrina/etazh/nachalo.rscene"),
    ),
    (
        "scenes/etazh/konec.rscene",
        include_str!("../../../../games/demo/scenes/vitrina/etazh/konec.rscene"),
    ),
    (
        "scenes/etazh/zal.rscene",
        include_str!("../../../../games/demo/scenes/vitrina/etazh/zal.rscene"),
    ),
    (
        "scenes/etazh/sklad.rscene",
        include_str!("../../../../games/demo/scenes/vitrina/etazh/sklad.rscene"),
    ),
    (
        "scenes/etazh/peshera.rscene",
        include_str!("../../../../games/demo/scenes/vitrina/etazh/peshera.rscene"),
    ),
];

/// Уровень метроидвании на карте мира (Жн.8): строка `map` после названия.
fn on_map(text: &str, title: &str, at: &str, name: &str) -> String {
    let line = format!("    title: \"{title}\",");
    text.replace("\r\n", "\n").replacen(
        &line,
        &format!("{line}\n    map: (at: {at}, size: (2, 1), name: \"{name}\"),"),
        1,
    )
}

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
        .replace("../../scripts/vitrina-lampy.luau", "scripts/lampy.luau")
        .replace("../../geroy/geroy.rsprite", "../geroy/geroy.rsprite");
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
                if g == Genre::Adventure3d {
                    // Модели заготовки лежат в проекте: сцена читается из его папки.
                    let dir = std::env::temp_dir()
                        .join(format!("reyvec-genre-3d-{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&dir);
                    g.write(&dir).unwrap();
                    // Сцена лежит в `scenes/`: на Linux путь «scenes/../modeli» требует папку.
                    std::fs::create_dir_all(dir.join("scenes")).unwrap();
                    let space =
                        reyvec_space::SpaceScene::parse_in(&text, Some(&dir.join("scenes")))
                            .unwrap_or_else(|e| panic!("{g:?} {name}: {e}"));
                    let _ = std::fs::remove_dir_all(&dir);
                    assert!(space.hero.is_some(), "{g:?} {name}: нет героя");
                    continue;
                }
                let file = SceneFile::parse(&text).unwrap_or_else(|e| panic!("{g:?} {name}: {e}"));
                assert!(
                    file.nodes.iter().any(|n| n.player.is_some()),
                    "{g:?} {name}: нет героя"
                );
                // Комнаты метроидвании — на карте мира (Жн.22).
                if g == Genre::Metroidvania {
                    assert!(file.map.is_some(), "{g:?} {name}: нет map");
                }
            }
        }
    }
}
