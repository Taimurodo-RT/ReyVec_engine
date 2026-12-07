//! Каталог возможностей скриптов (ЛА.1, `reyvec_script::catalog`) против слов логики
//! уровня: сигналы и действия проводов в каталоге — ровно те, что знает
//! `reyvec_frame`, с теми же требованиями к цели, а признак «работает в объёме» — тот,
//! что принимает файл 3D-сцены. Каталог хранит слова строками (у `reyvec-script` нет
//! связи с `reyvec-frame`), поэтому сверка живёт здесь.

use reyvec_frame::{Signal, WireAction};
use reyvec_script::catalog::{self, Cap};

/// Имя действия, как в файле. Без `_`: новое действие провода не соберётся, пока его
/// нет здесь — а значит, и в каталоге.
fn action_name(a: WireAction) -> &'static str {
    match a {
        WireAction::Open => "Open",
        WireAction::Close => "Close",
        WireAction::Toggle => "Toggle",
        WireAction::Show => "Show",
        WireAction::Hide => "Hide",
        WireAction::Signal => "Signal",
        WireAction::Start => "Start",
        WireAction::Stop => "Stop",
        WireAction::Count => "Count",
        WireAction::Uncount => "Uncount",
        WireAction::Reset => "Reset",
        WireAction::Talk => "Talk",
        WireAction::Enter => "Enter",
        WireAction::Travel => "Travel",
        WireAction::Play => "Play",
    }
}

const ALL_ACTIONS: [WireAction; 15] = [
    WireAction::Open,
    WireAction::Close,
    WireAction::Toggle,
    WireAction::Show,
    WireAction::Hide,
    WireAction::Signal,
    WireAction::Start,
    WireAction::Stop,
    WireAction::Count,
    WireAction::Uncount,
    WireAction::Reset,
    WireAction::Talk,
    WireAction::Enter,
    WireAction::Travel,
    WireAction::Play,
];

fn names(caps: &[Cap]) -> Vec<&'static str> {
    let mut v: Vec<&str> = caps.iter().map(|c| c.name).collect();
    v.sort_unstable();
    v
}

/// Маленький файл объёма: провод `on` → `do` к двери. Сигналы кнопки шлёт кнопка,
/// остальные — вторая дверь (предмет в объёме — что-то одно).
fn sample(on: &str, action: &str) -> String {
    let source = if matches!(on, "Pressed" | "Released") {
        "button: (mode: Push)"
    } else {
        "door: (by: (0.0, 0.1, 0.0), time: 0.1)"
    };
    format!(
        r#"(
    format: "reyvec-space",
    version: 1,
    materials: [(name: "м", color: (0.5, 0.5, 0.5))],
    objects: [
        (name: "дверь", material: "м", shape: Box(size: (1.0, 2.0, 0.1)),
            door: (by: (1.0, 0.0, 0.0), time: 0.5)),
        (name: "кнопка", material: "м", at: (2.0, 1.0, 0.0), shape: Box(size: (0.2, 0.2, 0.1)),
            {source},
            wires: [(on: {on}, to: "дверь", do: {action})]),
    ],
)"#
    )
}

/// Принимает ли файл объёма такой провод: ошибка «в 3D пока есть» — нет; другие ошибки
/// (например, «это не дверь») здесь не важны.
fn volume_takes(on: &str, action: &str) -> bool {
    match reyvec_space::SpaceScene::parse(&sample(on, action)) {
        Ok(_) => true,
        Err(e) => !e.contains("в 3D пока есть"),
    }
}

#[test]
fn wire_words_match_frame() {
    let mut signals: Vec<&str> = Signal::ALL.iter().map(|s| s.name()).collect();
    signals.sort_unstable();
    assert_eq!(names(catalog::SIGNALS), signals, "сигналы");

    let mut actions: Vec<&str> = ALL_ACTIONS.iter().map(|&a| action_name(a)).collect();
    actions.sort_unstable();
    assert_eq!(names(catalog::ACTIONS), actions, "действия проводов");
    for a in ALL_ACTIONS {
        let c = catalog::find(&format!("wire.do.{}", action_name(a))).unwrap();
        assert_eq!(c.needs, a.needs(), "{}: что нужно у цели", c.name);
    }
}

#[test]
fn volume_flags_match_space_file() {
    // Сам образец файла верный: иначе любая ошибка сошла бы за «принято».
    if let Err(e) = reyvec_space::SpaceScene::parse(&sample("Pressed", "Toggle")) {
        panic!("образец 3D-файла не читается: {e}");
    }
    for c in catalog::SIGNALS {
        assert_eq!(
            c.worlds.volume(),
            volume_takes(c.name, "Toggle"),
            "сигнал {}: признак «в объёме»",
            c.name
        );
    }
    for c in catalog::ACTIONS {
        assert_eq!(
            c.worlds.volume(),
            volume_takes("Pressed", c.name),
            "действие {}: признак «в объёме»",
            c.name
        );
    }
}
