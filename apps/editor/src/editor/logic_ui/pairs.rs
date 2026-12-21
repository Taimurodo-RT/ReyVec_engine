//! Модуль сам предлагает пару (Ил.12): рычаг поставили рядом с дверью — «Соединить?».
//!
//! Выбран предмет, который шлёт сигнал (кнопка, рычаг, плита, зона), и у него ещё нет
//! проводов; рядом есть предмет, который умеет отвечать (дверь, платформа по пути,
//! спрятанный предмет). Видимую лампу не предлагаем: показывать её незачем. Тогда в сцене между ними пунктир и кнопка «Соединить»:
//! она пишет обычные провода (`wires`), как карточка «Провода» в инспекторе. Выбрана
//! дверь без входящих проводов — то же с ближней кнопкой.

use reyvec_scene::{ButtonMode, NodeDesc, Prop, SceneFile, Signal, WireAction, WireDesc};

use super::wires::{action_title, all_nodes, signal_title, targets};
use crate::editor::geom::Placed;

/// Дальше этого (единиц сцены, между серединами) пару не предлагаем.
pub(crate) const NEAR: f64 = 1.5;

/// Предложение соединить `from` (шлёт сигнал) и `to` (отвечает).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    pub(crate) from: Vec<usize>,
    pub(crate) to: Vec<usize>,
    /// Новые провода предмета `from`.
    pub(crate) wires: Vec<WireDesc>,
    /// «рычаг: нажата → открыть «дверь»».
    pub(crate) text: String,
}

/// Чем предмет отвечает: действие на «вкл» и на «выкл» (если есть).
fn answer(n: &NodeDesc) -> Option<(WireAction, Option<WireAction>)> {
    let hidden = matches!(n.props.get("hidden"), Some(Prop::Flag(true)));
    if n.door.is_some() {
        Some((WireAction::Open, Some(WireAction::Close)))
    } else if n.path.is_some() {
        Some((WireAction::Start, Some(WireAction::Stop)))
    } else if hidden {
        Some((WireAction::Show, Some(WireAction::Hide)))
    } else {
        None
    }
}

/// Сигналы «вкл» и «выкл» предмета, который шлёт.
fn signals(n: &NodeDesc) -> Option<(Signal, Option<Signal>)> {
    if let Some(b) = &n.button {
        // Кнопка-нажатие отпускается сама: «выкл» у неё нет, только у рычага и плиты.
        let off = (b.mode != ButtonMode::Push).then_some(Signal::Released);
        Some((Signal::Pressed, off))
    } else if n.zone.is_some() {
        Some((Signal::Entered, Some(Signal::Left)))
    } else {
        None
    }
}

/// Имя, по которому провод найдёт ровно `to`: своё вложенное — `./имя`, иначе имя, если
/// оно в сцене одно.
fn name_for(file: &SceneFile, from: &[usize], to: &[usize], n: &NodeDesc) -> Option<String> {
    let all = all_nodes(file);
    let own = to.len() > from.len() && to.starts_with(from);
    let name = if own {
        format!("./{}", n.name)
    } else {
        n.name.clone()
    };
    let probe = WireDesc {
        on: Signal::Pressed,
        to: Some(name.clone()),
        tag: None,
        action: WireAction::Show,
        after: 0.0,
    };
    (!n.name.is_empty() && targets(file, from, &probe) == [to.to_vec()] && !all.is_empty())
        .then_some(name)
}

/// Кто-нибудь уже шлёт провод в `to`?
fn wired_in(file: &SceneFile, to: &[usize]) -> bool {
    all_nodes(file).into_iter().any(|(p, n)| {
        n.wires
            .iter()
            .any(|w| targets(file, &p, w).iter().any(|t| t == to))
    })
}

