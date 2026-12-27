//! Повтор и условия в разметке (шаг И.8а, `docs/game-ui.md`).
//!
//! `for item in game.inventory.items { Slot(item.name) }` повторяет блоки внутри по
//! разу на каждый элемент списка. Список в данных игры — это число элементов по пути
//! `game.inventory.items.count` и поля элементов по номерам с нуля:
//! `game.inventory.items.0.name`, `game.inventory.items.1.name`… Внутри повтора
//! `item.name` значит поле этого элемента, `item.index` — его номер (с нуля).
//!
//! `if game.hero.hp < 20 { Text("Мало здоровья") }` — блоки внутри есть, только пока
//! условие верно. Пока данных по условию нет, блоков тоже нет. `else { … }` сразу после
//! него — блоки на случай, когда условие не верно (И.9б).
//!
//! Раскрываются они до сборки экрана, по данным игры. Когда меняется число элементов
//! или значение в условии, экран собирается заново ([`Expanded::deps`]); поля элементов
//! пересчитываются, как любые живые значения, без сборки.

use crate::UiError;
use crate::data::{UiData, compute, is_path, truth};
use crate::syntax::{Arg, Modifier, Node, Pos, Value};

/// Служебный модификатор строки повтора: `rename_node` ставит его каждому блоку строки
/// с её номером, модель кладёт номер в [`crate::model::Element::row`] (ЛЭ.1). В файле его
/// не пишут: имя с подчёркиванием занято движком.
pub const ROW: &str = "_row";

/// Больше элементов один повтор не раскрывает: опечатка в числе не повесит игру.
pub const MAX_REPEAT: usize = 10_000;

/// Блоки после раскрытия повторов и условий и пути данных, от которых зависит их набор.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Expanded {
    pub nodes: Vec<Node>,
    /// Пути, при перемене которых экран надо собрать заново: числа элементов списков и
    /// значения в условиях `if`.
    pub deps: Vec<String>,
}

/// Раскрывает `for` и `if` в `nodes` (на любой глубине) по данным `data`.
pub fn expand(nodes: &[Node], data: &UiData) -> Result<Expanded, UiError> {
    let mut out = Expanded::default();
    out.nodes = expand_into(nodes, data, &mut out.deps)?;
    out.deps.sort();
    out.deps.dedup();
    Ok(out)
}

fn expand_into(
    nodes: &[Node],
    data: &UiData,
    deps: &mut Vec<String>,
) -> Result<Vec<Node>, UiError> {
    let mut out = Vec::with_capacity(nodes.len());
    // Выполнено ли условие `if` прямо перед этим блоком: для `else`.
    let mut last_if: Option<bool> = None;
    for n in nodes {
        let after_if = last_if.take();
        match n.kind.as_str() {
            "else" => {
                let Some(on) = after_if else {
                    return Err(UiError::Meaning {
                        pos: n.pos,
                        message: "else пишется сразу после if: if … { … } else { … }".into(),
                    });
                };
                if !on {
                    out.extend(expand_into(
                        n.children.as_deref().unwrap_or_default(),
                        data,
                        deps,
                    )?);
                }
            }
            "for" => {
                let (name, source) = for_parts(n)?;
                let body = n.children.as_deref().unwrap_or_default();
                match source {
                    Source::List(list) => {
                        let count_path = format!("{list}.count");
                        deps.push(count_path.clone());
                        let count = match data.get(&count_path) {
                            Some(Value::Number(c)) if *c > 0.0 => (*c as usize).min(MAX_REPEAT),
                            // Списка нет, а по пути лежит число: повтор столько раз
                            // (`for heart in game.hero.hp_max`).
                            None => {
                                deps.push(list.to_owned());
                                times(data.get(list))
                            }
                            _ => 0,
                        };
                        let as_list = data.get(&count_path).is_some();
                        for i in 0..count {
                            let path = if as_list {
                                format!("{list}.{i}")
                            } else {
                                name.to_owned()
                            };
                            let renamed: Vec<Node> = body
                                .iter()
                                .map(|c| rename_node(c, name, &path, i))
                                .collect();
                            out.extend(expand_into(&renamed, data, deps)?);
                        }
                    }
                    Source::Times(value, pos) => {
                        paths_in(value, deps);
                        let count = times(compute(value, pos, data).ok().as_ref());
                        for i in 0..count {
                            let renamed: Vec<Node> =
                                body.iter().map(|c| rename_node(c, name, name, i)).collect();
                            out.extend(expand_into(&renamed, data, deps)?);
                        }
                    }
                }
            }
            "if" => {
                let cond = &n.args[0];
                paths_in(&cond.value, deps);
                // Пока данных нет (игра их ещё не дала), условие не выполнено.
                let on = compute(&cond.value, cond.pos, data)
                    .ok()
                    .map(|v| truth(&v, cond.pos))
                    .transpose()?
                    .unwrap_or(false);
                last_if = Some(on);
                if on {
                    out.extend(expand_into(
                        n.children.as_deref().unwrap_or_default(),
                        data,
                        deps,
                    )?);
                }
            }
            _ => {
                let mut n = n.clone();
                lift_looks(&mut n, data, deps)?;
                if let Some(kids) = &n.children {
                    n.children = Some(expand_into(kids, data, deps)?);
                }
                out.push(n);
            }
        }
    }
    Ok(out)
}

