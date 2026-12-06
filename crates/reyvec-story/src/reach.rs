//! «Сыграть отсюда» (Сю.32): начать разговор с любой карточки так, будто игрок до неё дошёл.
//!
//! [`Story::path_to`] ищет путь по стрелкам диалога от первой карточки до нужной; из
//! нескольких путей берёт тот, где меньше всего приходится «нарушать» мир (развилка
//! сейчас ведёт в другую сторону, вариант ответа сейчас не виден). [`Story::walk_to`]
//! проходит этот путь без игрока: переменные, задания, память и отношения меняются, как в
//! игре, выбранные варианты отмечаются «уже выбирались». Где мир пришлось обойти, — строка
//! в ответе, чтобы автор видел, что подогнано. События для игры и скрипты не выполняются
//! (как и в проигрывателе), о них тоже строка.

use std::collections::{BTreeMap, VecDeque};

use crate::format::Node;
use crate::play::Talk;
use crate::{State, Story};

/// Шаг пути: карточка и номер варианта ответа, через который пошли дальше.
pub type PathStep = (String, Option<usize>);

impl Story {
    /// Стрелки из карточки: куда, через какой вариант, «против мира» ли этот шаг сейчас.
    fn reach_edges(&mut self, node: &Node, state: &State) -> Vec<(String, Option<usize>, bool)> {
        let mut out = Vec::new();
        match node {
            Node::Line { choices, next, .. } => {
                for (i, c) in choices.iter().enumerate() {
                    let ok = c.when.trim().is_empty() || self.eval(&c.when, state).unwrap_or(true);
                    out.push((c.next.clone(), Some(i), !ok));
                }
                if !next.is_empty() {
                    out.push((next.clone(), None, false));
                }
            }
            Node::Check { when, yes, no, .. } => match self.eval(when, state) {
                Ok(ok) => {
                    out.push((yes.clone(), None, !ok));
                    out.push((no.clone(), None, ok));
                }
                Err(_) => {
                    out.push((yes.clone(), None, false));
                    out.push((no.clone(), None, false));
                }
            },
            _ => out.extend(
                node.targets()
                    .into_iter()
                    .map(|t| (t.to_string(), None, false)),
            ),
        }
        out
    }

    /// Путь от первой карточки диалога до `target` (обе включительно). `None` — карточки
    /// нет или до неё не дойти по стрелкам.
    pub fn path_to(&mut self, state: &State, dialog: &str, target: &str) -> Option<Vec<PathStep>> {
        let d = self.dialogs.get(dialog)?.clone();
        let start = d.start_node()?.to_string();
        d.node(target)?;
        // Поиск в ширину, где шаг «против мира» стоит 1, а обычный — 0.
        let mut cost: BTreeMap<String, usize> = BTreeMap::from([(start.clone(), 0)]);
        let mut prev: BTreeMap<String, (String, Option<usize>)> = BTreeMap::new();
        let mut queue = VecDeque::from([start.clone()]);
        while let Some(id) = queue.pop_front() {
            let Some(node) = d.node(&id) else {
                continue;
            };
            let base = cost[&id];
            for (next, choice, forced) in self.reach_edges(node, state) {
                if d.node(&next).is_none() {
                    continue;
                }
                let c = base + usize::from(forced);
                if cost.get(&next).is_none_or(|&old| c < old) {
                    cost.insert(next.clone(), c);
                    prev.insert(next.clone(), (id.clone(), choice));
                    if forced {
                        queue.push_back(next);
                    } else {
                        queue.push_front(next);
                    }
                }
            }
        }
        let mut path = vec![(target.to_string(), None)];
        let mut cur = target.to_string();
        while cur != start {
            let (p, choice) = prev.get(&cur)?.clone();
            path.push((p.clone(), choice));
            cur = p;
            if path.len() > d.nodes.len() + 1 {
                return None;
            }
        }
        path.reverse();
        Some(path)
    }

