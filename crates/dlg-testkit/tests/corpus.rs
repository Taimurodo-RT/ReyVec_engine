//! Рч.6в: корпус фраз игрока (`data/corpus.tsv`) на мире «Слобода».
//!
//! У каждой фразы записан правильный фрейм: акт, предмет, отношение, объект, отрицание
//! (и тема — пока только метка для Рч.8). Прогон (`dlg_testkit::corpus`) считает точность
//! по группам и по слотам, пишет отчёт со списком промахов в `snapshots/corpus_report.txt`,
//! а тест не пускает падение ниже порога. Порог можно только поднимать. Обновить отчёт:
//! `UPDATE_SNAPSHOTS=1 cargo test -p dlg-testkit --test corpus`.

use std::path::Path;

/// Порог точности целой фразы, в процентах. Только поднимать.
const MIN_EXACT: u32 = 87;
/// Порог точности акта, в процентах. Только поднимать.
const MIN_ACT: u32 = 96;

#[test]
fn corpus_accuracy_not_below_threshold() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/dialog/ru-test");
    let r =
        dlg_testkit::corpus::run(&dir, dlg_testkit::corpus::SLOBODA).expect("Слобода собирается");
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/corpus_report.txt"
    );
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::write(path, &r.text).unwrap();
    }
    let head = r.text.lines().next().unwrap_or_default();
    assert!(
        r.exact >= MIN_EXACT && r.act >= MIN_ACT,
        "точность разбора упала ниже порога ({MIN_EXACT}% целиком, {MIN_ACT}% акт):\n{head}"
    );
    let want = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        r.text == want,
        "отчёт корпуса изменился (UPDATE_SNAPSHOTS=1 — принять):\n{head}"
    );
}
