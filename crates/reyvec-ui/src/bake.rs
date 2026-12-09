//! Что на экране можно «запечь» (заготовка, 2026-12-09): для финальной сборки неподвижные
//! ветки экрана — рамка, фон, заголовок, украшения — можно один раз нарисовать в
//! картинку и показывать её вместо прямоугольников, букв, теней и градиентов каждый
//! кадр. Здесь только проверка: для каждого блока — можно ли, а если нет, то почему.
//! Само запекание и выключение адаптива — потом, во вкладке «Сборка».
//!
//! Запекание идёт под каждый язык своей картинкой: при смене языка экран собирается
//! заново, слова `Text(tr("…"))` уже стоят в нём готовыми. Перевод в значении модификатора
//! — пометка [`Why::Language`], а не запрет.

use crate::model::{Element, Kind, Step};
use crate::syntax::{Arg, Value};

/// Почему блок нельзя запечь (или можно только с оговоркой).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Why {
    /// Текст меняется с языком: картинка — под каждый язык.
    Language,
    /// Читает данные игры или экрана (`game.…`, `$settings.…`, вставки в текст).
    Data,
    /// Меняется от мыши и клавиш: состояния (`.hover { … }`, `.when`), кнопка, ползунок,
    /// поле ввода, перетаскивание.
    Input,
    /// Двигается: плавность, появление, анимация.
    Motion,
    /// Рисуется каждый кадр заново: живой фон (шейдер), ролик, прокрутка, блок над
    /// предметом мира (`.follow`).
    Live,
}

impl Why {
    /// Можно ли всё-таки запечь (под каждый язык своей картинкой).
    pub fn bakeable(self) -> bool {
        self == Why::Language
    }

    /// Как причина называется для автора.
    pub fn label(self) -> &'static str {
        match self {
            Why::Language => "перевод: картинка под каждый язык",
            Why::Data => "данные игры",
            Why::Input => "отвечает на мышь и клавиши",
            Why::Motion => "движение",
            Why::Live => "рисуется каждый кадр",
        }
    }
}

/// Один блок экрана: путь в дереве, свои причины и можно ли запечь его ветку целиком.
#[derive(Clone, Debug, PartialEq)]
pub struct BakeBlock {
    pub path: Vec<usize>,
    /// Свои причины блока, без детей; по порядку, без повторов.
    pub why: Vec<Why>,
    /// Блок и все его дети запекаются (оговорка про язык не мешает).
    pub whole: bool,
}

/// Проверка всего экрана.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BakePlan {
    /// Все блоки, родитель раньше детей; корень — путь `[]`.
    pub blocks: Vec<BakeBlock>,
}

impl BakePlan {
    /// Верхние запекаемые ветки: блок запекается целиком, а родитель — нет. Это и есть
    /// будущие картинки.
    pub fn roots(&self) -> Vec<&[usize]> {
        self.blocks
            .iter()
            .filter(|b| b.whole)
            .filter(|b| {
                !self
                    .blocks
                    .iter()
                    .any(|p| p.whole && p.path.len() < b.path.len() && b.path.starts_with(&p.path))
            })
            .map(|b| b.path.as_slice())
            .collect()
    }

    /// Сколько блоков попадает в запекаемые ветки и сколько всего.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.blocks.iter().filter(|b| b.whole).count(),
            self.blocks.len(),
        )
    }

    pub fn block(&self, path: &[usize]) -> Option<&BakeBlock> {
        self.blocks.iter().find(|b| b.path == path)
    }
}

/// Проверка дерева от `root`.
pub(crate) fn plan(root: &Element) -> BakePlan {
    let mut out = BakePlan::default();
    walk(root, &mut Vec::new(), false, &mut out);
    out
}

/// Обходит блок, возвращает «ветка запекается целиком». `moving` — предок меняет вид от
/// мыши или двигается: дети наследуют его цвет и прозрачность, их отдельно не запечь.
fn walk(el: &Element, path: &mut Vec<usize>, moving: bool, out: &mut BakePlan) -> bool {
    let at = out.blocks.len();
    out.blocks.push(BakeBlock {
        path: path.clone(),
        why: own(el),
        whole: false,
    });
    let mut whole = !moving && out.blocks[at].why.iter().all(|w| w.bakeable());
    let moving = moving
        || out.blocks[at]
            .why
            .iter()
            .any(|w| matches!(w, Why::Input | Why::Motion));
    for (i, c) in el.children.iter().enumerate() {
        path.push(i);
        whole &= walk(c, path, moving, out);
        path.pop();
    }
    out.blocks[at].whole = whole;
    whole
}