/// `.when(p.best) { .look(filled) }` (Вт.16): вид из темы выбирается при сборке, как
/// стиль по классу, поэтому `.look` из условия по данным поднимается к блоку здесь же, до
/// сборки: условие верно — блок получает этот вид. Путь условия — в `deps`, как у `if`:
/// данные сменились — экран собирается заново. Условия по состояниям (`.when(hover)`)
/// и окну так не умеют — для них ошибка с подсказкой.
fn lift_looks(n: &mut Node, data: &UiData, deps: &mut Vec<String>) -> Result<(), UiError> {
    let mut chosen: Option<Modifier> = None;
    for m in &mut n.modifiers {
        if m.name != "when" {
            continue;
        }
        let Some(inner) = &mut m.inner else { continue };
        let Some(at) = inner.iter().position(|i| i.name == "look") else {
            continue;
        };
        let by_data = !m.args.is_empty()
            && m.args
                .iter()
                .all(|a| a.name.is_none() && crate::data::is_live(&a.value));
        if !by_data {
            return Err(UiError::Meaning {
                pos: inner[at].pos,
                message: ".look в .when — только по данным: .when(p.best) { .look(filled) }; для наведения и других состояний меняйте цвета: .hover { .background(…) }".into(),
            });
        }
        let look = inner.remove(at);
        let mut on = true;
        for a in &m.args {
            paths_in(&a.value, deps);
            on &= compute(&a.value, a.pos, data)
                .ok()
                .map(|v| truth(&v, a.pos))
                .transpose()?
                .unwrap_or(false);
        }
        if on {
            chosen = Some(look);
        }
    }
    // Пустое после подъёма условие больше ничего не меняет.
    n.modifiers
        .retain(|m| !(m.name == "when" && m.inner.as_ref().is_some_and(Vec::is_empty)));
    if let Some(look) = chosen {
        n.modifiers.retain(|m| m.name != "look");
        n.modifiers.push(look);
    }
    Ok(())
}

/// Откуда `for` берёт свои повторы.
enum Source<'a> {
    /// Путь к списку данных игры (или к числу, если списка там нет).
    List(&'a str),
    /// Выражение-число: `for heart in game.hero.hp_max + 1`.
    Times(&'a Value, Pos),
}

/// Сколько раз повторять по числу: целая часть, не меньше нуля, не больше [`MAX_REPEAT`].
fn times(v: Option<&Value>) -> usize {
    match v {
        Some(Value::Number(c)) if *c > 0.0 => (*c as usize).min(MAX_REPEAT),
        _ => 0,
    }
}

/// Имя элемента и откуда повторы у `for`.
fn for_parts(n: &Node) -> Result<(&str, Source<'_>), UiError> {
    let bad = |pos: Pos| UiError::Meaning {
        pos,
        message: "for: список — путь к данным игры, for item in game.inventory.items, \
                  или число, for heart in game.hero.hp_max"
            .into(),
    };
    let (Value::Name(name), Some(list)) = (&n.args[0].value, n.args.get(1)) else {
        return Err(bad(n.pos));
    };
    match &list.value {
        Value::Name(path) if is_path(path) => Ok((name, Source::List(path))),
        Value::Op(..) | Value::Call(..) | Value::Number(_) => {
            Ok((name, Source::Times(&list.value, list.pos)))
        }
        _ => Err(bad(list.pos)),
    }
}

/// Пути данных игры в значении.
fn paths_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Name(n) if is_path(n) => out.push(n.clone()),
        Value::Call(_, args) => args.iter().for_each(|a| paths_in(&a.value, out)),
        Value::Op(a, _, b) => {
            paths_in(a, out);
            paths_in(b, out);
        }
        Value::If(c, a, b) => {
            paths_in(c, out);
            paths_in(a, out);
            paths_in(b, out);
        }
        _ => {}
    }
}

