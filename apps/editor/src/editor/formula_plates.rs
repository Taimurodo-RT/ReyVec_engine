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

/// Формула обратно в текст: то, что пишется в файл после правки плашками. Вложенные
/// действия — в скобках, чтобы порядок не поменялся.
pub(crate) fn text(f: &F) -> String {
    // Сила действия: чем больше, тем крепче держит (как в разборе).
    let prec = |op: &str| {
        LEVELS
            .iter()
            .position(|l| l.contains(&op))
            .unwrap_or(LEVELS.len())
    };
    let inner = |x: &F| match x {
        F::Bin(..) => format!("({})", text(x)),
        _ => text(x),
    };
    let side = |x: &F, parent: &str, right: bool| match x {
        F::Bin(op, ..) if prec(op) < prec(parent) || (right && prec(op) == prec(parent)) => {
            format!("({})", text(x))
        }
        _ => text(x),
    };
    match f {
        F::Num(n) => n.clone(),
        F::Str(s) if s.contains('"') => format!("'{s}'"),
        F::Str(s) => format!("\"{s}\""),
        F::Letter(l) | F::Name(l) => l.clone(),
        F::Word(b) => b.to_string(),
        F::Not(x) => format!("not {}", inner(x)),
        F::Neg(x) => format!("-{}", inner(x)),
        F::Bin(op, l, r) => format!("{} {op} {}", side(l, op, false), side(r, op, true)),
        F::Call(name, args) => {
            let list: Vec<String> = args.iter().map(text).collect();
            format!("{name}({})", list.join(", "))
        }
    }
}

/// Кусок по пути `path` (номера детей сверху вниз).
fn at_mut<'a>(f: &'a mut F, path: &[usize]) -> Option<&'a mut F> {
    let Some((&i, rest)) = path.split_first() else {
        return Some(f);
    };
    let child = match f {
        F::Not(x) | F::Neg(x) if i == 0 => x.as_mut(),
        F::Bin(_, l, _) if i == 0 => l.as_mut(),
        F::Bin(_, _, r) if i == 1 => r.as_mut(),
        F::Call(_, args) => args.get_mut(i)?,
        _ => return None,
    };
    at_mut(child, rest)
}

/// Заменить кусок по пути; вернёт новую формулу текстом.
pub(crate) fn replaced(f: &F, path: &[usize], new: F) -> Option<String> {
    let mut f = f.clone();
    *at_mut(&mut f, path)? = new;
    Some(text(&f))
}

/// Обёртки куска из меню плашки: что получится из `x`.
pub(crate) fn wraps(x: &F) -> [(&'static str, F); 4] {
    [
        (
            "если … то это, иначе 0",
            F::Call(
                "pick".into(),
                vec![
                    F::Letter("a".into()),
                    F::Word(true),
                    x.clone(),
                    F::Num("0".into()),
                ],
            ),
        ),
        (
            "склеить с текстом",
            F::Call("join".into(), vec![x.clone(), F::Str(String::new())]),
        ),
        (
            "большее из этого и 0",
            F::Call("max".into(), vec![x.clone(), F::Num("0".into())]),
        ),
        ("округлить", F::Call("round".into(), vec![x.clone()])),
    ]
}

/// Обёртку снять: что остаётся вместо функции.
pub(crate) fn unwrapped(f: &F) -> Option<F> {
    match f {
        F::Call(name, args) => match cond(name, args) {
            Some((_, yes, _)) => Some(yes.clone()),
            None => args.first().cloned(),
        },
        F::Not(x) | F::Neg(x) => Some((**x).clone()),
        _ => None,
    }
}

/// Что сделали с плашками.
pub(crate) enum Picked {
    /// Новый текст формулы.
    Text(String),
    /// Править текстом.
    Edit,
}

/// Плашки на холсте (Ил.4а, Ил.4б). Щелчок по плашке — меню: вход a–d, да/нет, своё
/// значение, обернуть в выбор или функцию, снять обёртку; карандаш — править текстом.
pub(crate) fn show(ui: &mut Ui, id: egui::Id, f: &F) -> Option<Picked> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 3.0);
            let mut cx = Cx {
                root: f,
                id,
                out: &mut out,
            };
            plate(ui, &mut cx, f, &mut Vec::new(), 0);
        });
        let pen = crate::editor::widgets::mini_icon(ui, "pencil", true, "Править текстом");
        if pen.on_hover_text(text(f)).clicked() {
            out = Some(Picked::Edit);
        }
    });
    out
}

