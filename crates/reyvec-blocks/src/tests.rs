use super::*;

/// Набор для тестов: детали — просто имена, материалов нет.
type TestKit = Kit<String, String>;

const KIT: &str = r##"(
    format: "reyvec-kit",
    version: 1,
    cell: (1.0, 3.0, 1.0),
    labels: [(name: "пол", char: "."), (name: "стена", char: "#"), (name: "проём", char: "D")],
    groups: {"стенка": ["стена", "проём"]},
    pieces: [
        (name: "плита", shape: "плита"),
        (name: "плита-тёмная", shape: "плита-тёмная"),
        (name: "перила", shape: "перила"),
        (name: "рука", shape: "рука"),
        (name: "столб", shape: "столб"),
        (name: "перемычка", shape: "перемычка"),
    ],
    rules: [
        (name: "перила", on: "пол", near: ["* _ *", "* @ *", "* * *"],
            below: ["* * *", "* !земля *", "* * *"],
            all_turns: true, keep_going: true,
            place: [(piece: "перила", at: (0.0, 0.0, -0.45))]),
        (name: "пол", on: "пол", variants: [
            (weight: 3.0, place: [(piece: "плита")]),
            (weight: 1.0, place: [(piece: "плита-тёмная")]),
        ]),
        (name: "руки", on: "стенка", near: ["* стенка *", "* @ *", "* * *"],
            all_turns: true, keep_going: true,
            place: [(piece: "рука", at: (0.0, 0.0, -0.25))]),
        (name: "проём", on: "проём", near: ["* * *", "стенка @ стенка", "* * *"],
            place: [(piece: "перемычка")]),
        (name: "прямая", on: "стена", near: ["* !стенка *", "стенка @ стенка", "* !стенка *"]),
        (name: "столб", on: "стена", place: [(piece: "столб")]),
    ],
)"##;

fn kit() -> TestKit {
    ron::from_str(KIT).unwrap()
}

fn grid(rules: &Rules, floors: &[(i32, &[&str])]) -> Grid {
    let entry = BlocksEntry {
        kit: String::new(),
        at: [0.0; 3],
        seed: 0,
        legend: BTreeMap::new(),
        floors: floors
            .iter()
            .map(|(level, rows)| FloorEntry {
                level: *level,
                rows: rows.iter().map(|r| r.to_string()).collect(),
            })
            .collect(),
        pinned: Vec::new(),
    };
    rules.grid(&entry).unwrap()
}

fn names(rules: &Rules, l: &Layout, cell: [i32; 3]) -> Vec<(String, f32)> {
    let mut v: Vec<_> = l
        .placed
        .iter()
        .filter(|p| p.cell == cell)
        .map(|p| (rules.pieces()[p.piece].clone(), p.turn.rem_euclid(360.0)))
        .collect();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v
}

#[test]
fn quarter_turn_matches_object_turn() {
    // −z («вперёд», первая строка образца) после четверти оборота смотрит в −x, как
    // `Quat::from_rotation_y(90°) * (0, 0, −1) = (−1, 0, 0)`.
    assert_eq!(turn_cells([0, -1], 1), [-1, 0]);
    assert_eq!(turn_cells([0, -1], 2), [0, 1]);
    assert_eq!(turn_cells([0, -1], 3), [1, 0]);
    assert_eq!(turn_cells([2, 5], 4), [2, 5]);
    assert_eq!(turn_point([0.0, -0.45], 1), [-0.45, 0.0]);
}

#[test]
fn walls_close_in_corners_by_themselves() {
    let r = kit().rules().unwrap();
    let g = grid(&r, &[(0, &["###", "#.#", "###"])]);
    let l = r.layout(&g, 0, &[]).unwrap();
    assert!(l.missing.is_empty(), "{:?}", l.missing);
    // Угол (0, 0, 0): соседи-стены справа (+x) и спереди (+z) — столб и две руки.
    assert_eq!(
        names(&r, &l, [0, 0, 0]),
        vec![
            ("рука".into(), 180.0),
            ("рука".into(), 270.0),
            ("столб".into(), 0.0)
        ]
    );
    // Середина верхней стены (1, 0, 0): прямая — только две руки, без столба.
    assert_eq!(
        names(&r, &l, [1, 0, 0]),
        vec![("рука".into(), 90.0), ("рука".into(), 270.0)]
    );
}