/// Блок с подставленным элементом: `name.поле` → `path.поле`, `name.index` → `index`.
/// Блоку (с большой буквы) ещё ставится номер строки ([`ROW`]); у вложенного повтора
/// его номер встаёт последним и побеждает.
fn rename_node(n: &Node, name: &str, path: &str, index: usize) -> Node {
    let mut modifiers: Vec<Modifier> = n
        .modifiers
        .iter()
        .map(|m| rename_modifier(m, name, path, index))
        .collect();
    if n.kind.starts_with(|c: char| c.is_uppercase()) {
        modifiers.push(Modifier {
            name: ROW.into(),
            args: vec![Arg {
                name: None,
                value: Value::Number(index as f32),
                pos: n.pos,
            }],
            inner: None,
            pos: n.pos,
        });
    }
    Node {
        kind: n.kind.clone(),
        args: rename_args(&n.args, name, path, index),
        children: n.children.as_ref().map(|kids| {
            kids.iter()
                .map(|c| rename_node(c, name, path, index))
                .collect()
        }),
        modifiers,
        pos: n.pos,
    }
}

fn rename_modifier(m: &Modifier, name: &str, path: &str, index: usize) -> Modifier {
    Modifier {
        name: m.name.clone(),
        args: rename_args(&m.args, name, path, index),
        inner: m.inner.as_ref().map(|inner| {
            inner
                .iter()
                .map(|i| rename_modifier(i, name, path, index))
                .collect()
        }),
        pos: m.pos,
    }
}

fn rename_args(args: &[Arg], name: &str, path: &str, index: usize) -> Vec<Arg> {
    args.iter()
        .map(|a| Arg {
            name: a.name.clone(),
            value: rename(&a.value, name, path, index),
            pos: a.pos,
        })
        .collect()
}

