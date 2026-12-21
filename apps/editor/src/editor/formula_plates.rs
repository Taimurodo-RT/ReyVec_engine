//! Формула из плашек (Ил.4): `pick(done, true, a, join(shown, a))` на холсте читается
//! как «если [done] то [a] иначе [склеить shown, a]». Текст формулы остаётся главным —
//! его пишет код и правит щелчок по плашкам; плашки только показывают его по-человечески.

use super::theme::*;
use egui::{Color32, Frame, Margin, RichText, Ui};

/// Кусок формулы.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum F {
    Num(String),
    Str(String),
    /// Вход узла: a, b, c, d.
    Letter(String),
    /// Да или нет.
    Word(bool),
    /// Данные экрана и прочие слова.
    Name(String),
    Call(String, Vec<F>),
    Bin(String, Box<F>, Box<F>),
    Not(Box<F>),
    Neg(Box<F>),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(String),
    Str(String),
    Id(String),
    Op(String),
    Open,
    Close,
    Comma,
}

fn tokens(s: &str) -> Option<Vec<Tok>> {
    let c: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() {
            i += 1;
        } else if ch.is_ascii_digit()
            || (ch == '.' && c.get(i + 1).is_some_and(char::is_ascii_digit))
        {
            let start = i;
            while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') {
                i += 1;
            }
            out.push(Tok::Num(c[start..i].iter().collect()));
        } else if ch == '"' || ch == '\'' {
            let start = i + 1;
            i += 1;
            while i < c.len() && c[i] != ch {
                i += 1;
            }
            if i >= c.len() {
                return None;
            }
            out.push(Tok::Str(c[start..i].iter().collect()));
            i += 1;
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            out.push(Tok::Id(c[start..i].iter().collect()));
        } else if ch == '(' {
            out.push(Tok::Open);
            i += 1;
        } else if ch == ')' {
            out.push(Tok::Close);
            i += 1;
        } else if ch == ',' {
            out.push(Tok::Comma);
            i += 1;
        } else {
            let two: String = c[i..(i + 2).min(c.len())].iter().collect();
            if ["==", "~=", "<=", ">=", ".."].contains(&two.as_str()) {
                out.push(Tok::Op(two));
                i += 2;
            } else if "+-*/%^<>".contains(ch) {
                out.push(Tok::Op(ch.to_string()));
                i += 1;
            } else {
                return None;
            }
        }
    }
    Some(out)
}

/// Слои действий от слабых к сильным.
const LEVELS: [&[&str]; 6] = [
    &["or"],
    &["and"],
    &["==", "~=", "<", ">", "<=", ">="],
    &[".."],
    &["+", "-"],
    &["*", "/", "%"],
];

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }

    fn op_at(&self, level: &[&str]) -> Option<String> {
        match self.peek()? {
            Tok::Op(o) if level.contains(&o.as_str()) => Some(o.clone()),
            Tok::Id(w) if level.contains(&w.as_str()) => Some(w.clone()),
            _ => None,
        }
    }

    fn level(&mut self, n: usize) -> Option<F> {
        if n == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.level(n + 1)?;
        while let Some(op) = self.op_at(LEVELS[n]) {
            self.i += 1;
            let right = self.level(n + 1)?;
            left = F::Bin(op, Box::new(left), Box::new(right));
        }
        Some(left)
    }

    fn unary(&mut self) -> Option<F> {
        match self.peek()? {
            Tok::Id(w) if w == "not" => {
                self.i += 1;
                Some(F::Not(Box::new(self.unary()?)))
            }
            Tok::Op(o) if o == "-" => {
                self.i += 1;
                Some(F::Neg(Box::new(self.unary()?)))
            }
            _ => {
                let base = self.atom()?;
                if matches!(self.peek(), Some(Tok::Op(o)) if o == "^") {
                    self.i += 1;
                    let exp = self.unary()?;
                    return Some(F::Bin("^".into(), Box::new(base), Box::new(exp)));
                }
                Some(base)
            }
        }
    }

    fn atom(&mut self) -> Option<F> {
        let t = self.peek()?.clone();
        self.i += 1;
        match t {
            Tok::Num(n) => Some(F::Num(n)),
            Tok::Str(s) => Some(F::Str(s)),
            Tok::Open => {
                let inner = self.level(0)?;
                (self.peek() == Some(&Tok::Close)).then(|| self.i += 1)?;
                Some(inner)
            }
            Tok::Id(w) => {
                if self.peek() == Some(&Tok::Open) {
                    self.i += 1;
                    let mut args = Vec::new();
                    if self.peek() == Some(&Tok::Close) {
                        self.i += 1;
                        return Some(F::Call(w, args));
                    }
                    loop {
                        args.push(self.level(0)?);
                        match self.peek()? {
                            Tok::Comma => self.i += 1,
                            Tok::Close => {
                                self.i += 1;
                                return Some(F::Call(w, args));
                            }
                            _ => return None,
                        }
                    }
                }
                Some(match w.as_str() {
                    "true" => F::Word(true),
                    "false" => F::Word(false),
                    "a" | "b" | "c" | "d" => F::Letter(w),
                    "and" | "or" | "not" => return None,
                    _ => F::Name(w),
                })
            }
            _ => None,
        }
    }
}

