//! Этап 12: проверки сборщика — дыры, привязка ошибок к строкам, подмена пакета
//! на границе хода.

use std::path::{Path, PathBuf};

use dlg_testkit::{Bench, build_content, default_content, text};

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

fn patched(name: &str, file: &str, from: &str, to: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dlg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&default_content(), &dir);
    let p = dir.join(file);
    let s = std::fs::read_to_string(&p).unwrap();
    assert!(s.contains(from), "{from}");
    std::fs::write(&p, s.replacen(from, to, 1)).unwrap();
    dir
}

fn report(dir: &Path) -> dlg_build::Report {
    dlg_build::build_from_dirs(&dlg_build::layer_dirs(dir).unwrap()).report
}

#[test]
fn demo_content_has_no_holes() {
    let r = report(&default_content());
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert!(r.holes.is_empty(), "{:?}", r.holes);
}

#[test]
fn missing_phrase_kind_is_a_hole() {
    let dir = patched(
        "hole",
        "core/phrases.ron",
        "(kind: \"grudge\"",
        "(kind: \"grudge_x\"",
    );
    let r = report(&dir);
    assert!(
        r.holes.iter().any(|h| h.contains("«grudge»")),
        "{:?}",
        r.holes
    );
}

#[test]
fn unknown_key_error_points_to_line() {
    let dir = patched(
        "line",
        "demo/world.ron",
        "(\"demo.guard\", \"core.serves\", \"demo.baron\")",
        "(\"demo.guard\", \"core.serves\", \"demo.baronn\")",
    );
    let r = report(&dir);
    let e = r
        .errors
        .iter()
        .find(|e| e.contains("demo.baronn"))
        .expect("ошибка");
    let line = e.split(':').nth(1).unwrap();
    let n: usize = line.parse().expect("номер строки");
    let src = std::fs::read_to_string(dir.join("demo/world.ron")).unwrap();
    assert!(
        src.lines().nth(n - 1).unwrap().contains("demo.baronn"),
        "{e}"
    );
}

#[test]
fn syntax_error_points_to_line() {
    let dir = patched("syntax", "demo/world.ron", "ago: 2),", "ago: 2)");
    let r = report(&dir);
    assert!(
        r.errors
            .iter()
            .any(|e| e.contains("demo/world.ron:") && e.contains(" | ")),
        "{:?}",
        r.errors
    );
}

/// Пакет, поставленный в очередь, подменяется только в начале следующего хода.
#[test]
fn queued_pack_applies_at_turn_boundary() {
    let mut b = Bench::demo(3);
    b.world.vars.insert("quest.bandits".into(), 1);
    b.set_trust("demo.smith", 70);
    let (c, _) = b.talk("demo.smith");
    let dir = patched(
        "hot",
        "core/phrases.ron",
        "(kind: \"dont_know_that\", templates: [\"Этого про [S:вин] я не знаю.\", \"Тут не подскажу.\"]),",
        "(kind: \"dont_know_that\", templates: [\"НОВАЯ ФРАЗА.\"]),",
    );
    let (pack, _) = build_content(&dir).unwrap();
    b.sys.queue_pack(pack.clone());
    b.world.set_pack(pack);
    let t = b.say(c, "где барон?");
    assert!(text(&t).contains("НОВАЯ ФРАЗА"), "{}", text(&t));
    assert!(b.sys.last_notes.iter().any(|n| n.contains("границе хода")));
}