    /// Пройти диалог до карточки `target` без игрока и вернуть разговор, который
    /// продолжится с неё, и строки о том, что пришлось подогнать или пропустить.
    pub fn walk_to(
        &mut self,
        state: &mut State,
        dialog: &str,
        target: &str,
    ) -> Result<(Talk, Vec<String>), String> {
        let path = self
            .path_to(state, dialog, target)
            .ok_or(format!("до карточки «{target}» не дойти от начала диалога"))?;
        let d = self.dialogs.get(dialog).cloned().ok_or("нет диалога")?;
        let mut notes = Vec::new();
        for w in path.windows(2) {
            let ((id, choice), (next, _)) = (&w[0], &w[1]);
            let Some(node) = d.node(id).cloned() else {
                continue;
            };
            match node {
                Node::Line {
                    id: line,
                    choices,
                    key,
                    ..
                } => {
                    if let Some(c) = choice.and_then(|i| choices.get(i).map(|c| (i, c))) {
                        let (i, c) = c;
                        if !c.when.trim().is_empty() && !self.eval(&c.when, state).unwrap_or(true) {
                            notes.push(format!(
                                "вариант «{}» сейчас не виден ({}) — выбран, как будто виден",
                                c.text, c.when
                            ));
                        }
                        let line_key = if key.is_empty() {
                            format!("{dialog}.{line}")
                        } else {
                            key
                        };
                        state.chosen.insert(if c.key.is_empty() {
                            format!("{line_key}.{}", i + 1)
                        } else {
                            c.key.clone()
                        });
                    }
                }
                Node::Check { id, when, yes, .. } => {
                    let want = *next == yes;
                    match self.eval(&when, state) {
                        Ok(ok) if ok != want => notes.push(format!(
                            "#{id}: условие «{when}» сейчас {} — прошли по стрелке «{}»",
                            if ok { "верно" } else { "неверно" },
                            if want { "да" } else { "нет" }
                        )),
                        Err(e) => notes.push(format!("#{id}: условие не считается: {e}")),
                        _ => {}
                    }
                }
                Node::Set { changes, .. } => {
                    for c in &changes {
                        crate::play::apply(state, c)?;
                    }
                }
                Node::Event { name, args, .. } => {
                    if let Some(op) = name.strip_prefix("quest.") {
                        self.quest_event(state, op, &args)?;
                    } else if crate::memory::texts_needed(&name).is_some() {
                        self.memory_event(state, &name, &args)?;
                    } else {
                        notes.push(format!("событие для игры {name} пропущено"));
                    }
                }
                Node::Run { func, .. } => notes.push(format!("скрипт {func} не запускался")),
                _ => {}
            }
            self.quest_tick(state)?;
        }
        let mut talk = self.talk(dialog)?;
        talk.node = target.to_string();
        Ok((talk, notes))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Step, Story};

    #[test]
    fn walk_to_a_card_sets_the_world_on_the_way() {
        let (mut s, _) = Story::from_texts(crate::EXAMPLE);
        let mut state = s.new_state();
        // До «взять задание»: знакомство (переменная) и вариант «Мне нужен меч» — всё честно.
        let (mut talk, notes) = s.walk_to(&mut state, "kuznec.privet", "vzyat").unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(state.vars["kuznec.znakom"], crate::Value::Bool(true));
        assert!(state.chosen.contains("kuznec.privet.vopros.1"));
        // Разговор продолжается с «взять»: задание начинается, разговор кончается.
        while s.step(&mut talk, &mut state) != Step::End {}
        assert_eq!(state.quests["mech"].status, crate::Status::Active);
    }

    #[test]
    fn walk_says_what_it_had_to_force() {
        let (mut s, _) = Story::from_texts(crate::EXAMPLE);
        let mut state = s.new_state();
        // «Меч готов?» виден только на стадии «zhdat» — задание даже не начато.
        let (_, notes) = s.walk_to(&mut state, "kuznec.privet", "gotov").unwrap();
        assert!(notes.iter().any(|n| n.contains("Меч готов?")), "{notes:?}");
        // Нет такой карточки — ошибка.
        assert!(s.walk_to(&mut state, "kuznec.privet", "net_takoy").is_err());
        // Путь из одной карточки — начало.
        let p = s.path_to(&state, "kuznec.privet", "nachalo").unwrap();
        assert_eq!(p, vec![("nachalo".to_string(), None)]);
    }
}
