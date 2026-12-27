//! Инспектор мира (Пв.5, `docs/roadmap/posle-fabriki.md`): «что с ним и почему» про
//! любой предмет сцены — для консоли (`осмотр <имя>`). Без имени — сводка: кто жив,
//! что горит, что варится, чего ждёт режиссёр.
//!
//! Собирает то, что уже знают системы мира: здоровье врага, материал, печь, режиссёр,
//! преграда с условием, свойства, провода, которые меняют предмет, и его последние
//! сигналы. Сам ничего не меняет.

use super::*;
use reyvec_frame::Prop;

fn prop(p: &Prop) -> String {
    match p {
        Prop::Flag(b) => if *b { "да" } else { "нет" }.to_owned(),
        Prop::Number(n) => format!("{n}"),
        Prop::Text(t) => format!("«{t}»"),
    }
}

/// Строки «что с ним» одного предмета (без проводов и сигналов).
fn state(world: &World, e: Entity, now: f64) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(p) = world.get::<Player>(e) {
        out.push(format!(
            "герой: здоровье {} из {}{}",
            p.health.hp,
            p.health.max,
            if p.controlled {
                ", управляется"
            } else {
                ""
            }
        ));
        if let Some((w, _)) = &p.held {
            out.push(format!("в руках: {w}"));
        }
        if !p.locked.is_empty() {
            out.push(format!("закрытые умения из файла: {}", p.locked.join(", ")));
        }
        if let Some(c) = world.get::<super::skills::Caster>(e)
            && c.max > 0.0
        {
            out.push(format!("мана {:.1} из {}", c.mana, c.max));
        }
    }
    if let Some(t) = world.get::<Target>(e) {
        let d = &t.dummy;
        out.push(if d.alive() {
            format!("враг: здоровье {} из {}", d.hp, d.max_hp)
        } else if d.respawn > 0.0 {
            format!("враг разбит, встанет через {:.1} с", d.broken.max(0.0))
        } else {
            "враг разбит насовсем".to_owned()
        });
    }
    if let Some(m) = world.get::<super::matter::Matter>(e) {
        out.push(format!("материал: {}", m.describe()));
    }
    if let Some(w) = world.get::<super::craft::Workbench>(e) {
        out.push(match &w.busy {
            Some((r, at)) => format!(
                "станция «{}»: варит {r}, готово через {:.1} с",
                w.station,
                (at - now).max(0.0)
            ),
            None => format!("станция «{}»: свободна", w.station),
        });
    }
    if let Some(d) = world.get::<super::director::Director>(e) {
        out.push(format!("режиссёр: {}", d.describe(now)));
    }
    if let Some(b) = world.get::<super::details::Barrier>(e) {
        out.push(format!("преграда: стоит, пока не выполнено «{}»", b.cond));
    }
    if let Some(g) = world.get::<GlobalPlacement>(e)
        && g.hidden
    {
        out.push("спрятан".to_owned());
    }
    out
}

/// Подробно про предмет `name`.
pub(super) fn one(world: &mut World, name: &str) -> Result<String, String> {
    let mut q = world.query::<(Entity, &Name)>();
    let Some(e) = q
        .iter(world)
        .find(|(_, n)| n.as_str() == name)
        .map(|(e, _)| e)
    else {
        let mut q = world.query::<&Name>();
        let near: Vec<&str> = q
            .iter(world)
            .map(Name::as_str)
            .filter(|n| n.to_lowercase().contains(&name.to_lowercase()))
            .take(6)
            .collect();
        return Err(if near.is_empty() {
            format!("нет предмета «{name}»")
        } else {
            format!("нет предмета «{name}»; похожие: {}", near.join(", "))
        });
    };
    let now = world.resource::<SceneTime>().0;
    let mut out = vec![format!("«{name}»")];
    if let Some(g) = world.get::<GlobalPlacement>(e) {
        let at = g.affine * reyvec_vector::Point::new(0.0, 0.0);
        out.push(format!("место ({:.2}, {:.2})", at.x, at.y));
    }
    out.extend(state(world, e, now));
    if let Some(p) = world.get::<Props>(e) {
        if !p.values.is_empty() {
            let list: Vec<String> = p
                .values
                .iter()
                .map(|(k, v)| format!("{k} = {}", prop(v)))
                .collect();
            out.push(format!("свойства: {}", list.join(", ")));
        }
        if !p.tags.is_empty() {
            out.push(format!("метки: {}", p.tags.join(", ")));
        }
    }
    // Почему меняется: провода, которые ведут к нему.
    let mut q = world.query::<(&super::signals::Sender, Option<&Name>)>();
    let wires: Vec<String> = q
        .iter(world)
        .flat_map(|(s, from)| {
            let from = from.map_or("без имени", Name::as_str).to_owned();
            s.wires
                .iter()
                .zip(&s.targets)
                .filter(|(_, t)| t.contains(&e))
                .map(move |(w, _)| format!("«{from}» {} → {:?}", w.on.name(), w.action))
                .collect::<Vec<_>>()
        })
        .collect();
    if !wires.is_empty() {
        out.push(format!("его меняют провода: {}", wires.join("; ")));
    }
    let step = world.resource::<Events>().step;
    let recent: Vec<String> = world
        .resource::<super::signals::Logic>()
        .recent
        .iter()
        .filter(|(_, who, _)| *who == e)
        .rev()
        .take(4)
        .map(|(s, _, sig)| {
            format!(
                "{} ({:.1} с назад)",
                sig.name(),
                step.saturating_sub(*s) as f64 / 60.0
            )
        })
        .collect();
    if !recent.is_empty() {
        out.push(format!("последние сигналы: {}", recent.join(", ")));
    }
    Ok(out.join("\n"))
}

/// Сводка мира: по строке на каждый предмет с состоянием (герои, враги, материалы,
/// печи, режиссёры, преграды), не больше `limit`.
pub(super) fn all(world: &mut World, limit: usize) -> String {
    let now = world.resource::<SceneTime>().0;
    let mut q = world.query::<(Entity, &Name)>();
    let named: Vec<(Entity, String)> = q
        .iter(world)
        .map(|(e, n)| (e, n.as_str().to_owned()))
        .collect();
    let mut lines: Vec<String> = named
        .iter()
        .filter_map(|(e, n)| {
            let s = state(world, *e, now);
            let s: Vec<String> = s.into_iter().filter(|l| l != "спрятан").collect();
            (!s.is_empty()).then(|| format!("«{n}»: {}", s.join("; ")))
        })
        .collect();
    if lines.is_empty() {
        return "в мире нет предметов с состоянием (героев, врагов, материалов, печей)".into();
    }
    let more = lines.len().saturating_sub(limit);
    lines.truncate(limit);
    if more > 0 {
        lines.push(format!("… и ещё {more}; «осмотр <имя>» — подробно"));
    }
    lines.join("\n")
}
