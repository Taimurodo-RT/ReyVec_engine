//! Действия кнопок экрана в тексте файла (И.11и, вкладка «Логика» «Интерфейса»).
//!
//! Действия кнопки — то, что в её фигурных скобках: `Button("Играть") { close() }`.
//! Здесь они читаются строками (как написаны в файле) и пишутся обратно списком; и
//! новая функция Luau дописывается в скрипт рядом с экраном.

use std::path::{Path, PathBuf};

use reyvec_ui::edit::block_at;
use reyvec_ui::model::Element;

/// Место в тексте по строке и столбцу (с единицы, столбец — в буквах), как в
/// [`reyvec_ui::Pos`].
fn offset(src: &str, line: u32, column: u32) -> Option<usize> {
    let start = if line <= 1 {
        0
    } else {
        src.match_indices('\n').nth(line as usize - 2)?.0 + 1
    };
    let rest = &src[start..];
    let col = rest
        .char_indices()
        .nth(column.saturating_sub(1) as usize)
        .map_or(rest.len(), |(i, _)| i);
    Some(start + col)
}

/// Кусок текста без комментариев `// …` (кроме тех, что внутри кавычек), в одну строку.
fn without_comments(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut quoted = false;
        let mut cut = line.len();
        let b = line.as_bytes();
        for i in 0..b.len() {
            match b[i] {
                b'"' if i == 0 || b[i - 1] != b'\\' => quoted = !quoted,
                b'/' if !quoted && b.get(i + 1) == Some(&b'/') => {
                    cut = i;
                    break;
                }
                _ => {}
            }
        }
        let l = line[..cut].trim();
        if !l.is_empty() {
            out.push(l.to_owned());
        }
    }
    out.join(" ")
}

/// Действия кнопки строками, как они написаны в файле: `open(Settings)`, `log("…")`.
pub(crate) fn action_texts(src: &str, el: &Element) -> Vec<String> {
    let Some(block) = block_at(src, el.pos.line, el.pos.column) else {
        return Vec::new();
    };
    let Some(body) = block.body else {
        return Vec::new();
    };
    let mut starts: Vec<usize> = el
        .actions
        .iter()
        .filter(|a| a.pos.file == 0)
        .filter_map(|a| offset(src, a.pos.line, a.pos.column))
        .filter(|o| body.contains(o))
        .collect();
    starts.sort_unstable();
    starts
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let end = starts.get(i + 1).copied().unwrap_or(body.end);
            without_comments(&src[s..end])
        })
        .filter(|t| !t.is_empty())
        .collect()
}

/// Новый текст файла: у кнопки на `line`, `column` в фигурных скобках ровно `list`. Одно
/// действие — в строку с кнопкой, несколько — каждое на своей строке; пустой список
/// убирает скобки.
pub(crate) fn set_actions(
    src: &str,
    line: u32,
    column: u32,
    list: &[String],
) -> Result<String, String> {
    let block = block_at(src, line, column).ok_or("кнопка не найдена в файле")?;
    let inner = match list {
        [] => String::new(),
        [one] => format!(" {{ {one} }}"),
        many => {
            let pad = format!("{}    ", block.indent);
            let lines: String = many.iter().map(|a| format!("\n{pad}{a}")).collect();
            format!(" {{{lines}\n{}}}", block.indent)
        }
    };
    let mut out = src.to_owned();
    match block.body {
        Some(body) => {
            // От пробелов перед `{` до `}` включительно.
            let open = src[..body.start].rfind('{').ok_or("нет «{» у кнопки")?;
            let from = src[..open].trim_end().len();
            let close = body.end + src[body.end..].find('}').ok_or("нет «}» у кнопки")? + 1;
            out.replace_range(from..close, &inner);
        }
        None => out.insert_str(block.head_end, &inner),
    }
    Ok(out)
}

