//! Элементы библиотеки (Б.1, документ «Системная библиотека интерфейса»).
//!
//! `piece Checkbox(label, $value, enabled: true) { Row { … } }` объявляет элемент: один
//! корневой блок с параметрами. Вызов `Checkbox("Музыка", $settings.music).padding(8)`
//! в экране раскрывается в этот блок при сборке:
//!
//! - имя параметра в теле заменяется значением из вызова (`label` → `"Музыка"`), путь
//!   через точку — тоже (`item.name`, если передали путь `item`);
//! - параметр со знаком `$` — связь в обе стороны: в вызове пишется `$путь`;
//! - `Slot()` в теле — блоки из фигурных скобок вызова;
//! - модификаторы вызова ложатся на корень поверх его собственных, место корня — место
//!   вызова (редактор правит их в файле экрана), места блоков внутри — в файле элемента;
//! - стили находят корень по имени элемента: `style Checkbox { … }`, его части —
//!   вложенными стилями по классам: `style Checkbox { box { … } }`.
//!
//! Элементы связаны, а не скопированы: поправили элемент в библиотеке — поменялись все
//! экраны, где он стоит. Раскрытие идёт один раз при чтении файла, до повторов и условий
//! ([`crate::repeat`]), поэтому `for` и `if` внутри элемента работают.

use std::collections::HashMap;

use crate::UiError;
use crate::syntax::{Arg, Modifier, Node, PieceDecl, Pos, Value};

/// Служебный модификатор корня раскрытого элемента: имя элемента для стилей и дерева
/// редактора. В файлах его не пишут.
pub const MARK: &str = "piece";

/// Блок, вместо которого встают дети из места вызова.
pub const SLOT: &str = "Slot";

/// Глубже элементы друг в друга не раскрываются: элемент, который зовёт сам себя, не
/// повесит сборку.
const MAX_DEPTH: usize = 16;

/// Элементы по имени: позже добавленный с тем же именем главнее (свой элемент проекта
/// поверх системного, элемент файла экрана поверх всех).
#[derive(Clone, Debug, Default)]
pub struct Pieces {
    map: HashMap<String, PieceDecl>,
}

impl Pieces {
    pub fn add(&mut self, list: impl IntoIterator<Item = PieceDecl>) {
        for p in list {
            self.map.insert(p.name.clone(), p);
        }
    }

    pub fn get(&self, name: &str) -> Option<&PieceDecl> {
        self.map.get(name)
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Имена элементов по алфавиту.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().cloned().collect();
        v.sort();
        v
    }

    /// Раскрывает вызовы элементов в `nodes` на любой глубине.
    pub fn expand(&self, nodes: &[Node]) -> Result<Vec<Node>, UiError> {
        expand_into(self, nodes, 0)
    }
}

fn meaning(pos: Pos, message: impl Into<String>) -> UiError {
    UiError::Meaning {
        pos,
        message: message.into(),
    }
}

fn expand_into(pieces: &Pieces, nodes: &[Node], depth: usize) -> Result<Vec<Node>, UiError> {
    let mut out = Vec::with_capacity(nodes.len());
    for n in nodes {
        // Метку пишет только раскрытие; в файле её быть не должно (на глубине — уже
        // раскрытые дети вызова, у них она своя).
        if depth == 0
            && let Some(m) = n.modifiers.iter().find(|m| m.name == MARK)
        {
            return Err(meaning(
                m.pos,
                "piece — объявление элемента верхнего уровня: piece Имя(…) { … }, а не модификатор",
            ));
        }
        let kids = match &n.children {
            Some(k) => Some(expand_into(pieces, k, depth)?),
            None => None,
        };
        match pieces.get(&n.kind) {
            Some(p) => {
                if depth >= MAX_DEPTH {
                    return Err(meaning(
                        n.pos,
                        format!(
                            "элемент {} раскрывается глубже {MAX_DEPTH} раз: похоже, он зовёт сам себя",
                            p.name
                        ),
                    ));
                }
                let one = call(p, n, kids.as_deref())?;
                out.extend(expand_into(pieces, &[one], depth + 1)?);
            }
            None => {
                if n.kind == SLOT {
                    return Err(meaning(
                        n.pos,
                        "Slot() бывает только внутри элемента piece: туда встают блоки из места вызова",
                    ));
                }
                let mut n = n.clone();
                n.children = kids;
                out.push(n);
            }
        }
    }
    Ok(out)
}