#[test]
fn arms_point_to_their_neighbours() {
    let r = kit().rules().unwrap();
    let g = grid(&r, &[(0, &["##"])]);
    let l = r.layout(&g, 0, &[]).unwrap();
    // Левая стена: сосед справа (+x), рука сдвинута на +x к нему.
    let arm = l
        .placed
        .iter()
        .find(|p| p.cell == [0, 0, 0] && r.pieces()[p.piece] == "рука")
        .unwrap();
    assert!(
        (arm.at[0] - 0.75).abs() < 1e-6 && (arm.at[2] - 0.5).abs() < 1e-6,
        "{arm:?}"
    );
    assert_eq!(arm.turn, 270.0);
}

#[test]
fn railings_only_where_the_floor_hangs_over_a_drop() {
    let r = kit().rules().unwrap();
    // Первый этаж — пол на земле, перил нет. Второй этаж — полоса пола: перила по
    // трём открытым краям у крайних клеток и по двум — у средней.
    let g = grid(&r, &[(0, &["..."]), (1, &["..."])]);
    let l = r.layout(&g, 0, &[]).unwrap();
    let rails = |c| {
        names(&r, &l, c)
            .into_iter()
            .filter(|(n, _)| n == "перила")
            .count()
    };
    assert_eq!(rails([1, 0, 0]), 0);
    assert_eq!(rails([0, 1, 0]), 3);
    assert_eq!(rails([1, 1, 0]), 2);
    assert_eq!(rails([2, 1, 0]), 3);
    // Плита стоит под перилами в каждой клетке пола.
    assert_eq!(l.hits[1], 6);
}

#[test]
fn variants_are_stable_and_follow_weights() {
    let r = kit().rules().unwrap();
    let row: String = ".".repeat(400);
    let g = grid(&r, &[(0, &[row.as_str()])]);
    let a = r.layout(&g, 7, &[]).unwrap();
    let b = r.layout(&g, 7, &[]).unwrap();
    assert_eq!(a, b, "то же число случайности — та же раскладка");
    let dark = a
        .placed
        .iter()
        .filter(|p| r.pieces()[p.piece] == "плита-тёмная")
        .count();
    assert!(
        (60..140).contains(&dark),
        "тёмных плит {dark} из 400, ждали около 100"
    );
    let c = r.layout(&g, 8, &[]).unwrap();
    assert_ne!(a, c, "другое число — другие варианты");
    // Правка одной клетки не меняет варианты остальных.
    let mut g2 = g.clone();
    g2.set([0, 0, 0], None);
    let d = r.layout(&g2, 7, &[]).unwrap();
    let keep: Vec<_> = a.placed.iter().filter(|p| p.cell[0] > 1).collect();
    let keep2: Vec<_> = d.placed.iter().filter(|p| p.cell[0] > 1).collect();
    assert_eq!(keep, keep2);
}

#[test]
fn door_needs_walls_on_both_sides_and_missing_cells_are_reported() {
    let r = kit().rules().unwrap();
    let g = grid(&r, &[(0, &["#D#", "   ", " D "])]);
    let l = r.layout(&g, 0, &[]).unwrap();
    assert_eq!(
        names(&r, &l, [1, 0, 0])
            .iter()
            .filter(|(n, _)| n == "перемычка")
            .count(),
        1
    );
    assert_eq!(
        l.missing,
        vec![[1, 0, 2]],
        "одинокий проём без стен — правила нет"
    );
}

