//! Образцы поведений узлами (демо-платформер): обычные узлы, которые можно разбирать
//! и менять. «+» на странице «Поведения» создаёт из образца новый файл `.rlogic`.
//!
//! Места узлов в образцах не пишутся: при создании файла граф раскладывается сам
//! («Разложить»), значения с одним проводом сворачиваются в поля.

/// Образец: название в меню, подсказка, имя файла латиницей и текст `.rlogic`.
pub(crate) struct Sample {
    pub(crate) title: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) stem: &'static str,
    pub(crate) text: &'static str,
}

/// Враг ходит туда-сюда: у стены или обрыва разворачивается.
const WALKER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [(name: "speed", kind: "number", default: 0.3, title: "Скорость")],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "flow.if"),
        (id: 3, kind: "value.compare", args: {"op": "~=", "b": 0.0}),
        (id: 4, kind: "value.math", args: {"op": "+"}),
        (id: 5, kind: "set.me", args: {"name": "dir"}),
        (id: 6, kind: "value.math", args: {"op": "-", "a": 0.0}),
        (id: 7, kind: "value.pick"),
        (id: 8, kind: "set.me", args: {"name": "move"}),
        (id: 9, kind: "value.math", args: {"op": "*"}),
        (id: 10, kind: "value.pick", args: {"yes": 1.0, "no": -1.0}),
        (id: 11, kind: "value.compare", args: {"op": "==", "b": 1.0}),
        (id: 12, kind: "value.me", args: {"name": "dir"}),
        (id: 13, kind: "value.param", args: {"name": "speed"}),
        (id: 14, kind: "value.me", args: {"name": "wall"}),
        (id: 15, kind: "value.me", args: {"name": "edge"}),
        (id: 16, kind: "value.compare", args: {"op": "~=", "b": 0.0}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (14, "value"), to: (4, "a")),
        (from: (15, "value"), to: (4, "b")),
        (from: (4, "value"), to: (3, "a")),
        (from: (3, "value"), to: (2, "condition")),
        (from: (2, "then"), to: (5, "in")),
        (from: (14, "value"), to: (16, "a")),
        (from: (16, "value"), to: (7, "condition")),
        (from: (14, "value"), to: (7, "yes")),
        (from: (15, "value"), to: (7, "no")),
        (from: (7, "value"), to: (6, "b")),
        (from: (6, "value"), to: (5, "value")),
        (from: (5, "next"), to: (8, "in")),
        (from: (2, "else"), to: (8, "in")),
        (from: (12, "value"), to: (11, "a")),
        (from: (11, "value"), to: (10, "condition")),
        (from: (10, "value"), to: (9, "a")),
        (from: (13, "value"), to: (9, "b")),
        (from: (9, "value"), to: (8, "value")),
    ],
)
"#;

/// Шипы по таймеру: поведение стоит на плитке-таймере и прячет и показывает предмет
/// «Шипы» (`scene.hide` — не виден, не твёрдый и не ранит; `me.hidden` только
/// невидимость). Видны «Держать» секунд, спрятаны «Пауза» секунд, и так по кругу.
const SPIKES: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [
        (name: "spikes", kind: "thing", default: "шипы", title: "Шипы"),
        (name: "hold", kind: "seconds", default: 1.0, title: "Держать"),
        (name: "pause", kind: "seconds", default: 1.5, title: "Пауза"),
    ],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "scene.show"),
        (id: 3, kind: "wait"),
        (id: 4, kind: "value.param", args: {"name": "hold"}),
        (id: 5, kind: "scene.hide"),
        (id: 6, kind: "wait"),
        (id: 7, kind: "value.param", args: {"name": "pause"}),
        (id: 8, kind: "value.param", args: {"name": "spikes"}),
        (id: 9, kind: "value.param", args: {"name": "spikes"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (8, "value"), to: (2, "предмет")),
        (from: (2, "next"), to: (3, "in")),
        (from: (4, "value"), to: (3, "секунды")),
        (from: (3, "next"), to: (5, "in")),
        (from: (9, "value"), to: (5, "предмет")),
        (from: (5, "next"), to: (6, "in")),
        (from: (7, "value"), to: (6, "секунды")),
    ],
)
"#;

