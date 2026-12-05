//! «Отладчик экрана» (И.11г): что в открытом экране, скорее всего, сломано или забыто.
//!
//! Проверки идут по дереву блоков [`UiScreen`] и тому, что о файле знает редактор:
//! - ошибка разбора файла и ошибка пересчёта по данным игры;
//! - кнопка без действия (кроме выключенной `.disabled()`) и кнопка, которая только
//!   пишет в консоль;
//! - функция кнопки, которой нет в скриптах `.luau` рядом с экраном;
//! - тексты, которые не влезли в своё место;
//! - блок за краем окна игры (когда экран уже доехал до места);
//! - ключи языка, которых нет в других языках.
//!
//! Это подсказки, а не приговор: функцию может дать игра, блок за краем может въезжать
//! анимацией.

use reyvec_ui::UiScreen;
use reyvec_ui::model::{COMMANDS, Element, Kind};

/// Насколько серьёзно.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    /// Экран не работает или работает не так.
    Error,
    /// Стоит посмотреть.
    Warn,
}

/// Найденная проблема: что не так и у какого блока (путь в дереве текущего экрана).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Problem {
    pub level: Level,
    pub text: String,
    pub path: Option<Vec<usize>>,
}

/// Что о файле знает редактор, кроме самого экрана.
pub(crate) struct Facts<'a> {
    /// Ошибка разбора файла.
    pub error: Option<&'a str>,
    /// Функции из скриптов `.luau` рядом с экраном; `None` — скриптов рядом нет.
    pub functions: Option<&'a [String]>,
    /// Пробелы в переводах ([`reyvec_ui::Texts::gaps`]).
    pub gaps: &'a [String],
    /// Размер окна, под который экран разложен в последний раз, и стоит ли он на
    /// месте (анимации появления закончились).
    pub size: Option<[f32; 2]>,
    pub settled: bool,
}

/// Все проблемы: сначала ошибки, потом предупреждения, внутри — по порядку в дереве.
pub(crate) fn check(screen: Option<&UiScreen>, facts: &Facts<'_>) -> Vec<Problem> {
    let mut out = Vec::new();
    if let Some(e) = facts.error {
        out.push(Problem {
            level: Level::Error,
            text: format!("Файл не разобрать: {e}"),
            path: None,
        });
    }
    let Some(screen) = screen else {
        return out;
    };
    if let Some(e) = screen.problem() {
        out.push(Problem {
            level: Level::Error,
            text: format!("Данные игры: {e}"),
            path: None,
        });
    }
    if let Some(root) = screen.root() {
        let mut path = Vec::new();
        for (i, child) in root.children.iter().enumerate() {
            path.push(i);
            walk(child, &mut path, screen, facts, &mut out);
            path.pop();
        }
    }
    for t in screen.overflowing() {
        out.push(Problem {
            level: Level::Warn,
            text: format!("Текст не влезает в своё место: «{t}»"),
            path: None,
        });
    }
    for g in facts.gaps {
        out.push(Problem {
            level: Level::Warn,
            text: format!("Перевод: {g}"),
            path: None,
        });
    }
    out.sort_by_key(|p| p.level);
    out
}

fn walk(
    el: &Element,
    path: &mut Vec<usize>,
    screen: &UiScreen,
    facts: &Facts<'_>,
    out: &mut Vec<Problem>,
) {
    let who = || {
        let text = screen.text_inside(path).unwrap_or_default();
        if text.is_empty() {
            el.type_name.clone()
        } else {
            format!("{} «{}»", el.type_name, short(&text))
        }
    };
    let button = el.type_name == "Button";
    if button && !el.disabled && el.actions.is_empty() && el.drop.is_none() {
        out.push(Problem {
            level: Level::Warn,
            text: format!("{}: кнопка ничего не делает — нет действия в {{ }}", who()),
            path: Some(path.clone()),
        });
    }
    if button && !el.actions.is_empty() && el.actions.iter().all(|a| a.name == "log") {
        out.push(Problem {
            level: Level::Warn,
            text: format!("{}: кнопка только пишет в консоль", who()),
            path: Some(path.clone()),
        });
    }
    // Переход на экран, которого нет, движок не пропускает ещё при разборе файла.
    for a in el.actions.iter().chain(el.drop.iter()) {
        if COMMANDS.iter().any(|(c, ..)| *c == a.name) {
            continue;
        }
        let near = match facts.functions {
            Some(f) if f.contains(&a.name) => continue,
            Some(_) => "её нет в скриптах .luau рядом с экраном",
            None => "рядом с экраном нет скриптов .luau",
        };
        out.push(Problem {
            level: Level::Warn,
            text: format!(
                "{}: функция {}() — {near}; её должна дать игра, иначе кнопка не сработает",
                who(),
                a.name
            ),
            path: Some(path.clone()),
        });
    }
    if facts.settled
        && let Some(size) = facts.size
        && let Some(r) = screen.block_rect(path)
    {
        let out_of = r[0] < -2.0 || r[1] < -2.0 || r[2] > size[0] + 2.0 || r[3] > size[1] + 2.0;
        let empty = r[2] - r[0] < 1.0 || r[3] - r[1] < 1.0;
        if out_of && !empty {
            out.push(Problem {
                level: Level::Warn,
                text: format!("{}: выходит за край окна игры", who()),
                path: Some(path.clone()),
            });
        }
    }
    // Внутри прокрутки блоки и должны уходить за край; внутри кнопки — её надпись.
    if matches!(el.kind, Kind::Scroll) || button {
        return;
    }
    for (i, child) in el.children.iter().enumerate() {
        path.push(i);
        walk(child, path, screen, facts, out);
        path.pop();
    }
}

