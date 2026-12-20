//! Тексты и переводы у выбранного блока (И.13е).
//!
//! У текста с ключом `tr("menu.save")` во вкладке «Стиль» видны поля всех языков папки
//! `ui/lang` (русский — главный): набрали и ушли из поля — слово записано в файл языка
//! (`"menu.save": "Сохранить",`, остальное в файле как было). Пустое поле — «нет
//! перевода» красным: игра покажет слово главного языка. У текста в кавычках —
//! «Сделать переводимым…»: ключ (подсказка из имени экрана), и строка уезжает в главный
//! язык, а в экране остаётся `tr("ключ")`.

use std::ops::Range;

use super::*;

/// Строка в кавычках, как в RON и `.rui`.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Конец строки в кавычках, которая начинается в `src[start]` (`"`): байт после `"`.
fn string_end(src: &str, start: usize) -> Option<usize> {
    let mut esc = false;
    for (i, c) in src[start + 1..].char_indices() {
        match c {
            _ if esc => esc = false,
            '\\' => esc = true,
            '"' => return Some(start + 1 + i + 1),
            _ => {}
        }
    }
    None
}

/// Слово ключа `key` в файле языка: место строки значения (с кавычками) и само слово.
pub(crate) fn lang_value(src: &str, key: &str) -> Option<(Range<usize>, String)> {
    let pat = format!("{}:", quoted(key));
    let mut from = 0;
    while let Some(i) = src[from..].find(&pat) {
        let at = from + i;
        // Не в комментарии: от начала строки до ключа — только пробелы.
        let line_start = src[..at].rfind('\n').map_or(0, |n| n + 1);
        if src[line_start..at].trim().is_empty() {
            let rest = at + pat.len();
            let q = rest + src[rest..].find('"')?;
            let end = string_end(src, q)?;
            let value: String = ron::from_str(&src[q..end]).ok()?;
            return Some((q..end, value));
        }
        from = at + pat.len();
    }
    None
}

/// Ключи файла языка по порядку (строки `"ключ": "слово"` внутри `texts`).
pub(crate) fn lang_keys(src: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let t = line.trim_start();
        let Some(rest) = t.strip_prefix('"') else {
            continue;
        };
        let Some(end) = rest.find('"') else {
            continue;
        };
        let key = &rest[..end];
        if !rest[end + 1..].trim_start().starts_with(':') || !key_ok(key) {
            continue;
        }
        if let Some((_, v)) = lang_value(src, key) {
            out.push((key.to_owned(), v));
        }
    }
    out
}

/// Новое слово ключа `key`: правится строка ключа или дописывается новая в конец
/// `texts: { … }`. Новый текст файла.
pub(crate) fn set_lang_value(src: &str, key: &str, value: &str) -> Result<String, String> {
    if let Some((range, _)) = lang_value(src, key) {
        let mut s = src.to_owned();
        s.replace_range(range, &quoted(value));
        return Ok(s);
    }
    let open = src
        .find("texts:")
        .and_then(|i| src[i..].find('{').map(|j| i + j))
        .ok_or_else(|| "в файле языка нет texts: { … }".to_owned())?;
    // Закрывающая скобка списка: глубина скобок без строк.
    let mut depth = 0;
    let mut i = open;
    let close = loop {
        let Some(c) = src[i..].chars().next() else {
            return Err("в файле языка не закрыт texts: { … }".into());
        };
        match c {
            '"' => {
                i = string_end(src, i).ok_or("строка не закрыта")?;
                continue;
            }
            '/' if src[i..].starts_with("//") => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    break i;
                }
            }
            _ => {}
        }
        i += c.len_utf8();
    };
    // Отступ — как у прежних строк (или 8 пробелов).
    let indent = src[open..close]
        .lines()
        .skip(1)
        .find(|l| l.trim_start().starts_with('"'))
        .map_or("        ".to_owned(), |l| {
            l[..l.len() - l.trim_start().len()].to_owned()
        });
    let line_start = src[..close].rfind('\n').map_or(close, |n| n + 1);
    let before_close = &src[line_start..close];
    let mut s = src.to_owned();
    let line = format!("{indent}{}: {},\n", quoted(key), quoted(value));
    if before_close.trim().is_empty() {
        s.insert_str(line_start, &line);
    } else {
        s.insert_str(close, &format!("\n{line}"));
    }
    Ok(s)
}

