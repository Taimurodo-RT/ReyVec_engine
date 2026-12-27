//! Подсказки по наведению в тексте `.rui` (раунд 6, пункт 4): мышь задержалась на имени
//! блока, модификатора или слова языка — рядом карточка «как пишется» и «что делает»,
//! например `Rect { дети }`. Сразу — с зажатым Alt.

use std::ops::Range;
use std::time::Duration;

use super::text::{Tok, tokens};

/// Сколько мышь стоит на слове, прежде чем показать подсказку (без Alt).
pub(crate) const SIGN_AFTER: Duration = Duration::from_millis(500);

/// Подсказка: как пишется и что делает.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sign {
    pub(crate) head: &'static str,
    pub(crate) about: &'static str,
}

/// Блоки: имя, как пишется, что делает.
const BLOCKS: &[(&str, &str, &str)] = &[
    (
        "Slot",
        "Slot()",
        "в элементе piece: сюда встают блоки из { } места вызова",
    ),
    (
        "Column",
        "Column { дети }",
        "дети друг под другом; промежуток — .spacing(…)",
    ),
    (
        "Row",
        "Row { дети }",
        "дети в строку слева направо; промежуток — .spacing(…)",
    ),
    (
        "Grid",
        "Grid(columns: число, spacing: длина) { дети }",
        "сетка: дети по клеткам, столбцов — columns",
    ),
    (
        "Scroll",
        "Scroll { дети }",
        "прокрутка, когда дети не влезают",
    ),
    (
        "Stack",
        "Stack { дети }",
        "дети друг на друге, первый внизу",
    ),
    (
        "Layer",
        "Layer(\"Имя\") { дети }",
        "слой экрана: холст на всё окно, лежит прямо в экране; .passthrough() — мышь насквозь",
    ),
    (
        "Rect",
        "Rect { дети }",
        "прямоугольник: размер, фон и рамка — модификаторами",
    ),
    (
        "Text",
        "Text(\"надпись\")   Text(tr(\"ключ\"))",
        "надпись; \\(выражение) внутри кавычек вставляет значение",
    ),
    ("Spacer", "Spacer", "пустое место, растягивается"),
    (
        "Button",
        "Button(\"надпись\", icon: \"play\") { действие() }   Button(icon: \"x\")   Button { блоки }",
        "кнопка: в { } — что сделать по нажатию; icon: — значок слева от надписи или вместо неё",
    ),
    (
        "Bar",
        "Bar(значение 0…1)",
        "полоска: здоровье, загрузка; цвет — .fill(…)",
    ),
    (
        "Icon",
        "Icon(\"имя\")",
        "значок Lucide или свой из ui/icons/*.svg; толщина — .weight(…)",
    ),
    (
        "Slider",
        "Slider($путь, from: 0, to: 1, step: 0.1)",
        "ползунок, связан с данными в обе стороны",
    ),
    (
        "Toggle",
        "Toggle($путь)",
        "переключатель да/нет, связан с данными",
    ),
    (
        "TextField",
        "TextField($путь) { действие по Enter }",
        "поле ввода текста",
    ),
];

