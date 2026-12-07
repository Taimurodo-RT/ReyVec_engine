//! Концовки визуальной новеллы (Сю.25): карточка «Конец» с названием — одна из концовок
//! истории. Здесь — карта «какие выборы ведут к какой концовке».
//!
//! От каждого варианта ответа идём по стрелкам вперёд (все ветки развилок, «наугад» и
//! «процент», переходы в другие диалоги) и собираем концовки, до которых можно дойти.
//! Условия развилок не считаются: карта показывает, куда история **может** повернуть.
//! Выбор **решает**, если концовки за ним не те же, что за соседними вариантами той же
//! реплики: после него какие-то концовки уже не достать.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::Story;
use crate::format::Node;

/// Концовка и где она.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub title: String,
    pub dialog: String,
    pub node: String,
}

/// Вариант ответа и концовки за ним.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fork {
    pub dialog: String,
    /// Реплика с вариантами.
    pub node: String,
    pub choice: usize,
    pub text: String,
    /// Названия концовок, до которых можно дойти после этого выбора.
    pub reaches: BTreeSet<String>,
    /// Выбор решает: соседние варианты ведут к другим концовкам.
    pub decides: bool,
}

/// Карта концовок.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// Концовки по названию (одно название в нескольких карточках — одна концовка).
    pub endings: Vec<Ending>,
    /// Варианты ответа, после которых достижима хоть одна концовка.
    pub forks: Vec<Fork>,
}

impl Map {
    /// Только решающие выборы.
    pub fn decisive(&self) -> impl Iterator<Item = &Fork> {
        self.forks.iter().filter(|f| f.decides)
    }
}

/// Все концовки истории: названия по порядку диалогов и карточек, без повторов.
pub fn endings(story: &Story) -> Vec<Ending> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for d in story.dialogs.values() {
        for n in &d.nodes {
            if let Node::End { id, ending, .. } = n {
                let title = ending.trim();
                if !title.is_empty() && seen.insert(title.to_string()) {
                    out.push(Ending {
                        title: title.to_string(),
                        dialog: d.id.clone(),
                        node: id.clone(),
                    });
                }
            }
        }
    }
    out
}

/// Концовки, до которых можно дойти из карточки `node` диалога `dialog`.
pub fn reachable(story: &Story, dialog: &str, node: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut stack = vec![(dialog.to_string(), node.to_string())];
    while let Some((d, n)) = stack.pop() {
        if n.is_empty() || !seen.insert((d.clone(), n.clone())) {
            continue;
        }
        let Some(card) = story.dialogs.get(&d).and_then(|x| x.node(&n)) else {
            continue;
        };
        match card {
            Node::End { ending, .. } => {
                if !ending.trim().is_empty() {
                    out.insert(ending.trim().to_string());
                }
            }
            Node::Jump {
                dialog: to,
                node: at,
                ..
            } => {
                let start = if at.is_empty() {
                    story
                        .dialogs
                        .get(to)
                        .and_then(|x| x.start_node())
                        .unwrap_or("")
                        .to_string()
                } else {
                    at.clone()
                };
                stack.push((to.clone(), start));
            }
            other => {
                for t in other.targets() {
                    stack.push((d.clone(), t.to_string()));
                }
            }
        }
    }
    out
}

/// Карта концовок: все концовки и варианты ответа, после которых до них можно дойти.
pub fn map(story: &Story) -> Map {
    let endings = endings(story);
    let mut forks = Vec::new();
    if endings.is_empty() {
        return Map { endings, forks };
    }
    for d in story.dialogs.values() {
        for n in &d.nodes {
            let Node::Line { id, choices, .. } = n else {
                continue;
            };
            let sets: Vec<BTreeSet<String>> = choices
                .iter()
                .map(|c| reachable(story, &d.id, &c.next))
                .collect();
            for (i, (c, reaches)) in choices.iter().zip(&sets).enumerate() {
                if reaches.is_empty() {
                    continue;
                }
                let decides = sets.iter().enumerate().any(|(j, s)| j != i && s != reaches);
                forks.push(Fork {
                    dialog: d.id.clone(),
                    node: id.clone(),
                    choice: i,
                    text: c.text.clone(),
                    reaches: reaches.clone(),
                    decides,
                });
            }
        }
    }
    Map { endings, forks }
}