/// Шрифт языка в файле языка (`fonts: { "Inter": "NotoSansJP" }`): `to` — вместо
/// `from`, `None` — убрать замену. Нет списка `fonts` — он встаёт после `name`.
pub(crate) fn set_lang_font(src: &str, from: &str, to: Option<&str>) -> Result<String, String> {
    let entry = |s: &str| {
        let open = s
            .find("fonts:")
            .and_then(|i| s[i..].find('{').map(|j| i + j))?;
        let close = open + s[open..].find('}')?;
        Some((open, close))
    };
    let mut s = src.to_owned();
    if entry(&s).is_none() {
        let Some(to) = to else {
            return Ok(s);
        };
        let after_name = s
            .find("name:")
            .and_then(|i| s[i..].find('\n').map(|j| i + j + 1))
            .ok_or_else(|| "в файле языка нет name: …".to_owned())?;
        let indent = &s[s[..after_name - 1].rfind('\n').map_or(0, |n| n + 1)..]
            .chars()
            .take_while(|c| *c == ' ')
            .collect::<String>();
        s.insert_str(
            after_name,
            &format!("{indent}fonts: {{ {}: {} }},\n", quoted(from), quoted(to)),
        );
        return Ok(s);
    }
    let (open, close) = entry(&s).expect("есть");
    // Пары внутри: "из": "в", через запятую.
    let inner = &s[open + 1..close];
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut rest = inner;
    while let Some(a) = rest.find('"') {
        let Some(b) = string_end(rest, a) else { break };
        let key = rest[a + 1..b - 1].to_owned();
        rest = &rest[b..];
        let Some(c) = rest.find('"') else { break };
        let Some(d) = string_end(rest, c) else { break };
        pairs.push((key, rest[c + 1..d - 1].to_owned()));
        rest = &rest[d..];
    }
    pairs.retain(|(k, _)| !k.eq_ignore_ascii_case(from));
    if let Some(to) = to {
        pairs.push((from.to_owned(), to.to_owned()));
    }
    let body = pairs
        .iter()
        .map(|(k, v)| format!("{}: {}", quoted(k), quoted(v)))
        .collect::<Vec<_>>()
        .join(", ");
    s.replace_range(open..=close, &format!("{{ {body} }}"));
    Ok(s)
}

/// Ключ перевода в скобках блока: `Text(tr("menu.save"))` → `menu.save`.
pub(crate) fn tr_key(args: &str) -> Option<String> {
    let i = args.find("tr(")?;
    let rest = &args[i + 3..];
    let q = rest.find('"')?;
    let end = string_end(rest, q)?;
    ron::from_str(&rest[q..end]).ok()
}

/// Ключ из имени экрана и слова: «Новая игра» на экране Main → `main.text_1` (номер —
/// первый свободный).
fn suggest_key(screen: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let base: String = screen
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let base = if base.is_empty() {
        "screen".into()
    } else {
        base
    };
    (1..)
        .map(|n| format!("{base}.text_{n}"))
        .find(|k| !taken(k))
        .expect("бесконечный ряд")
}

