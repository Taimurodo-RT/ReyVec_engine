//! Этап 13: сервисы редактора проверяются без интерфейса.

use std::path::{Path, PathBuf};

use dlg_studio::*;
use dlg_testkit::default_content;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        let dst = to.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &dst);
        } else {
            std::fs::copy(&p, &dst).unwrap();
        }
    }
}

fn temp_content(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dlg-studio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&default_content(), &dir);
    dir
}

#[test]
fn word_table_shows_all_forms() {
    let s = Studio::open(&default_content()).unwrap();
    let t = s.word_table("лес", "м 1c П2").unwrap();
    assert_eq!(t.len(), 7, "6 падежей + второй предложный");
    assert_eq!(t[1].sg, "леса");
    assert_eq!(t[6].case, "мест");
    assert_eq!(t[6].sg, "лесу");
    assert!(
        s.word_table("лес", "абв").is_err(),
        "неверный индекс — ошибка, а не мусор"
    );
    let f = s.concept_forms("demo.merchant").unwrap();
    assert_eq!(f[2].sg, "купцу");
}

#[test]
fn issues_have_file_and_line() {
    let s = Studio::open(&default_content()).unwrap();
    let w = s
        .issues()
        .iter()
        .find(|i| i.text.contains("demo.village"))
        .expect("тема без ответа");
    assert_eq!(w.severity, Severity::Warning);
    assert_eq!(w.file.as_deref(), Some("demo/world.ron"));
    assert!(w.line.is_some());
    assert!(
        w.snippet
            .as_deref()
            .is_some_and(|s| s.contains("demo.village"))
    );
}

#[test]
fn preview_with_trace_by_steps() {
    let mut s = Studio::open(&default_content()).unwrap();
    s.bench.world.vars.insert("quest.bandits".into(), 1);
    s.set_trust("demo.guard", 55);
    s.preview_start("demo.guard").unwrap();
    let t = s.preview_say("где барон?").unwrap();
    assert!(t.lines[0].text.contains("столице"));
    let steps: Vec<&str> = t.trace.iter().map(|x| x.step).collect();
    for want in [
        "2. Разбор ввода",
        "3. Выбор правила",
        "4. Решение персонажа",
        "5. Фраза",
    ] {
        assert!(steps.contains(&want), "{steps:?}");
    }
}

#[test]
fn explain_rules_shows_failed_conditions() {
    let mut s = Studio::open(&default_content()).unwrap();
    s.set_trust("demo.guard", 55);
    let e = s.explain("demo.guard", "где барон?").unwrap();
    assert!(e.frame.contains("demo.baron"));
    assert_eq!(e.winner.as_deref(), Some("fantasy.guard_about_lord"));
    let off = e
        .rules
        .iter()
        .find(|r| r.key == "demo.guard_off_duty")
        .unwrap();
    assert!(!off.passed);
    assert!(
        off.conds
            .iter()
            .any(|(c, ok)| c.contains("guard.off_duty") && !ok)
    );
    // У купца жанровое правило стражи не проходит по роли.
    let e = s.explain("demo.merchant", "где барон?").unwrap();
    let g = e
        .rules
        .iter()
        .find(|r| r.key == "fantasy.guard_about_lord")
        .unwrap();
    assert!(g.conds.iter().any(|(c, ok)| c.starts_with("роль") && !ok));
    assert_eq!(e.winner.as_deref(), Some("core.ask"));
}

#[test]
fn add_synonym_edits_source_and_parser_understands() {
    let dir = temp_content("syn");
    let mut s = Studio::open(&dir).unwrap();
    s.bench.world.vars.insert("quest.bandits".into(), 1);
    s.set_trust("demo.guard", 60);
    s.preview_start("demo.guard").unwrap();
    let t = s.preview_say("где ярл?").unwrap();
    assert!(!t.lines[0].text.contains("столице"));
    let u = s.unrecognized();
    assert!(u.iter().any(|(text, _)| text.contains("ярл")), "{u:?}");
    let file = s.add_synonym("demo.baron", "ярл").unwrap();
    assert!(std::fs::read_to_string(file).unwrap().contains("\"ярл\""));
    let t = s.preview_say("где ярл?").unwrap();
    assert!(t.lines[0].text.contains("столице"), "{}", t.lines[0].text);
    assert!(
        s.add_synonym("demo.baron", "ярл").is_err(),
        "повтор не добавляется"
    );
}

#[test]
fn insert_synonym_text_edit() {
    let src =
        "(key: \"a.x\", kind: Thing, name: \"x\", index: \"м 1a\"),\n(key: \"a.y\", syn: [\"z\"]),";
    let out = insert_synonym(src, "a.x", "икс").unwrap();
    assert!(out.starts_with("(key: \"a.x\", syn: [\"икс\"], kind"));
    let out = insert_synonym(src, "a.y", "игрек").unwrap();
    assert!(out.contains("syn: [\"игрек\", \"z\"]"));
}

#[test]
fn knowledge_matrix_marks_truth_rumor_and_wrong() {
    let s = Studio::open(&default_content()).unwrap();
    let m = s.knowledge();
    let row = |name: &str| m.people.iter().position(|p| p == name).unwrap();
    let col = |t: &str| m.topics.iter().position(|x| x == t).unwrap();
    let located = col("demo.baron — core.located");
    assert_eq!(m.cells[row("Бран")][located], Knows::Truth);
    assert_eq!(
        m.cells[row("Агния")][located],
        Knows::Wrong,
        "травница заблуждается"
    );
    assert_eq!(m.cells[row("Тихон")][located], Knows::No, "кузнец не знает");
    let stolen = col("demo.amulet — core.stolen_by");
    assert_eq!(m.cells[row("Мирон")][stolen], Knows::Truth, "тайна купца");
}

#[test]
fn issue_parsing() {
    let i = Issue::parse(
        Severity::Error,
        "demo/world.ron:43:13: Expected comma\n      43 |  (s: 1)",
    );
    assert_eq!(i.file.as_deref(), Some("demo/world.ron"));
    assert_eq!(i.line, Some(43));
    assert_eq!(i.text, "Expected comma");
    assert_eq!(i.snippet.as_deref(), Some("(s: 1)"));
    let i = Issue::parse(Severity::Hole, "нет системных реплик вида «x»");
    assert!(i.file.is_none());
}
