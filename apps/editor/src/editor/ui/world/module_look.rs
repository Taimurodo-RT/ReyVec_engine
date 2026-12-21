//! Окно модулей, часть Ил.11б: «Подходит к твоей сцене» и живое превью модуля.
//!
//! Подсказки смотрят на уровень: дверь без рычага, спрятанный предмет, который никто не
//! показывает, ящики без плиты, уровень без света. Превью рисует фигуры модуля (его
//! предмет и вложенные) в маленькой рамке; под мышью оно оживает: дверь ездит,
//! спрятанное мигает, свет светит.

use egui::{Color32, Painter, Pos2, Rect, pos2, vec2};
use reyvec_scene::{NodeDesc, Prop, SceneFile, ShapeDesc};

use super::modules::{MODULES, Module};
use crate::editor::logic_ui::wires::{all_nodes, targets};

/// Что предложить уровню `file` и почему (до трёх, без повторов).
pub(crate) fn fits(file: &SceneFile) -> Vec<(&'static Module, String)> {
    let all = all_nodes(file);
    let wired_in = |to: &[usize]| {
        all.iter().any(|(p, n)| {
            n.wires
                .iter()
                .any(|w| targets(file, p, w).iter().any(|t| t == to))
        })
    };
    let module = |title: &str| MODULES.iter().find(|m| m.title == title);
    let mut out: Vec<(&'static Module, String)> = Vec::new();
    let mut add = |title: &str, why: String| {
        if let Some(m) = module(title)
            && out.len() < 3
            && !out.iter().any(|(o, _)| o.title == m.title)
        {
            out.push((m, why));
        }
    };
    for (p, n) in &all {
        if n.door.is_some() && !wired_in(p) && !n.door.is_some_and(|d| d.needs_key) {
            add(
                "Рычаг",
                format!("У двери «{}» нет рычага: поставьте рядом", n.name),
            );
        }
    }
    // Поведения могут показать спрятанное сами (`scene.show`): тогда не подсказывать.
    let scripted = all.iter().any(|(_, n)| n.has_script());
    for (p, n) in &all {
        let hidden = matches!(n.props.get("hidden"), Some(Prop::Flag(true)));
        if hidden && !wired_in(p) && !scripted {
            add(
                "Рычаг",
                format!("«{}» спрятан, и его никто не показывает", n.name),
            );
        }
    }
    let bodies = all.iter().any(|(_, n)| n.body.is_some());
    let plates = all.iter().any(|(_, n)| n.button.is_some());
    if bodies && !plates {
        add(
            "Плита и дверь",
            "Ящики есть, а плиты нет: ящик на плите держит дверь".into(),
        );
    }
    if !all.iter().any(|(_, n)| !n.lights.is_empty()) {
        add("Лампа", "В уровне нет света: лампа даст тени".into());
    }
    let hero = all.iter().any(|(_, n)| n.player.is_some());
    let flag = all.iter().any(|(_, n)| n.checkpoint.is_some());
    if hero && !flag && width(file) > 6.0 {
        add(
            "Флажок",
            "Уровень длинный: флажок сохранит место после падения".into(),
        );
    }
    out
}

/// Ширина уровня по местам предметов верхнего уровня.
fn width(file: &SceneFile) -> f64 {
    let xs = file.nodes.iter().map(|n| n.at.0);
    let (lo, hi) = xs.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| {
        (l.min(x), h.max(x))
    });
    if lo.is_finite() { hi - lo } else { 0.0 }
}

/// Предмет модуля (для превью).
pub(crate) fn node_of(m: &Module) -> Option<NodeDesc> {
    let text = format!(
        "(format: \"reyvec-scene\", version: 1, nodes: [{}])",
        m.text
    );
    SceneFile::parse(&text).ok()?.nodes.into_iter().next()
}

fn color(c: &reyvec_scene::Hex) -> Color32 {
    let [r, g, b, _] = c.0.to_srgb_array();
    Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8)
}

/// Фигура в координатах модуля: рамка и что рисовать.
enum Mark {
    Rect([f64; 2], [f64; 2], Color32),
    Circle([f64; 2], f64, Color32),
    Glow([f64; 2], f64, Color32),
}

/// Фигуры модуля со вложенными; `t` — время оживления (0 — покой).
fn marks(n: &NodeDesc, at: [f64; 2], t: f64, out: &mut Vec<Mark>) {
    let hidden = matches!(n.props.get("hidden"), Some(Prop::Flag(true)));
    // Под мышью спрятанное мигает, дверь ездит туда-сюда.
    if hidden && (t == 0.0 || (t * 1.5).fract() < 0.5) {
        return;
    }
    let mut at = [at[0] + n.at.0, at[1] + n.at.1];
    if let Some(d) = n.door
        && t > 0.0
    {
        let k = (0.5 - 0.5 * (t * 2.0).cos()).clamp(0.0, 1.0);
        at = [at[0] + d.by.0 * k, at[1] + d.by.1 * k];
    }
    for s in &n.shapes {
        match s {
            ShapeDesc::Rect {
                at: c,
                size,
                color: col,
                ..
            } => out.push(Mark::Rect(
                [at[0] + c.0, at[1] + c.1],
                [size.0, size.1],
                color(col),
            )),
            ShapeDesc::Circle {
                at: c,
                r,
                color: col,
                ..
            } => {
                out.push(Mark::Circle([at[0] + c.0, at[1] + c.1], *r, color(col)));
            }
            _ => {}
        }
    }
    for l in &n.lights {
        if let reyvec_scene::LightDesc::Point {
            at: c,
            color: col,
            reach,
            ..
        } = l
        {
            out.push(Mark::Glow(
                [at[0] + c.0, at[1] + c.1],
                (f64::from(*reach) * 0.25).max(0.08),
                color(col),
            ));
        }
    }
    for c in &n.children {
        marks(c, at, t, out);
    }
}

