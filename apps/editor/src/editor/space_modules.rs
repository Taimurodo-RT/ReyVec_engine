//! Модули уровня 3D: «Что добавим в уровень?» для сцены `.rspace`, как окно модулей
//! уровня 2D (Ил.11а).
//!
//! Модуль — обычные предметы сцены 3D (кнопка, дверь, тело физики, «Место», враг,
//! зона) с проводами между собой; поставленный правится в инспекторе, как всё
//! остальное. Финиш, флажок и ловушка — зоны объёма (`zone`).

use super::ron_edit::{EditError, insert_item, set_root_field};
use super::shape_edit::{quoted, triple};
use super::space_edit;

/// Что ставит модуль.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Kind {
    /// Предметы списка `objects`.
    Objects(&'static [Obj]),
    /// Герой от третьего лица: поле `hero` сцены и предмет-тело.
    Hero,
    /// Лампа списка `lamps`.
    Lamp,
    /// Окно с интерьером списка `interiors` (ФИ.2г): стекло, за ним комната из файла.
    Window,
}

/// Предмет модуля: имя, материал (имя и цвет), сдвиг от точки модуля и остальное поле
/// записи (`shape: …` и роли). В `rest` `{0}`, `{1}`… — имена предметов модуля по
/// порядку (их подставляют уже с номером, если такие имена в сцене заняты).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Obj {
    pub(crate) name: &'static str,
    pub(crate) material: (&'static str, &'static str),
    pub(crate) at: [f64; 3],
    pub(crate) rest: &'static str,
}

/// Готовый модуль 3D: раздел, название, значок Lucide, что делает, что ставит.
pub(crate) struct Module3 {
    pub(crate) group: &'static str,
    pub(crate) title: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) about: &'static str,
    pub(crate) kind: Kind,
}

/// Разделы окна по порядку.
pub(crate) const GROUPS: [&str; 6] = [
    "Начало и цель",
    "Механизмы",
    "Препятствия и опоры",
    "Свет",
    "Дома",
    "Люди и враги",
];

const DOOR: (&str, &str) = ("дверь", "#5a6f86");
const BUTTON: (&str, &str) = ("кнопка", "#d23a2f");
const PLATE: (&str, &str) = ("плита", "#e0b12a");
const SWITCH: (&str, &str) = ("переключатель", "#3fa36a");
const WALL: (&str, &str) = ("стена", "#b9b2a6");
const WOOD: (&str, &str) = ("дерево", "#a0703c");

const DOOR_SHAPE: &str =
    "shape: Box(size: (1.18, 2.18, 0.08), round: 0.01), door: (by: (1.22, 0.0, 0.0), time: 0.8)";