/// Сколько решающих выборов ведёт к каждой концовке (для подписи столбца).
pub fn counts(map: &Map) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> =
        map.endings.iter().map(|e| (e.title.clone(), 0)).collect();
    for f in map.decisive() {
        for t in &f.reaches {
            *out.entry(t.clone()).or_default() += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::from_text;

    fn story_with(text: &str) -> Story {
        let (mut s, _) = Story::from_texts(crate::EXAMPLE);
        let old = s.dialogs["kuznec.privet"].clone();
        let mut d = from_text(text, &old).unwrap();
        d.id = "final".into();
        d.start = String::new();
        s.dialogs.insert("final".into(), d);
        s
    }

    const FINAL: &str = "== vybor
kuznec: Что решишь?
* Взять меч -> mech
* Уйти -> ujti
* Подумать -> dumat

== mech
концовка Меч героя

== ujti
концовка Тихая жизнь

== dumat
наугад -> mech, ujti
";

    #[test]
    fn choices_lead_to_endings_and_decisive_ones_are_marked() {
        let s = story_with(FINAL);
        let m = map(&s);
        let titles: Vec<&str> = m.endings.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Меч героя", "Тихая жизнь"]);
        let f: Vec<_> = m.forks.iter().filter(|f| f.dialog == "final").collect();
        assert_eq!(f.len(), 3);
        assert_eq!(
            f[0].reaches,
            BTreeSet::from(["Меч героя".to_string()]),
            "взять меч — только меч"
        );
        assert!(f[0].decides && f[1].decides);
        // «Подумать» ведёт к обеим — тоже отличается от соседей.
        assert_eq!(f[2].reaches.len(), 2);
        assert_eq!(counts(&m)["Меч героя"], 2);
    }

    #[test]
    fn ending_is_remembered_and_goes_through_text() {
        let mut s = story_with(FINAL);
        let mut state = s.new_state();
        let mut talk = s.talk("final").unwrap();
        assert!(matches!(
            s.step(&mut talk, &mut state),
            crate::Step::Line(_)
        ));
        talk.choose(0, &mut state);
        assert_eq!(s.step(&mut talk, &mut state), crate::Step::End);
        assert!(state.endings.contains("Меч героя"));
        let back = s.restore(&s.save(&state).unwrap()).unwrap();
        assert!(
            back.endings.contains("Меч героя"),
            "концовка сохраняется с игрой"
        );
        let text = crate::text::to_text(&s.dialogs["final"]);
        assert!(text.contains("== mech\nконцовка Меч героя\n"), "{text}");
        assert!(from_text("== x\nконцовка\n", &s.dialogs["final"]).is_err());
    }

    #[test]
    fn jumps_carry_endings_from_other_dialogs() {
        let mut s = story_with(FINAL);
        let old = s.dialogs["kuznec.privet"].clone();
        let mut d = from_text(
            "== a\nkuznec: Пойдём?\n* Да -> b\n* Нет -> c\n\n== b\nперейти final#mech\n\n== c\nконец\n",
            &old,
        )
        .unwrap();
        d.id = "pered".into();
        s.dialogs.insert("pered".into(), d);
        let m = map(&s);
        let yes = m
            .forks
            .iter()
            .find(|f| f.dialog == "pered" && f.choice == 0)
            .unwrap();
        assert_eq!(yes.reaches, BTreeSet::from(["Меч героя".to_string()]));
        assert!(yes.decides, "«Нет» ведёт к простому концу без концовки");
        assert!(!m.forks.iter().any(|f| f.dialog == "pered" && f.choice == 1));
    }
}