/// Начало длинного текста.
fn short(text: &str) -> String {
    let t: String = text.chars().take(24).collect();
    if t.len() < text.len() {
        format!("{t}…")
    } else {
        t
    }
}

/// Имена функций Luau в тексте скрипта: `function имя(`, `local function имя(`,
/// `имя = function(`.
pub(crate) fn luau_functions(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let l = line.trim_start();
        let l = l.strip_prefix("local ").unwrap_or(l);
        let name = if let Some(rest) = l.strip_prefix("function ") {
            rest.split('(').next()
        } else if let Some((left, right)) = l.split_once('=') {
            right
                .trim_start()
                .starts_with("function")
                .then_some(left.trim())
        } else {
            None
        };
        if let Some(n) = name.map(str::trim)
            && !n.is_empty()
            && n.chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
        {
            // `M.имя` — функция модуля: кнопка зовёт её по последнему имени.
            out.push(n.rsplit('.').next().unwrap_or(n).to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(functions: Option<&'a [String]>) -> Facts<'a> {
        Facts {
            error: None,
            functions,
            gaps: &[],
            size: None,
            settled: false,
        }
    }

    #[test]
    fn finds_dead_buttons_and_missing_functions() {
        let src = "screen Main {\n    Column {\n        Button(\"Пусто\")\n        Button(\"Лог\") { log(\"x\") }\n        Button(\"Сюда\") { open(Other) }\n        Button(\"Своя\") { start() }\n        Button(\"Нет\") { missing() }\n        Button(\"Выкл\").disabled()\n    }\n}\nscreen Other {\n}\n";
        let s = UiScreen::parse(src).unwrap();
        let funcs = luau_functions("local x = 1\nfunction start()\nend\nM.go = function() end\n");
        assert_eq!(funcs, ["start", "go"]);
        let found = check(Some(&s), &facts(Some(&funcs)));
        let texts: Vec<&str> = found.iter().map(|p| p.text.as_str()).collect();
        let has = |what: &str| texts.iter().any(|t| t.contains(what));
        assert!(has("«Пусто»: кнопка ничего не делает"), "{texts:#?}");
        assert!(has("«Лог»: кнопка только пишет в консоль"), "{texts:#?}");
        assert!(!has("open(Other)"), "{texts:#?}");
        assert!(!has("start()"), "{texts:#?}");
        assert!(has("функция missing() — её нет в скриптах"), "{texts:#?}");
        assert!(!has("Выкл"), "выключенная кнопка без действия — не ошибка");
        // Ошибка разбора файла — первой.
        let broken = Facts {
            error: Some("строка 1: что-то не так"),
            ..facts(Some(&funcs))
        };
        assert_eq!(check(Some(&s), &broken)[0].level, Level::Error);
        assert_eq!(
            found
                .iter()
                .find(|p| p.text.contains("Пусто"))
                .unwrap()
                .path,
            Some(vec![0, 0])
        );
        // Скриптов рядом нет: функция — только предупреждение.
        let found = check(Some(&s), &facts(None));
        assert!(
            found
                .iter()
                .any(|p| p.text.contains("missing() — рядом с экраном нет скриптов"))
        );
    }

    #[test]
    fn engine_demo_screens_have_no_errors() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let funcs = luau_functions(&std::fs::read_to_string(dir.join("demo.luau")).unwrap());
        for file in ["demo.rui", "pause.rui", "hud.rui"] {
            let s = UiScreen::load(&dir, file).unwrap();
            let errors: Vec<Problem> = check(Some(&s), &facts(Some(&funcs)))
                .into_iter()
                .filter(|p| p.level == Level::Error)
                .collect();
            assert!(errors.is_empty(), "{file}: {errors:#?}");
        }
    }
}