/// Формула как дерево плашек; `None` — не разобрать (тогда видно текст).
pub(crate) fn parse(s: &str) -> Option<F> {
    let mut p = P {
        t: tokens(s)?,
        i: 0,
    };
    let f = p.level(0)?;
    (p.i == p.t.len()).then_some(f)
}

/// Стоит ли показывать плашками: есть выбор, функция или условие — простое `a * 2`
/// понятно и текстом.
pub(crate) fn worth(f: &F) -> bool {
    match f {
        F::Call(..) | F::Not(_) => true,
        F::Bin(op, l, r) => {
            ["and", "or", "==", "~=", "<", ">", "<=", ">="].contains(&op.as_str())
                || worth(l)
                || worth(r)
        }
        F::Neg(x) => worth(x),
        _ => false,
    }
}

/// Название функции по-русски.
fn call_title(name: &str) -> Option<&'static str> {
    Some(match name {
        "min" => "меньшее из",
        "max" => "большее из",
        "abs" => "без знака",
        "floor" => "вниз до целого",
        "ceil" => "вверх до целого",
        "round" => "округлить",
        "sqrt" => "корень",
        "mod" => "остаток",
        "join" => "склеить",
        "choose" => "взять по номеру",
        "pi" => "π",
        _ => return None,
    })
}

fn op_title(op: &str) -> &str {
    match op {
        "*" => "×",
        "/" => "÷",
        "==" => "=",
        "~=" => "≠",
        "<=" => "≤",
        ">=" => "≥",
        "and" => "и",
        "or" => "или",
        "%" => "остаток",
        ".." => "+",
        o => o,
    }
}

/// Плашки одной строкой текста — для подписи и тестов.
pub(crate) fn words(f: &F) -> String {
    match f {
        F::Num(n) => n.clone(),
        F::Str(s) => format!("«{s}»"),
        F::Letter(l) | F::Name(l) => l.clone(),
        F::Word(true) => "да".into(),
        F::Word(false) => "нет".into(),
        F::Not(x) => format!("не {}", words(x)),
        F::Neg(x) => format!("−{}", words(x)),
        F::Bin(op, l, r) => format!("{} {} {}", words(l), op_title(op), words(r)),
        F::Call(name, args) => {
            if let Some(c) = cond(name, args) {
                return format!(
                    "если {} то {} иначе {}",
                    words(c.0),
                    words(c.1),
                    c.2.map_or("пусто".into(), words)
                );
            }
            let list: Vec<String> = args.iter().map(words).collect();
            if name == "pick" {
                let mut out = format!("выбрать по {}:", list.first().cloned().unwrap_or_default());
                let rest = &list[1.min(list.len())..];
                for pair in rest.chunks(2) {
                    match pair {
                        [k, v] => out.push_str(&format!(" {k} → {v};")),
                        [v] => out.push_str(&format!(" иначе {v}")),
                        _ => {}
                    }
                }
                return out;
            }
            let title = call_title(name).unwrap_or(name);
            format!("{title} ({})", list.join(", "))
        }
    }
}