#[test]
fn pinned_cell_overrides_rules() {
    let r = kit().rules().unwrap();
    let g = grid(&r, &[(0, &["###"])]);
    let pins = [
        Pin {
            cell: [1, 0, 0],
            piece: "столб".into(),
            turn: 45.0,
        },
        Pin {
            cell: [2, 0, 0],
            piece: String::new(),
            turn: 0.0,
        },
    ];
    let l = r.layout(&g, 0, &pins).unwrap();
    assert_eq!(names(&r, &l, [1, 0, 0]), vec![("столб".into(), 45.0)]);
    assert!(names(&r, &l, [2, 0, 0]).is_empty());
    assert!(
        l.placed
            .iter()
            .filter(|p| p.cell == [1, 0, 0])
            .all(|p| p.rule.is_none())
    );
}

#[test]
fn mistakes_in_the_kit_are_named() {
    let bad = KIT.replace(
        "piece: \"столб\")]),\n    ],",
        "piece: \"колонна\")]),\n    ],",
    );
    let e = ron::from_str::<TestKit>(&bad).unwrap().rules().unwrap_err();
    assert!(e.contains("«столб»") && e.contains("колонна"), "{e}");
    let bad = KIT.replace("\"* _ *\", \"* @ *\"", "\"* _ *\", \"* @\"");
    let e = ron::from_str::<TestKit>(&bad).unwrap().rules().unwrap_err();
    assert!(e.contains("три слова") && e.contains("перила"), "{e}");
    let bad = KIT.replace("on: \"проём\", near", "on: \"дверь\", near");
    let e = ron::from_str::<TestKit>(&bad).unwrap().rules().unwrap_err();
    assert!(e.contains("дверь"), "{e}");
    let r = kit().rules().unwrap();
    let entry = BlocksEntry {
        kit: String::new(),
        at: [0.0; 3],
        seed: 0,
        legend: BTreeMap::new(),
        floors: vec![FloorEntry {
            level: 0,
            rows: vec!["#x".into()],
        }],
        pinned: Vec::new(),
    };
    let e = r.grid(&entry).unwrap_err();
    assert!(e.contains("«x»"), "{e}");
}

#[test]
fn legend_of_the_level_adds_letters() {
    let r = kit().rules().unwrap();
    let entry = BlocksEntry {
        kit: String::new(),
        at: [0.0; 3],
        seed: 0,
        legend: [("x".to_string(), "стена".to_string())].into(),
        floors: vec![FloorEntry {
            level: 2,
            rows: vec!["x#".into()],
        }],
        pinned: Vec::new(),
    };
    let g = r.grid(&entry).unwrap();
    assert_eq!(g.get([0, 2, 0]), g.get([1, 2, 0]));
    assert_eq!(g.len(), 2);
}

#[test]
fn mirror_tries_flipped_patterns() {
    let text = r#"(
        format: "reyvec-kit", version: 1,
        labels: [(name: "а", char: "a"), (name: "б", char: "b"), (name: "в", char: "c")],
        pieces: [(name: "x", shape: "x")],
        rules: [(on: "а", turns: One, near: ["* * *", "б @ в", "* * *"], place: [(piece: "x")])],
    )"#;
    let k: TestKit = ron::from_str(text).unwrap();
    let r = k.rules().unwrap();
    let g = grid(&r, &[(0, &["cab"])]);
    assert_eq!(r.layout(&g, 0, &[]).unwrap().missing.len(), 3);
    let k2: TestKit = ron::from_str(&text.replace("turns: One", "turns: Mirror")).unwrap();
    let r2 = k2.rules().unwrap();
    let l = r2.layout(&g, 0, &[]).unwrap();
    assert!(
        l.placed.iter().any(|p| p.cell == [1, 0, 0]),
        "в зеркале «в а б» подходит"
    );
}