/// Ключ: латиница, цифры, `_` и точки.
fn key_ok(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('.')
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

/// Языки папки `ui/lang`: код и путь, главный первым.
pub(super) fn lang_files(ui_dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = reyvec_ui::lang::lang_files(&ui_dir.join("lang")).unwrap_or_default();
    out.sort_by(|a, b| (a.0 != MAIN_LANG, &a.0).cmp(&(b.0 != MAIN_LANG, &b.0)));
    out
}

impl UiScreens {
    /// Переводы выбранного текста: поля языков или «Сделать переводимым…».
    pub(super) fn translations(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(path) = open.selected.clone() else {
            return;
        };
        let Some(el) = screen.element(&path) else {
            return;
        };
        if !(matches!(el.kind, Kind::Text(_)) || el.type_name == "Button") || el.pos.file != 0 {
            return;
        }
        let pos = el.pos;
        let screen_name = screen.current().to_owned();
        let src = open.src.clone();
        let dir = open.dir.clone();
        let Some(block) = reyvec_ui::edit::block_at(&src, pos.line, pos.column) else {
            return;
        };
        let Some(args) = block.args.clone() else {
            return;
        };
        let langs = self.shelf.langs(&dir);
        let mut write: Vec<(PathBuf, String)> = Vec::new();
        let mut make: Option<String> = None;
        let mut cancel = false;
        crate::editor::widgets::fold(RichText::new("Переводы").strong())
            .id_salt("ui-style-langs")
            .default_open(true)
            .show(ui, |ui| {
                if let Some(key) = tr_key(&src[args.clone()]) {
                    ui.label(RichText::new(format!("ключ {key}")).monospace().small());
                    if langs.is_empty() {
                        ui.label(RichText::new("папки ui/lang нет").color(MUTED));
                    }
                    for (code, file) in langs.iter() {
                        let text = self.shelf.text(file).unwrap_or_default();
                        let now = lang_value(&text, &key).map(|(_, v)| v);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [36.0, 18.0],
                                egui::Label::new(RichText::new(code).color(MUTED)),
                            );
                            let id = egui::Id::unique(("lang", code.as_str(), key.as_str()));
                            let mut typed: String = ui
                                .data(|d| d.get_temp(id))
                                .unwrap_or_else(|| now.clone().unwrap_or_default());
                            let r = ui.add(
                                crate::editor::widgets::line(&mut typed)
                                    .hint_text("нет перевода")
                                    .desired_width(f32::INFINITY),
                            );
                            if r.has_focus() {
                                ui.data_mut(|d| d.insert_temp(id, typed.clone()));
                            } else {
                                ui.data_mut(|d| d.remove::<String>(id));
                            }
                            if r.lost_focus() && Some(&typed) != now.as_ref() && !typed.is_empty() {
                                match set_lang_value(&text, &key, &typed) {
                                    Ok(t) => write.push((file.clone(), t)),
                                    Err(e) => {
                                        ui.label(RichText::new(e).small().color(BAD));
                                    }
                                }
                            }
                        });
                        if now.is_none() {
                            ui.label(
                                RichText::new(if *code == MAIN_LANG {
                                    "нет слова в главном языке: игра покажет ключ"
                                } else {
                                    "нет перевода: игра покажет слово главного языка"
                                })
                                .small()
                                .color(BAD),
                            );
                        }
                    }
                } else if src[args.clone()].trim_start().starts_with('"') {
                    if langs.is_empty() {
                        ui.label(
                            RichText::new("Чтобы переводить, нужна папка ui/lang с ru.rlang")
                                .small()
                                .color(MUTED),
                        );
                        return;
                    }
                    match self.tr_key.as_mut() {
                        None => {
                            if ui
                                .button("Сделать переводимым…")
                                .on_hover_text(
                                    "Строка уедет в файл главного языка под ключом, а в экране \
                                     будет tr(\"ключ\"): потом слово можно перевести",
                                )
                                .clicked()
                            {
                                let texts: Vec<String> = langs
                                    .iter()
                                    .filter_map(|(_, f)| std::fs::read_to_string(f).ok())
                                    .collect();
                                let taken =
                                    |k: &str| texts.iter().any(|t| lang_value(t, k).is_some());
                                self.tr_key = Some(suggest_key(&screen_name, &taken));
                            }
                        }
                        Some(key) => {
                            ui.horizontal(|ui| {
                                ui.label("Ключ");
                                let r =
                                    ui.add(crate::editor::widgets::line(key).desired_width(160.0));
                                let enter =
                                    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if enter || ui.button("Создать ключ").clicked() {
                                    make = Some(key.trim().to_owned());
                                }
                                cancel =
                                    named_icon(ui, "x", SMALL_ICON, "Отмена", "", true).clicked();
                            });
                        }
                    }
                }
            });
        if cancel {
            self.tr_key = None;
        }
        let wrote = !write.is_empty();
        for (file, text) in write {
            if let Err(e) = crate::editor::disk::write(&file, text) {
                self.said.push((BAD, format!("перевод не записан: {e}")));
            }
        }
        if wrote {
            self.reload();
        }
        if let Some(key) = make {
            let done = self.make_translatable(&key, pos, &langs);
            match done {
                Ok(()) => self.tr_key = None,
                Err(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.note = Some(e);
                    }
                }
            }
        }
    }

    /// Строка в кавычках блока → слово главного языка под ключом `key`, в экране
    /// `tr("key")`.
    fn make_translatable(
        &mut self,
        key: &str,
        pos: reyvec_ui::Pos,
        langs: &[(String, PathBuf)],
    ) -> Result<(), String> {
        if !key_ok(key) {
            return Err("ключ — латиница, цифры, _ и точки: menu.save".into());
        }
        let (_, main) = langs.first().ok_or("нет файлов языков")?;
        let main_text = std::fs::read_to_string(main).map_err(|e| e.to_string())?;
        if lang_value(&main_text, key).is_some() {
            return Err(format!("ключ «{key}» уже есть"));
        }
        let (screen_text, word) = self.with_src(|src| {
            let block = reyvec_ui::edit::block_at(src, pos.line, pos.column)
                .ok_or("блок не нашёлся в тексте файла")?;
            let args = block.args.ok_or("у блока нет текста")?;
            let q = args.start + src[args.clone()].find('"').ok_or("нет строки в кавычках")?;
            let end = string_end(src, q).ok_or("строка не закрыта")?;
            let word: String = ron::from_str(&src[q..end])
                .map_err(|_| "строка с вставками \\( ) — правится в файле")?;
            if src[q..end].contains("\\(") {
                return Err("строка с вставками \\( ) — правится в файле".into());
            }
            let mut s = src.to_owned();
            s.replace_range(q..end, &format!("tr({})", quoted(key)));
            Ok((s, word))
        })?;
        let new_main = set_lang_value(&main_text, key, &word)?;
        crate::editor::disk::write(main, new_main).map_err(|e| e.to_string())?;
        self.write(&format!("перевод «{key}»"), screen_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANG: &str = "// русский\n(\n    name: \"Русский\",\n    texts: {\n        \"menu.save\": \"Сохранить\",   // кнопка\n        \"menu.quote\": \"Он сказал \\\"да\\\"\",\n    },\n)\n";

    #[test]
    fn lang_fonts_are_written() {
        let src = "(\n    name: \"日本語\",\n    texts: { \"a\": \"b\" },\n)\n";
        let one = super::set_lang_font(src, "Inter", Some("NotoSansJP")).unwrap();
        assert!(
            one.contains("    fonts: { \"Inter\": \"NotoSansJP\" },\n"),
            "{one}"
        );
        let two = super::set_lang_font(&one, "Pixel", Some("Kana")).unwrap();
        assert!(
            two.contains("fonts: { \"Inter\": \"NotoSansJP\", \"Pixel\": \"Kana\" }"),
            "{two}"
        );
        let three = super::set_lang_font(&two, "inter", None).unwrap();
        assert!(three.contains("fonts: { \"Pixel\": \"Kana\" }"), "{three}");
        let t = reyvec_ui::Texts::default();
        let mut t = t;
        t.add("ja", &three, "ja.ron").unwrap();
        assert_eq!(
            t.fonts_of("ja").get("Pixel").map(String::as_str),
            Some("Kana")
        );
    }

    #[test]
    fn lang_keys_are_listed_in_order() {
        let src = "// \"не.ключ\": \"x\"\n(\n    name: \"Русский\",\n    texts: {\n        \"menu.play\": \"Играть\",\n        \"menu.quit\": \"Выйти\",\n    },\n)\n";
        assert_eq!(
            lang_keys(src),
            [
                ("menu.play".to_owned(), "Играть".to_owned()),
                ("menu.quit".to_owned(), "Выйти".to_owned())
            ]
        );
    }

    #[test]
    fn lang_values_are_read_changed_and_added() {
        assert_eq!(lang_value(LANG, "menu.save").unwrap().1, "Сохранить");
        assert_eq!(
            lang_value(LANG, "menu.quote").unwrap().1,
            "Он сказал \"да\""
        );
        assert!(lang_value(LANG, "menu.none").is_none());
        let s = set_lang_value(LANG, "menu.save", "Записать").unwrap();
        assert!(
            s.contains("\"menu.save\": \"Записать\",   // кнопка"),
            "{s}"
        );
        let s = set_lang_value(&s, "menu.new", "Новая \"игра\"").unwrap();
        assert!(
            s.contains("        \"menu.new\": \"Новая \\\"игра\\\"\",\n    },"),
            "{s}"
        );
        assert_eq!(lang_value(&s, "menu.new").unwrap().1, "Новая \"игра\"");
        // Файл по-прежнему читается языком движка.
        let mut t = reyvec_ui::Texts::default();
        t.add("ru", &s, "ru.ron").expect("читается");
        assert_eq!(
            tr_key("tr(\"menu.save\", n: 3)").as_deref(),
            Some("menu.save")
        );
    }

    #[test]
    fn engine_lang_files_take_a_new_key() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/lang");
        for f in ["ru.ron", "en.ron", "ja.ron"] {
            let src = std::fs::read_to_string(dir.join(f)).unwrap();
            let s = set_lang_value(&src, "test.new_key", "слово").unwrap();
            let mut t = reyvec_ui::Texts::default();
            t.add("xx", &s, f)
                .expect("файл языка читается после правки");
            assert_eq!(lang_value(&s, "test.new_key").unwrap().1, "слово");
        }
    }

    /// «Сделать переводимым…» мышью: строка уехала в ru.ron, в экране tr("ключ"), поле
    /// английского пустое с пометкой; набрали перевод — он в en.ron.
    #[test]
    fn text_is_made_translatable_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-langs-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/lang")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let lang = |name: &str| format!("(\n    name: \"{name}\",\n    texts: {{\n    }},\n)\n");
        std::fs::write(dir.join("ui/lang/ru.ron"), lang("Русский")).unwrap();
        std::fs::write(dir.join("ui/lang/en.ron"), lang("English")).unwrap();
        std::fs::write(
            dir.join("ui/menu.rui"),
            "screen Main {\n    Column {\n        Text(\"Привет\")\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        bot.select_ui("Text «Привет»");
        bot.click("Сделать переводимым…");
        bot.click("Создать ключ");
        bot.settle();
        let screen = std::fs::read_to_string(dir.join("ui/menu.rui")).unwrap();
        assert!(screen.contains("Text(tr(\"main.text_1\"))"), "{screen}");
        let ru = std::fs::read_to_string(dir.join("ui/lang/ru.ron")).unwrap();
        assert_eq!(lang_value(&ru, "main.text_1").unwrap().1, "Привет");
        bot.select_ui("Text «Привет»");
        bot.find("нет перевода: игра покажет слово главного языка");
        let en = bot
            .widgets
            .iter()
            .filter(|w| w.role == egui::accesskit::Role::TextInput && w.value.is_empty())
            .max_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))
            .expect("поле английского")
            .clone();
        bot.click_at(en.rect.center());
        bot.type_text("Hello");
        bot.settle();
        let en = std::fs::read_to_string(dir.join("ui/lang/en.ron")).unwrap();
        assert_eq!(lang_value(&en, "main.text_1").unwrap().1, "Hello");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
