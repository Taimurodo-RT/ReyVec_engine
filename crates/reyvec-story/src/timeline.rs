//! Шкала времени мира (Сц.2, `docs/roadmap/posle-fabriki.md`), первый шаг — сутки мира
//! из распорядков персонажей (Сю.12): по часам, кто куда пошёл и чем занят, кто с кем
//! оказался в одном месте и может поговорить (`chats`), какие сцены идут в этом месте
//! (`place` диалога). Отдельного файла событий нет: шкала собирается из того, что
//! автор уже написал.

use crate::Story;
use crate::life::routine_at;

/// Что происходит в час `hour`.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    /// Час игры, 0–24.
    pub hour: f64,
    pub text: String,
}

fn place_name(story: &Story, id: &str) -> String {
    story
        .locations
        .get(id)
        .map_or_else(|| id.to_owned(), |l| l.name.clone())
}

/// `7.5` → `7:30`.
pub fn clock(hour: f64) -> String {
    let m = (hour * 60.0).round() as i64;
    format!("{}:{:02}", (m / 60).rem_euclid(24), m.rem_euclid(60))
}

/// Сутки мира: по часам, по порядку.
pub fn day(story: &Story) -> Vec<Moment> {
    let mut out = Vec::new();
    // Часы, когда кто-то меняет место или дело.
    let mut hours: Vec<f64> = story
        .characters
        .values()
        .flat_map(|c| c.day.iter().map(|r| r.from))
        .collect();
    hours.sort_by(f64::total_cmp);
    hours.dedup();
    for &h in &hours {
        for c in story.characters.values() {
            for r in c.day.iter().filter(|r| r.from == h) {
                let doing = if r.doing.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", r.doing)
                };
                out.push(Moment {
                    hour: h,
                    text: format!("{} → {}{doing}", c.name, place_name(story, &r.place)),
                });
            }
        }
        // Кто вместе с этого часа: пары, у которых есть разговор.
        for c in story.characters.values() {
            let Some(here) = routine_at(&c.day, h) else {
                continue;
            };
            for chat in &c.chats {
                let Some(other) = story.characters.get(&chat.with) else {
                    continue;
                };
                let Some(there) = routine_at(&other.day, h) else {
                    continue;
                };
                let met_before = hours.iter().copied().rfind(|&p| p < h).is_some_and(|p| {
                    routine_at(&c.day, p).map(|r| &r.place)
                        == routine_at(&other.day, p).map(|r| &r.place)
                        && routine_at(&c.day, p).map(|r| &r.place) == Some(&here.place)
                });
                if here.place == there.place && !met_before {
                    let when = if chat.when.is_empty() {
                        String::new()
                    } else {
                        format!(", если {}", chat.when)
                    };
                    out.push(Moment {
                        hour: h,
                        text: format!(
                            "{} и {} вместе в месте «{}»: могут поговорить ({}{when})",
                            c.name,
                            other.name,
                            place_name(story, &here.place),
                            chat.dialog
                        ),
                    });
                }
            }
        }
    }
    out
}

/// Какие сцены идут в каждом месте и кто там бывает по распорядку: место → строки.
pub fn places(story: &Story) -> Vec<String> {
    let mut out = Vec::new();
    for (id, l) in &story.locations {
        let scenes: Vec<String> = story
            .dialogs
            .values()
            .filter(|d| d.place == *id)
            .map(|d| {
                if d.title.is_empty() {
                    d.id.clone()
                } else {
                    d.title.clone()
                }
            })
            .collect();
        let mut visits = Vec::new();
        for c in story.characters.values() {
            let mut list: Vec<&crate::life::Routine> = c.day.iter().collect();
            list.sort_by(|a, b| a.from.total_cmp(&b.from));
            for (i, r) in list.iter().enumerate() {
                if r.place != *id {
                    continue;
                }
                let till = list.get(i + 1).or(list.first()).map_or(r.from, |n| n.from);
                visits.push(format!("{} {}–{}", c.name, clock(r.from), clock(till)));
            }
        }
        let mut line = format!("{}:", l.name);
        if !visits.is_empty() {
            line.push_str(&format!(" бывают {}", visits.join(", ")));
        }
        if !scenes.is_empty() {
            line.push_str(&format!("; сцены: {}", scenes.join(", ")));
        }
        if visits.is_empty() && scenes.is_empty() {
            line.push_str(" никто не бывает, сцен нет");
        }
        out.push(line);
    }
    out
}

/// Всё текстом: сутки по часам, потом места.
pub fn report(story: &Story) -> String {
    let moments = day(story);
    let mut out = Vec::new();
    if moments.is_empty() {
        out.push("У персонажей нет распорядка дня (поле day): сутки пустые.".to_owned());
    } else {
        out.push("Сутки мира:".to_owned());
        let mut last = None;
        for m in &moments {
            if last != Some(m.hour) {
                out.push(clock(m.hour));
                last = Some(m.hour);
            }
            out.push(format!("  {}", m.text));
        }
    }
    let p = places(story);
    if !p.is_empty() {
        out.push("Места:".to_owned());
        out.extend(p.into_iter().map(|l| format!("  {l}")));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Встроенный сюжет: кузнец в 6 идёт в кузню, в 12 обедать; кузнец и Петька вместе
    /// в кузне и могут поговорить; у кузни видно, кто когда бывает.
    #[test]
    fn the_builtin_day_has_moves_and_meetings() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../story"));
        let (story, _) = Story::load_dir(dir);
        let text = report(&story);
        assert!(
            text.contains("6:00\n  Кузнец Борис → Кузня (rabotaet)"),
            "{text}"
        );
        assert!(text.contains("могут поговорить (kuznec.uchenik"), "{text}");
        assert!(text.contains("Кузнец Борис 6:00–12:00"), "{text}");
        assert_eq!(clock(7.5), "7:30");
        assert_eq!(clock(24.0), "0:00");
    }
}
