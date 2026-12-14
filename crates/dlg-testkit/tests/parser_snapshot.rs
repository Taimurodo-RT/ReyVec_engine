//! Этап 11: снимок разбора на наборе фраз. Любое изменение словаря или
//! парсера видно в диффе снимка. Обновить: `UPDATE_SNAPSHOTS=1 cargo test`.

use dlg_core::parser::{ParseCtx, parse};
use dlg_testkit::{Bench, build_content, default_content, text};
use dlg_types::*;

fn render() -> String {
    let (pack, _) = build_content(&default_content()).unwrap();
    let lang = dlg_core::language_for(&pack.lang);
    let key = |c: Option<ConceptId>| c.map_or("—".to_string(), |c| pack.concept(c).key.clone());
    let mut ctx = ParseCtx {
        last_subject: None,
        last_place: None,
        addressee: None,
        max_chars: 200,
    };
    let src = include_str!("phrases.txt");
    let mut out = String::new();
    for line in src.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(k) = line.strip_prefix('@') {
            let c = pack.concept_by_key(k).unwrap();
            ctx.last_subject = Some(c);
            ctx.last_place = (pack.concept(c).kind == pack::ConceptKind::Place).then_some(c);
            out += &format!("@ {k}\n");
            continue;
        }
        let p = parse(&pack, lang.as_ref(), line, &ctx);
        let f = &p.frame;
        out += &format!(
            "{line}\n    акт {} | предмет {} | отношение {} | объект {}{}{}{} | понято {}%\n",
            f.act.map_or("—", |a| a.name_ru()),
            key(f.subject),
            f.relation
                .map_or("—".into(), |r| pack.relation(r).key.clone()),
            key(f.object),
            if f.negated {
                " | отрицание"
            } else {
                ""
            },
            if p.several {
                " | несколько предложений"
            } else {
                ""
            },
            if p.fixed.is_empty() {
                String::new()
            } else {
                format!(
                    " | опечатки {}",
                    p.fixed
                        .iter()
                        .map(|(a, b)| format!("{a}→{b}"))
                        .collect::<Vec<_>>()
                        .join(",")
                )
            },
            f.confidence
        );
    }
    out
}

#[test]
fn parser_snapshot() {
    let got = render();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/parser.txt");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() || !path.exists() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap();
    if got != want {
        let diff: Vec<String> = got
            .lines()
            .zip(want.lines())
            .filter(|(a, b)| a != b)
            .take(10)
            .map(|(a, b)| format!("было:  {b}\nстало: {a}"))
            .collect();
        panic!(
            "снимок разбора изменился (UPDATE_SNAPSHOTS=1 — принять):\n{}",
            diff.join("\n")
        );
    }
}

/// Главный критерий этапа: набранный вопрос даёт тот же ответ, что клик по теме.
#[test]
fn typed_question_equals_topic_click() {
    for who in ["demo.guard", "demo.smith", "demo.herbalist", "demo.captain"] {
        for (topic, typed) in [
            ("demo.baron", "барон"),
            ("demo.amulet", "амулет"),
            ("demo.bandits", "разбойники"),
        ] {
            let run = |input: PlayerInput| {
                let mut b = Bench::demo(31);
                b.world.vars.insert("quest.bandits".into(), 1);
                b.set_trust(who, 70);
                let (c, _) = b.talk(who);
                text(&b.send(c, input))
            };
            let id = Bench::demo(31).id(topic);
            assert_eq!(
                run(PlayerInput::Topic(id)),
                run(PlayerInput::Text(typed.into())),
                "{who} / {topic}"
            );
        }
    }
}
