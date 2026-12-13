//! Печать реплики по буквам (ТК.6): когда какая буква появляется. Теги печати как в
//! Ren'Py: `{w}` — ждать нажатия, `{w=0.5}` — полсекунды, `{p}` / `{p=0.5}` — то же и
//! с новой строки, `{nw}` — в конце не ждать игрока, `{fast}` — всё до него сразу,
//! `{cps=20}…{/cps}` — своя скорость куска, `{cps=*2}` — вдвое быстрее. Остальные теги
//! разметки букв не дают; `{{` — одна скобка.
//!
//! Буквы считаются так же, как их раскладывает `reyvec_text::markup`: каждая буква
//! строки без тегов, `{p}` — перенос строки, тоже буква. Реплика делится нажатиями
//! `{w}` / `{p}` на отрезки; в каждом отрезке время идёт заново.

/// Когда появляется каждая буква реплики.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timeline {
    /// По букве: номер отрезка и секунды от его начала.
    letters: Vec<(usize, f32)>,
    /// По отрезку: когда он допечатан (с паузами `{w=…}` в конце).
    ends: Vec<f32>,
    /// `{nw}`: допечатав, не ждать игрока.
    pub no_wait: bool,
}

/// Запас на сложение дробей: буква на границе кадра не пропадает.
const EPS: f32 = 1e-4;

impl Timeline {
    /// Расписание для реплики `text` при скорости `speed` букв в секунду (0 — буквы
    /// сразу, но `{w}` и паузы остаются).
    pub fn new(text: &str, speed: f32) -> Timeline {
        let mut out = Timeline::default();
        let (mut seg, mut t) = (0usize, 0.0f32);
        let mut cps: Vec<f32> = Vec::new();
        let step = |cps: &[f32]| {
            let now = cps.last().copied().unwrap_or(speed);
            if now > 0.0 && speed > 0.0 {
                1.0 / now
            } else {
                0.0
            }
        };
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let tag = (c == '{' && !rest.starts_with("{{"))
                .then(|| rest.find('}'))
                .flatten();
            let Some(end) = tag else {
                // Буква (или `{{`, или `{` без пары — так его покажет и раскладка).
                t += step(&cps);
                out.letters.push((seg, t));
                rest = &rest[if rest.starts_with("{{") {
                    2
                } else {
                    c.len_utf8()
                }..];
                continue;
            };
            let body = rest[1..end].trim();
            rest = &rest[end + 1..];
            // Фуригана (ТК.9) появляется вместе со словом: её буквы не печатаются.
            if body == "rt" {
                rest = rest
                    .find("{/rt}")
                    .map_or("", |j| &rest[j + "{/rt}".len()..]);
                continue;
            }
            let (name, value) = match body.split_once('=') {
                Some((n, v)) => (n.trim(), Some(v.trim())),
                None => (body, None),
            };
            let secs = value
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|s| *s >= 0.0);
            match name {
                "w" | "p" => {
                    match secs {
                        Some(s) => t += s,
                        None => {
                            out.ends.push(t);
                            seg += 1;
                            t = 0.0;
                        }
                    }
                    if name == "p" {
                        // Перенос строки появляется сразу за паузой.
                        out.letters.push((seg, t));
                    }
                }
                "nw" => out.no_wait = true,
                "fast" => {
                    for l in &mut out.letters {
                        *l = (0, 0.0);
                    }
                    out.ends.clear();
                    (seg, t) = (0, 0.0);
                }
                "cps" => {
                    let base = cps.last().copied().unwrap_or(speed);
                    let v = value.unwrap_or("");
                    let new = match v.strip_prefix('*') {
                        Some(k) => k.parse::<f32>().ok().map(|k| base * k),
                        None => v.parse::<f32>().ok(),
                    };
                    cps.push(new.filter(|n| *n > 0.0).unwrap_or(base));
                }
                "/cps" => {
                    cps.pop();
                }
                _ => {}
            }
        }
        out.ends.push(t);
        out
    }

    /// Букв в реплике.
    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// Номер последнего отрезка.
    pub fn last(&self) -> usize {
        self.ends.len().saturating_sub(1)
    }

    /// Когда допечатан отрезок `seg`.
    pub fn end_of(&self, seg: usize) -> f32 {
        self.ends.get(seg).copied().unwrap_or(0.0)
    }

    /// Сколько букв видно в отрезке `seg` через `time` секунд от его начала.
    pub fn shown(&self, seg: usize, time: f32) -> usize {
        self.letters
            .partition_point(|&(s, t)| s < seg || (s == seg && t <= time + EPS))
    }
}

