//! Проверка сюжета: стрелки в никуда, неизвестные имена и переменные, ошибки условий.
//! Редактор показывает список, игра пишет его в консоль.

use std::collections::{BTreeSet, HashSet};

use crate::format::{Node, Value};
use crate::play::placeholders;
use crate::{Story, valid_id};

/// Найденная беда.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// Файл в `story/`.
    pub file: String,
    /// Где в файле: карточка, стадия, переменная.
    pub place: String,
    pub text: String,
    /// Только предупреждение: работать будет, но, похоже, задумано не так.
    pub warning: bool,
}

impl Problem {
    pub fn error(file: &str, place: &str, text: impl Into<String>) -> Self {
        Self {
            file: file.into(),
            place: place.into(),
            text: text.into(),
            warning: false,
        }
    }

    pub fn warning(file: &str, place: &str, text: impl Into<String>) -> Self {
        Self {
            warning: true,
            ..Self::error(file, place, text)
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = if self.warning {
            "предупреждение"
        } else {
            "ошибка"
        };
        if self.place.is_empty() {
            write!(f, "{}: {kind}: {}", self.file, self.text)
        } else {
            write!(f, "{} [{}]: {kind}: {}", self.file, self.place, self.text)
        }
    }
}

/// Теги разметки текста (ТК.3–ТК.6, как в `reyvec_text::markup::TAGS`): `{b}`,
/// `{/b}`, `{color=#…}`, `{w=0.5}` — не переменные. Неверный тег ищет редактор
/// разборщиком разметки.
pub const MARKUP_TAGS: &[&str] = &[
    "b", "i", "u", "s", "plain", "color", "alpha", "size", "font", "k", "cap", "icon", "image",
    "key", "w", "p", "nw", "fast", "cps", "typed", "wave", "shake", "fade", "grow", "rainbow",
    "fx", "a", "rb", "rt", "alt", "noalt",
];

/// `{…}` в реплике — тег разметки, а не переменная.
pub fn is_markup_tag(inside: &str) -> bool {
    let name = inside.trim().trim_start_matches('/');
    let name = name.split_once('=').map_or(name, |(n, _)| n).trim();
    MARKUP_TAGS.contains(&name)
}

/// Проверяет весь сюжет и заодно разбирает все условия.
pub fn check(story: &mut Story) -> Vec<Problem> {
    let mut out = Vec::new();
    for l in story.locations.values() {
        let file = story
            .files
            .get(&format!("m:{}", l.id))
            .cloned()
            .unwrap_or_default();
        if !valid_id(&l.id) {
            out.push(Problem::error(&file, "", bad_id(&l.id)));
        }
    }
    story.conds.characters = story.characters.keys().cloned().collect();
    story.conds.quests = story.quests.keys().cloned().collect();
    check_vars(story, &mut out);
    for c in story.characters.values() {
        for whom in c.relations.keys() {
            if !story.characters.contains_key(whom) {
                out.push(Problem::error(
                    story
                        .files
                        .get(&format!("c:{}", c.id))
                        .map_or("", String::as_str),
                    "relations",
                    format!("отношение к «{whom}», а такого персонажа нет"),
                ));
            }
        }
        if !valid_id(&c.id) {
            out.push(Problem::error(
                story
                    .files
                    .get(&format!("c:{}", c.id))
                    .map_or("", String::as_str),
                "",
                bad_id(&c.id),
            ));
        }
    }
    check_life(story, &mut out);
    let ids: Vec<String> = story.dialogs.keys().cloned().collect();
    for id in ids {
        check_dialog(story, &id, &mut out);
    }
    check_quests(story, &mut out);
    out
}

/// Распорядок и разговоры персонажей (Сю.12).
fn check_life(story: &mut Story, out: &mut Vec<Problem>) {
    // Место сцены (доска глав, Сю.27) — из мест сюжета.
    for d in story.dialogs.values() {
        if !d.place.is_empty() && !story.locations.contains_key(&d.place) {
            let file = story
                .files
                .get(&format!("d:{}", d.id))
                .cloned()
                .unwrap_or_default();
            out.push(Problem::warning(
                &file,
                "",
                format!("сцена идёт в месте «{}», а такого места нет", d.place),
            ));
        }
    }
    let state = story.new_state();
    let chars: Vec<_> = story.characters.values().cloned().collect();
    for c in chars {
        let file = story
            .files
            .get(&format!("c:{}", c.id))
            .cloned()
            .unwrap_or_default();
        // Два места в один час (Сц.4): с одного часа персонаж не может быть и тут, и там.
        for (i, r) in c.day.iter().enumerate() {
            if let Some(o) = c.day[..i]
                .iter()
                .find(|o| (o.from - r.from).abs() < 1e-9 && o.place != r.place)
            {
                out.push(Problem::error(
                    &file,
                    "day",
                    format!(
                        "с {} часов {} и в «{}», и в «{}»",
                        r.from, c.name, o.place, r.place
                    ),
                ));
            }
        }
        if !c.gone.trim().is_empty() {
            if let Err(e) = story.conds.compile(&c.gone) {
                out.push(Problem::error(
                    &file,
                    "gone",
                    format!("условие «{}»: {e}", c.gone),
                ));
            } else if let Err(e) = story.conds.eval(&c.gone, &state) {
                out.push(Problem::error(&file, "gone", e));
            }
        }
        for r in &c.day {
            if !(0.0..24.0).contains(&r.from) {
                out.push(Problem::error(
                    &file,
                    "day",
                    format!("час {} — нужен от 0 до 24", r.from),
                ));
            }
            if !valid_id(&r.place) {
                out.push(Problem::error(&file, "day", bad_id(&r.place)));
            } else if !story.locations.is_empty() && !story.locations.contains_key(&r.place) {
                // Мест нет совсем — старый проект, имена мест просто слова.
                out.push(Problem::warning(
                    &file,
                    "day",
                    format!("места «{}» нет среди мест сюжета — опечатка?", r.place),
                ));
            }
        }
        for ch in &c.chats {
            if !story.characters.contains_key(&ch.with) {
                out.push(Problem::error(
                    &file,
                    "chats",
                    format!("разговор с «{}», а такого персонажа нет", ch.with),
                ));
            } else if story.characters[&ch.with].day.is_empty() || c.day.is_empty() {
                out.push(Problem::warning(
                    &file,
                    "chats",
                    format!(
                        "разговор с «{}» не начнётся: у обоих должен быть распорядок дня",
                        ch.with
                    ),
                ));
            }
            if !story.dialogs.contains_key(&ch.dialog) {
                out.push(Problem::error(
                    &file,
                    "chats",
                    format!("нет диалога «{}»", ch.dialog),
                ));
            }
            if ch.every <= 0.0 {
                out.push(Problem::error(
                    &file,
                    "chats",
                    "«every» — сколько часов между разговорами, больше нуля",
                ));
            }
            if !ch.when.trim().is_empty() {
                if let Err(e) = story.conds.compile(&ch.when) {
                    out.push(Problem::error(
                        &file,
                        "chats",
                        format!("условие «{}»: {e}", ch.when),
                    ));
                } else if let Err(e) = story.conds.eval(&ch.when, &state) {
                    out.push(Problem::error(&file, "chats", e));
                }
            }
        }
    }
}

fn bad_id(id: &str) -> String {
    format!("имя «{id}»: только латиница в нижнем регистре, цифры, _ и . (на имя ссылается код)")
}

fn check_vars(story: &Story, out: &mut Vec<Problem>) {
    let file = story.vars_file_name();
    for name in story.vars.keys() {
        if !valid_id(name) {
            out.push(Problem::error(file, name, bad_id(name)));
        }
        // `kuznec` и `kuznec.znakom` вместе нельзя: в условиях `kuznec` — таблица.
        let prefix = format!("{name}.");
        if story.vars.keys().any(|o| o.starts_with(&prefix)) {
            out.push(Problem::error(
                file,
                name,
                format!("«{name}» — и переменная, и начало других имён ({name}.…)"),
            ));
        }
        for (taken, what) in [
            ("quest", "заданиями (quest.<задание>.state)"),
            ("memory", "памятью персонажей (memory.<персонаж>.<факт>)"),
            ("relation", "отношениями (relation.<персонаж>.<к кому>)"),
            ("has", "условием «есть предмет» (has(\"ключ\"))"),
            ("can", "условием «есть умение» (can(\"dash\"))"),
            ("flag", "условием «отметка в памяти игры» (flag(\"имя\"))"),
            ("count", "числом из памяти игры (count(\"имя\"))"),
        ] {
            if name == taken || name.starts_with(&format!("{taken}.")) {
                out.push(Problem::error(
                    file,
                    name,
                    format!("имя {taken} занято {what}"),
                ));
            }
        }
    }
}

fn check_dialog(story: &mut Story, id: &str, out: &mut Vec<Problem>) {
    let d = story.dialogs[id].clone();
    let file = story.dialog_file(id).to_string();
    if !valid_id(&d.id) {
        out.push(Problem::error(&file, "", bad_id(&d.id)));
    }
    if d.nodes.is_empty() {
        out.push(Problem::error(&file, "", "в диалоге нет карточек"));
        return;
    }
    let mut seen = HashSet::new();
    for n in &d.nodes {
        if !seen.insert(n.id()) {
            out.push(Problem::error(&file, n.id(), "две карточки с одним именем"));
        }
        if n.id().is_empty() {
            out.push(Problem::error(&file, "", "у карточки нет имени"));
        }
    }
    let start = d.start_node().unwrap_or("");
    if d.node(start).is_none() {
        out.push(Problem::error(
            &file,
            "start",
            format!("нет карточки «{start}»"),
        ));
    }
    for w in &d.with {
        if !story.characters.contains_key(w) {
            out.push(Problem::error(
                &file,
                "with",
                format!("нет персонажа «{w}»"),
            ));
        }
    }
    let state = story.new_state();
    let cond = |story: &mut Story, place: &str, expr: &str, out: &mut Vec<Problem>| {
        if expr.trim().is_empty() {
            return;
        }
        if let Err(e) = story.conds.compile(expr) {
            out.push(Problem::error(
                &file,
                place,
                format!("условие «{expr}»: {e}"),
            ));
        } else if let Err(e) = story.conds.eval(expr, &state) {
            out.push(Problem::error(&file, place, e));
        }
    };
    for n in &d.nodes {
        let place = n.id();
        for t in n.targets() {
            if t.is_empty() {
                out.push(Problem::error(&file, place, "стрелка никуда не ведёт"));
            } else if d.node(t).is_none() {
                out.push(Problem::error(
                    &file,
                    place,
                    format!("стрелка в несуществующую «{t}»"),
                ));
            }
        }
        if let Node::Line { settings, .. } | Node::Generate { settings, .. } = n
            && let Some(screen) = &settings.screen
            && let Some(p) = crate::bridge::screen_problem(screen)
        {
            out.push(Problem::warning(&file, place, p));
        }
        match n {
            Node::Line {
                who, text, choices, ..
            } => {
                if !story.characters.contains_key(who) {
                    out.push(Problem::error(
                        &file,
                        place,
                        format!("нет персонажа «{who}»"),
                    ));
                }
                let mut texts = vec![text.as_str()];
                texts.extend(choices.iter().map(|c| c.text.as_str()));
                for t in texts {
                    for p in placeholders(t) {
                        if !story.vars.contains_key(p) && !is_markup_tag(p) {
                            out.push(Problem::error(
                                &file,
                                place,
                                format!("в тексте {{{p}}}, а такой переменной нет"),
                            ));
                        }
                    }
                }
                for c in choices {
                    cond(story, place, &c.when, out);
                }
            }
            Node::Generate {
                who,
                task,
                fallback,
                words,
                allowed,
                ..
            } => {
                if !story.characters.contains_key(who) {
                    out.push(Problem::error(
                        &file,
                        place,
                        format!("нет персонажа «{who}»"),
                    ));
                }
                if fallback.trim().is_empty() {
                    out.push(Problem::error(
                        &file,
                        place,
                        "нет запасного текста: он звучит, когда модели нет или она ошиблась",
                    ));
                }
                if task.trim().is_empty() {
                    out.push(Problem::warning(
                        &file,
                        place,
                        "нет задачи для модели: она не поймёт, что сказать",
                    ));
                }
                if *words == 0 {
                    out.push(Problem::error(&file, place, "предел слов 0"));
                }
                for a in allowed {
                    if !crate::writer::allowed_event(a) {
                        out.push(Problem::error(
                            &file,
                            place,
                            format!("модели нельзя разрешить «{a}»: только quest.*, memory.*, relation.*"),
                        ));
                    }
                }
                for p in placeholders(fallback) {
                    if !story.vars.contains_key(p) && !is_markup_tag(p) {
                        out.push(Problem::error(
                            &file,
                            place,
                            format!("в тексте {{{p}}}, а такой переменной нет"),
                        ));
                    }
                }
            }
            Node::Check { when, .. } => {
                if when.trim().is_empty() {
                    out.push(Problem::error(&file, place, "у развилки нет условия"));
                }
                cond(story, place, when, out);
            }
            Node::Set { changes, .. } => {
                for c in changes {
                    let mut probe = story.new_state();
                    if let Err(e) = crate::play::apply(&mut probe, c) {
                        out.push(Problem::error(&file, place, e));
                    }
                }
            }
            Node::Event { name, args, .. } => {
                if let Some(op) = name.strip_prefix("quest.") {
                    check_quest_event(story, op, args, &file, place, out);
                } else if let Some(need) = crate::memory::texts_needed(name) {
                    check_memory_event(story, name, need, args, &file, place, out);
                } else if name.starts_with("memory.") || name.starts_with("relation.") {
                    out.push(Problem::error(
                        &file,
                        place,
                        format!(
                            "нет события {name} (есть memory.add, memory.forget, relation.add, \
                             relation.set)"
                        ),
                    ));
                }
            }
            Node::Jump { dialog, node, .. } => match story.dialogs.get(dialog) {
                None => out.push(Problem::error(
                    &file,
                    place,
                    format!("нет диалога «{dialog}»"),
                )),
                Some(other) => {
                    if !node.is_empty() && other.node(node).is_none() {
                        out.push(Problem::error(
                            &file,
                            place,
                            format!("в диалоге «{dialog}» нет карточки «{node}»"),
                        ));
                    }
                }
            },
            Node::Chance { percent, .. } if !(0.0..=100.0).contains(percent) => {
                out.push(Problem::error(
                    &file,
                    place,
                    "процент должен быть от 0 до 100",
                ));
            }
            Node::Play { scene, .. } if !crate::format::is_live(scene) => {
                out.push(Problem::error(
                    &file,
                    place,
                    format!("игра: «{scene}» — не сцена (нужен файл .rscene)"),
                ));
            }
            Node::Scene { shot, .. } => {
                for (spot, a) in shot.actors() {
                    if !story.characters.contains_key(&a.who) {
                        out.push(Problem::error(
                            &file,
                            place,
                            format!("сцена: {} нет персонажа «{}»", spot.word(), a.who),
                        ));
                    }
                }
                for (word, v) in shot.numbers() {
                    if v < 0.0 {
                        out.push(Problem::error(
                            &file,
                            place,
                            format!("сцена: {word} не может быть меньше нуля"),
                        ));
                    }
                }
                if shot.zoom > 4.0 {
                    out.push(Problem::warning(
                        &file,
                        place,
                        "сцена: приближение больше 4 — кадр станет кашей",
                    ));
                }
                for (spot, a) in shot.actors() {
                    if a.at.is_some_and(|x| !(-0.2..=1.2).contains(&x)) {
                        out.push(Problem::warning(
                            &file,
                            place,
                            format!("сцена: {} место за краем экрана", spot.word()),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    // Карточки, до которых не дойти от начала (и от переходов из других диалогов).
    let mut reach = BTreeSet::new();
    let mut stack = vec![start.to_string()];
    for other in story.dialogs.values() {
        for n in &other.nodes {
            if let Node::Jump { dialog, node, .. } = n
                && dialog == id
                && !node.is_empty()
            {
                stack.push(node.clone());
            }
        }
    }
    while let Some(n) = stack.pop() {
        if !reach.insert(n.clone()) {
            continue;
        }
        if let Some(node) = d.node(&n) {
            stack.extend(node.targets().into_iter().map(String::from));
        }
    }
    for n in &d.nodes {
        if !reach.contains(n.id()) {
            out.push(Problem::warning(
                &file,
                n.id(),
                "до карточки не дойти от начала",
            ));
        }
    }
}

fn check_memory_event(
    story: &Story,
    name: &str,
    need: usize,
    args: &[Value],
    file: &str,
    place: &str,
    out: &mut Vec<Problem>,
) {
    let text = |i: usize| match args.get(i) {
        Some(Value::Text(t)) => Some(t.as_str()),
        _ => None,
    };
    if (0..need).any(|i| text(i).is_none()) {
        out.push(Problem::error(
            file,
            place,
            format!("{name}: первые {need} аргумента — текст (персонаж, …)"),
        ));
        return;
    }
    let npc = text(0).unwrap_or("");
    if !story.characters.contains_key(npc) {
        out.push(Problem::error(
            file,
            place,
            format!("нет персонажа «{npc}»"),
        ));
    }
    let second = text(1).unwrap_or("");
    if name.starts_with("relation.") && !story.characters.contains_key(second) {
        out.push(Problem::error(
            file,
            place,
            format!("нет персонажа «{second}»"),
        ));
    }
    if name.starts_with("memory.") && !valid_id(second) {
        out.push(Problem::error(file, place, bad_id(second)));
    }
}

fn check_quest_event(
    story: &Story,
    op: &str,
    args: &[Value],
    file: &str,
    place: &str,
    out: &mut Vec<Problem>,
) {
    let text = |i: usize| match args.get(i) {
        Some(Value::Text(t)) => Some(t.as_str()),
        _ => None,
    };
    let need = match op {
        "start" | "complete" | "fail" => 1,
        "add" | "stage" => 2,
        _ => {
            out.push(Problem::error(
                file,
                place,
                format!("нет события quest.{op}"),
            ));
            return;
        }
    };
    if (0..need).any(|i| text(i).is_none()) {
        out.push(Problem::error(
            file,
            place,
            format!("quest.{op}: нужно {need} текстовых аргумента (задание…)"),
        ));
        return;
    }
    let qid = text(0).unwrap_or("");
    let Some(q) = story.quests.get(qid) else {
        out.push(Problem::error(file, place, format!("нет задания «{qid}»")));
        return;
    };
    let second = text(1).unwrap_or("");
    match op {
        "add"
            if !q
                .stages
                .iter()
                .any(|s| s.goals.iter().any(|g| g.id == second)) =>
        {
            out.push(Problem::error(
                file,
                place,
                format!("у задания «{qid}» нет цели «{second}»"),
            ));
        }
        "stage" if q.stage(second).is_none() => {
            out.push(Problem::error(
                file,
                place,
                format!("у задания «{qid}» нет стадии «{second}»"),
            ));
        }
        _ => {}
    }
}

fn check_quests(story: &mut Story, out: &mut Vec<Problem>) {
    let state = story.new_state();
    let quests: Vec<crate::format::Quest> = story.quests.values().cloned().collect();
    for q in &quests {
        let file = story
            .files
            .get(&format!("q:{}", q.id))
            .cloned()
            .unwrap_or_default();
        let mut cond = |story: &mut Story, place: &str, expr: &str| {
            if expr.trim().is_empty() {
                return;
            }
            if let Err(e) = story.conds.compile(expr) {
                out.push(Problem::error(
                    &file,
                    place,
                    format!("условие «{expr}»: {e}"),
                ));
            } else if let Err(e) = story.conds.eval(expr, &state) {
                out.push(Problem::error(&file, place, e));
            }
        };
        cond(story, "fail_when", &q.fail_when);
        for s in &q.stages {
            cond(story, &s.id, &s.done_when);
        }
        for c in &q.rewards {
            let mut probe = story.new_state();
            if let Err(e) = crate::play::apply(&mut probe, c) {
                out.push(Problem::error(&file, "rewards", e));
            }
        }
    }
    for q in story.quests.values() {
        let file = story
            .files
            .get(&format!("q:{}", q.id))
            .map_or("", String::as_str);
        if !valid_id(&q.id) {
            out.push(Problem::error(file, "", bad_id(&q.id)));
        }
        if q.stages.is_empty() {
            out.push(Problem::error(file, "", "у задания нет стадий"));
        }
        let mut seen = HashSet::new();
        for s in &q.stages {
            if !seen.insert(s.id.as_str()) {
                out.push(Problem::error(file, &s.id, "две стадии с одним именем"));
            }
            if !s.next.is_empty() && q.stage(&s.next).is_none() {
                out.push(Problem::error(
                    file,
                    &s.id,
                    format!("нет стадии «{}»", s.next),
                ));
            }
            for g in &s.goals {
                if g.count == 0 {
                    out.push(Problem::error(
                        file,
                        &s.id,
                        format!("у цели «{}» count 0", g.id),
                    ));
                }
                if let Some(e) = &g.on
                    && (e.signal.trim().is_empty() || e.from.trim().is_empty())
                {
                    out.push(Problem::error(
                        file,
                        &s.id,
                        format!("у цели «{}» в on пустой signal или from", g.id),
                    ));
                }
            }
        }
        if let Some(e) = &q.start_on
            && (e.signal.trim().is_empty() || e.from.trim().is_empty())
        {
            out.push(Problem::error(file, "start_on", "пустой signal или from"));
        }
    }
}

// ---- Умная проверка (Сю.15): то, что не ошибка формата, но почти наверняка ошибка автора.

/// Что меняет переменные сюжета вне сюжета — скрипты проекта (`story.set`). Редактор
/// собирает это из `.luau`; игре умная проверка не нужна.
#[derive(Clone, Debug, Default)]
pub struct Outside {
    pub writes: BTreeSet<String>,
}

/// Умная проверка: карточки, до которых не дойти; разговоры, которые не кончаются;
/// переменные, которые условия читают, но никто не меняет. Всё — предупреждения.
/// «Меняют, но не читают» не ищется: переменную может читать экран игры или таблица. Тупики заданий видит редактор по дорожкам (Сх.2): там нужны скрипты.
pub fn deep(story: &Story, outside: &Outside) -> Vec<Problem> {
    let mut out = Vec::new();
    // Куда входят из других диалогов (карточка «Перейти» с карточкой).
    let mut entries: BTreeSet<(String, String)> = BTreeSet::new();
    for d in story.dialogs.values() {
        for n in &d.nodes {
            if let Node::Jump { dialog, node, .. } = n
                && !node.is_empty()
            {
                entries.insert((dialog.clone(), node.clone()));
            }
        }
    }
    for d in story.dialogs.values() {
        dialog_paths(story, d, &entries, &mut out);
    }
    vars_use(story, outside, &mut out);
    gone_speak(story, &mut out);
    out
}

/// Сц.4: персонаж, которого уже может не быть (`gone`), говорит в карточке, перед
/// которой ни одна развилка и ни один вариант ответа не смотрят на переменные его
/// условия. Строгого «умер в главе 2» не доказать без игры, поэтому это
/// предупреждение: автор либо ставит развилку, либо знает, что сцена идёт раньше.
fn gone_speak(story: &Story, out: &mut Vec<Problem>) {
    for c in story.characters.values() {
        if c.gone.trim().is_empty() {
            continue;
        }
        let vars: Vec<&str> = story
            .vars
            .keys()
            .map(String::as_str)
            .filter(|v| reads_var(&c.gone, v))
            .collect();
        let guards = |expr: &str| vars.iter().any(|v| reads_var(expr, v));
        for d in story.dialogs.values() {
            let Some(start) = d.start_node().filter(|s| d.node(s).is_some()) else {
                continue;
            };
            let mut seen: BTreeSet<&str> = BTreeSet::new();
            let mut todo = vec![start];
            let mut said = None;
            while let Some(id) = todo.pop() {
                let Some(n) = d.node(id) else { continue };
                if !seen.insert(n.id()) {
                    continue;
                }
                match n {
                    Node::Check { when, .. } if guards(when) => continue,
                    Node::Line {
                        who, choices, next, ..
                    } => {
                        if *who == c.id && said.is_none() {
                            said = Some(n.id());
                        }
                        todo.extend(
                            choices
                                .iter()
                                .filter(|ch| !guards(&ch.when))
                                .map(|ch| ch.next.as_str()),
                        );
                        if !next.is_empty() {
                            todo.push(next);
                        }
                        continue;
                    }
                    Node::Generate { who, .. } if *who == c.id && said.is_none() => {
                        said = Some(n.id());
                    }
                    _ => {}
                }
                todo.extend(n.targets().into_iter().filter(|t| !t.is_empty()));
            }
            if let Some(at) = said {
                out.push(Problem::warning(
                    story.dialog_file(&d.id),
                    at,
                    format!(
                        "{} говорит здесь, но может быть уже нет (условие «{}»): перед \
                         репликой нет развилки по нему",
                        c.name, c.gone
                    ),
                ));
            }
        }
    }
}

/// Карточка кончает разговор или уводит из диалога.
fn exits(n: &Node) -> bool {
    match n {
        Node::End { .. } | Node::Jump { .. } => true,
        Node::Line { next, choices, .. } => next.is_empty() && choices.is_empty(),
        Node::Generate { next, .. } => next.is_empty(),
        _ => false,
    }
}

fn dialog_paths(
    story: &Story,
    d: &crate::Dialog,
    entries: &BTreeSet<(String, String)>,
    out: &mut Vec<Problem>,
) {
    let file = story.dialog_file(&d.id).to_string();
    let Some(start) = d.start_node().filter(|s| d.node(s).is_some()) else {
        return; // нет начала — это уже ошибка обычной проверки
    };
    // Вперёд от начала и от входов из других диалогов.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut todo: Vec<&str> = vec![start];
    todo.extend(
        entries
            .iter()
            .filter(|(dl, _)| *dl == d.id)
            .map(|(_, n)| n.as_str()),
    );
    while let Some(id) = todo.pop() {
        let Some(n) = d.node(id) else { continue };
        if !seen.insert(n.id()) {
            continue;
        }
        todo.extend(n.targets().into_iter().filter(|t| !t.is_empty()));
    }
    for n in &d.nodes {
        if !seen.contains(n.id()) {
            out.push(Problem::warning(
                &file,
                n.id(),
                "до карточки не дойти: ни одна стрелка не ведёт сюда от начала",
            ));
        }
    }
    // Назад от выходов: из каких карточек разговор может кончиться.
    let mut ends: BTreeSet<&str> = d.nodes.iter().filter(|n| exits(n)).map(Node::id).collect();
    loop {
        let before = ends.len();
        for n in &d.nodes {
            if !ends.contains(n.id()) && n.targets().iter().any(|t| ends.contains(t)) {
                ends.insert(n.id());
            }
        }
        if ends.len() == before {
            break;
        }
    }
    // Первая по порядку карточка, откуда не выйти, — одно предупреждение на петлю.
    if let Some(n) = d
        .nodes
        .iter()
        .find(|n| seen.contains(n.id()) && !ends.contains(n.id()))
    {
        out.push(Problem::warning(
            &file,
            n.id(),
            "отсюда разговор не кончится: дорожки ходят по кругу без «Конца»",
        ));
    }
}

/// Читает ли выражение переменную целиком (`hero.money`, но не `hero.money_max`).
fn reads_var(expr: &str, var: &str) -> bool {
    !expr.is_empty()
        && expr.contains(var)
        && crate::rename::rename_in_expr(&mut expr.to_string(), var, var) > 0
}

fn vars_use(story: &Story, outside: &Outside, out: &mut Vec<Problem>) {
    // Где переменную читает условие: (файл, место) первого такого места.
    let mut read_at: std::collections::BTreeMap<&str, (String, String)> = Default::default();
    let mut written: BTreeSet<&str> = BTreeSet::new();
    for var in story.vars.keys() {
        let v = var.as_str();
        let mut note = |file: &str, place: &str| {
            read_at
                .entry(v)
                .or_insert_with(|| (file.to_string(), place.to_string()));
        };
        for d in story.dialogs.values() {
            let file = story.dialog_file(&d.id);
            for n in &d.nodes {
                match n {
                    Node::Check { when, .. } if reads_var(when, v) => note(file, n.id()),
                    Node::Line { choices, .. } if choices.iter().any(|c| reads_var(&c.when, v)) => {
                        note(file, n.id());
                    }
                    Node::Set { changes, .. } if changes.iter().any(|c| c.var == *var) => {
                        written.insert(v);
                    }
                    _ => {}
                }
            }
        }
        for q in story.quests.values() {
            let file = story
                .files
                .get(&format!("q:{}", q.id))
                .map_or("quests", String::as_str);
            if reads_var(&q.fail_when, v) {
                note(file, "fail_when");
            }
            for s in &q.stages {
                if reads_var(&s.done_when, v) {
                    note(file, &s.id);
                }
            }
            if q.rewards.iter().any(|r| r.var == *var) {
                written.insert(v);
            }
        }
        for c in story.characters.values() {
            let file = story
                .files
                .get(&format!("c:{}", c.id))
                .map_or("characters", String::as_str);
            if c.chats.iter().any(|ch| reads_var(&ch.when, v)) {
                note(file, "chats");
            }
        }
    }
    for (var, (file, place)) in read_at {
        if !written.contains(var) && !outside.writes.contains(var) {
            out.push(Problem::warning(
                &file,
                &place,
                format!(
                    "«{var}» читает условие, но нигде не меняют: оно всегда видит значение \
                     из начала игры"
                ),
            ));
        }
    }
}

#[cfg(test)]
mod deep_tests {
    use super::*;
    use crate::EXAMPLE;

    fn with(extra: &[(&str, &str)]) -> Story {
        let mut files: Vec<(&str, &str)> = EXAMPLE.to_vec();
        files.extend_from_slice(extra);
        Story::from_texts(&files).0
    }

    /// Теги разметки в реплике — не переменные (ТК.6).
    #[test]
    fn markup_tags_are_not_variables() {
        for t in [
            "b",
            "/b",
            "color=#ff0000",
            "w=0.5",
            " p ",
            "cps=*2",
            "/cps",
            "nw",
        ] {
            assert!(is_markup_tag(t), "{t}");
        }
        assert!(!is_markup_tag("hero.name") && !is_markup_tag("gold"));
    }

    #[test]
    fn example_has_no_deep_problems() {
        let s = with(&[]);
        assert_eq!(deep(&s, &Outside::default()), Vec::new());
    }

    /// Карточка без входа, петля без выхода, условие на переменную, которую никто не
    /// меняет (а меняет скрипт — уже не беда).
    #[test]
    fn dead_cards_loops_and_frozen_vars() {
        let d = r#"(
            format: "reyvec-dialog",
            id: "test.krug",
            nodes: [
                Line(id: "a", who: "kuznec", text: "Привет.", choices: [
                    (text: "Ещё", next: "b"),
                    (text: "Если стыдно", when: "dvoe.proshli", next: "a"),
                ]),
                Line(id: "b", who: "kuznec", text: "Ещё раз.", next: "a"),
                Line(id: "sirota", who: "kuznec", text: "Меня никто не зовёт."),
                End(id: "konec"),
            ],
        )"#;
        let s = with(&[("dialogs/test.krug.ron", d)]);
        let p: Vec<(String, String)> = deep(&s, &Outside::default())
            .into_iter()
            .map(|p| (p.place.clone(), p.text.clone()))
            .collect();
        assert!(
            p.iter()
                .any(|(at, t)| at == "sirota" && t.contains("не дойти")),
            "{p:?}"
        );
        assert!(
            p.iter()
                .any(|(at, t)| at == "konec" && t.contains("не дойти")),
            "{p:?}"
        );
        assert!(
            p.iter()
                .any(|(at, t)| at == "a" && t.contains("не кончится")),
            "{p:?}"
        );
        // dvoe.proshli меняет награда задания «dver» — не беда. А новая переменная — беда.
        assert!(!p.iter().any(|(_, t)| t.contains("dvoe.proshli")), "{p:?}");
        let d2 = d.replace("dvoe.proshli", "hero.styd");
        let vars = include_str!("../../../story/vars.rvars").replacen(
            "vars: {",
            "vars: {\n        \"hero.styd\": false,",
            1,
        );
        let mut files: Vec<(&str, &str)> = EXAMPLE
            .iter()
            .copied()
            .filter(|(f, _)| *f != "vars.rvars")
            .collect();
        files.push(("vars.rvars", &vars));
        files.push(("dialogs/test.krug.ron", &d2));
        let s = Story::from_texts(&files).0;
        let frozen = |o: &Outside| {
            deep(&s, o)
                .into_iter()
                .any(|p| p.text.contains("«hero.styd» читает условие"))
        };
        assert!(frozen(&Outside::default()));
        let scripts = Outside {
            writes: ["hero.styd".to_string()].into(),
        };
        assert!(!frozen(&scripts), "скрипт меняет переменную");
    }

    /// Сц.4: кузнеца может уже не быть (`gone`) — его реплика без развилки по этому
    /// условию — предупреждение, за развилкой — нет; два места в один час — ошибка.
    #[test]
    fn the_gone_do_not_speak_and_nobody_is_in_two_places() {
        let talk = |guard: bool| {
            let first = if guard {
                r#"Check(id: "a", when: "not dvoe.proshli", yes: "b", no: "konec"),"#
            } else {
                r#"Line(id: "a", who: "uchenik", text: "Пойдём к кузнецу.", next: "b"),"#
            };
            format!(
                r#"(
                format: "reyvec-dialog",
                id: "test.pozdno",
                nodes: [
                    {first}
                    Line(id: "b", who: "kuznec", text: "Я тут.", next: "konec"),
                    End(id: "konec"),
                ],
            )"#
            )
        };
        let gone = |guard: bool| {
            let d = talk(guard);
            let mut s = with(&[("dialogs/test.pozdno.ron", &d)]);
            s.characters.get_mut("kuznec").unwrap().gone = "dvoe.proshli".into();
            assert!(check(&mut s).iter().all(|p| p.place != "gone"));
            deep(&s, &Outside::default())
                .into_iter()
                .filter(|p| p.text.contains("может быть уже нет"))
                .map(|p| (p.file, p.place))
                .collect::<Vec<_>>()
        };
        let open = gone(false);
        let closed = gone(true);
        assert!(
            open.iter()
                .any(|(f, at)| f.contains("test.pozdno") && at == "b"),
            "без развилки: {open:?}"
        );
        assert_eq!(
            closed.len() + 1,
            open.len(),
            "за развилкой — не беда: {closed:?}"
        );
        // Неверное условие — ошибка листа.
        let mut s = with(&[]);
        s.characters.get_mut("kuznec").unwrap().gone = "and and".into();
        assert!(
            check(&mut s)
                .iter()
                .any(|p| p.place == "gone" && !p.warning)
        );
        // Два места с одного часа.
        let mut s = with(&[]);
        let u = s.characters.get_mut("uchenik").unwrap();
        let mut twin = u.day[0].clone();
        twin.place = "dom".into();
        u.day.push(twin);
        let p = check(&mut s);
        assert!(
            p.iter().any(|p| !p.warning && p.text.contains("и в «")),
            "{p:?}"
        );
    }

    /// Места (Сю.16): у примера все места распорядка известны; опечатка — предупреждение;
    /// переименование места правит распорядок и ссылки в заметках.
    #[test]
    fn locations_typos_and_rename() {
        let mut s = with(&[]);
        assert_eq!(s.locations.len(), 3);
        assert!(check(&mut s).is_empty());
        s.characters.get_mut("uchenik").unwrap().day[0].place = "kuznja".into();
        let p = check(&mut s);
        assert!(
            p.iter()
                .any(|p| p.warning && p.text.contains("места «kuznja» нет")),
            "{p:?}"
        );
        let mut s = with(&[]);
        let r = s
            .rename(crate::rename::Kind::Location, "kuznya", "kuznica")
            .unwrap();
        assert_eq!(
            r.moved,
            Some((
                "places/kuznya.rplace".into(),
                "places/kuznica.rplace".into()
            ))
        );
        assert!(r.characters.contains(&"kuznec".to_string()));
        assert!(r.pages.contains(&"Кузня".to_string()));
        assert!(
            s.characters["uchenik"]
                .day
                .iter()
                .any(|d| d.place == "kuznica")
        );
        assert!(s.pages["Кузня"].contains("[[kuznica]]"));
        // Место сцены в диалогах тоже переименовано (доска глав, Сю.27).
        assert!(r.dialogs.contains(&"kuznec.privet".to_string()));
        assert_eq!(s.dialogs["kuznec.privet"].place, "kuznica");
        assert!(check(&mut s).is_empty());
        // Сцена в неизвестном месте — предупреждение.
        s.dialogs.get_mut("kuznec.privet").unwrap().place = "lavka".into();
        let p = check(&mut s);
        assert!(
            p.len() == 1 && p[0].warning && p[0].text.contains("lavka"),
            "{p:?}"
        );
    }
}