/// Модификаторы: имя и как пишется (что делает — из подсказки после точки).
const MODIFIERS: &[(&str, &str)] = &[
    ("padding", ".padding(все)   .padding(верх-низ, бока)"),
    ("margin", ".margin(все)   .margin(верх-низ, бока)"),
    ("spacing", ".spacing(длина)"),
    ("size", ".size(ширина, высота)"),
    ("width", ".width(длина)   .width(50%)"),
    ("height", ".height(длина)   .height(50%)"),
    ("grow", ".grow(доля)"),
    ("align", ".align(center | top_left | …, margin: длина)"),
    (
        "anchor",
        ".anchor(bottom_left, margin: 24)   .anchor(entity(…))",
    ),
    (
        "background",
        ".background(#цвет | gradient(…) | image(\"…\") | frame(\"…\", slice: n))",
    ),
    ("radius", ".radius(длина)"),
    ("border", ".border(#цвет, толщина)"),
    ("opacity", ".opacity(0…1)"),
    ("z", ".z(число)   кто сверху среди соседей"),
    ("color", ".color(#цвет)"),
    ("text_size", ".text_size(размер)   размер букв"),
    ("font", ".font(\"шрифт\")   Inter или файл из ui/fonts"),
    (
        "weight",
        ".weight(regular | medium | semibold | bold | 100…900; у значка — 0.5…4)",
    ),
    ("text_align", ".text_align(left | center | right | justify)"),
    (
        "text_outline",
        ".text_outline(#цвет, толщина[, #цвет, толщина…])",
    ),
    ("text_shadow", ".text_shadow(#цвет, x, y[, размытие])"),
    ("text_glow", ".text_glow(#цвет, размер)"),
    ("link_color", ".link_color(#цвет | none)"),
    ("link_line", ".link_line(true | false)"),
    ("line_height", ".line_height(1.4)"),
    ("letter_spacing", ".letter_spacing(пиксели)"),
    ("indent", ".indent(пиксели)"),
    ("max_lines", ".max_lines(число)"),
    ("text_case", ".text_case(upper | lower | none)"),
    (
        "line_break",
        ".line_break(strict | normal | loose | anywhere)",
    ),
    ("vertical", ".vertical(true | false | длина столбца)"),
    ("shadow", ".shadow(#цвет, размытие, x: 0, y: 6)"),
    ("glow", ".glow(#цвет, размытие)"),
    (
        "transition",
        ".transition(секунды)   .transition(background, color, 0.15)",
    ),
    (
        "enter",
        ".enter(fade | left | right | top | bottom | zoom, секунды)",
    ),
    ("offset", ".offset(x, y)"),
    ("free", ".free(x, y)"),
    (
        "role",
        "screen Имя { … }.role(say | choice | bubble | voiceover | history | своё)",
    ),
    ("rotate", ".rotate(градусы)"),
    ("scale", ".scale(во сколько раз, 0.1…10)"),
    ("animation", ".animation(Имя, секунды, repeat, delay: 0.2)"),
    ("class", ".class(имя, …)"),
    ("var", ".var(имя: значение)"),
    (
        "look",
        ".look(filled | tonal | outlined | text | elevated)   вид элемента из темы",
    ),
    (
        "state_layer",
        ".state_layer(off)   без подсветки наведения и нажатия (слой состояния)",
    ),
    (
        "tone",
        ".tone(error)   внутри блока primary берётся у роли или своего цвета темы",
    ),
    ("id", ".id(имя)"),
    ("visible", ".visible(условие)"),
    ("disabled", ".disabled { вид }   .disabled(условие)"),
    ("fill", ".fill(#цвет)"),
    ("knob", ".knob(#цвет)"),
    ("value", ".value(0…1)"),
    ("drag", ".drag(значение)"),
    ("drop", ".drop(функция, значение)"),
    ("follow", ".follow(путь, behind: hide | dim)"),
    ("tip", ".tip(\"текст\")   подсказка пузырём при наведении"),
    ("alt", ".alt(\"текст\")   что скажет озвучка"),
    (
        "announce",
        ".announce()   озвучка читает, когда слова меняются",
    ),
    (
        "passthrough",
        ".passthrough()   у слоя: плашки не ловят мышь, нажатие уходит ниже",
    ),
    (
        "show_on",
        ".show_on(hover)   часть видна, только пока родитель в состоянии; спрятанная мышь не ловит",
    ),
    (
        "modal",
        ".modal()   у слоя: пока виден, мышь и клавиши только его",
    ),
    (
        "repeat",
        ".repeat()   .repeat(0.1)   зажатая кнопка нажимается снова",
    ),
    (
        "hold",
        ".hold()   .hold(0.8)   нажатие только после удержания",
    ),
    (
        "double",
        ".double(функция, значения)   что делает двойной щелчок",
    ),
    (
        "drag_limit",
        ".drag_limit(x)   .drag_limit(y, parent)   куда можно тащить",
    ),
    (
        "hotkey",
        ".hotkey(\"прыжок\")   клавиша действия игры нажимает блок",
    ),
    (
        "sound",
        ".sound(\"assets/sounds/klik.ogg\")   звук нажатия; в .hover { } — звук наведения",
    ),
    (
        "press",
        "Row { … действие() }.press()   нажимается: мышь, Enter, A",
    ),
    (
        "toggle",
        ".toggle($путь)   нажатие переключает да/нет, включён — checked",
    ),
    (
        "choose",
        ".choose($путь, значение)   нажатие ставит значение, выбран — checked",
    ),
    (
        "focusable",
        ".focusable()   берёт фокус клавишами и геймпадом",
    ),
    (
        "slide",
        ".slide($путь, from: 0, to: 1, step: 0.1)   тянется мышью, стрелками и стиком",
    ),
    ("hover", ".hover { модификаторы }"),
    ("pressed", ".pressed { модификаторы }"),
    ("focus", ".focus { модификаторы }"),
    ("checked", ".checked { модификаторы }"),
    (
        "selected",
        ".selected { модификаторы }   выбран через .choose",
    ),
    ("open", ".open { модификаторы }   раскрыт через .expand"),
    (
        "expand",
        ".expand($путь)   заголовок раскрывает тело: тело .visible(путь)",
    ),
    (
        "tier",
        "screen … { }.tier(menu)   ярус экрана в стопке игры: system, popup, toast, dialog, menu, panel, story, hud, world",
    ),
    (
        "dragged",
        ".dragged { модификаторы }   ползунок или .drag тянут",
    ),
    (
        "held",
        ".held { модификаторы }   кнопку мыши держат дольше полсекунды",
    ),
    (
        "drop_hover",
        ".drop_hover { модификаторы }   над местом .drop несут блок",
    ),
    ("first", ".first { модификаторы }"),
    ("last", ".last { модификаторы }"),
    ("odd", ".odd { модификаторы }"),
    ("even", ".even { модификаторы }"),
    ("nth", ".nth(n) { модификаторы }"),
    (
        "when",
        ".when(hover, width < 1280, input: gamepad) { модификаторы }",
    ),
];

