//! Быстрые панели текстового режима, которым нужен проект (И.14е3): ключ перевода
//! `tr("…")` — поля всех языков (№11), переход `open(Экран)` — экраны файла (№12),
//! функция кнопки `new_game()` — функции скриптов `.luau` рядом и «Новая функция» (№13),
//! и подсказка модификаторов после точки (№17).

use std::ops::Range;
use std::path::{Path, PathBuf};

/// Модификаторы для подсказки после точки: имя и что делает.
pub(crate) const HINTS: &[(&str, &str)] = &[
    ("padding", "отступы внутри блока"),
    ("margin", "отступы снаружи блока"),
    ("spacing", "промежуток между детьми"),
    ("size", "ширина и высота"),
    ("width", "ширина"),
    ("height", "высота"),
    ("grow", "растягиваться на свободное место"),
    ("align", "место у родителя"),
    ("background", "фон: цвет, градиент, картинка"),
    ("radius", "скругление углов"),
    ("border", "рамка: цвет и толщина"),
    ("opacity", "прозрачность"),
    ("color", "цвет текста"),
    ("text_size", "размер букв"),
    ("font", "шрифт: Inter или файл из ui/fonts"),
    ("weight", "толщина букв (у значка — толщина линий)"),
    ("text_align", "как ставить строки: слева, по центру, справа"),
    ("text_outline", "обводка букв"),
    ("text_shadow", "тень букв"),
    ("text_glow", "свечение букв"),
    ("link_color", "цвет ссылок {a=…} в тексте"),
    ("link_line", "черта под ссылками: true или false"),
    ("line_height", "расстояние между строками"),
    ("letter_spacing", "расстояние между буквами"),
    ("indent", "отступ первой строки абзаца"),
    ("max_lines", "не больше стольких строк, дальше многоточие"),
    ("text_case", "ЗАГЛАВНЫЕ или строчные буквы"),
    ("line_break", "где можно переносить строку"),
    ("vertical", "текст столбцами сверху вниз"),
    ("shadow", "тень"),
    ("glow", "свечение"),
    ("transition", "плавность перемен вида"),
    ("enter", "как блок появляется с экраном"),
    ("offset", "сдвиг без перемены раскладки"),
    ("free", "свободно: x, y от угла родителя"),
    ("anchor", "привязка к краю экрана или к предмету"),
    (
        "role",
        "роль экрана для сюжета: какие реплики он показывает",
    ),
    ("rotate", "поворот в градусах"),
    ("scale", "увеличение вокруг середины"),
    ("animation", "анимация из ключевых кадров"),
    ("class", "стили-классы блока"),
    ("var", "своя переменная для блока и детей"),
    ("tone", "цвет роли внутри: .tone(error)"),
    ("look", "вид элемента из темы: .look(filled)"),
    (
        "state_layer",
        "подсветка наведения и нажатия: .state_layer(off)",
    ),
    ("id", "имя блока для игры"),
    ("visible", "показывать ли блок"),
    ("disabled", "кнопка выключена"),
    ("fill", "заливка полоски"),
    ("knob", "ручка ползунка"),
    ("value", "значение полоски и ползунка"),
    ("drag", "можно тащить мышью"),
    ("drop", "принимает перетащенное"),
    ("follow", "стоит над предметом мира"),
    ("hotkey", "клавиша действия игры нажимает блок"),
    ("sound", "звук нажатия; в состоянии — звук входа в него"),
    ("tip", "подсказка пузырём при наведении"),
    ("alt", "что скажет озвучка для незрячих"),
    ("announce", "озвучка читает, когда слова меняются"),
    ("press", "нажимается: действие в скобках блока"),
    ("toggle", "нажатие переключает да/нет в данных"),
    ("choose", "нажатие выбирает значение в данных"),
    ("focusable", "берёт фокус клавишами и геймпадом"),
    ("slide", "тянется: число в данных"),
    ("hover", "вид под мышью { … }"),
    ("pressed", "вид нажатого { … }"),
    ("focus", "вид в фокусе клавиатуры { … }"),
    ("checked", "вид включённого { … }"),
    ("selected", "вид выбранного из группы { … }"),
    ("dragged", "вид, пока тянут { … }"),
    ("open", "вид раскрытого { … }"),
    ("held", "вид удерживаемого (дольше полсекунды) { … }"),
    ("drop_hover", "вид места, над которым несут { … }"),
    ("expand", "раскрывает тело: да/нет в данных"),
    ("tier", "ярус экрана в стопке игры: .tier(menu)"),
    ("when", "вид при условии (…) { … }"),
];