/// Начало реплики с `n` буквами: теги внутри целиком, теги прямо за ними — тоже
/// (печать не показывает половину тега, а `{w}` за последней буквой уже пройден).
pub fn prefix(text: &str, n: usize) -> &str {
    let (mut shown, mut at) = (0, 0);
    while let Some((letters, len)) = next_piece(&text[at..]) {
        if letters > 0 && shown + letters > n {
            break;
        }
        shown += letters;
        at += len;
    }
    &text[..at]
}

/// Следующий кусок: сколько в нём букв (тег — 0, `{p}` — 1) и его длина в байтах.
fn next_piece(rest: &str) -> Option<(usize, usize)> {
    let c = rest.chars().next()?;
    if c != '{' {
        return Some((1, c.len_utf8()));
    }
    if rest.starts_with("{{") {
        return Some((1, 2));
    }
    match rest.find('}') {
        Some(end) => {
            let body = rest[1..end].trim();
            let name = body.split_once('=').map_or(body, |(n, _)| n.trim());
            if name == "rt" || name == "alt" {
                // Фуригана и текст для озвучки целиком, без букв печати.
                let close = if name == "rt" { "{/rt}" } else { "{/alt}" };
                let len = rest[end + 1..]
                    .find(close)
                    .map_or(rest.len(), |j| end + 1 + j + close.len());
                return Some((0, len));
            }
            Some((usize::from(name == "p"), end + 1))
        }
        None => Some((1, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_come_at_the_speed() {
        let t = Timeline::new("Я {b}жив{/b}{{", 10.0);
        assert_eq!(t.len(), 6);
        assert_eq!(t.shown(0, 0.0), 0);
        assert_eq!(t.shown(0, 0.35), 3);
        assert!((t.end_of(0) - 0.6).abs() < 1e-5);
        assert_eq!(t.last(), 0);
        assert_eq!(prefix("Я {b}жив{/b}{{", 2), "Я {b}");
        assert_eq!(prefix("Я {b}жив{/b}{{", 5), "Я {b}жив{/b}");
    }

    /// `{w}` делит реплику на отрезки, `{w=0.5}` — пауза, `{p}` — отрезок и перенос.
    /// Фуригана не печатается по буквам и встаёт целиком сразу за своим словом.
    #[test]
    fn ruby_comes_whole_with_its_word() {
        let line = "{rb}漢字{/rb}{rt}かんじ{/rt}だ";
        let t = Timeline::new(line, 10.0);
        assert_eq!(t.len(), 3);
        assert_eq!(prefix(line, 1), "{rb}漢");
        assert_eq!(prefix(line, 2), "{rb}漢字{/rb}{rt}かんじ{/rt}");
    }

    #[test]
    fn waits_split_the_line() {
        let t = Timeline::new("Ну{w=0.5} и{w} вот{p}всё", 10.0);
        // «Ну» 0.1 0.2, пауза до 0.7, « и» 0.8 0.9.
        assert_eq!(t.shown(0, 0.65), 2);
        assert_eq!(t.shown(0, 0.9), 4);
        assert_eq!(t.last(), 2);
        assert_eq!(t.shown(1, 0.0), 4, "после нажатия время с нуля");
        assert_eq!(t.shown(1, 0.4), 8);
        assert_eq!(t.shown(2, 0.0), 9, "перенос сразу");
        assert_eq!(t.shown(2, 9.0), t.len());
        assert_eq!(prefix("Ну{w=0.5} и{w} вот", 2), "Ну{w=0.5}");
    }

    #[test]
    fn fast_speed_and_no_wait() {
        let t = Timeline::new("Давно{w} забыто{fast} вот{nw}", 10.0);
        assert!(t.no_wait);
        assert_eq!(t.last(), 0, "{{fast}} снимает ожидания до себя");
        assert_eq!(t.shown(0, 0.0), "Давно забыто".chars().count());
        let t = Timeline::new("аа{cps=*2}бб{/cps}{cps=5}в", 10.0);
        assert!((t.end_of(0) - (0.2 + 0.1 + 0.2)).abs() < 1e-5);
        let t = Timeline::new("сразу{w}потом", 0.0);
        assert_eq!(t.shown(0, 0.0), 5);
        assert_eq!(t.last(), 1, "без скорости {{w}} всё равно ждёт");
    }
}