pub(crate) const MODULES: &[Module3] = &[
    Module3 {
        group: "Дома",
        title: "Окно с интерьером",
        icon: "app-window",
        about: "Стекло, за которым видна комната из другой сцены: мебель объёмная, \
                а самой комнаты в уровне нет. Ставьте на стену дома",
        kind: Kind::Window,
    },
    Module3 {
        group: "Начало и цель",
        title: "Герой",
        icon: "user-round",
        about: "Тот, кем играют: ходит, прыгает, лезет на уступы; камера за плечом",
        kind: Kind::Hero,
    },
    Module3 {
        group: "Начало и цель",
        title: "Финиш",
        icon: "trophy",
        about: "Золотая колонна: герой дошёл — «Уровень пройден!»",
        kind: Kind::Objects(&[Obj {
            name: "финиш",
            material: ("финиш", "#ffd75e"),
            at: [0.0, 1.0, 0.0],
            rest: "shape: Move(at: (1.2, 0.5, 0.0), shape: Cylinder(height: 3.0, radius: 0.2)), \
                   zone: (size: (2.0, 2.0, 1.5), finish: true)",
        }]),
    },
    Module3 {
        group: "Начало и цель",
        title: "Флажок",
        icon: "flag",
        about: "Точка сохранения: герой коснулся — после падения встанет здесь",
        kind: Kind::Objects(&[Obj {
            name: "флажок",
            material: ("флажок", "#50d070"),
            at: [0.0, 1.0, 0.0],
            rest: "shape: Move(at: (0.8, 0.0, 0.0), shape: Cylinder(height: 2.0, radius: 0.04)), \
                   zone: (size: (2.0, 2.0, 1.0), checkpoint: true)",
        }]),
    },
    Module3 {
        group: "Механизмы",
        title: "Кнопка и дверь",
        icon: "door-open",
        about: "Нажать кнопку (E) — дверь открывается, ещё раз — закрывается",
        kind: Kind::Objects(&[
            Obj {
                name: "дверь",
                material: DOOR,
                at: [0.0, 1.1, 0.0],
                rest: DOOR_SHAPE,
            },
            Obj {
                name: "кнопка",
                material: BUTTON,
                at: [-0.95, 1.2, 0.13],
                rest: "shape: Box(size: (0.16, 0.16, 0.06), round: 0.015), button: (mode: Push), \
                       wires: [(on: Pressed, to: {0}, do: Toggle)]",
            },
        ]),
    },
    Module3 {
        group: "Механизмы",
        title: "Переключатель и дверь",
        icon: "toggle-left",
        about: "Переключатель (E): включён — дверь открыта, выключен — закрыта",
        kind: Kind::Objects(&[
            Obj {
                name: "дверь",
                material: DOOR,
                at: [0.0, 1.1, 0.0],
                rest: DOOR_SHAPE,
            },
            Obj {
                name: "переключатель",
                material: SWITCH,
                at: [-0.95, 1.2, 0.13],
                rest: "shape: Box(size: (0.16, 0.16, 0.06), round: 0.015), button: (mode: Switch), \
                       wires: [(on: Pressed, to: {0}, do: Open), (on: Released, to: {0}, do: Close)]",
            },
        ]),
    },
    Module3 {
        group: "Механизмы",
        title: "Плита и дверь",
        icon: "square-arrow-down",
        about: "Пока на плите стоит герой или ящик — дверь открыта",
        kind: Kind::Objects(&[
            Obj {
                name: "дверь",
                material: DOOR,
                at: [0.0, 1.1, 0.0],
                rest: DOOR_SHAPE,
            },
            Obj {
                name: "плита",
                material: PLATE,
                at: [-1.6, 0.02, 1.2],
                rest: "shape: Box(size: (0.8, 0.04, 0.8), round: 0.01), button: (mode: Plate), \
                       wires: [(on: Pressed, to: {0}, do: Open), (on: Released, to: {0}, do: Close, after: 0.5)]",
            },
        ]),
    },
    Module3 {
        group: "Механизмы",
        title: "Кнопка",
        icon: "circle-dot",
        about: "Одна кнопка: провод к двери или другому предмету — в её свойствах",
        kind: Kind::Objects(&[Obj {
            name: "кнопка",
            material: BUTTON,
            at: [0.0, 1.2, 0.0],
            rest: "shape: Box(size: (0.16, 0.16, 0.06), round: 0.015), button: (mode: Push)",
        }]),
    },
    Module3 {
        group: "Механизмы",
        title: "Дверь",
        icon: "door-closed",
        about: "Одна дверь: откроется от кнопки, плиты или скрипта",
        kind: Kind::Objects(&[Obj {
            name: "дверь",
            material: DOOR,
            at: [0.0, 1.1, 0.0],
            rest: DOOR_SHAPE,
        }]),
    },
    Module3 {
        group: "Препятствия и опоры",
        title: "Ящик",
        icon: "box",
        about: "Падает и толкается; можно поставить на плиту",
        kind: Kind::Objects(&[Obj {
            name: "ящик",
            material: WOOD,
            at: [0.0, 0.25, 0.0],
            rest: "shape: Box(size: (0.5, 0.5, 0.5), round: 0.02), body: (density: 400.0)",
        }]),
    },
    Module3 {
        group: "Препятствия и опоры",
        title: "Бочка",
        icon: "cylinder",
        about: "Катится, если толкнуть",
        kind: Kind::Objects(&[Obj {
            name: "бочка",
            material: ("бочка", "#8a2f2a"),
            at: [0.0, 0.22, 0.0],
            rest: "shape: Cylinder(height: 0.44, radius: 0.2, round: 0.02), body: (density: 400.0)",
        }]),
    },
    Module3 {
        group: "Препятствия и опоры",
        title: "Стена",
        icon: "brick-wall",
        about: "Твёрдая преграда 2 × 2,6 м: через неё не пройти",
        kind: Kind::Objects(&[Obj {
            name: "стена",
            material: WALL,
            at: [0.0, 1.3, 0.0],
            rest: "shape: Box(size: (2.0, 2.6, 0.2))",
        }]),
    },
    Module3 {
        group: "Препятствия и опоры",
        title: "Уступ",
        icon: "chevrons-up",
        about: "Камень по пояс: герой на него влезает",
        kind: Kind::Objects(&[Obj {
            name: "уступ",
            material: ("камень", "#9a958a"),
            at: [0.0, 0.6, 0.0],
            rest: "shape: Box(size: (2.0, 1.2, 2.0))",
        }]),
    },
    Module3 {
        group: "Препятствия и опоры",
        title: "Ловушка с шипами",
        icon: "triangle-exclamation-point",
        about: "Шипы на полу: ранят героя, пока он на них",
        kind: Kind::Objects(&[Obj {
            name: "шипы",
            material: ("шипы", "#c0c4cc"),
            at: [0.0, 1.0, 0.0],
            rest: "shape: Move(at: (0.0, -0.95, 0.0), shape: Box(size: (2.0, 0.1, 1.5))), \
                   zone: (size: (2.0, 2.0, 1.5), damage: 1)",
        }]),
    },
    Module3 {
        group: "Свет",
        title: "Зона с лампой",
        icon: "lamp",
        about: "Герой вошёл в зону — над ней загорается лампа, вышел — гаснет",
        kind: Kind::Objects(&[
            Obj {
                name: "лампа зоны",
                material: ("лампа", "#ffe8b0"),
                at: [0.0, 2.6, 0.0],
                rest: "shape: Sphere(radius: 0.12)",
            },
            Obj {
                name: "зона",
                material: ("пол зоны", "#6a7080"),
                at: [0.0, 1.0, 0.0],
                rest: "shape: Move(at: (0.0, -0.99, 0.0), shape: Box(size: (2.0, 0.01, 2.0))), \
                       zone: (size: (2.0, 2.0, 2.0)), \
                       wires: [(on: Entered, to: {0}, do: Show), (on: Left, to: {0}, do: Hide)]",
            },
        ]),
    },
    Module3 {
        group: "Свет",
        title: "Лампа",
        icon: "lightbulb",
        about: "Тёплый свет с тенями, в 1,5 м над полом",
        kind: Kind::Lamp,
    },
    Module3 {
        group: "Люди и враги",
        title: "Место осмотра",
        icon: "eye",
        about: "Подойти и нажать E — герой говорит строку (её правят в «Месте действия»)",
        kind: Kind::Objects(&[Obj {
            name: "камень с надписью",
            material: ("камень", "#9a958a"),
            at: [0.0, 0.3, 0.0],
            rest: "shape: Box(size: (0.6, 0.6, 0.4), round: 0.05), \
                   spot: (say: \"Осмотреть\", look: \"Старая надпись: «Дальше — башня».\")",
        }]),
    },
    Module3 {
        group: "Люди и враги",
        title: "Враг",
        icon: "skull",
        about: "Идёт за героем и бьёт; разбивается ударами",
        kind: Kind::Objects(&[Obj {
            name: "враг",
            material: ("враг", "#7a3a8a"),
            at: [0.0, 0.0, 0.0],
            rest: "shape: Move(at: (0.0, 0.8, 0.0), shape: Capsule(height: 0.8, radius: 0.3)), \
                   npc: (act: Follow, health: 2, damage: 1)",
        }]),
    },
];

