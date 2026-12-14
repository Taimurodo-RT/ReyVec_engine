//! Рч.6б: мир для грамматики «Слобода» (`engine-content/dialog/ru-test`).
//! Живые реплики жителей с трудными словами: мужской род на -а, фамилии, несклоняемые,
//! только множественное, второй предложный, «в/на» по месту. Разговоры пишутся в снимок
//! `snapshots/grammar_world.txt`; обновить: `UPDATE_SNAPSHOTS=1 cargo test -p dlg-testkit`.

use std::path::{Path, PathBuf};

use dlg_testkit::{Bench, text};
use dlg_types::PlayerInput;

fn content() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/dialog/ru-test")
}

/// Кого о чём спросить: житель, доверие, вопросы.
const TALKS: &[(&str, i32, &[&str])] = &[
    (
        "gr.elder",
        60,
        &[
            "где воевода живёт?",
            "кому служишь?",
            "у кого ключ?",
            "где судья?",
            "где медведь?",
        ],
    ),
    (
        "gr.voevoda",
        60,
        &[
            "где староста?",
            "где волки?",
            "у кого знамя?",
            "кто украл знамя?",
        ],
    ),
    (
        "gr.widow",
        60,
        &["где староста?", "где ты живёшь?", "где живёт мать?"],
    ),
    (
        "gr.merchant",
        60,
        &["кто украл знамя?", "что продаёшь?", "кому служит слуга?"],
    ),
    (
        "gr.merchantwife",
        60,
        &["где знамя?", "что продаёшь?", "что продаёт Петров?"],
    ),
    (
        "gr.ferryman",
        60,
        &["кого ты видел?", "где гостья?", "где живёшь?"],
    ),
    (
        "gr.hunter",
        60,
        &["кого ты видел?", "где медведь?", "где живёшь?"],
    ),
    (
        "gr.innkeeper",
        60,
        &[
            "что продаёшь?",
            "где пропал юноша?",
            "где Мари?",
            "кому служит дьяк?",
        ],
    ),
    ("gr.judge", -10, &["где ты?", "кто украл знамя?"]),
    ("gr.clerk", 50, &["кому служишь?", "где судья?"]),
];

fn render() -> String {
    let mut out = String::new();
    for (seed, &(who, trust, questions)) in TALKS.iter().enumerate() {
        let mut b = Bench::new(&content(), seed as u64 + 1).expect("Слобода собирается");
        b.set_trust(who, trust);
        let (c, hello) = b.talk(who);
        out += &format!("== {who} (доверие {trust})\n  > {}\n", text(&hello));
        for q in questions {
            let t = b.say(c, q);
            out += &format!("  {q}\n  > {}\n", text(&t));
        }
        b.send(c, PlayerInput::Bye);
    }
    out
}

#[test]
fn sloboda_transcript_matches_snapshot() {
    let got = render();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/grammar_world.txt"
    );
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::write(path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        got == want,
        "разговоры в Слободе изменились (UPDATE_SNAPSHOTS=1 — принять):\n{got}"
    );
}