/// Видит героя и бежит к нему по платформам (движок сам прыгает и спрыгивает:
/// `me.go_x`, `me.go_y`). Дальше «Видит» — забывает цель и стоит.
const CHASER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [(name: "see", kind: "number", default: 3.0, title: "Видит")],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "value.math", args: {"op": "-"}),
        (id: 3, kind: "value.hero", args: {"name": "x"}),
        (id: 4, kind: "value.me", args: {"name": "x"}),
        (id: 5, kind: "flow.if"),
        (id: 6, kind: "value.compare", args: {"op": "<"}),
        (id: 7, kind: "value.math", args: {"op": "*"}),
        (id: 8, kind: "value.math", args: {"op": "*"}),
        (id: 9, kind: "value.param", args: {"name": "see"}),
        (id: 10, kind: "set.me", args: {"name": "go_x"}),
        (id: 11, kind: "value.hero", args: {"name": "x"}),
        (id: 12, kind: "set.me", args: {"name": "go_y"}),
        (id: 13, kind: "value.hero", args: {"name": "y"}),
        (id: 14, kind: "clear.me", args: {"name": "go_x"}),
    ],
    wires: [
        (from: (3, "value"), to: (2, "a")),
        (from: (4, "value"), to: (2, "b")),
        (from: (1, "next"), to: (5, "in")),
        (from: (2, "value"), to: (7, "a")),
        (from: (2, "value"), to: (7, "b")),
        (from: (9, "value"), to: (8, "a")),
        (from: (9, "value"), to: (8, "b")),
        (from: (7, "value"), to: (6, "a")),
        (from: (8, "value"), to: (6, "b")),
        (from: (6, "value"), to: (5, "condition")),
        (from: (5, "then"), to: (10, "in")),
        (from: (11, "value"), to: (10, "value")),
        (from: (10, "next"), to: (12, "in")),
        (from: (13, "value"), to: (12, "value")),
        (from: (5, "else"), to: (14, "in")),
    ],
)
"#;