/// Состояния: после имени идут фигурные скобки, а не круглые.
const STATES: [&str; 9] = [
    "hover",
    "pressed",
    "focus",
    "checked",
    "selected",
    "dragged",
    "open",
    "held",
    "drop_hover",
];

/// Сколько строк подсказки видно сразу.
pub(crate) const HINT_ROWS: usize = 8;

/// Что вставить вместо набранного начала: текст и где после этого курсор (в буквах от
/// начала вставки).
pub(crate) fn hint_insert(name: &str) -> (String, usize) {
    if STATES.contains(&name) {
        (format!("{name} {{ }}"), name.chars().count() + 3)
    } else if name == "disabled" {
        (format!("{name}()"), name.chars().count() + 2)
    } else {
        (format!("{name}()"), name.chars().count() + 1)
    }
}

/// Подходящие модификаторы для начала `prefix`.
pub(crate) fn hints_for(prefix: &str) -> Vec<(&'static str, &'static str)> {
    HINTS
        .iter()
        .filter(|(n, _)| n.starts_with(prefix) && *n != prefix)
        .copied()
        .collect()
}

/// Набирают имя модификатора: байт `at` сразу за `.` или за буквами после неё, а перед
/// точкой — конец блока или модификатора (`)`, `}`) или начало строки цепочки. Где
/// набранное начало (байты).
pub(crate) fn hint_at(text: &str, at: usize) -> Option<Range<usize>> {
    if at > text.len() || !text.is_char_boundary(at) {
        return None;
    }
    let start = super::quick::word_start(text, at);
    let dot = start.checked_sub(1)?;
    if text.as_bytes()[dot] != b'.' {
        return None;
    }
    let line_start = text[..dot].rfind('\n').map_or(0, |i| i + 1);
    let lead = &text[line_start..dot];
    let ok = lead.trim().is_empty() || matches!(lead.trim_end().chars().last(), Some(')' | '}'));
    if !ok || lead.contains("//") {
        return None;
    }
    (!hints_for(&text[start..at]).is_empty()).then_some(start..at)
}

/// Экраны файла: `screen Имя` и `overlay Имя` (старое `layer Имя`) верхнего уровня.
pub(crate) fn screens_in(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let t = l
                .strip_prefix("screen ")
                .or_else(|| l.strip_prefix("overlay "))
                .or_else(|| l.strip_prefix("layer "))?;
            let name = t.split(|c: char| c == '{' || c.is_whitespace()).next()?;
            (!name.is_empty()).then(|| name.to_owned())
        })
        .collect()
}

/// Функции скриптов `.luau` в папке `dir`: имя и файл.
pub(crate) fn functions_near(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "luau"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap_or_default();
        for n in super::debug::luau_functions(&src) {
            out.push((n, f.clone()));
        }
    }
    out
}

/// Команды интерфейса в действиях кнопки: это не функции скриптов.
pub(crate) const COMMANDS: [&str; 10] = [
    "open",
    "url",
    "back",
    "close",
    "quit",
    "log",
    "next_lang",
    "next_theme",
    "tr",
    "var",
];