fn rename(v: &Value, name: &str, path: &str, index: usize) -> Value {
    let swap = |n: &str| -> Option<String> {
        if n == name {
            Some(path.to_owned())
        } else {
            n.strip_prefix(name)
                .and_then(|rest| rest.strip_prefix('.'))
                .map(|rest| format!("{path}.{rest}"))
        }
    };
    match v {
        Value::Name(n) if n == &format!("{name}.index") => Value::Number(index as f32),
        Value::Name(n) if n == &format!("{name}.number") => Value::Number(index as f32 + 1.0),
        Value::Name(n) => swap(n).map_or_else(|| v.clone(), Value::Name),
        Value::Bind(n) => swap(n).map_or_else(|| v.clone(), Value::Bind),
        Value::Call(f, args) => Value::Call(f.clone(), rename_args(args, name, path, index)),
        Value::Op(a, op, b) => Value::Op(
            Box::new(rename(a, name, path, index)),
            *op,
            Box::new(rename(b, name, path, index)),
        ),
        Value::If(c, a, b) => Value::If(
            Box::new(rename(c, name, path, index)),
            Box::new(rename(a, name, path, index)),
            Box::new(rename(b, name, path, index)),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    fn nodes(src: &str) -> Vec<Node> {
        let doc = parse(src).unwrap();
        doc.screens[0].children.clone()
    }

    #[test]
    fn for_repeats_once_per_element_with_its_fields() {
        let src = r#"screen S {
            for item in game.bag.items {
                Text("\(item.name) ×\(item.count)").id(item.index)
            }
        }"#;
        let mut data = UiData::default();
        data.set_number("game.bag.items.count", 3.0);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes.len(), 3);
        assert_eq!(out.deps, ["game.bag.items.count"]);
        let Value::Call(_, parts) = &out.nodes[2].args[0].value else {
            panic!("вставка");
        };
        assert_eq!(parts[0].value, Value::Name("game.bag.items.2.name".into()));
        assert_eq!(parts[2].value, Value::Name("game.bag.items.2.count".into()));
        assert_eq!(out.nodes[1].modifiers[0].args[0].value, Value::Number(1.0));
        // Пустой и неизвестный список — ни одного.
        assert!(
            expand(&nodes(src), &UiData::default())
                .unwrap()
                .nodes
                .is_empty()
        );
    }

    #[test]
    fn for_over_a_number_repeats_that_many_times() {
        let src = r#"screen S {
            for heart in game.hero.hp_max {
                Rect().opacity(heart.number <= game.hero.hp ? 1 : 0.3)
            }
            for dot in game.hero.hp_max - 1 { Text("\(dot.index)") }
        }"#;
        let mut data = UiData::default();
        data.set_number("game.hero.hp_max", 3.0);
        data.set_number("game.hero.hp", 2.0);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes.len(), 5, "3 сердца и 2 точки");
        assert!(out.deps.contains(&"game.hero.hp_max".to_owned()));
        let Value::If(c, _, _) = &out.nodes[2].modifiers[0].args[0].value else {
            panic!("условие");
        };
        let Value::Op(a, _, _) = c.as_ref() else {
            panic!("сравнение");
        };
        assert_eq!(**a, Value::Number(3.0), "heart.number считается с единицы");
        let Value::Call(_, parts) = &out.nodes[4].args[0].value else {
            panic!("вставка");
        };
        assert_eq!(parts[0].value, Value::Number(1.0));
        // Числа ещё нет — повторов нет.
        assert!(
            expand(&nodes(src), &UiData::default())
                .unwrap()
                .nodes
                .is_empty()
        );
    }

    #[test]
    fn if_keeps_blocks_only_while_true_and_nested_for_works() {
        let src = r#"screen S {
            if game.hero.hp < 20 { Text("Мало здоровья") }
            for row in game.rows {
                for cell in row.cells { Rect().id(cell.index) }
            }
        }"#;
        let mut data = UiData::default();
        data.set_number("game.hero.hp", 50.0);
        data.set_number("game.rows.count", 2.0);
        data.set_number("game.rows.0.cells.count", 1.0);
        data.set_number("game.rows.1.cells.count", 3.0);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes.len(), 4, "1 + 3 клетки, текста нет");
        assert!(out.deps.contains(&"game.hero.hp".to_owned()));
        assert!(out.deps.contains(&"game.rows.1.cells.count".to_owned()));
        data.set_number("game.hero.hp", 10.0);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes[0].kind, "Text");
    }

    #[test]
    fn else_shows_its_blocks_while_the_if_is_false() {
        let src = r#"screen S {
            if game.coal { Text("уголь") } else { Rect() Rect() }
        }"#;
        let mut data = UiData::default();
        data.set_flag("game.coal", true);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes.len(), 1);
        assert_eq!(out.nodes[0].kind, "Text");
        data.set_flag("game.coal", false);
        let out = expand(&nodes(src), &data).unwrap();
        assert_eq!(out.nodes.len(), 2);
        assert_eq!(out.nodes[0].kind, "Rect");
        // Без данных условие не выполнено: видно else.
        assert_eq!(
            expand(&nodes(src), &UiData::default()).unwrap().nodes.len(),
            2
        );
        let bad = nodes("screen S { Rect() else { Rect() } }");
        let e = expand(&bad, &UiData::default()).unwrap_err().to_string();
        assert!(e.contains("сразу после if"), "{e}");
        let e = parse("screen S { if game.a { } else Rect() }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("после else"), "{e}");
    }

    #[test]
    fn bad_repeat_says_how_to_write_it() {
        let e = parse("screen S { for item of game.x { } }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("ждал in"), "{e}");
        let e = parse("screen S { for item in game.x }")
            .unwrap_err()
            .to_string();
        assert!(e.contains("{ }"), "{e}");
        let bad = nodes("screen S { for item in width { Rect() } }");
        let e = expand(&bad, &UiData::default()).unwrap_err().to_string();
        assert!(e.contains("путь к данным"), "{e}");
    }
}
