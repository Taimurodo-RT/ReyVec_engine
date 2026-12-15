//! Рч.6г: все реплики жителей проходят проверки, выборка для отсмотра — в снимке.
//! Обновить выборку: `UPDATE_SNAPSHOTS=1 cargo test -p dlg-testkit --test review`.

use std::path::{Path, PathBuf};

use dlg_testkit::review::{lint_text, sample, summary, sweep};
use dlg_types::pack::dlg_lang_types::GGender;

fn content(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../engine-content/dialog/{name}"))
}

#[test]
fn every_reply_passes_lints() {
    for name in ["ru-test", "ru"] {
        let s = sweep(&content(name)).expect("набор собирается");
        assert!(s.replies.len() > 3000, "{name}: мало реплик в прогоне");
        assert!(s.lints.is_empty(), "{name}: {}", summary(&s, 30));
    }
}

#[test]
fn review_sample_matches_snapshot() {
    let s = sweep(&content("ru-test")).unwrap();
    let got = sample(&s, 300);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/review_sample.txt"
    );
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::write(path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        got == want,
        "выборка реплик изменилась (UPDATE_SNAPSHOTS=1 — принять)"
    );
}

/// Каждая проверка ловит то, что должна.
#[test]
fn lints_catch_mistakes() {
    let lang = dlg_core::language_for("ru");
    let dir = content("ru-test");
    let (pack, _) = dlg_testkit::build_content(&dir).unwrap();
    let past = dlg_testkit::review::past_forms(&pack);
    let check = |g: GGender, text: &str| lint_text(lang.as_ref(), &past, g, text);
    let m = GGender::M;
    assert!(check(m, "Я слышал о мельнике.").is_empty());
    assert!(check(m, "Бывай... ик.").is_empty());
    for (g, bad, what) in [
        (m, "Я слышал о амулете.", "об амулете"),
        (m, "Служу вместе с стражником.", "со стражником"),
        (m, "Был в вторник на рынке.", "во вторник"),
        (m, "Я видела гостью.", "по роду"),
        (GGender::F, "Своими глазами видел, я не вру.", "по роду"),
        (m, "[S:им] уехал.", "шаблон"),
        (m, "Староста  на пристани.", "двойной пробел"),
        (m, "староста на пристани.", "строчная"),
        (m, "Староста на пристани", "знака в конце"),
        (m, "Путник. Путник, выручай.", "дважды"),
        (m, "Ну и ну. ладно.", "после точки"),
        (m, "Да ,ладно.", "пробел перед"),
    ] {
        let found = check(g, bad);
        assert!(
            found.iter().any(|p| p.contains(what)),
            "«{bad}»: ждали замечание «{what}», а есть {found:?}"
        );
    }
}