/// Стрелок (как `games/demo/scripts/vrag-strelok.luau`): стоит, герой рядом и на той
/// же высоте — поворачивается к нему и стреляет раз в «Выстрел раз в» секунд.
const SHOOTER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [
        (name: "see", kind: "number", default: 2.5, title: "Видит на"),
        (name: "every", kind: "seconds", default: 1.6, title: "Выстрел раз в"),
        (name: "speed", kind: "number", default: 1.8, title: "Скорость искры"),
    ],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "set.me", args: {"name": "reload"}),
        (id: 3, kind: "value.math", args: {"op": "-"}),
        (id: 4, kind: "value.compare", args: {"op": "or"}),
        (id: 5, kind: "value.me", args: {"name": "reload"}),
        (id: 6, kind: "value.param", args: {"name": "every"}),
        (id: 7, kind: "flow.if"),
        (id: 8, kind: "value.compare", args: {"op": "and"}),
        (id: 9, kind: "value.compare", args: {"op": "<"}),
        (id: 10, kind: "value.math", args: {"op": "max"}),
        (id: 11, kind: "value.math", args: {"op": "-"}),
        (id: 12, kind: "value.hero", args: {"name": "x"}),
        (id: 13, kind: "value.me", args: {"name": "x"}),
        (id: 14, kind: "value.math", args: {"op": "-", "a": 0.0}),
        (id: 15, kind: "value.param", args: {"name": "see"}),
        (id: 16, kind: "value.compare", args: {"op": "<", "b": 0.35}),
        (id: 17, kind: "value.math", args: {"op": "max"}),
        (id: 18, kind: "value.math", args: {"op": "-"}),
        (id: 19, kind: "value.hero", args: {"name": "y"}),
        (id: 20, kind: "value.me", args: {"name": "y"}),
        (id: 21, kind: "value.math", args: {"op": "-", "a": 0.0}),
        (id: 22, kind: "set.me", args: {"name": "face"}),
        (id: 23, kind: "value.pick", args: {"yes": -1.0, "no": 1.0}),
        (id: 24, kind: "value.compare", args: {"op": "<", "b": 0.0}),
        (id: 25, kind: "flow.if"),
        (id: 26, kind: "value.compare", args: {"op": "<=", "b": 0.0}),
        (id: 27, kind: "value.me", args: {"name": "reload"}),
        (id: 28, kind: "set.me", args: {"name": "reload"}),
        (id: 29, kind: "value.param", args: {"name": "every"}),
        (id: 30, kind: "scene.shoot", args: {"vy": 0.0}),
        (id: 31, kind: "value.math", args: {"op": "+"}),
        (id: 32, kind: "value.me", args: {"name": "x"}),
        (id: 33, kind: "value.math", args: {"op": "*", "b": 0.14}),
        (id: 34, kind: "value.me", args: {"name": "face"}),
        (id: 35, kind: "value.math", args: {"op": "+", "b": 0.02}),
        (id: 36, kind: "value.me", args: {"name": "y"}),
        (id: 37, kind: "value.math", args: {"op": "*"}),
        (id: 38, kind: "value.me", args: {"name": "face"}),
        (id: 39, kind: "value.param", args: {"name": "speed"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (5, "value"), to: (4, "a")),
        (from: (6, "value"), to: (4, "b")),
        (from: (4, "value"), to: (3, "a")),
        (from: (1, "dt"), to: (3, "b")),
        (from: (3, "value"), to: (2, "value")),
        (from: (2, "next"), to: (7, "in")),
        (from: (12, "value"), to: (11, "a")),
        (from: (13, "value"), to: (11, "b")),
        (from: (11, "value"), to: (10, "a")),
        (from: (11, "value"), to: (14, "b")),
        (from: (14, "value"), to: (10, "b")),
        (from: (10, "value"), to: (9, "a")),
        (from: (15, "value"), to: (9, "b")),
        (from: (19, "value"), to: (18, "a")),
        (from: (20, "value"), to: (18, "b")),
        (from: (18, "value"), to: (17, "a")),
        (from: (18, "value"), to: (21, "b")),
        (from: (21, "value"), to: (17, "b")),
        (from: (17, "value"), to: (16, "a")),
        (from: (9, "value"), to: (8, "a")),
        (from: (16, "value"), to: (8, "b")),
        (from: (8, "value"), to: (7, "condition")),
        (from: (7, "then"), to: (22, "in")),
        (from: (11, "value"), to: (24, "a")),
        (from: (24, "value"), to: (23, "condition")),
        (from: (23, "value"), to: (22, "value")),
        (from: (22, "next"), to: (25, "in")),
        (from: (27, "value"), to: (26, "a")),
        (from: (26, "value"), to: (25, "condition")),
        (from: (25, "then"), to: (28, "in")),
        (from: (29, "value"), to: (28, "value")),
        (from: (28, "next"), to: (30, "in")),
        (from: (32, "value"), to: (31, "a")),
        (from: (34, "value"), to: (33, "a")),
        (from: (33, "value"), to: (31, "b")),
        (from: (31, "value"), to: (30, "x")),
        (from: (36, "value"), to: (35, "a")),
        (from: (35, "value"), to: (30, "y")),
        (from: (38, "value"), to: (37, "a")),
        (from: (39, "value"), to: (37, "b")),
        (from: (37, "value"), to: (30, "vx")),
    ],
)
"#;