/// Пара для выбранного `sel`, если она есть; `skip` — пары, от которых отказались.
pub(crate) fn offer(
    file: &SceneFile,
    placed: &[Placed],
    sel: &[usize],
    skip: &[(Vec<usize>, Vec<usize>)],
) -> Option<Offer> {
    let node = |p: &[usize]| crate::editor::outline::node_at(file, p);
    let center = |p: &[usize]| placed.iter().find(|x| x.path == p).map(|x| x.own.center());
    let me = node(sel)?;
    let here = center(sel)?;
    let dist = |p: &[usize]| {
        center(p).map(|c| ((c[0] - here[0]).powi(2) + (c[1] - here[1]).powi(2)).sqrt())
    };
    // Выбран тот, кто шлёт: ищем ответчика рядом. Выбран ответчик: ищем свободную кнопку.
    let candidates: Vec<(Vec<usize>, Vec<usize>)> = if signals(me).is_some() && me.wires.is_empty()
    {
        all_nodes(file)
            .into_iter()
            .filter(|(p, n)| p.as_slice() != sel && answer(n).is_some() && !wired_in(file, p))
            .map(|(p, _)| (sel.to_vec(), p))
            .collect()
    } else if answer(me).is_some() && !wired_in(file, sel) {
        all_nodes(file)
            .into_iter()
            .filter(|(p, n)| p.as_slice() != sel && signals(n).is_some() && n.wires.is_empty())
            .map(|(p, _)| (p, sel.to_vec()))
            .collect()
    } else {
        Vec::new()
    };
    let (from, to) = candidates
        .into_iter()
        .filter(|pair| !skip.contains(pair))
        .filter_map(|(f, t)| {
            let other = if f == sel { &t } else { &f };
            Some((dist(other)?, f, t))
        })
        .filter(|(d, _, _)| *d <= NEAR)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, f, t)| (f, t))?;
    let (src, dst) = (node(&from)?, node(&to)?);
    let target = name_for(file, &from, &to, dst)?;
    let (on, off) = signals(src)?;
    let (mut yes, no) = answer(dst)?;
    // Кнопка-нажатие у двери: каждый удар — то открыть, то закрыть.
    if off.is_none() && dst.door.is_some() {
        yes = WireAction::Toggle;
    }
    let wire = |on, action| WireDesc {
        on,
        to: Some(target.clone()),
        tag: None,
        action,
        after: 0.0,
    };
    let mut wires = vec![wire(on, yes)];
    if let (Some(off), Some(no)) = (off, no) {
        wires.push(wire(off, no));
    }
    let text = format!(
        "{}: {} → {} «{}»",
        src.name,
        signal_title(on),
        action_title(yes),
        dst.name
    );
    Some(Offer {
        from,
        to,
        wires,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(nodes: &str) -> SceneFile {
        SceneFile::parse(&format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [{nodes}])"
        ))
        .expect("сцена читается")
    }

    const LEVER: &str =
        r#"(name: "рычаг", at: (0.0, 0.0), button: (size: (0.12, 0.24), mode: Switch))"#;
    const DOOR: &str = r##"(name: "ворота", at: (0.8, 0.2), door: (by: (0.0, 0.66), time: 0.6), shapes: [Rect(at: (0.0, 0.0), size: (0.12, 0.62), color: "#6a7080", solid: true)])"##;

    #[test]
    fn a_lever_next_to_a_door_offers_to_open_it() {
        let file = scene(&format!("{LEVER}, {DOOR}"));
        let placed = crate::editor::geom::place_all(&file);
        let o = offer(&file, &placed, &[0], &[]).expect("пара есть");
        assert_eq!((o.from.as_slice(), o.to.as_slice()), (&[0][..], &[1][..]));
        assert_eq!(o.text, "рычаг: нажата → открыть «ворота»");
        assert_eq!(o.wires.len(), 2, "рычаг ещё и закрывает");
        assert_eq!(o.wires[1].action, WireAction::Close);
        // С двери — та же пара.
        assert_eq!(offer(&file, &placed, &[1], &[]), Some(o.clone()));
        // Отказались — больше не предлагаем.
        assert_eq!(offer(&file, &placed, &[0], &[(vec![0], vec![1])]), None);
        // Провода записаны — пары нет, сцена читается с ними.
        let text = super::super::wires::wires_text(&o.wires).unwrap();
        let wired = scene(&format!(
            "{}, wires: {text}), {DOOR}",
            LEVER.strip_suffix(')').unwrap()
        ));
        assert!(
            wired.nodes[0]
                .wires
                .iter()
                .all(|w| { super::super::wires::problem(&wired, &[0], w).is_none() })
        );
        let placed = crate::editor::geom::place_all(&wired);
        assert_eq!(offer(&wired, &placed, &[0], &[]), None);
        assert_eq!(offer(&wired, &placed, &[1], &[]), None);
    }

    #[test]
    fn far_or_unnamed_neighbours_are_not_offered() {
        let far = DOOR.replace("(0.8, 0.2)", "(4.0, 0.2)");
        let file = scene(&format!("{LEVER}, {far}"));
        let placed = crate::editor::geom::place_all(&file);
        assert_eq!(offer(&file, &placed, &[0], &[]), None, "далеко");
        // Две двери с одним именем: провод по имени задел бы обе.
        let file = scene(&format!("{LEVER}, {DOOR}, {}", DOOR.replace("0.8", "1.0")));
        let placed = crate::editor::geom::place_all(&file);
        assert_eq!(offer(&file, &placed, &[0], &[]), None);
        // Плита с лампой: спрятанный предмет показывают, а кнопка-нажатие не прячет.
        let file = scene(
            r#"(name: "кнопка", button: (size: (0.1, 0.1), mode: Push)),
               (name: "лампа", at: (0.3, 0.5), props: { "hidden": true })"#,
        );
        let placed = crate::editor::geom::place_all(&file);
        let o = offer(&file, &placed, &[0], &[]).unwrap();
        assert_eq!(o.wires.len(), 1);
        assert_eq!(o.wires[0].action, WireAction::Show);
        // Видимая лампа не в паре.
        let file = scene(
            r##"(name: "кнопка", button: (size: (0.1, 0.1), mode: Switch)),
               (name: "лампа", at: (0.3, 0.5), lights: [Point(at: (0.0, 0.0), color: "#ffd9a0", power: 1.2, reach: 0.8, size: 0.02)])"##,
        );
        let placed = crate::editor::geom::place_all(&file);
        assert_eq!(offer(&file, &placed, &[0], &[]), None);
    }
}
