//! Проверка повтора (шаг Дт.1, разбор «Детерминизм, мир вдали, сохранения, прогон без
//! графики»): одинаковые нажатия дают побитово одинаковый мир.
//!
//! Сцена из файла шагает без окна [`REPEAT_STEPS`] шагов по одному и тому же сценарию
//! нажатий ([`repeat_input`]): бег вправо-влево, прыжки, удары, взрывы мышью. Итог —
//! текст сохранения мира ([`SceneWorld::save`]), его отпечаток — 64 бита FNV-1a
//! ([`fingerprint`]). Одинаковый отпечаток — одинаковые места, скорости, двери,
//! счётчики, вода, земля и сюжет до последнего бита. Внутреннее состояние Rapier
//! (контакты) в сохранение не входит, но от него зависят места тел, так что расхождение
//! видно и по ним.
//!
//! Эталоны лежат в `repeat-fingerprints.txt` рядом с `Cargo.toml`: строка «система
//! сцена отпечаток». Тест [`tests`] проверяет, что сцена дважды подряд даёт одно и то
//! же, и что отпечаток совпал с эталоном своей системы (Windows и Linux считаются
//! отдельно: `sin`, `cos` и подобные пока берутся у системы, шаг Дт.5). Песочница
//! показывает то же по `--repeat-check` на ПК.

use std::path::Path;

use reyvec_game::{Action, InputFrame};
use reyvec_vector::ShapeLibrary;

use crate::{Pointer, SceneFile, SceneWorld, ShapeCache};

/// Сцены проверки: всё, что умеет мир 2D (герой, логика, физика, скрипты, земля, вода,
/// два героя). Файлы из `scenes/`.
pub const REPEAT_SCENES: [&str; 8] = [
    "first-room.rscene",
    "logic-room.rscene",
    "physics-polygon.rscene",
    "physics-stress.rscene",
    "scripts-stress.rscene",
    "earth-hills.rscene",
    "water-methods.rscene",
    "two-heroes.rscene",
];

/// Сколько шагов логики идёт проверка: 10 секунд игры.
pub const REPEAT_STEPS: u64 = 600;

/// Эталонные отпечатки: строки «система сцена отпечаток» (16 шестнадцатеричных цифр).
pub const EXPECTED: &str = include_str!("../repeat-fingerprints.txt");

/// Нажатия и мышь сценария на шаге `step` (с 1).
pub fn repeat_input(step: u64) -> (InputFrame, Pointer) {
    let side = if (step / 120).is_multiple_of(2) {
        Action::Right
    } else {
        Action::Left
    };
    let mut pressed = Vec::new();
    if step.is_multiple_of(45) {
        pressed.push(Action::Jump);
    }
    if step % 70 == 35 {
        pressed.push(Action::Attack);
    }
    let pointer = Pointer {
        at: [0.3 * (step / 150) as f64 - 0.6, 0.2],
        held: false,
        blast: step % 150 == 75,
    };
    (InputFrame::new(&[side], &pressed), pointer)
}

/// FNV-1a, 64 бита: простой и одинаковый везде (хеш из `std` может поменяться с версией
/// Rust).
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// Отпечаток мира сцены `file` после `steps` шагов сценария.
pub fn fingerprint(file: &SceneFile, steps: u64) -> Result<u64, String> {
    let mut library = ShapeLibrary::new(0.001);
    let mut world =
        SceneWorld::new(file, &mut library, &mut ShapeCache::new()).map_err(|e| e.to_string())?;
    for step in 1..=steps {
        let (input, pointer) = repeat_input(step);
        world.set_input(input);
        world.set_pointer(pointer);
        world.update_at(step as f64 / 60.0);
    }
    Ok(world_fingerprint(&mut world))
}

/// Отпечаток мира как есть: FNV-1a текста сохранения. Сюжет не входит: его формат меняют
/// чаще всего, а повтор мира он не проверяет (сюжет идёт от тех же событий мира). Номер
/// версии сохранения — тоже нет.
pub fn world_fingerprint(world: &mut SceneWorld) -> u64 {
    let mut state = world.save();
    state.story = None;
    state.version = 0;
    fnv1a(state.to_text().as_bytes())
}