/// Значения параметров `p` из вызова `n`.
fn bind_args(p: &PieceDecl, n: &Node) -> Result<HashMap<String, Value>, UiError> {
    let mut got: HashMap<String, Value> = HashMap::new();
    let mut next = 0;
    for a in &n.args {
        let (param, at) = match &a.name {
            Some(name) => match p.params.iter().find(|q| q.name == *name) {
                Some(q) => (q, a.pos),
                None => {
                    return Err(meaning(
                        a.pos,
                        format!(
                            "у {} нет параметра «{name}». Есть: {}",
                            p.name,
                            params_list(p)
                        ),
                    ));
                }
            },
            None => {
                let Some(q) = p.params.get(next) else {
                    return Err(meaning(
                        a.pos,
                        format!(
                            "у {} параметров {}: {}",
                            p.name,
                            p.params.len(),
                            params_list(p)
                        ),
                    ));
                };
                next += 1;
                (q, a.pos)
            }
        };
        if got.contains_key(&param.name) {
            return Err(meaning(at, format!("параметр «{}» дан дважды", param.name)));
        }
        if param.bind && !matches!(a.value, Value::Bind(_)) {
            return Err(meaning(
                at,
                format!(
                    "{}: «{}» — связь в обе стороны, пишется $путь, например $settings.audio.music",
                    p.name, param.name
                ),
            ));
        }
        got.insert(param.name.clone(), a.value.clone());
    }
    for q in &p.params {
        if got.contains_key(&q.name) {
            continue;
        }
        match &q.default {
            Some(v) => {
                got.insert(q.name.clone(), v.clone());
            }
            None => {
                return Err(meaning(
                    n.pos,
                    format!("{}: не хватает «{}» ({})", p.name, q.name, params_list(p)),
                ));
            }
        }
    }
    Ok(got)
}