/// Имя функции под байтом `at`: `имя()` с пустыми скобками в действиях кнопки (после
/// `{` на той же строке или на своей строке). Где имя (байты).
pub(crate) fn function_at(text: &str, at: usize) -> Option<Range<usize>> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    let start = super::quick::word_start(text, at);
    let end = text[at..]
        .find(|c: char| !word(c))
        .map_or(text.len(), |i| at + i);
    let name = &text[start..end];
    if name.is_empty() || COMMANDS.contains(&name) || name.starts_with(|c: char| c.is_ascii_digit())
    {
        return None;
    }
    if !text[end..].starts_with("()") {
        return None;
    }
    // Слева — `{` или `;`/начало строки: это действие, а не модификатор `.имя()`.
    let left = text[..start].trim_end_matches([' ', '\t']);
    matches!(left.chars().last(), Some('{' | '\n' | ';')).then_some(start..end)
}

/// Языки проекта для ключа `key`: код, файл и текст (`None` — перевода нет).
pub(crate) fn tr_values(ui_dir: &Path, key: &str) -> Vec<(String, PathBuf, Option<String>)> {
    let mut langs = reyvec_ui::lang::lang_files(&ui_dir.join("lang")).unwrap_or_default();
    langs.sort_by(|a, b| (a.0 != "ru", &a.0).cmp(&(b.0 != "ru", &b.0)));
    langs
        .into_iter()
        .map(|(code, path)| {
            let src = std::fs::read_to_string(&path).unwrap_or_default();
            let v = super::langs::lang_value(&src, key).map(|(_, v)| v);
            (code, path, v)
        })
        .collect()
}

/// Записать перевод `value` ключа `key` в файл языка `path`.
pub(crate) fn write_tr(path: &Path, key: &str, value: &str) -> Result<(), String> {
    let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let out = super::langs::set_lang_value(&src, key, value)?;
    crate::editor::disk::write(path, &out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_letters_never_break_the_lookups() {
        // Ошибка с ПК Романа: «start byte index … is inside 'з'» — слово искалось
        // с `+ 1` за русской буквой. Каждое место текста с русскими словами — без паники.
        let src = "// заметка: значок\nscreen М {\n    Button(\"Звук\") { звук() }\n    Text(tr(\"меню.звук\")).заметка\n    Icon(\"star\") Rect().з(1)\n}\n";
        for at in 0..=src.len() {
            let _ = function_at(src, at);
            let _ = hint_at(src, at);
            let _ = super::super::quick::value_at(src, at);
        }
    }

    #[test]
    fn hints_screens_and_functions_are_found() {
        let src = "screen Main {\n    Button(\"Играть\") { new_game() }\n    Text(\"a\").pa\n    .ra\n    Button(\"b\") { open(Settings) }\n}\nlayer Hud { }\nscreen Settings { }\n";
        let at = |s: &str| src.find(s).unwrap();
        // После `)` и в начале строки цепочки — подсказка; набранное — начало.
        let r = hint_at(src, at(".pa") + 3).unwrap();
        assert_eq!(&src[r], "pa");
        assert_eq!(hints_for("pa"), [("padding", "отступы внутри блока")]);
        let r = hint_at(src, at(".ra") + 3).unwrap();
        assert_eq!(&src[r], "ra");
        let r = hint_at(src, at(".ra") + 1).unwrap();
        assert!(r.is_empty());
        // Число с точкой и текст — не подсказка.
        assert!(hint_at("x(0.5)", 3).is_none());
        assert!(hint_at("// a.b", 4).is_none());
        assert_eq!(hint_insert("hover"), ("hover { }".into(), 8));
        assert_eq!(hint_insert("size"), ("size()".into(), 5));
        assert_eq!(screens_in(src), ["Main", "Hud", "Settings"]);
        // Функция кнопки — имя с пустыми скобками в действиях, не команда.
        let r = function_at(src, at("new_game") + 2).unwrap();
        assert_eq!(&src[r], "new_game");
        assert!(function_at(src, at("open(") + 1).is_none());
        assert!(function_at("Text(\"a\").disabled()", 12).is_none());
    }
}