/// Чего уровню 3D не хватает для игры: героя.
pub(crate) fn needs_hero(text: &str) -> bool {
    space_edit::hero_at(text).is_none()
}

/// У уровня 3D нет финиша: ни одной зоны с `finish`.
pub(crate) fn needs_finish(text: &str) -> bool {
    !space_edit::objects(text)
        .into_iter()
        .flatten()
        .any(|o| o.zone.is_some_and(|z| z.finish))
}

/// Материал `name` есть в сцене; нет — добавить с цветом `color`.
fn ensure_material(text: &str, (name, color): (&str, &str)) -> Result<String, EditError> {
    if space_edit::materials(text)
        .into_iter()
        .flatten()
        .any(|m| m.name == name)
    {
        return Ok(text.to_owned());
    }
    insert_item(
        text,
        &[],
        "materials",
        usize::MAX,
        &format!("(name: {}, color: {})", quoted(name), quoted(color)),
    )
}

/// Имя `base`, которого нет среди `taken` (иначе с номером: «дверь 2»).
fn free_name(base: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken.iter().any(|t| t == n))
        .unwrap_or_else(|| base.to_owned())
}

/// Поставить модуль `m` в точку `at` (на полу). Ответ — текст сцены и номер первого
/// нового предмета (`None` — модуль без предметов списка, например лампа).
pub(crate) fn put(
    text: &str,
    m: &Module3,
    at: [f64; 3],
) -> Result<(String, Option<usize>), EditError> {
    let add = |a: [f64; 3], d: [f64; 3]| {
        let v = [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
        v.map(|x| (x * 1000.0).round() / 1000.0)
    };
    match m.kind {
        Kind::Lamp => Ok((space_edit::add_lamp(text, add(at, [0.0, 1.5, 0.0]))?, None)),
        Kind::Window => {
            let (t, _) = super::space_windows::add_window(
                text,
                add(at, [0.0, 1.7, 0.0]),
                0.0,
                super::space_windows::NEW_ROOM,
            )?;
            Ok((t, None))
        }
        Kind::Hero => {
            if !needs_hero(text) {
                return Err(EditError(
                    "герой уже есть: сдвиньте его значок в окне".into(),
                ));
            }
            let first = space_edit::objects(text).len();
            let taken = space_edit::names(text);
            let body = free_name("герой", &taken);
            let mut t = ensure_material(text, ("герой", "#3b5f8a"))?;
            // Тело героя: ноги в нуле, предмет едет за героем (Жн.23).
            let item = format!(
                "(name: {}, material: \"герой\", shape: Union(shapes: [Move(at: (0.0, 0.92, 0.0), \
                 shape: Capsule(height: 0.5, radius: 0.24)), Move(at: (0.0, 1.5, 0.0), shape: \
                 Sphere(radius: 0.19))]))",
                quoted(&body)
            );
            t = insert_item(&t, &[], "objects", usize::MAX, &item)?;
            let hero = format!(
                "Some((at: {}, body: {}, climb: 1.4, air_jumps: 1))",
                triple(add(at, [0.0; 3])),
                quoted(&body)
            );
            t = set_root_field(&t, "hero", &hero)?;
            Ok((t, Some(first)))
        }
        Kind::Objects(objs) => {
            let first = space_edit::objects(text).len();
            let mut taken = space_edit::names(text);
            let names: Vec<String> = objs
                .iter()
                .map(|o| {
                    let n = free_name(o.name, &taken);
                    taken.push(n.clone());
                    n
                })
                .collect();
            let mut t = text.to_owned();
            for (o, name) in objs.iter().zip(&names) {
                t = ensure_material(&t, o.material)?;
                let mut rest = o.rest.to_owned();
                for (i, n) in names.iter().enumerate() {
                    rest = rest.replace(&format!("{{{i}}}"), &quoted(n));
                }
                let item = format!(
                    "(name: {}, material: {}, at: {},\n    {rest})",
                    quoted(name),
                    quoted(o.material.0),
                    triple(add(at, o.at)),
                );
                t = insert_item(&t, &[], "objects", usize::MAX, &item)?;
            }
            Ok((t, Some(first)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_space::space_file::SpaceScene;

    const EMPTY: &str = r#"(
    format: "reyvec-space",
    version: 1,
    materials: [
        (name: "пол", color: (0.3, 0.3, 0.3), grid: true),
    ],
    objects: [
        (name: "пол", material: "пол", shape: Plane(normal: (0.0, 1.0, 0.0), offset: 0.0)),
    ],
)
"#;

    /// Каждый модуль встаёт в пустую сцену, и сцена после него читается движком.
    #[test]
    fn every_module_reads_back() {
        for m in MODULES {
            let (t, _) =
                put(EMPTY, m, [1.0, 0.0, 2.0]).unwrap_or_else(|e| panic!("{}: {e}", m.title));
            SpaceScene::parse(&t).unwrap_or_else(|e| panic!("{}: {e}\n{t}", m.title));
        }
    }

    /// Два раза «Кнопка и дверь»: у второй пары свои имена, и провод второй кнопки
    /// ведёт ко второй двери.
    #[test]
    fn second_pair_wires_its_own_door() {
        let m = MODULES
            .iter()
            .find(|m| m.title == "Кнопка и дверь")
            .unwrap();
        let (t, _) = put(EMPTY, m, [0.0; 3]).unwrap();
        let (t, first) = put(&t, m, [3.0, 0.0, 0.0]).unwrap();
        assert_eq!(first, Some(3));
        let objs: Vec<_> = space_edit::objects(&t).into_iter().flatten().collect();
        let button = objs.iter().find(|o| o.name == "кнопка 2").unwrap();
        assert_eq!(button.wires[0].to, "дверь 2");
        assert_eq!(
            space_edit::materials(&t).len(),
            3,
            "материалы не повторяются"
        );
        SpaceScene::parse(&t).unwrap();
    }

    /// Финиш — зона с `finish`: после него уровню финиша хватает.
    #[test]
    fn finish_is_a_zone() {
        let m = MODULES.iter().find(|m| m.title == "Финиш").unwrap();
        assert!(needs_finish(EMPTY));
        let (t, _) = put(EMPTY, m, [0.0; 3]).unwrap();
        assert!(!needs_finish(&t));
    }

    /// Герой ставится один раз: второй — понятная ошибка.
    #[test]
    fn hero_goes_once() {
        let m = MODULES.iter().find(|m| m.title == "Герой").unwrap();
        assert!(needs_hero(EMPTY));
        let (t, _) = put(EMPTY, m, [0.0, 0.0, 4.0]).unwrap();
        assert!(!needs_hero(&t));
        assert_eq!(space_edit::hero_at(&t), Some([0.0, 0.0, 4.0]));
        assert!(put(&t, m, [0.0; 3]).is_err());
    }
}