/// Как параметры пишутся: `label, $value, size: 24`.
fn params_list(p: &PieceDecl) -> String {
    p.params
        .iter()
        .map(|q| {
            let mut s = if q.bind {
                format!("${}", q.name)
            } else {
                q.name.clone()
            };
            if q.default.is_some() {
                s.push_str(": …");
            }
            s
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Вызов `n` элемента `p`, дети вызова уже раскрыты (`kids`).
fn call(p: &PieceDecl, n: &Node, kids: Option<&[Node]>) -> Result<Node, UiError> {
    let got = bind_args(p, n)?;
    let mut body = subst_node(&p.body, &got);
    // Действия в скобках вызова (`Button("Играть") { new_game() }`, с маленькой буквы)
    // уходят корню элемента: его поведение (`.press()`) их и выполнит. Блоки — в Slot.
    let (calls, blocks): (Vec<Node>, Vec<Node>) = kids
        .unwrap_or_default()
        .iter()
        .cloned()
        .partition(|k| k.kind.starts_with(|c: char| c.is_lowercase()));
    let kids = (!blocks.is_empty()).then_some(&blocks[..]);
    let mut used_slot = false;
    body.children = body
        .children
        .take()
        .map(|c| fill_slots(c, kids.unwrap_or_default(), &mut used_slot));
    if !calls.is_empty() {
        body.children.get_or_insert_with(Vec::new).extend(calls);
    }
    if let Some(k) = kids
        && !k.is_empty()
        && !used_slot
    {
        return Err(meaning(
            k[0].pos,
            format!(
                "у {} нет места для блоков в {{ }}: в элементе нет Slot()",
                p.name
            ),
        ));
    }
    let mut modifiers = vec![Modifier {
        name: MARK.into(),
        args: vec![Arg {
            name: None,
            value: Value::Name(p.name.clone()),
            pos: n.pos,
        }],
        inner: None,
        pos: n.pos,
    }];
    modifiers.append(&mut body.modifiers);
    modifiers.extend(n.modifiers.iter().cloned());
    body.modifiers = modifiers;
    body.pos = n.pos;
    Ok(body)
}

/// `Slot()` на любой глубине — дети вызова.
fn fill_slots(nodes: Vec<Node>, kids: &[Node], used: &mut bool) -> Vec<Node> {
    let mut out = Vec::with_capacity(nodes.len());
    for mut n in nodes {
        if n.kind == SLOT {
            *used = true;
            out.extend(kids.iter().cloned());
            continue;
        }
        n.children = n.children.take().map(|c| fill_slots(c, kids, used));
        out.push(n);
    }
    out
}

fn subst_node(n: &Node, got: &HashMap<String, Value>) -> Node {
    Node {
        kind: n.kind.clone(),
        args: subst_args(&n.args, got),
        children: n
            .children
            .as_ref()
            .map(|k| k.iter().map(|c| subst_node(c, got)).collect()),
        modifiers: n.modifiers.iter().map(|m| subst_modifier(m, got)).collect(),
        pos: n.pos,
    }
}

fn subst_modifier(m: &Modifier, got: &HashMap<String, Value>) -> Modifier {
    // Имена классов — не значения: `.class(label)` остаётся классом, даже если есть
    // параметр `label`.
    let args = if m.name == "class" {
        m.args.clone()
    } else {
        subst_args(&m.args, got)
    };
    Modifier {
        name: m.name.clone(),
        args,
        inner: m
            .inner
            .as_ref()
            .map(|i| i.iter().map(|x| subst_modifier(x, got)).collect()),
        pos: m.pos,
    }
}

fn subst_args(args: &[Arg], got: &HashMap<String, Value>) -> Vec<Arg> {
    args.iter()
        .map(|a| Arg {
            name: a.name.clone(),
            value: subst(&a.value, got),
            pos: a.pos,
        })
        .collect()
}

/// Путь параметра: `$value` или `value` при переданном `$settings.music` —
/// `settings.music`; переданное значение-путь `game.hero` — `game.hero`.
fn path_of(v: &Value) -> Option<&str> {
    match v {
        Value::Bind(p) | Value::Name(p) => Some(p),
        _ => None,
    }
}

fn subst(v: &Value, got: &HashMap<String, Value>) -> Value {
    // `имя` целиком или `имя.поле` (если передан путь).
    let swap = |n: &str| -> Option<Value> {
        if let Some(v) = got.get(n) {
            return Some(match v {
                // Связь, прочитанная как значение: путь без `$`.
                Value::Bind(p) => Value::Name(p.clone()),
                other => other.clone(),
            });
        }
        let (head, rest) = n.split_once('.')?;
        let base = path_of(got.get(head)?)?;
        Some(Value::Name(format!("{base}.{rest}")))
    };
    match v {
        Value::Name(n) => swap(n).unwrap_or_else(|| v.clone()),
        Value::Bind(n) => match got.get(n.as_str()).and_then(path_of) {
            Some(p) => Value::Bind(p.to_owned()),
            None => match n.split_once('.') {
                Some((head, rest)) => match got.get(head).and_then(path_of) {
                    Some(base) => Value::Bind(format!("{base}.{rest}")),
                    None => v.clone(),
                },
                None => v.clone(),
            },
        },
        // `var(имя)` — переменная темы, а не параметр.
        Value::Call(f, _) if f == "var" => v.clone(),
        Value::Call(f, args) => Value::Call(f.clone(), subst_args(args, got)),
        Value::Op(a, op, b) => Value::Op(Box::new(subst(a, got)), *op, Box::new(subst(b, got))),
        Value::If(c, a, b) => Value::If(
            Box::new(subst(c, got)),
            Box::new(subst(a, got)),
            Box::new(subst(b, got)),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syntax::parse;

    fn expanded(src: &str) -> Result<Vec<Node>, UiError> {
        let doc = parse(src).unwrap();
        let mut p = Pieces::default();
        p.add(doc.pieces.clone());
        p.expand(&doc.screens[0].children)
    }

    #[test]
    fn a_call_becomes_the_piece_body_with_its_values() {
        let src = r#"
piece Check(label, $value, size: 24) {
    Row {
        Toggle($value).class(box)
        Text(label).font(size).class(label)
    }.spacing(8)
}
screen S {
    Check("Музыка", $settings.music).padding(4)
    Check("Звук", $settings.sound, size: 30)
}
"#;
        let out = expanded(src).unwrap();
        assert_eq!(out.len(), 2);
        let a = &out[0];
        assert_eq!(a.kind, "Row");
        let names: Vec<&str> = a.modifiers.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            ["piece", "spacing", "padding"],
            "метка, свои, из вызова"
        );
        assert_eq!(a.pos.line, 9, "место корня — место вызова");
        let kids = a.children.as_ref().unwrap();
        assert_eq!(kids[0].args[0].value, Value::Bind("settings.music".into()));
        assert_eq!(kids[1].args[0].value, Value::Text("Музыка".into()));
        assert_eq!(
            kids[1].modifiers[0].args[0].value,
            Value::Number(24.0),
            "по умолчанию"
        );
        let b = out[1].children.as_ref().unwrap();
        assert_eq!(b[1].modifiers[0].args[0].value, Value::Number(30.0));
    }

    #[test]
    fn slot_takes_the_callers_blocks_and_pieces_nest() {
        let src = r#"
piece Panel(title) {
    Column { Text(title)  Slot() }
}
piece Hi(who) { Text("\(who.name)!") }
screen S {
    Panel("Окно") { Hi(game.hero)  Rect() }
}
"#;
        let out = expanded(src).unwrap();
        let kids = out[0].children.as_ref().unwrap();
        let kinds: Vec<&str> = kids.iter().map(|k| k.kind.as_str()).collect();
        assert_eq!(kinds, ["Text", "Text", "Rect"]);
        let Value::Call(_, parts) = &kids[1].args[0].value else {
            panic!("вставка");
        };
        assert_eq!(parts[0].value, Value::Name("game.hero.name".into()));
    }

    #[test]
    fn mistakes_are_named() {
        let piece = "piece Check(label, $value) { Row { Toggle($value) Text(label) } }\n";
        let err = |screen: &str| {
            expanded(&format!("{piece}screen S {{ {screen} }}"))
                .unwrap_err()
                .to_string()
        };
        assert!(err("Check(\"a\")").contains("не хватает «value»"));
        assert!(err("Check(\"a\", settings.x)").contains("связь"));
        assert!(err("Check(\"a\", $s.x, big: 1)").contains("нет параметра «big»"));
        assert!(err("Check(\"a\", $s.x) { Rect() }").contains("Slot()"));
        assert!(err("Slot()").contains("только внутри элемента"));
        assert!(err("Rect().piece(X)").contains("верхнего уровня"));
        let me = "piece Me { Column { Me() } }\nscreen S { Me() }";
        assert!(expanded(me).unwrap_err().to_string().contains("сам себя"));
        assert!(
            parse("piece low { Rect() }").is_err(),
            "имя с большой буквы"
        );
        assert!(parse("piece Two { Rect() Rect() }").is_err(), "один корень");
    }
}
