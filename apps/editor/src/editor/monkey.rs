//! «Бот-хулиган»: редактор без окна, по которому тысячи раз щёлкают как попало.
//!
//! Странные сочетания инструментов (открыл экран, ушёл в «Сюжет», нажал Ctrl+Z, вернулся,
//! удалил…) руками не перебрать. Бот на копии проекта примера случайно (но повторимо: от
//! зерна) жмёт кнопки, переключает вкладки, тащит мышью, печатает и жмёт клавиши. Тест
//! падает, если редактор где-то паникует: в сообщении зерно и последние шаги — по ним
//! случай повторяется и становится обычным тестом.
//!
//! Шагов по умолчанию немного (CI), больше — `REYVEC_MONKEY_STEPS=20000`, другие зёрна —
//! `REYVEC_MONKEY_SEEDS=1,2,3`.

use std::path::{Path, PathBuf};

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, pos2};

use super::layout::WORKSPACES;
use super::mouse_build::Bot;

/// Надписи, на которые бот не жмёт: окно проектов (уводит из проекта-копии), ключ и
/// машинный перевод (сеть), выход и окно.
const SKIP: [&str; 8] = [
    "Проекты",
    "ключ",
    "Перевести",
    "Выход",
    "Закрыть редактор",
    "Свернуть",
    "Развернуть",
    "программой",
];

/// Простой повторимый генератор (xorshift).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// Копия проекта примера (сцены, ассеты, экраны, сюжет, данные) во временной папке.
fn copy_project(to: &Path) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for dir in ["scenes", "assets", "ui", "story", "data"] {
        copy_dir(&root.join(dir), &to.join(dir));
    }
}

fn copy_dir(from: &Path, to: &Path) {
    let _ = std::fs::create_dir_all(to);
    let Ok(read) = std::fs::read_dir(from) else {
        return;
    };
    for e in read.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            let _ = std::fs::copy(&p, to.join(e.file_name()));
        }
    }
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// Один случайный шаг; ответ — что сделано (для отчёта).
fn step(bot: &mut Bot, dice: &mut Dice) -> String {
    let targets: Vec<_> = bot
        .widgets
        .iter()
        .filter(|w| !w.disabled && !w.label.is_empty())
        .filter(|w| !SKIP.iter().any(|s| w.label.contains(s)))
        .filter(|w| w.rect.width() > 1.0 && w.rect.height() > 1.0)
        .filter(|w| {
            !matches!(
                w.role,
                Role::Label | Role::TextRun | Role::Image | Role::GenericContainer
            )
        })
        .cloned()
        .collect();
    match dice.below(12) {
        0..=5 if !targets.is_empty() => {
            let w = &targets[dice.below(targets.len())];
            bot.click_at(w.rect.center());
            format!("щёлкнул «{}» ({:?})", w.label, w.role)
        }
        6 => {
            let ws = WORKSPACES[dice.below(WORKSPACES.len())].name;
            if bot.all(ws).is_empty() {
                return "вкладки не видно".into();
            }
            bot.click(ws);
            format!("вкладка «{ws}»")
        }
        7 => {
            let keys = [
                (Key::Z, Modifiers::COMMAND, "Ctrl+Z"),
                (Key::Y, Modifiers::COMMAND, "Ctrl+Y"),
                (Key::D, Modifiers::COMMAND, "Ctrl+D"),
                (Key::S, Modifiers::COMMAND, "Ctrl+S"),
                (Key::Delete, Modifiers::NONE, "Delete"),
                (Key::Escape, Modifiers::NONE, "Esc"),
                (Key::Enter, Modifiers::NONE, "Enter"),
                (Key::Tab, Modifiers::NONE, "Tab"),
                (Key::F2, Modifiers::NONE, "F2"),
            ];
            let (k, m, name) = keys[dice.below(keys.len())];
            bot.frame(vec![key(k, m)]);
            bot.settle();
            format!("клавиша {name}")
        }
        8 if !targets.is_empty() => {
            let w = &targets[dice.below(targets.len())];
            let from = w.rect.center();
            let to = pos2(dice.below(1600) as f32, dice.below(1200) as f32);
            bot.drag(from, to);
            format!("тащил «{}» в {to:?}", w.label)
        }
        9 => {
            let texts = ["а", "1", "-5", "Привет", "", "{", "0.5"];
            let t = texts[dice.below(texts.len())];
            bot.frame(vec![Event::Text(t.to_owned())]);
            bot.settle();
            format!("напечатал «{t}»")
        }
        10 => {
            let at = pos2(dice.below(1600) as f32, dice.below(1200) as f32);
            bot.frame(vec![Event::PointerMoved(at)]);
            for pressed in [true, false] {
                bot.frame(vec![Event::PointerButton {
                    pos: at,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            bot.settle();
            format!("правая кнопка в {at:?}")
        }
        _ => {
            let at = pos2(dice.below(1600) as f32, dice.below(1200) as f32);
            bot.click_at(at);
            format!("щелчок в {at:?}")
        }
    }
}

fn run(seed: u64, steps: usize) {
    let dir = std::env::temp_dir().join(format!("reyvec-monkey-{}-{seed}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    copy_project(&dir);
    let scene: PathBuf = dir.join("scenes/first-room.rscene");
    let text = std::fs::read_to_string(&scene).expect("сцена примера");
    let mut bot = Bot::new(&dir, scene, text);
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut done: Vec<String> = Vec::new();
    for n in 0..steps {
        let res =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| step(&mut bot, &mut dice)));
        match res {
            Ok(what) => done.push(format!("{n}: [{}] {what}", bot.ui.workspace_name())),
            Err(e) => {
                let tail = done[done.len().saturating_sub(25)..].join("\n");
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                panic!(
                    "Бот-хулиган сломал редактор: зерно {seed}, шаг {n}.\n{msg}\n\
                     Последние шаги:\n{tail}"
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn env_list(name: &str, default: &[u64]) -> Vec<u64> {
    std::env::var(name)
        .ok()
        .map(|v| v.split(',').filter_map(|s| s.trim().parse().ok()).collect())
        .unwrap_or_else(|| default.to_vec())
}

#[test]
fn monkey_cannot_break_the_editor() {
    let steps = env_list("REYVEC_MONKEY_STEPS", &[300])[0] as usize;
    for seed in env_list("REYVEC_MONKEY_SEEDS", &[1, 2]) {
        run(seed, steps);
    }
}