/// Летун (dummy с `fly: true`): летает туда-сюда на своей высоте, не дальше «Размах»
/// от места, где появился; у стены разворачивается.
const FLYER: &str = r#"(
    format: "reyvec-logic",
    version: 1,
    params: [
        (name: "range", kind: "number", default: 1.0, title: "Размах"),
        (name: "speed", kind: "number", default: 0.4, title: "Скорость"),
    ],
    nodes: [
        (id: 1, kind: "handlers.update"),
        (id: 2, kind: "set.me", args: {"name": "home_x"}),
        (id: 3, kind: "value.compare", args: {"op": "or"}),
        (id: 4, kind: "value.me", args: {"name": "home_x"}),
        (id: 5, kind: "value.me", args: {"name": "x"}),
        (id: 6, kind: "flow.if"),
        (id: 7, kind: "value.compare", args: {"op": "or"}),
        (id: 8, kind: "value.compare", args: {"op": ">"}),
        (id: 9, kind: "value.math", args: {"op": "-"}),
        (id: 10, kind: "value.me", args: {"name": "x"}),
        (id: 11, kind: "value.me", args: {"name": "home_x"}),
        (id: 12, kind: "value.param", args: {"name": "range"}),
        (id: 13, kind: "value.compare", args: {"op": ">", "b": 0.0}),
        (id: 14, kind: "value.me", args: {"name": "wall"}),
        (id: 15, kind: "set.me", args: {"name": "dir", "value": -1.0}),
        (id: 16, kind: "flow.if"),
        (id: 17, kind: "value.compare", args: {"op": "or"}),
        (id: 18, kind: "value.compare", args: {"op": "<"}),
        (id: 19, kind: "value.math", args: {"op": "-", "a": 0.0}),
        (id: 20, kind: "value.param", args: {"name": "range"}),
        (id: 21, kind: "value.compare", args: {"op": "<", "b": 0.0}),
        (id: 22, kind: "value.me", args: {"name": "wall"}),
        (id: 23, kind: "set.me", args: {"name": "dir", "value": 1.0}),
        (id: 24, kind: "set.me", args: {"name": "move"}),
        (id: 25, kind: "value.math", args: {"op": "*"}),
        (id: 26, kind: "value.pick", args: {"yes": -1.0, "no": 1.0}),
        (id: 27, kind: "value.compare", args: {"op": "==", "b": -1.0}),
        (id: 28, kind: "value.me", args: {"name": "dir"}),
        (id: 29, kind: "value.param", args: {"name": "speed"}),
    ],
    wires: [
        (from: (1, "next"), to: (2, "in")),
        (from: (4, "value"), to: (3, "a")),
        (from: (5, "value"), to: (3, "b")),
        (from: (3, "value"), to: (2, "value")),
        (from: (2, "next"), to: (6, "in")),
        (from: (10, "value"), to: (9, "a")),
        (from: (11, "value"), to: (9, "b")),
        (from: (9, "value"), to: (8, "a")),
        (from: (12, "value"), to: (8, "b")),
        (from: (14, "value"), to: (13, "a")),
        (from: (8, "value"), to: (7, "a")),
        (from: (13, "value"), to: (7, "b")),
        (from: (7, "value"), to: (6, "condition")),
        (from: (6, "then"), to: (15, "in")),
        (from: (6, "else"), to: (16, "in")),
        (from: (9, "value"), to: (18, "a")),
        (from: (20, "value"), to: (19, "b")),
        (from: (19, "value"), to: (18, "b")),
        (from: (22, "value"), to: (21, "a")),
        (from: (18, "value"), to: (17, "a")),
        (from: (21, "value"), to: (17, "b")),
        (from: (17, "value"), to: (16, "condition")),
        (from: (16, "then"), to: (23, "in")),
        (from: (15, "next"), to: (24, "in")),
        (from: (23, "next"), to: (24, "in")),
        (from: (16, "else"), to: (24, "in")),
        (from: (28, "value"), to: (27, "a")),
        (from: (27, "value"), to: (26, "condition")),
        (from: (26, "value"), to: (25, "a")),
        (from: (29, "value"), to: (25, "b")),
        (from: (25, "value"), to: (24, "value")),
    ],
)
"#;