/// Дописать функцию `name` в скрипт `.luau` рядом с экраном: в `<имя файла экрана>.luau`,
/// а если его нет — в первый скрипт папки; скриптов нет — создаётся
/// `<имя файла экрана>.luau`. Функция с таким именем уже есть — файл не меняется.
/// Возвращает путь скрипта.
pub(crate) fn add_function(dir: &Path, screen_file: &str, name: &str) -> Result<PathBuf, String> {
    let ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !ok {
        return Err("имя функции — буквы, цифры и _, не с цифры: new_game".into());
    }
    let stem = Path::new(screen_file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "screen".into());
    let own = dir.join(format!("{stem}.luau"));
    let path = if own.is_file() {
        own
    } else {
        let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "luau"))
            .collect();
        found.sort();
        found.into_iter().next().unwrap_or(own)
    };
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    if super::ui_debug::luau_functions(&old)
        .iter()
        .any(|f| f == name)
    {
        return Ok(path);
    }
    let head = if old.is_empty() {
        format!(
            "-- Функции кнопок экрана {screen_file}. Кнопка зовёт функцию по имени:\n\
             -- Button(\"…\") {{ {name}() }}.\n"
        )
    } else if old.ends_with('\n') {
        old
    } else {
        format!("{old}\n")
    };
    let text = format!("{head}\nfunction {name}()\n    ui.log(\"{name}\")\nend\n");
    crate::editor::disk::write(&path, text)
        .map_err(|e| format!("не записать {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_ui::UiScreen;

    const SRC: &str = "screen Main {\n    Column {\n        Button(\"А\") { open(Other)  // туда\n            log(\"x // не комментарий\") }\n        Button(\"Б\")\n    }\n}\nscreen Other {\n}\n";

    fn texts(src: &str, path: &[usize]) -> Vec<String> {
        let s = UiScreen::parse(src).unwrap();
        action_texts(src, s.element(path).unwrap())
    }

    #[test]
    fn actions_are_read_and_written_back() {
        assert_eq!(
            texts(SRC, &[0, 0]),
            ["open(Other)", "log(\"x // не комментарий\")"]
        );
        assert!(texts(SRC, &[0, 1]).is_empty());
        let at = |src: &str, path: &[usize]| {
            let p = UiScreen::parse(src).unwrap().element(path).unwrap().pos;
            (p.line, p.column)
        };
        let a = at(SRC, &[0, 0]);
        // Одно действие — в строку; кнопке без скобок скобки появляются.
        let one = set_actions(SRC, a.0, a.1, &["back()".into()]).unwrap();
        let b = at(&one, &[0, 1]);
        assert!(
            one.contains("Button(\"А\") { back() }\n        Button(\"Б\")"),
            "{one}"
        );
        let two = set_actions(&one, b.0, b.1, &["close()".into(), "quit()".into()]).unwrap();
        assert!(
            two.contains("Button(\"Б\") {\n            close()\n            quit()\n        }"),
            "{two}"
        );
        assert_eq!(texts(&two, &[0, 1]), ["close()", "quit()"]);
        // Пустой список убирает скобки.
        let none = set_actions(&two, a.0, a.1, &[]).unwrap();
        assert!(none.contains("Button(\"А\")\n"), "{none}");
        UiScreen::parse(&none).unwrap();
    }

    #[test]
    fn new_function_goes_into_the_script_next_to_the_screen() {
        let dir = std::env::temp_dir().join(format!("reyvec-ui-actions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = add_function(&dir, "menu.rui", "start").unwrap();
        assert_eq!(p, dir.join("menu.luau"));
        add_function(&dir, "menu.rui", "start").unwrap();
        add_function(&dir, "menu.rui", "stop").unwrap();
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.matches("function start()").count(), 1, "{text}");
        assert_eq!(
            super::super::ui_debug::luau_functions(&text),
            ["start", "stop"]
        );
        assert!(add_function(&dir, "menu.rui", "2bad").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