/// Что делают модификаторы, которых нет в подсказке после точки.
const MORE_ABOUT: &[(&str, &str)] = &[
    ("z", "кто сверху среди соседей: больше — поверх"),
    ("first", "вид первого среди соседей"),
    ("last", "вид последнего среди соседей"),
    ("odd", "вид нечётных среди соседей"),
    ("even", "вид чётных среди соседей"),
    ("nth", "вид каждого n-го среди соседей"),
    ("passthrough", "плашки слоя не ловят мышь"),
    ("show_on", "часть видна только в состоянии родителя"),
    ("modal", "слой-окно: ниже ничего не нажимается"),
    ("repeat", "повтор, пока кнопку держат"),
    ("hold", "нажатие после удержания"),
    ("double", "двойной щелчок"),
    ("drag_limit", "тащится только по оси или внутри родителя"),
];

/// Слова языка.
const WORDS: &[(&str, &str, &str)] = &[
    (
        "screen",
        "screen Имя { блоки }",
        "экран: открывается целиком",
    ),
    (
        "overlay",
        "overlay Имя { блоки }",
        "экран поверх игры, игра идёт",
    ),
    (
        "piece",
        "piece Имя(значение, $связь, имя: по умолчанию) { Блок }",
        "элемент библиотеки: зовётся как блок, Имя(…), и связан с источником",
    ),
    (
        "head",
        "head { theme(\"…\") styles(\"…\") }",
        "что подключить: тему, стили",
    ),
    (
        "style",
        "style Вид > .класс { модификаторы }",
        "правило стиля для блоков",
    ),
    ("styles", "styles(\"файл\")", "подключить файл стилей"),
    (
        "theme",
        "theme Имя { переменные }",
        "тема: набор переменных",
    ),
    (
        "vars",
        "vars { имя: значение }",
        "переменные по умолчанию для тем",
    ),
    (
        "animation",
        "animation Имя { 0% { … } 100% { … } }",
        "ключевые кадры анимации",
    ),
    (
        "for",
        "for x in список { блоки }",
        "повторить блоки для каждого",
    ),
    ("in", "for x in список { блоки }", "из какого списка"),
    (
        "if",
        "if условие { блоки } else { блоки }",
        "показать блоки по условию",
    ),
    (
        "else",
        "if условие { блоки } else { блоки }",
        "иначе — эти блоки",
    ),
    ("tr", "tr(\"ключ\", значения…)", "текст на языке игрока"),
    (
        "var",
        "var(имя)",
        "переменная темы; всегда есть палитра Material (var(red_500)), у темы с seed — роли (var(primary), var(on_surface))",
    ),
];