/// Образцы в меню «+» по порядку.
pub(crate) const SAMPLES: [Sample; 5] = [
    Sample {
        title: "Ходит туда-сюда",
        hint: "Враг идёт со «Скоростью» и разворачивается у стены и у обрыва",
        stem: "hodit",
        text: WALKER,
    },
    Sample {
        title: "Шипы по таймеру",
        hint: "Ставится на плитку: предмет «Шипы» виден «Держать» секунд, потом спрятан \
               (не ранит) «Пауза» секунд, и так по кругу",
        stem: "shipy",
        text: SPIKES,
    },
    Sample {
        title: "Видит героя и бежит",
        hint: "Ближе «Видит» — бежит к герою по платформам (сам прыгает и спрыгивает), \
               дальше — стоит",
        stem: "pogonya",
        text: CHASER,
    },
    Sample {
        title: "Стреляет издали",
        hint: "Стоит; герой ближе «Видит на» и на той же высоте — поворачивается к нему и \
               стреляет искрой раз в «Выстрел раз в» секунд",
        stem: "strelok",
        text: SHOOTER,
    },
    Sample {
        title: "Летает туда-сюда",
        hint: "Летун (у врага в уровне fly: true): летает на своей высоте не дальше \
               «Размах» от места появления, у стены разворачивается",
        stem: "letun",
        text: FLYER,
    },
];