struct Cx<'a> {
    root: &'a F,
    id: egui::Id,
    out: &'a mut Option<Picked>,
}

impl Cx<'_> {
    fn set(&mut self, path: &[usize], new: F) {
        if let Some(t) = replaced(self.root, path, new) {
            *self.out = Some(Picked::Text(t));
        }
    }

    /// Меню плашки по пути `path` под ответом `r`.
    fn menu(&mut self, r: &egui::Response, path: &[usize], me: &F) {
        let key = self.id.with(("plate", path.to_vec()));
        egui::Popup::menu(r).id(key).show(|ui| {
            ui.set_min_width(190.0);
            ui.label(RichText::new("Поставить сюда").small().color(MUTED));
            ui.horizontal(|ui| {
                for l in ["a", "b", "c", "d"] {
                    if ui
                        .button(l)
                        .on_hover_text(format!("Вход {l} узла"))
                        .clicked()
                    {
                        self.set(path, F::Letter(l.into()));
                    }
                }
                if ui.button("да").clicked() {
                    self.set(path, F::Word(true));
                }
                if ui.button("нет").clicked() {
                    self.set(path, F::Word(false));
                }
            });
            // Своё: число, «текст» в кавычках или кусок формулы.
            let typed = key.with("typed");
            let mut s: String = ui.data(|d| d.get_temp(typed)).unwrap_or_default();
            let line = ui.add(
                crate::editor::widgets::line(&mut s)
                    .hint_text("своё: 5, \"текст\", a + 1")
                    .desired_width(180.0),
            );
            if line.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(new) = parse(&s)
            {
                self.set(path, new);
                s.clear();
            }
            ui.data_mut(|d| d.insert_temp(typed, s));
            ui.separator();
            ui.label(RichText::new("Обернуть").small().color(MUTED));
            for (title, new) in wraps(me) {
                if ui.button(title).clicked() {
                    self.set(path, new);
                }
            }
            if let Some(inner) = unwrapped(me)
                && ui.button("Снять обёртку").clicked()
            {
                self.set(path, inner);
            }
        });
    }
}

fn word(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(TEXT_DIM));
}

