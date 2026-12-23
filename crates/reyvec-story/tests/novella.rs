//! Демо-новелла «Лесная тропа» (Нв.10, `games/novella`): читается без ошибок, обе концовки
//! достижимы, у каждой реплики есть английский перевод.

use std::path::Path;

use reyvec_story::{Step, Story};

fn novella() -> Story {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/novella/story");
    let (mut story, problems) = Story::load_dir(&dir);
    assert!(problems.is_empty(), "{problems:#?}");
    let checked = reyvec_story::check::check(&mut story);
    assert!(checked.is_empty(), "{checked:#?}");
    story
}

/// Проходит главы с первой, выбирая варианты по порядку из `picks`; возвращает концовку
/// и тексты реплик.
fn play(story: &mut Story, lang: &str, picks: &[usize]) -> (Vec<String>, Vec<String>) {
    let mut state = story.new_state();
    state.lang = lang.to_owned();
    let mut talk = story.talk("glava1").unwrap();
    let mut picks = picks.iter();
    let mut lines = Vec::new();
    for _ in 0..200 {
        match story.step(&mut talk, &mut state) {
            Step::Line(s) => {
                lines.push(s.text.clone());
                if !s.choices.is_empty() {
                    let i = *picks.next().expect("выборов больше, чем ответов");
                    assert!(talk.choose(i, &mut state));
                }
            }
            Step::End => return (state.endings.iter().cloned().collect(), lines),
            Step::Wait { .. } | Step::Event { .. } => {}
            other => panic!("в новелле нет {other:?}"),
        }
    }
    panic!("новелла не кончилась");
}

#[test]
fn both_endings_can_be_reached() {
    let mut s = novella();
    let titles: Vec<String> = reyvec_story::endings::endings(&s)
        .into_iter()
        .map(|e| e.title)
        .collect();
    assert_eq!(titles.len(), 2, "{titles:?}");
    let (stream, lines) = play(&mut s, "", &[0, 0]);
    assert_eq!(stream, ["Мельница на рассвете"]);
    assert!(
        lines.iter().any(|l| l.starts_with("Вежливых")),
        "вежливую лесник провожает"
    );
    let (pines, _) = play(&mut s, "", &[1, 1, 1]);
    assert_eq!(pines, ["Огни старого бора"]);
    let (_, rude) = play(&mut s, "", &[1, 0]);
    assert!(rude.iter().any(|l| l.starts_with("Одна так одна")));
}

#[test]
fn every_line_has_an_english_translation() {
    let mut s = novella();
    let (done, all) = reyvec_story::translate::progress(&s, "en");
    assert_eq!(done, all, "переведено {done} из {all}");
    let (_, lines) = play(&mut s, "en", &[0, 1, 0]);
    assert_eq!(
        lines[0],
        "It's getting dark... I think I took a wrong turn."
    );
    assert!(lines.iter().all(|l| l.is_ascii()), "{lines:?}");
    let mut state = s.new_state();
    state.lang = "en".into();
    let mut talk = s.talk("glava1").unwrap();
    match s.step(&mut talk, &mut state) {
        Step::Line(l) => assert_eq!(l.name, "Asya", "имя персонажа тоже переведено"),
        other => panic!("{other:?}"),
    }
    let mut x = reyvec_story::extras::Extras::of(&s);
    x.translate(&s, &state);
    let names: Vec<&str> = (0..x.endings.len()).map(|i| x.ending_name(i)).collect();
    assert!(names.iter().all(|n| n.is_ascii()), "{names:?}");
    assert!(
        x.chapters.iter().all(|c| c.title.is_ascii()),
        "{:?}",
        x.chapters
    );
}