/// Текст нового файла из образца: узлы разложены, значения свёрнуты в поля.
pub(crate) fn file_text(s: &Sample) -> Result<String, String> {
    let mut g = super::logic_nodes::NodeGraph::parse(s.text)?;
    g.arrange();
    Ok(g.text())
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_script::{ActorIn, HeroIn, Scripts, graph};

    fn luau(s: &Sample) -> String {
        let text = file_text(s).unwrap_or_else(|e| panic!("{}: {e}", s.title));
        let g = graph::parse(&text).unwrap();
        graph::to_luau(&g)
            .unwrap_or_else(|e| panic!("{}: {e:?}", s.title))
            .text
    }

    fn input(time: f64, x: f64, wall: f64) -> ActorIn {
        ActorIn {
            time,
            x,
            wall,
            edge: 0.0,
            on_ground: true,
            alive: true,
            ..ActorIn::default()
        }
    }

    #[test]
    fn every_sample_becomes_luau_and_runs() {
        for s in &SAMPLES {
            let text = luau(s);
            let mut scripts = Scripts::new();
            // Предмет, который прячут «Шипы по таймеру», в уровне есть.
            scripts
                .view()
                .lock()
                .unwrap()
                .set_items(vec![reyvec_script::ViewItem {
                    id: 5,
                    name: "шипы".into(),
                    ..reyvec_script::ViewItem::default()
                }]);
            let id = scripts.load_text(&format!("{}.rlogic", s.stem), &text);
            let a = scripts.actor(id).unwrap();
            for step in 0..120 {
                let t = f64::from(step) / 60.0;
                scripts.run(&a, &input(t, 0.0, 0.0), &HeroIn::default(), 1.0 / 60.0);
            }
            assert!(
                scripts.errors().is_empty(),
                "{}: {:?}\n{text}",
                s.title,
                scripts.errors()
            );
        }
    }

    #[test]
    fn spikes_show_and_hide_by_time() {
        use reyvec_script::{SceneCommand, ViewItem};
        let text = luau(&SAMPLES[1]);
        let mut s = Scripts::new();
        s.view().lock().unwrap().set_items(vec![ViewItem {
            id: 5,
            name: "шипы".into(),
            ..ViewItem::default()
        }]);
        let id = s.load_text("shipy.rlogic", &text);
        let a = s.actor(id).unwrap();
        let mut shown = Vec::new();
        for step in 0..=300 {
            let t = f64::from(step) / 60.0;
            s.run(&a, &input(t, 0.0, 0.0), &HeroIn::default(), 1.0 / 60.0);
            let list = s.view().lock().unwrap().take_commands();
            for c in list {
                if let SceneCommand::Show { id: 5, shown: v } = c {
                    shown.push((step, v));
                }
            }
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        // Показаны сразу, спрятаны через секунду, снова показаны ещё через полторы.
        assert_eq!(shown[0], (0, true), "{shown:?}");
        assert!(matches!(shown[1], (59..=61, false)), "{shown:?}");
        assert!(matches!(shown[2], (149..=151, true)), "{shown:?}");
    }

    #[test]
    fn walker_turns_at_walls_and_edges() {
        let text = luau(&SAMPLES[0]);
        let mut s = Scripts::new();
        let id = s.load_text("hodit.rlogic", &text);
        let a = s.actor(id).unwrap();
        let mut step = |wall: f64, edge: f64| {
            let i = ActorIn {
                wall,
                edge,
                ..input(0.0, 0.0, 0.0)
            };
            s.run(&a, &i, &HeroIn::default(), 1.0 / 60.0).move_x
        };
        assert!((step(0.0, 0.0) + 0.3).abs() < 1e-9, "сначала влево");
        assert!((step(0.0, -1.0) - 0.3).abs() < 1e-9, "обрыв слева — вправо");
        assert!((step(0.0, 0.0) - 0.3).abs() < 1e-9, "и дальше вправо");
        assert!((step(1.0, 0.0) + 0.3).abs() < 1e-9, "стена справа — влево");
        assert!((step(0.0, 1.0) + 0.3).abs() < 1e-9, "обрыв справа — влево");
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }

    #[test]
    fn shooter_faces_the_hero_and_fires_on_reload() {
        use reyvec_script::SceneCommand;
        let text = luau(&SAMPLES[3]);
        let mut s = Scripts::new();
        let id = s.load_text("strelok.rlogic", &text);
        let a = s.actor(id).unwrap();
        let hero = HeroIn {
            x: -1.0,
            ..HeroIn::default()
        };
        let mut shots = Vec::new();
        let mut face = None;
        for step in 0..=240 {
            let t = f64::from(step) / 60.0;
            let out = s.run(&a, &input(t, 0.0, 0.0), &hero, 1.0 / 60.0);
            face = out.face.or(face);
            let list = s.view().lock().unwrap().take_commands();
            for c in list {
                if let SceneCommand::Shoot { vel, .. } = c {
                    shots.push((step, vel[0]));
                }
            }
        }
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(face, Some(-1.0), "смотрит на героя слева");
        // Первый выстрел через 1.6 с, второй ещё через 1.6 с; искра летит влево.
        assert_eq!(shots.len(), 2, "{shots:?}");
        assert!((95..=97).contains(&shots[0].0), "{shots:?}");
        assert!(shots[0].1 < 0.0, "{shots:?}");
    }

    #[test]
    fn flyer_turns_at_its_range() {
        let text = luau(&SAMPLES[4]);
        let mut s = Scripts::new();
        let id = s.load_text("letun.rlogic", &text);
        let a = s.actor(id).unwrap();
        let mut step = |x: f64| {
            s.run(&a, &input(0.0, x, 0.0), &HeroIn::default(), 1.0 / 60.0)
                .move_x
        };
        assert!((step(0.0) - 0.4).abs() < 1e-9, "сначала вправо");
        assert!((step(1.5) + 0.4).abs() < 1e-9, "за размахом справа — влево");
        assert!((step(0.0) + 0.4).abs() < 1e-9, "и дальше влево");
        assert!(
            (step(-1.5) - 0.4).abs() < 1e-9,
            "за размахом слева — вправо"
        );
    }

    #[test]
    fn chaser_goes_to_the_hero_only_when_near() {
        let text = luau(&SAMPLES[2]);
        let mut s = Scripts::new();
        let id = s.load_text("pogonya.rlogic", &text);
        let a = s.actor(id).unwrap();
        let hero = |x, y| HeroIn {
            x,
            y,
            ..HeroIn::default()
        };
        let near = s.run(&a, &input(0.0, 0.0, 0.0), &hero(2.0, 1.0), 1.0 / 60.0);
        assert_eq!(near.go, Some([2.0, 1.0]));
        let far = s.run(&a, &input(0.1, 0.0, 0.0), &hero(9.0, 1.0), 1.0 / 60.0);
        assert_eq!(far.go, None, "далеко — цель забыта, стоит");
        assert!(s.errors().is_empty(), "{:?}", s.errors());
    }
}
