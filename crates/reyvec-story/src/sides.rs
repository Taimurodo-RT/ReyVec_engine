//! Разговор при разных состояниях (Сц.7, `docs/roadmap/posle-fabriki.md`): один диалог
//! проигрывается дважды с разными значениями переменных, ответы рядом. Так видно, что
//! кузнец говорит при доверии 10 и при доверии 90, не проходя игру дважды.
//!
//! Проигрыватель тот же, что в игре ([`Story::step`]); варианты ответа выбираются по
//! списку номеров, а когда он кончился — первый видимый.

use crate::Story;
use crate::format::Value;
use crate::play::Step;

/// Не больше стольких шагов: разговор по кругу не держит проигрыватель вечно.
const MAX_STEPS: usize = 300;

/// `имя=значение` в значение переменной по её типу в начале игры: да/нет, число, текст.
pub fn parse_set(story: &Story, text: &str) -> Result<(String, Value), String> {
    let (var, raw) = text
        .split_once('=')
        .ok_or(format!("«{text}»: нужно имя=значение"))?;
    let var = var.trim();
    let raw = raw.trim();
    let start = story
        .vars
        .get(var)
        .ok_or(format!("нет переменной «{var}» в story/vars.rvars"))?;
    let bad = || format!("«{var}»: «{raw}» не {}", start.kind());
    let value = match start {
        Value::Bool(_) => match raw.to_lowercase().as_str() {
            "да" | "true" | "1" | "вкл" => Value::Bool(true),
            "нет" | "false" | "0" | "выкл" => Value::Bool(false),
            _ => return Err(bad()),
        },
        Value::Int(_) => Value::Int(raw.parse().map_err(|_| bad())?),
        Value::Float(_) => Value::Float(raw.replace(',', ".").parse().map_err(|_| bad())?),
        Value::Text(_) => Value::Text(raw.to_owned()),
    };
    Ok((var.to_owned(), value))
}

/// Проиграть диалог с переменными `sets`; `picks` — номера вариантов (с 1) по порядку
/// развилок. Ответ — строки: реплики, варианты и что выбрано, события, в конце — что
/// разговор поменял.
pub fn play(
    story: &mut Story,
    dialog: &str,
    sets: &[(String, Value)],
    picks: &[usize],
) -> Result<Vec<String>, String> {
    let mut state = story.new_state();
    for (var, value) in sets {
        state.vars.insert(var.clone(), value.clone());
    }
    let before = state.vars.clone();
    let mut talk = story.talk(dialog)?;
    let mut out = Vec::new();
    let mut picks = picks.iter();
    for _ in 0..MAX_STEPS {
        match story.step(&mut talk, &mut state) {
            Step::Line(shown) => {
                out.push(format!("{}: {}", shown.name, shown.text));
                if !shown.choices.is_empty() {
                    let n = picks
                        .next()
                        .copied()
                        .filter(|n| (1..=shown.choices.len()).contains(n))
                        .unwrap_or(1);
                    for (i, c) in shown.choices.iter().enumerate() {
                        let mark = if i + 1 == n { "→" } else { " " };
                        out.push(format!("  {mark} {}) {}", i + 1, c.text));
                    }
                    talk.choose(n - 1, &mut state);
                }
            }
            Step::Event { name, .. } => out.push(format!("(событие {name})")),
            Step::Run { func, .. } => out.push(format!("(скрипт {func})")),
            Step::Wait { .. } => {}
            Step::Play { scene } => {
                out.push(format!(
                    "(игровая вставка {scene}: дальше разговор ведёт игра)"
                ));
                break;
            }
            Step::End => break,
        }
    }
    if let Some(e) = &talk.error {
        out.push(format!("Ошибка: {e}"));
    }
    for (var, now) in &state.vars {
        if before.get(var) != Some(now) {
            let was = before
                .get(var)
                .map(crate::traces::shown)
                .unwrap_or_default();
            out.push(format!(
                "Поменял: {var} {was} → {}",
                crate::traces::shown(now)
            ));
        }
    }
    Ok(out)
}

/// Две записи разговора столбцами; строки, которые отличаются, помечены `≠`.
pub fn side_by_side(a: &[String], b: &[String], width: usize) -> String {
    let cut = |s: &str| -> String {
        let n = s.chars().count();
        if n <= width {
            format!("{s}{}", " ".repeat(width - n))
        } else {
            let mut t: String = s.chars().take(width.saturating_sub(1)).collect();
            t.push('…');
            t
        }
    };
    let rows = a.len().max(b.len());
    (0..rows)
        .map(|i| {
            let l = a.get(i).map_or("", String::as_str);
            let r = b.get(i).map_or("", String::as_str);
            let mark = if l == r { " " } else { "≠" };
            format!("{} {mark} {}", cut(l), r)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARS: &str = r#"(format: "reyvec-story-vars", version: 1, vars: {"doverie": 0})"#;
    const SMITH: &str = r#"(format: "reyvec-character", id: "kuznec", name: "Кузнец")"#;
    const TALK: &str = r#"(
        format: "reyvec-dialog",
        id: "kuznec.zakaz",
        nodes: [
            Check(id: "v", when: "doverie >= 50", yes: "drug", no: "chuzhoy"),
            Line(id: "drug", who: "kuznec", text: "Для тебя скую лучший меч.", choices: [
                (text: "Спасибо", next: "konec"),
                (text: "Не надо", next: "konec"),
            ]),
            Line(id: "chuzhoy", who: "kuznec", text: "Чужим не кую.", next: "konec"),
            End(id: "konec"),
        ],
    )"#;

    fn story() -> Story {
        let (s, problems) = Story::from_texts(&[
            ("vars.rvars", VARS),
            ("characters/kuznec.rchar", SMITH),
            ("dialogs/kuznec.zakaz.rdlg", TALK),
        ]);
        assert!(problems.is_empty(), "{problems:?}");
        s
    }

    /// Доверие 10 и 90: разные ответы кузнеца, рядом и с пометкой; второй вариант
    /// выбирается по номеру.
    #[test]
    fn one_talk_with_two_states() {
        let mut s = story();
        let low = parse_set(&s, "doverie=10").unwrap();
        let high = parse_set(&s, "doverie=90").unwrap();
        assert!(parse_set(&s, "doverie=много").is_err());
        assert!(parse_set(&s, "netu=1").is_err());
        let a = play(&mut s, "kuznec.zakaz", &[low], &[]).unwrap();
        let b = play(&mut s, "kuznec.zakaz", &[high], &[2]).unwrap();
        assert_eq!(a, ["Кузнец: Чужим не кую."]);
        assert_eq!(b[0], "Кузнец: Для тебя скую лучший меч.");
        assert!(b.iter().any(|l| l.contains("→ 2) Не надо")), "{b:?}");
        let both = side_by_side(&a, &b, 30);
        assert!(both.starts_with("Кузнец: Чужим не кую."), "{both}");
        assert!(both.contains('≠'), "{both}");
        assert!(play(&mut s, "netu", &[], &[]).is_err());
    }
}