/// `pick(x, true, да, нет)` — это «если x то да иначе нет».
fn cond<'a>(name: &str, args: &'a [F]) -> Option<(&'a F, &'a F, Option<&'a F>)> {
    match (name, args) {
        ("pick", [x, F::Word(true), yes, rest @ ..]) if rest.len() <= 1 => {
            Some((x, yes, rest.first()))
        }
        _ => None,
    }
}

/// Плашки на холсте. Вернёт ответ всей группы (щелчок — править текстом).
pub(crate) fn show(ui: &mut Ui, f: &F) -> egui::Response {
    let r = ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
        plate(ui, f, 0);
    });
    r.response.interact(egui::Sense::click())
}

fn word(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(TEXT_DIM));
}

fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::NONE
        .fill(color.gamma_multiply(0.18))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(color));
        });
}

fn plate(ui: &mut Ui, f: &F, depth: usize) {
    match f {
        F::Num(n) => chip(ui, n, TEXT),
        F::Str(s) => chip(ui, &format!("«{s}»"), GOOD),
        F::Letter(l) => chip(ui, l, ACCENT),
        F::Word(b) => chip(ui, if *b { "да" } else { "нет" }, TEXT),
        F::Name(n) => chip(ui, n, Color32::from_rgb(190, 150, 255)),
        F::Not(x) => {
            ui.horizontal(|ui| {
                word(ui, "не");
                plate(ui, x, depth);
            });
        }
        F::Neg(x) => {
            ui.horizontal(|ui| {
                word(ui, "−");
                plate(ui, x, depth);
            });
        }
        F::Bin(op, l, r) => {
            ui.horizontal(|ui| {
                plate(ui, l, depth);
                word(ui, op_title(op));
                plate(ui, r, depth);
            });
        }
        F::Call(name, args) => {
            let fill = CARD.lerp_to_gamma(Color32::WHITE, 0.05 + 0.04 * depth as f32);
            Frame::NONE
                .fill(fill)
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| call(ui, name, args, depth + 1));
        }
    }
}

fn call(ui: &mut Ui, name: &str, args: &[F], depth: usize) {
    if let Some((x, yes, no)) = cond(name, args) {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                word(ui, "если");
                plate(ui, x, depth);
            });
            ui.horizontal(|ui| {
                word(ui, "то");
                plate(ui, yes, depth);
            });
            ui.horizontal(|ui| {
                word(ui, "иначе");
                match no {
                    Some(no) => plate(ui, no, depth),
                    None => word(ui, "пусто"),
                }
            });
        });
        return;
    }
    if name == "pick" {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                word(ui, "выбрать по");
                if let Some(k) = args.first() {
                    plate(ui, k, depth);
                }
            });
            for pair in args[1.min(args.len())..].chunks(2) {
                ui.horizontal(|ui| match pair {
                    [k, v] => {
                        plate(ui, k, depth);
                        word(ui, "→");
                        plate(ui, v, depth);
                    }
                    [v] => {
                        word(ui, "иначе");
                        plate(ui, v, depth);
                    }
                    _ => {}
                });
            }
        });
        return;
    }
    ui.horizontal(|ui| {
        word(ui, call_title(name).unwrap_or(name));
        for (i, a) in args.iter().enumerate() {
            if i > 0 && name == "join" {
                word(ui, "+");
            }
            plate(ui, a, depth);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_reads_as_if_then_else() {
        let f = parse("pick(done, true, a, join(shown, a))").unwrap();
        assert!(worth(&f));
        assert_eq!(words(&f), "если done то a иначе склеить (shown, a)");
        let f = parse("join(pick(shown, \"Ошибка\", 0, shown), a)").unwrap();
        assert_eq!(
            words(&f),
            "склеить (выбрать по shown: «Ошибка» → 0; иначе shown, a)"
        );
    }

    #[test]
    fn plain_math_stays_text_and_bad_text_is_not_parsed() {
        let f = parse("a * 2 + b").unwrap();
        assert!(!worth(&f));
        assert_eq!(words(&f), "a × 2 + b");
        assert_eq!(
            words(&parse("not (a >= 3) and b ~= c").unwrap()),
            "не a ≥ 3 и b ≠ c"
        );
        assert_eq!(words(&parse("-a ^ 2").unwrap()), "−a ^ 2");
        for bad in ["pick(a,", "a +", "\"нет конца", "a $ b", "", "a b"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