/// Кб.7: условия правила — этаж, каждая N-я клетка, край сетки.
#[test]
fn conditions_pick_levels_every_nth_and_edges() {
    let text = r##"(
        format: "reyvec-kit",
        version: 1,
        labels: [(name: "мост", char: "=")],
        pieces: [(name: "опора", shape: "о"), (name: "край", shape: "к"),
                 (name: "верх", shape: "в"), (name: "настил", shape: "н")],
        rules: [
            (name: "опоры", on: "мост", when: (every: (n: 3, along: X)), keep_going: true,
                place: [(piece: "опора")]),
            (name: "края", on: "мост", when: (edge: true), keep_going: true,
                place: [(piece: "край")]),
            (name: "верх", on: "мост", when: (levels: (1, 1)), place: [(piece: "верх")]),
            (name: "настил", on: "мост", place: [(piece: "настил")]),
        ],
    )"##;
    let kit: TestKit = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .unwrap();
    let rules = kit.rules().unwrap();
    let g = grid(&rules, &[(0, &["=======", "======="]), (1, &["  ="])]);
    let layout = rules.layout(&g, 0, &[]).unwrap();
    let at = |cell: [i32; 3]| -> Vec<&str> {
        let mut v: Vec<&str> = layout
            .placed
            .iter()
            .filter(|p| p.cell == cell)
            .map(|p| rules.pieces()[p.piece].as_str())
            .collect();
        v.sort_unstable();
        v
    };
    // Опоры на x = 0, 3, 6; край — крайние ряды и столбцы; второй этаж — «верх».
    assert_eq!(at([0, 0, 0]), ["край", "настил", "опора"]);
    assert_eq!(at([1, 0, 0]), ["край", "настил"]);
    assert_eq!(at([3, 0, 1]), ["край", "настил", "опора"]);
    assert_eq!(at([2, 1, 0]), ["верх", "край"]);
    let n = |piece: &str| {
        layout
            .placed
            .iter()
            .filter(|p| rules.pieces()[p.piece] == piece)
            .count()
    };
    assert_eq!(n("опора"), 6);
    assert_eq!(n("настил"), 14);
    assert!(layout.missing.is_empty());
    // Края сетки считаются по всем этажам: в узкой полосе 7 × 2 крайние все клетки.
    assert_eq!(n("край"), 15);
    let bad = text.replace("n: 3", "n: 0");
    let kit: TestKit = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(&bad)
        .unwrap();
    assert!(kit.rules().unwrap_err().contains("every"));
    let w = When {
        edge: Some(false),
        ..When::default()
    };
    assert!(w.fits([1, 0, 1], [0, 2, 0, 2]));
    assert!(!w.fits([0, 0, 1], [0, 2, 0, 2]));
    assert!(When::default().is_empty());
}

/// Кб.7б: правило-ряд ставит одну деталь на весь прямой ряд — в середину, с длиной;
/// ряд вдоль z берёт поворот на четверть; перила-ряд по каждому открытому краю.
#[test]
fn runs_place_one_long_piece_per_straight_row() {
    let text = r##"(
        format: "reyvec-kit",
        version: 1,
        labels: [(name: "мост", char: "=")],
        pieces: [(name: "настил", shape: "н"), (name: "перила", shape: "п")],
        rules: [
            (name: "перила", on: "мост", near: ["* _ *", "* @ *", "* * *"],
                all_turns: true, keep_going: true, run: true,
                place: [(piece: "перила", at: (0.0, 0.0, -0.45))]),
            (name: "настил", on: "мост", run: true, place: [(piece: "настил")]),
        ],
    )"##;
    let kit: TestKit = ron::from_str(text).unwrap();
    let rules = kit.rules().unwrap();
    // Ряд из пяти по x и отдельный ряд из трёх по z.
    let g = grid(
        &rules,
        &[(0, &["=====", "", "      =", "      =", "      ="])],
    );
    let layout = rules.layout(&g, 0, &[]).unwrap();
    assert!(layout.missing.is_empty());
    let decks: Vec<&Placed> = layout
        .placed
        .iter()
        .filter(|p| rules.pieces()[p.piece] == "настил")
        .collect();
    assert_eq!(decks.len(), 2, "{decks:?}");
    let x = decks.iter().find(|p| p.length == 5).expect("ряд по x");
    assert_eq!(x.cell, [0, 0, 0]);
    assert!(
        (x.at[0] - 2.5).abs() < 1e-5 && (x.at[2] - 0.5).abs() < 1e-5,
        "{x:?}"
    );
    assert_eq!(x.turn.rem_euclid(360.0), 0.0);
    let z = decks.iter().find(|p| p.length == 3).expect("ряд по z");
    assert!(
        (z.at[0] - 6.5).abs() < 1e-5 && (z.at[2] - 3.5).abs() < 1e-5,
        "{z:?}"
    );
    assert_eq!(z.turn.rem_euclid(180.0), 90.0);
    // Перила: у ряда по x — два длинных края и два торца; у ряда по z — так же.
    let rails: Vec<u32> = layout
        .placed
        .iter()
        .filter(|p| rules.pieces()[p.piece] == "перила")
        .map(|p| p.length)
        .collect();
    let mut sorted = rails.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, [1, 1, 1, 1, 3, 3, 5, 5], "{rails:?}");
    // Хиты — по поставленным рядам, а не по клеткам.
    assert_eq!(layout.hits, vec![8, 2]);
}