/// Подсказка для слова под байтом `at`: где слово (байты) и что показать.
pub(crate) fn sign_at(text: &str, at: usize) -> Option<(Range<usize>, Sign)> {
    if at >= text.len() || !text.is_char_boundary(at) {
        return None;
    }
    let (range, tok) = tokens(text).into_iter().find(|(r, _)| r.contains(&at))?;
    // Соседние куски одного вида склеены (`.first.hover`): взять слово под `at`.
    let is_word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let b = text.as_bytes();
    if !is_word(b[at]) {
        return None;
    }
    let mut start = at;
    while start > range.start && is_word(b[start - 1]) {
        start -= 1;
    }
    let mut end = at;
    while end < range.end && is_word(b[end]) {
        end += 1;
    }
    let word = &text[start..end];
    let sign = match tok {
        Tok::Kind => BLOCKS
            .iter()
            .find(|(n, ..)| *n == word)
            .map(|(_, head, about)| Sign { head, about })?,
        Tok::Modifier => {
            let head = MODIFIERS.iter().find(|(n, _)| *n == word)?.1;
            let about = super::quick_more::HINTS
                .iter()
                .chain(MORE_ABOUT)
                .find(|(n, _)| *n == word)
                .map_or("", |(_, a)| *a);
            Sign { head, about }
        }
        Tok::Word | Tok::Plain => {
            let (_, head, about) = WORDS.iter().find(|(n, ..)| *n == word)?;
            // `tr` и `var` — только как вызов: `tr(`.
            if matches!(word, "tr" | "var") && b.get(end) != Some(&b'(') {
                return None;
            }
            Sign { head, about }
        }
        _ => return None,
    };
    Some((start..end, sign))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_for_blocks_modifiers_and_words() {
        let t = "screen Menu {\n  Rect { Text(\"Rect\") }.padding(8).hover { .opacity(1) }\n}\n";
        let at = |w: &str, n: usize| t.match_indices(w).nth(n).unwrap().0 + 1;
        let (r, s) = sign_at(t, at("Rect", 0)).unwrap();
        assert_eq!(&t[r], "Rect");
        assert_eq!(s.head, "Rect { дети }");
        // Внутри кавычек — не блок.
        assert_eq!(sign_at(t, at("Rect", 1)), None);
        let (r, s) = sign_at(t, at("padding", 0)).unwrap();
        assert_eq!(&t[r], "padding");
        assert!(s.head.starts_with(".padding("));
        assert_eq!(s.about, "отступы внутри блока");
        assert_eq!(
            sign_at(t, at("opacity", 0)).unwrap().1.about,
            "прозрачность"
        );
        assert_eq!(
            sign_at(t, at("screen", 0)).unwrap().1.head,
            "screen Имя { блоки }"
        );
        // Имя экрана и точка — без подсказки.
        assert_eq!(sign_at(t, at("Menu", 0)), None);
        assert_eq!(sign_at(t, t.find(".padding").unwrap()), None);
    }

    #[test]
    fn every_block_and_modifier_of_the_language_has_a_sign() {
        for k in reyvec_ui::block_kinds() {
            assert!(
                BLOCKS.iter().any(|(n, ..)| n == k),
                "нет подсказки блока {k}"
            );
        }
        for m in reyvec_ui::modifier_names() {
            assert!(
                MODIFIERS.iter().any(|(n, _)| n == m),
                "нет подсказки модификатора {m}"
            );
            assert!(
                super::super::quick_more::HINTS
                    .iter()
                    .chain(MORE_ABOUT)
                    .any(|(n, _)| n == m),
                "нет описания модификатора {m}"
            );
        }
    }

    #[test]
    fn hover_card_after_a_pause_or_with_alt() {
        use crate::editor::mouse_build::Bot;
        use egui::{Event, Modifiers, pos2};
        let dir = std::env::temp_dir().join(format!("reyvec-signs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/sign.rui"),
            "screen SignScreen {\n    Text(\"x\").background(#FF8800)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("SignScreen");
        bot.click("Текстовый");
        // Мышь левее квадратика цвета ведём по строке, пока не встанет на «background».
        let sw = bot.find("Цвет #FF8800").rect;
        let word = |bot: &Bot| {
            let t = bot.ui.ui_screens().text.as_ref().unwrap();
            t.sign.as_ref().map(|(r, _)| t.text[r.clone()].to_owned())
        };
        let mut x = sw.left();
        while word(&bot).as_deref() != Some("background") {
            x -= 3.0;
            assert!(
                x > sw.left() - 300.0,
                "мышь не нашла слово: {:?}",
                word(&bot)
            );
            bot.frame(vec![Event::PointerMoved(pos2(x, sw.center().y))]);
        }
        let head = ".background(#цвет | gradient(…) | image(\"…\") | frame(\"…\", slice: n))";
        assert!(bot.all(head).is_empty(), "сразу без Alt — рано");
        // С Alt — сразу.
        bot.frame(vec![Event::ModifiersChanged(Modifiers::ALT)]);
        bot.frame(vec![Event::ModifiersChanged(Modifiers::ALT)]);
        bot.find(head);
        bot.find("фон: цвет, градиент, картинка");
        bot.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        bot.frame(vec![]);
        assert!(bot.all(head).is_empty());
        // Без Alt — после паузы.
        std::thread::sleep(SIGN_AFTER);
        bot.frame(vec![]);
        bot.frame(vec![]);
        bot.find(head);
        // Ушла мышь со слова — карточки нет.
        bot.frame(vec![Event::PointerMoved(pos2(
            sw.right() + 300.0,
            sw.center().y,
        ))]);
        bot.frame(vec![]);
        assert!(bot.all(head).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