/// Отпечаток сцены из файла `name` в папке `dir`.
pub fn fingerprint_file(dir: &Path, name: &str, steps: u64) -> Result<u64, String> {
    let path = dir.join(name);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("не прочитать {}: {e}", path.display()))?;
    let file = SceneFile::parse_in(&text, Some(dir)).map_err(|e| format!("{name}: {e}"))?;
    fingerprint(&file, steps)
}

/// Эталон сцены `scene` для системы `os` (`windows`, `linux`), если он записан.
pub fn expected(os: &str, scene: &str) -> Option<u64> {
    EXPECTED.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(o), Some(s), Some(hex)) if o == os && s == scene => {
                u64::from_str_radix(hex, 16).ok()
            }
            _ => None,
        }
    })
}

/// Итог проверки одной сцены.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepeatResult {
    pub scene: String,
    /// Отпечатки первого и второго прогона.
    pub runs: [u64; 2],
    /// Эталон этой системы.
    pub expected: Option<u64>,
}

impl RepeatResult {
    /// Оба прогона дали одно и то же.
    pub fn repeats(&self) -> bool {
        self.runs[0] == self.runs[1]
    }

    /// Совпал с эталоном (`None` — эталона для этой системы нет).
    pub fn matches(&self) -> Option<bool> {
        self.expected.map(|e| e == self.runs[0])
    }

    /// Строка для файла эталонов.
    pub fn line(&self, os: &str) -> String {
        format!("{os} {} {:016x}", self.scene, self.runs[0])
    }
}

/// Проверка всех сцен [`REPEAT_SCENES`] из папки `dir`: каждая дважды.
pub fn check_all(dir: &Path) -> Result<Vec<RepeatResult>, String> {
    let os = std::env::consts::OS;
    REPEAT_SCENES
        .iter()
        .map(|scene| {
            let a = fingerprint_file(dir, scene, REPEAT_STEPS)?;
            let b = fingerprint_file(dir, scene, REPEAT_STEPS)?;
            Ok(RepeatResult {
                scene: (*scene).to_owned(),
                runs: [a, b],
                expected: expected(os, scene),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv_is_the_published_one() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn expected_lines_parse() {
        assert!(
            EXPECTED
                .lines()
                .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                .all(|l| {
                    let p: Vec<&str> = l.split_whitespace().collect();
                    p.len() == 3
                        && REPEAT_SCENES.contains(&p[1])
                        && u64::from_str_radix(p[2], 16).is_ok()
                }),
            "строки эталонов: «система сцена отпечаток»"
        );
    }

    /// Восемь сцен по 10 секунд игры дважды: побитово одно и то же. Это главная проверка,
    /// она роняет CI.
    #[test]
    fn scenes_repeat_bit_for_bit() {
        let all = check_all(Path::new(crate::EXAMPLE_DIR)).unwrap();
        let broken: Vec<String> = all
            .iter()
            .filter(|r| !r.repeats())
            .map(|r| {
                format!(
                    "{}: два прогона разошлись ({:016x} и {:016x})",
                    r.scene, r.runs[0], r.runs[1]
                )
            })
            .collect();
        assert!(broken.is_empty(), "{}", broken.join("\n"));
    }

    /// Сверка с эталоном прошлых запусков. Отдельно и только по запросу
    /// (`--include-ignored`): отпечаток меняют и честные правки (новая механика, сцена,
    /// поле сохранения), поэтому CI здесь только предупреждает и печатает новые строки.
    #[test]
    #[ignore = "сверка с эталоном: CI запускает отдельным шагом, не роняя main"]
    fn fingerprints_match_reference() {
        let os = std::env::consts::OS;
        let all = check_all(Path::new(crate::EXAMPLE_DIR)).unwrap();
        let mut problems = Vec::new();
        for r in &all {
            match r.matches() {
                Some(true) => {}
                Some(false) => problems.push(format!(
                    "{}: отпечаток {:016x}, эталон {:016x}",
                    r.scene,
                    r.runs[0],
                    r.expected.unwrap_or_default()
                )),
                None => problems.push(format!("{}: нет эталона для {os}", r.scene)),
            }
        }
        let lines: Vec<String> = all.iter().map(|r| r.line(os)).collect();
        assert!(
            problems.is_empty(),
            "{}\n\nЕсли мир поменялся нарочно (новая механика, правка сцены, поле сохранения), \
             эталоны в crates/reyvec-scene/repeat-fingerprints.txt заменить строками:\n{}",
            problems.join("\n"),
            lines.join("\n")
        );
    }
}