/// Свои причины блока.
fn own(el: &Element) -> Vec<Why> {
    let mut why = Vec::new();
    if el.interactive
        || el.bind.is_some()
        || el.drag.is_some()
        || el.drop.is_some()
        || el.field.is_some()
    {
        why.push(Why::Input);
    }
    if el.follow.is_some()
        || matches!(el.kind, Kind::Scroll)
        || el.look.effect.is_some()
        || el.look.image.as_ref().is_some_and(|i| i.video)
    {
        why.push(Why::Live);
    }
    if el.look.transition > 0.0
        || el.look.enter.is_some()
        || el.look.motion.is_some()
        || !el.motions.is_empty()
    {
        why.push(Why::Motion);
    }
    // Текст со вставками данных; `tr("…")` уже стал словами языка — запекание и так
    // идёт под каждый язык (экран собирается заново при смене языка).
    if let Kind::Text(t) = &el.kind
        && let Some(parts) = &t.parts
    {
        let before = why.len();
        args_why(parts, &mut why);
        if why.len() == before {
            why.push(Why::Data);
        }
    }
    for step in &el.script {
        match step {
            Step::Mod(m, _) => {
                if crate::model::is_state(&m.name) {
                    why.push(Why::Input);
                }
                args_why(&m.args, &mut why);
            }
            Step::Args(args, _) => args_why(args, &mut why),
        }
    }
    why.sort();
    why.dedup();
    why
}

fn args_why(args: &[Arg], why: &mut Vec<Why>) {
    for a in args {
        value_why(&a.value, why);
    }
}

fn value_why(v: &Value, why: &mut Vec<Why>) {
    match v {
        Value::Bind(_) => why.push(Why::Data),
        Value::Name(p) => {
            if crate::data::ROOTS
                .iter()
                .any(|r| p.strip_prefix(r).is_some_and(|t| t.starts_with('.')))
            {
                why.push(Why::Data);
            }
        }
        Value::Text(t) if t.contains("\\(") => why.push(Why::Data),
        Value::Call(name, args) => {
            if name == "tr" {
                why.push(Why::Language);
            }
            args_why(args, why);
        }
        Value::Op(a, _, b) => {
            value_why(a, why);
            value_why(b, why);
        }
        Value::If(c, a, b) => {
            value_why(c, why);
            value_why(a, why);
            value_why(b, why);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::Why;
    use crate::UiScreen;

    /// Неподвижная ветка и перевод запекаются, данные, кнопка и движение — нет.
    #[test]
    fn static_branches_bake_and_live_blocks_say_why() {
        let s = UiScreen::parse(
            r#"screen Main {
                Column {
                    Text("Меню")
                    Rect().size(10, 10).background(#FF0000)
                }
                Text(tr("menu.play"))
                Text("Монеты: \(game.coins)")
                Button("Играть") { close() }
                Rect().size(10, 10).transition(0.2)
                Rect().size(10, 10).hover { .opacity(0.5) }
            }"#,
        )
        .unwrap();
        let plan = s.bake_plan();
        let why = |p: &[usize]| plan.block(p).unwrap().why.clone();
        assert_eq!(plan.roots(), vec![&[0][..], &[1][..]]);
        assert!(why(&[0]).is_empty());
        assert!(why(&[1]).is_empty(), "перевод — под каждый язык");
        assert_eq!(why(&[2]), [Why::Data]);
        assert!(why(&[3]).contains(&Why::Input));
        assert_eq!(why(&[4]), [Why::Motion]);
        assert_eq!(why(&[5]), [Why::Input]);
        assert!(
            !plan.block(&[]).unwrap().whole,
            "экран целиком не запекается"
        );
        let (baked, all) = plan.counts();
        assert_eq!((baked, all), (4, plan.blocks.len()));
    }
}