fn chip(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    Frame::NONE
        .fill(color.gamma_multiply(0.18))
        .corner_radius(4.0)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(12.0).color(color));
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Слово-ручка функции: щелчок — меню этой функции целиком.
fn handle(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(
        egui::Label::new(RichText::new(text).size(12.0).color(TEXT_DIM))
            .sense(egui::Sense::click()),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn plate(ui: &mut Ui, cx: &mut Cx, f: &F, path: &mut Vec<usize>, depth: usize) {
    let leaf = match f {
        F::Num(n) => Some(chip(ui, n, TEXT)),
        F::Str(s) => Some(chip(ui, &format!("«{s}»"), GOOD)),
        F::Letter(l) => Some(chip(ui, l, ACCENT)),
        F::Word(b) => Some(chip(ui, if *b { "да" } else { "нет" }, TEXT)),
        F::Name(n) => Some(chip(ui, n, Color32::from_rgb(190, 150, 255))),
        _ => None,
    };
    if let Some(r) = leaf {
        cx.menu(&r, path, f);
        return;
    }
    let here = path.clone();
    let mut child = |ui: &mut Ui, cx: &mut Cx, i: usize, x: &F, depth: usize| {
        path.push(i);
        plate(ui, cx, x, path, depth);
        path.pop();
    };
    match f {
        F::Not(x) | F::Neg(x) => {
            ui.horizontal(|ui| {
                let r = handle(
                    ui,
                    if matches!(f, F::Not(_)) {
                        "не"
                    } else {
                        "−"
                    },
                );
                cx.menu(&r, &here, f);
                child(ui, cx, 0, x, depth);
            });
        }
        F::Bin(op, l, r) => {
            ui.horizontal(|ui| {
                child(ui, cx, 0, l, depth);
                let h = handle(ui, op_title(op));
                cx.menu(&h, &here, f);
                child(ui, cx, 1, r, depth);
            });
        }
        F::Call(name, args) => {
            let fill = CARD.lerp_to_gamma(Color32::WHITE, 0.05 + 0.04 * depth as f32);
            Frame::NONE
                .fill(fill)
                .corner_radius(6.0)
                .inner_margin(Margin::symmetric(6, 3))
                .show(ui, |ui| {
                    call(ui, cx, f, name, args, &here, &mut child, depth + 1)
                });
        }
        _ => {}
    }
}

type Child<'a> = dyn FnMut(&mut Ui, &mut Cx, usize, &F, usize) + 'a;

#[allow(clippy::too_many_arguments)]
fn call(
    ui: &mut Ui,
    cx: &mut Cx,
    f: &F,
    name: &str,
    args: &[F],
    here: &[usize],
    child: &mut Child,
    depth: usize,
) {
    if let Some((x, yes, no)) = cond(name, args) {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let r = handle(ui, "если");
                cx.menu(&r, here, f);
                child(ui, cx, 0, x, depth);
            });
            ui.horizontal(|ui| {
                word(ui, "то");
                child(ui, cx, 2, yes, depth);
            });
            ui.horizontal(|ui| {
                word(ui, "иначе");
                match no {
                    Some(no) => child(ui, cx, 3, no, depth),
                    None => word(ui, "пусто"),
                }
            });
        });
        return;
    }
    if name == "pick" {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let r = handle(ui, "выбрать по");
                cx.menu(&r, here, f);
                if let Some(k) = args.first() {
                    child(ui, cx, 0, k, depth);
                }
            });
            let rest = &args[1.min(args.len())..];
            for (n, pair) in rest.chunks(2).enumerate() {
                let i = 1 + 2 * n;
                ui.horizontal(|ui| match pair {
                    [k, v] => {
                        child(ui, cx, i, k, depth);
                        word(ui, "→");
                        child(ui, cx, i + 1, v, depth);
                    }
                    [v] => {
                        word(ui, "иначе");
                        child(ui, cx, i, v, depth);
                    }
                    _ => {}
                });
            }
        });
        return;
    }
    ui.horizontal(|ui| {
        let r = handle(ui, call_title(name).unwrap_or(name));
        cx.menu(&r, here, f);
        for (i, a) in args.iter().enumerate() {
            if i > 0 && name == "join" {
                word(ui, "+");
            }
            child(ui, cx, i, a, depth);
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

    /// Правка плашками (Ил.4б): кусок по пути меняется, текст читается обратно тем же.
    #[test]
    fn plates_edit_the_formula_text() {
        let src = "pick(done, true, a, join(shown, a))";
        let f = parse(src).unwrap();
        assert_eq!(text(&f), src);
        // «то a» → вход b.
        assert_eq!(
            replaced(&f, &[2], F::Letter("b".into())).unwrap(),
            "pick(done, true, b, join(shown, a))"
        );
        // Внутри «склеить» второй кусок — текст.
        assert_eq!(
            replaced(&f, &[3, 1], F::Str("!".into())).unwrap(),
            "pick(done, true, a, join(shown, \"!\"))"
        );
        // Обернуть «a» в «большее из a и 0», потом снять обёртку.
        let a = parse("a * 2 + b").unwrap();
        let (_, max) = wraps(&F::Letter("a".into())).into_iter().nth(2).unwrap();
        let t = replaced(&a, &[0, 0], max.clone()).unwrap();
        assert_eq!(t, "max(a, 0) * 2 + b");
        assert_eq!(unwrapped(&max), Some(F::Letter("a".into())));
        // Скобки сохраняют порядок действий.
        let t = text(&parse("(a + 1) * 2").unwrap());
        assert_eq!(t, "(a + 1) * 2");
        assert_eq!(parse(&t), parse("(a + 1) * 2"));
        assert_eq!(replaced(&a, &[5], F::Word(true)), None, "нет такого места");
        assert!(
            reyvec_icons::svg("pencil", 2.0, "#FFFFFF").is_some(),
            "значок карандаша"
        );
    }
}