/// Кб.7в: двойная сетка — у островка травы 2 × 2 четыре внешних угла, четыре края и
/// середина; клетки травы без клеточных правил не красные.
#[test]
fn corner_rules_fill_the_dual_grid() {
    let text = r##"(
        format: "reyvec-kit",
        version: 1,
        labels: [(name: "трава", char: "т")],
        pieces: [(name: "угол", shape: "у"), (name: "край", shape: "к"),
                 (name: "середина", shape: "с"), (name: "выемка", shape: "в")],
        rules: [
            (name: "середина", on: "трава", corner: ["трава трава", "трава трава"],
                place: [(piece: "середина")]),
            (name: "выемка", on: "трава", corner: ["трава трава", "трава _"],
                place: [(piece: "выемка")]),
            (name: "край", on: "трава", corner: ["_ _", "трава трава"],
                place: [(piece: "край")]),
            (name: "угол", on: "трава", corner: ["_ _", "_ трава"],
                place: [(piece: "угол")]),
        ],
    )"##;
    let kit: TestKit = ron::from_str(text).unwrap();
    let rules = kit.rules().unwrap();
    let g = grid(&rules, &[(0, &["тт", "тт"])]);
    let layout = rules.layout(&g, 0, &[]).unwrap();
    assert!(layout.missing.is_empty(), "{:?}", layout.missing);
    let n = |piece: &str| {
        layout
            .placed
            .iter()
            .filter(|p| rules.pieces()[p.piece] == piece)
            .count()
    };
    assert_eq!(
        (n("угол"), n("край"), n("середина"), n("выемка")),
        (4, 4, 1, 0)
    );
    // Угол (0, 0) — дальний левый: трава от него справа-спереди, как в образце, без
    // поворота; деталь стоит в самом углу.
    let c = layout.placed.iter().find(|p| p.cell == [0, 0, 0]).unwrap();
    assert_eq!(rules.pieces()[c.piece], "угол");
    assert_eq!(c.turn.rem_euclid(360.0), 0.0);
    assert_eq!(c.at, [0.0, 0.0, 0.0]);
    // Противоположный угол (2, 2) — тот же образец, повёрнутый на пол-оборота.
    let c = layout.placed.iter().find(|p| p.cell == [2, 0, 2]).unwrap();
    assert_eq!(c.turn.rem_euclid(360.0), 180.0);
    // Островок буквой «Г»: во внутреннем углу — выемка.
    let g = grid(&rules, &[(0, &["тт", "т"])]);
    let layout = rules.layout(&g, 0, &[]).unwrap();
    assert_eq!(
        layout
            .placed
            .iter()
            .filter(|p| rules.pieces()[p.piece] == "выемка")
            .count(),
        1
    );
    // corner с near — ошибка.
    let bad = text.replacen(
        "corner: [\"_ _\", \"_ трава\"],",
        "corner: [\"_ _\", \"_ трава\"], near: [\"* * *\", \"* @ *\", \"* * *\"],",
        1,
    );
    let kit: TestKit = ron::from_str(&bad).unwrap();
    assert!(kit.rules().unwrap_err().contains("corner"));
}