/// Превью модуля в `rect`: фигуры, вписанные в рамку; `t > 0` — оживает.
pub(crate) fn preview(p: &Painter, rect: Rect, n: &NodeDesc, t: f64) {
    let mut list = Vec::new();
    // Рамка — по покою и по оживлению, чтобы ездящая дверь не вылезала.
    marks(n, [-n.at.0, -n.at.1], 0.0, &mut list);
    let mut moving = Vec::new();
    marks(n, [-n.at.0, -n.at.1], 0.75, &mut moving);
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for m in list.iter().chain(&moving) {
        let (c, half) = match m {
            Mark::Rect(c, s, ..) => (*c, [s[0] / 2.0, s[1] / 2.0]),
            Mark::Circle(c, r, _) | Mark::Glow(c, r, _) => (*c, [*r, *r]),
        };
        for k in 0..2 {
            lo[k] = lo[k].min(c[k] - half[k]);
            hi[k] = hi[k].max(c[k] + half[k]);
        }
    }
    if !lo[0].is_finite() {
        return;
    }
    let inner = rect.shrink(4.0);
    let span = [(hi[0] - lo[0]).max(0.05), (hi[1] - lo[1]).max(0.05)];
    let k = (f64::from(inner.width()) / span[0]).min(f64::from(inner.height()) / span[1]);
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let to = |q: [f64; 2]| -> Pos2 {
        pos2(
            inner.center().x + ((q[0] - mid[0]) * k) as f32,
            inner.center().y - ((q[1] - mid[1]) * k) as f32,
        )
    };
    list.clear();
    marks(n, [-n.at.0, -n.at.1], t, &mut list);
    let p = p.with_clip_rect(rect);
    for m in &list {
        match m {
            Mark::Glow(c, r, col) => {
                let on = if t > 0.0 { 0.45 } else { 0.2 };
                p.circle_filled(to(*c), (*r * k) as f32, col.gamma_multiply(on));
            }
            Mark::Rect(c, s, col) => {
                let r = Rect::from_center_size(to(*c), vec2((s[0] * k) as f32, (s[1] * k) as f32));
                p.rect_filled(r, 1.0, *col);
            }
            Mark::Circle(c, r, col) => {
                p.circle_filled(to(*c), ((*r * k) as f32).max(1.0), *col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(nodes: &str) -> SceneFile {
        SceneFile::parse(&format!(
            "(format: \"reyvec-scene\", version: 1, nodes: [{nodes}])"
        ))
        .unwrap()
    }

    #[test]
    fn the_level_asks_for_what_it_lacks() {
        // Дверь без рычага, ящик без плиты, света нет.
        let f = scene(r#"(name: "ворота", door: ()), (name: "ящик", body: (size: (0.1, 0.1)))"#);
        let got: Vec<&str> = fits(&f).iter().map(|(m, _)| m.title).collect();
        assert_eq!(got, ["Рычаг", "Плита и дверь", "Лампа"]);
        assert!(fits(&f)[0].1.contains("ворота"));
        // Дверь с рычагом и лампа есть — просить нечего.
        let f = scene(
            r##"(name: "рычаг", button: (), wires: [(on: Pressed, to: "ворота", do: Open)]),
               (name: "ворота", door: ()),
               (name: "лампа", lights: [Point(at: (0.0, 0.0), color: "#ffffff", power: 1.0, reach: 1.0, size: 0.02)])"##,
        );
        assert!(
            fits(&f).is_empty(),
            "{:?}",
            fits(&f).iter().map(|f| &f.1).collect::<Vec<_>>()
        );
    }

    #[test]
    fn every_module_has_a_preview() {
        for m in MODULES {
            let n = node_of(m).unwrap_or_else(|| panic!("{}", m.title));
            let mut list = Vec::new();
            marks(&n, [0.0, 0.0], 0.0, &mut list);
            let glow = !n.lights.is_empty();
            assert!(
                !list.is_empty() || glow || m.title == "Финиш",
                "{}",
                m.title
            );
        }
        // Дверь под мышью уезжает.
        let door = node_of(MODULES.iter().find(|m| m.title == "Дверь").unwrap()).unwrap();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        marks(&door, [0.0, 0.0], 0.0, &mut a);
        marks(&door, [0.0, 0.0], 0.75, &mut b);
        let y = |l: &[Mark]| match l.first() {
            Some(Mark::Rect(c, ..)) => c[1],
            _ => f64::NAN,
        };
        assert!(y(&b) > y(&a) + 0.1);
    }
}
