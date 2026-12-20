//! Стили и темы мышью (И.13д) во вкладке «Стиль».
//!
//! - «Тема»: переменные активной темы (`theme Forge { accent = #F5A54A }`) из файлов,
//!   подключённых экраном. Цвет — кнопкой цвета, число — полем; правка пишет значение в
//!   файл темы (комментарий строки остаётся) и видна на всех экранах с этой темой.
//!   Выражения (`var(gap) * 2`) правятся в тексте.
//! - «Стили»: правила `style … { }` подключённых файлов и самого экрана; те, что
//!   действуют на выбранный блок, отмечены. Щелчок открывает правило в «Текстовом» режиме
//!   на его строке.
//! - «Сделать стилем»: своё оформление блока (фон, цвет, шрифт, отступ, скругление,
//!   обводка, прозрачность, тень, свечение, плавность) переезжает в новый стиль-класс
//!   `style имя { … }` в конце файла экрана, а блок получает `.class(имя)`. Выглядит блок
//!   так же: класс сильнее вида блока. Одна правка — один шаг «Отменить».

use std::ops::Range;

use super::*;

/// Модификаторы оформления, которые «Сделать стилем» уносит в стиль. Размеры, место и
/// имена остаются у блока.
const MOVABLE: [&str; 13] = [
    "background",
    "color",
    "font",
    "text_size",
    "padding",
    "radius",
    "border",
    "opacity",
    "shadow",
    "glow",
    "transition",
    "fill",
    "knob",
];

/// Переменная темы в тексте файла.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Var {
    pub(crate) theme: String,
    pub(crate) name: String,
    /// Байты значения (без комментария и пробелов по краям).
    pub(crate) value: Range<usize>,
    pub(crate) line: u32,
}

/// Правило стиля: что выбирает и на какой строке (с 1).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rule {
    pub(crate) selector: String,
    pub(crate) line: u32,
}

/// Строки файла с началом в байтах и кодом без комментария `//` (вне кавычек).
fn code_lines(src: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in src.split_inclusive('\n') {
        let mut in_str = false;
        let mut prev = '\0';
        let mut end = line.trim_end_matches(['\n', '\r']).len();
        for (i, c) in line.char_indices() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            }
            if !in_str && c == '/' && prev == '/' {
                end = end.min(i - 1);
                break;
            }
            prev = c;
        }
        out.push((at, &line[..end]));
        at += line.len();
    }
    out
}

/// Глубина скобок `{ }` в строке кода (без кавычек).
pub(super) fn braces(code: &str) -> i32 {
    let mut in_str = false;
    let mut prev = '\0';
    let mut d = 0;
    for c in code.chars() {
        if c == '"' && prev != '\\' {
            in_str = !in_str;
        }
        if !in_str {
            match c {
                '{' => d += 1,
                '}' => d -= 1,
                _ => {}
            }
        }
        prev = c;
    }
    d
}

/// Переменные тем файла по порядку.
pub(crate) fn theme_vars(src: &str) -> Vec<Var> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut theme: Option<String> = None;
    for (n, (start, code)) in code_lines(src).into_iter().enumerate() {
        let t = code.trim();
        if depth == 0
            && let Some(rest) = t.strip_prefix("theme ")
        {
            theme = rest
                .split(|c: char| c == '{' || c.is_whitespace())
                .next()
                .map(str::to_owned);
        } else if depth == 0 && (t.starts_with("vars ") || t.starts_with("vars{")) {
            // Переменные по умолчанию файла (`vars { }`, раунд 6) — как тема «vars».
            theme = Some("vars".to_owned());
        } else if depth == 1
            && let Some(th) = &theme
            && let Some((name, _)) = t.split_once('=')
        {
            let name = name.trim();
            if !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                let eq = code.find('=').expect("есть =");
                let raw = &code[eq + 1..];
                let lead = raw.len() - raw.trim_start().len();
                let v0 = start + eq + 1 + lead;
                let v1 = v0 + raw.trim().len();
                out.push(Var {
                    theme: th.clone(),
                    name: name.to_owned(),
                    value: v0..v1,
                    line: n as u32 + 1,
                });
            }
        }
        depth += braces(code);
        if depth <= 0 {
            depth = 0;
            theme = None;
        }
    }
    out
}

/// Новое значение переменной: остальное в файле как было.
pub(crate) fn set_var(src: &str, v: &Var, value: &str) -> String {
    let mut s = src.to_owned();
    s.replace_range(v.value.clone(), value);
    s
}

/// Правила `style … {` верхнего уровня файла.
pub(crate) fn rules(src: &str) -> Vec<Rule> {
    let mut out = Vec::new();
    let mut depth = 0;
    for (n, (_, code)) in code_lines(src).into_iter().enumerate() {
        if depth == 0
            && let Some(rest) = code.trim().strip_prefix("style ")
        {
            let sel = rest.split('{').next().unwrap_or(rest).trim();
            out.push(Rule {
                selector: sel.to_owned(),
                line: n as u32 + 1,
            });
        }
        depth = (depth + braces(code)).max(0);
    }
    out
}

/// Имя класса: с маленькой буквы, латиница, цифры и `_`.
fn class_name_ok(name: &str) -> bool {
    let mut c = name.chars();
    c.next().is_some_and(|f| f.is_ascii_lowercase())
        && c.all(|x| x.is_ascii_lowercase() || x.is_ascii_digit() || x == '_')
}

/// «Сделать стилем»: оформление блока в строке `line`, столбце `column` — в новый стиль
/// `name` в конце файла, у блока `.class(name)`. Новый текст файла.
pub(crate) fn make_style(src: &str, line: u32, column: u32, name: &str) -> Result<String, String> {
    if !class_name_ok(name) {
        return Err("имя стиля — с маленькой латинской буквы: card, big_title".into());
    }
    if rules(src).iter().any(|r| r.selector == name) {
        return Err(format!("стиль «{name}» в этом файле уже есть"));
    }
    let block = reyvec_ui::edit::block_at(src, line, column)
        .ok_or_else(|| "блок не нашёлся в тексте файла".to_owned())?;
    let moved: Vec<&reyvec_ui::edit::ModSource> = block
        .mods
        .iter()
        .filter(|m| !m.inner && MOVABLE.contains(&m.name.as_str()))
        .collect();
    if moved.is_empty() {
        return Err("у блока нет своего оформления (фон, цвет, шрифт, рамка…)".into());
    }
    let body: Vec<String> = moved
        .iter()
        .map(|m| format!("    {}", src[m.span.clone()].trim()))
        .collect();
    let names: Vec<String> = moved.iter().map(|m| m.name.clone()).collect();
    let mut text = src.to_owned();
    for n in &names {
        text = reyvec_ui::edit::remove_modifier(&text, line, column, n)?;
    }
    // Класс: дописать к своему `.class(…)` или поставить новый.
    let block = reyvec_ui::edit::block_at(&text, line, column)
        .ok_or_else(|| "блок не нашёлся после правки".to_owned())?;
    let class = block
        .mods
        .iter()
        .find(|m| !m.inner && m.name == "class")
        .and_then(|m| m.args.clone())
        .map(|r| format!("{}, {name}", text[r].trim()))
        .unwrap_or_else(|| name.to_owned());
    text = reyvec_ui::edit::set_modifier(&text, line, column, "class", &class)?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&format!(
        "\n// Стиль из блока (\u{ab}Сделать стилем\u{bb}): блокам с .class({name}).\nstyle {name} {{\n{}\n}}\n",
        body.join("\n")
    ));
    Ok(text)
}

/// Класс, который надо дать блоку вида `type_name`, чтобы правило `selector` его
/// выбрало: `title` → `title`, `Button.danger` у кнопки → `danger`. `None` — правило
/// выбирает не по классу (вид целиком, вложенные) или не для этого вида.
pub(super) fn class_for(selector: &str, type_name: &str) -> Option<String> {
    let simple = |c: &str| {
        !c.is_empty()
            && c.starts_with(|ch: char| ch.is_ascii_lowercase())
            && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    };
    match selector.split_once('.') {
        Some((ty, class)) if ty == type_name && simple(class) => Some(class.to_owned()),
        None if simple(selector) => Some(selector.to_owned()),
        _ => None,
    }
}

/// Место выбранного блока в файле.
fn el_pos(s: &UiScreens) -> reyvec_ui::Pos {
    s.open
        .as_ref()
        .and_then(|o| o.screen.as_ref()?.element(o.selected.as_ref()?))
        .map(|el| el.pos)
        .unwrap_or_default()
}

/// Цвет `#RRGGBB[AA]` из текста (и для быстрой панели цвета, И.14б).
pub(super) fn parse_hex(v: &str) -> Option<[u8; 4]> {
    let h = v.strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some([byte(0)?, byte(2)?, byte(4)?, 255]),
        8 => Some([byte(0)?, byte(2)?, byte(4)?, byte(6)?]),
        _ => None,
    }
}

impl UiScreens {
    /// Стили во вкладке «Откуда» (раунд 10, вместо списка всех стилей под панелью):
    /// какие действуют на выбранный блок и какие к нему подходят — с «Применить» (класс
    /// блоку). Щелчок по имени — правило текстом. Тема здесь не правится (И.14а).
    pub(super) fn block_styles(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (Some(screen), Some(path)) = (open.screen.as_ref(), open.selected.as_ref()) else {
            return;
        };
        let Some(el) = screen.element(path) else {
            return;
        };
        let files: Vec<PathBuf> = screen.files().to_vec();
        let origins: Vec<String> = el.origins.iter().map(|(_, f)| f.clone()).collect();
        // Свои классы блока (без `.look`): к ним добавляется новый.
        let own_classes: Vec<String> =
            reyvec_ui::edit::block_at(&open.src, el.pos.line, el.pos.column)
                .and_then(|b| {
                    let m = b.mods.iter().rfind(|m| !m.inner && m.name == "class")?;
                    let r = m.args.clone()?;
                    Some(
                        open.src[r]
                            .split(',')
                            .map(|c| c.trim().to_owned())
                            .filter(|c| !c.is_empty())
                            .collect(),
                    )
                })
                .unwrap_or_default();
        let mine = el.pos.file == 0;
        let mut acting = Vec::new();
        let mut fitting = Vec::new();
        for f in &files {
            let Some(list) = self.shelf.rules(f) else {
                continue;
            };
            let fname = f
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            for r in list.iter() {
                let mark = format!("{fname}, строка {})", r.line);
                if origins.iter().any(|o| o.ends_with(&mark)) {
                    acting.push((f.clone(), fname.clone(), r.clone()));
                } else if let Some(class) = class_for(&r.selector, &el.type_name)
                    && !el.classes.contains(&class)
                {
                    fitting.push((f.clone(), fname.clone(), r.clone(), class));
                }
            }
        }
        let mut jump: Option<(PathBuf, u32)> = None;
        let mut apply: Option<Edit> = None;
        ui.add_space(GAP_L);
        heading(ui, "СТИЛИ БЛОКА");
        if acting.is_empty() {
            ui.label(
                RichText::new("Ни один стиль файла не действует: всё из темы и самого блока.")
                    .small()
                    .color(MUTED),
            );
        }
        for (f, fname, r) in &acting {
            let text = RichText::new(format!("style {}", r.selector))
                .monospace()
                .color(ACCENT);
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(false, text)
                    .on_hover_text("Действует на этот блок. Щелчок — открыть правило текстом")
                    .clicked()
                {
                    jump = Some((f.clone(), r.line));
                }
                ui.label(RichText::new(fname).small().color(MUTED));
            });
        }
        if !fitting.is_empty() {
            ui.add_space(GAP_M);
            heading(ui, "ПОДХОДЯТ К БЛОКУ");
            for (f, fname, r, class) in &fitting {
                ui.horizontal(|ui| {
                    // Проверка Е.1: «Применить» делает блок таким, как стиль (класс вместо
                    // прежних), а «+» — добавляет класс к прежним, как в CSS.
                    if mine
                        && ui
                            .add(crate::editor::widgets::mini("Применить"))
                            .on_hover_text(format!(
                                "Сделать блок таким: .class({class}) вместо прежних классов. Стиль сразу подействует"
                            ))
                            .clicked()
                    {
                        apply = Some(Edit::Set("class", class.clone()));
                    }
                    if mine
                        && !own_classes.is_empty()
                        && ui
                            .add(crate::editor::widgets::mini("+"))
                            .on_hover_text(format!(
                                "Добавить класс {class} к прежним: .class({}, {class}) — действуют оба стиля",
                                own_classes.join(", ")
                            ))
                            .clicked()
                    {
                        let mut all = own_classes.clone();
                        all.push(class.clone());
                        apply = Some(Edit::Set("class", all.join(", ")));
                    }
                    let text = RichText::new(format!("style {}", r.selector)).monospace();
                    if ui
                        .selectable_label(false, text)
                        .on_hover_text("Щелчок — открыть правило текстом")
                        .clicked()
                    {
                        jump = Some((f.clone(), r.line));
                    }
                    ui.label(RichText::new(fname).small().color(MUTED));
                });
            }
        }
        if let Some(edit) = apply {
            self.apply(&edit, el_pos(self));
        }
        if let Some((path, line)) = jump {
            self.set_mode(Mode::Text);
            if let Ok(mut t) = RuiText::open(&path) {
                t.go_line(line);
                self.text = Some(t);
            }
        }
    }

    /// «Сделать стилем…» у выбранного блока: поле имени и кнопка.
    pub(super) fn style_from_block(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(pos) = open
            .selected
            .as_ref()
            .and_then(|p| open.screen.as_ref()?.element(p))
            .map(|el| el.pos)
        else {
            return;
        };
        if pos.file != 0 {
            return;
        }
        let mut go = false;
        let mut cancel = false;
        match self.style_name.as_mut() {
            None => {
                if ui
                    .button("Сделать стилем…")
                    .on_hover_text(
                        "Оформление блока (фон, цвет, шрифт, рамка, тень…) переедет в новый \
                         стиль, а блок получит его класс. Тот же стиль потом дают другим блокам",
                    )
                    .clicked()
                {
                    self.style_name = Some(String::new());
                }
            }
            Some(name) => {
                ui.horizontal(|ui| {
                    ui.label("Имя стиля");
                    let r = ui.add(
                        crate::editor::widgets::line(name)
                            .hint_text("card")
                            .desired_width(120.0),
                    );
                    go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    go |= ui.button("Создать стиль").clicked();
                    cancel = named_icon(ui, "x", SMALL_ICON, "Отмена", "", true).clicked();
                });
            }
        }
        if cancel {
            self.style_name = None;
        }
        if go && let Some(name) = self.style_name.clone() {
            let name = name.trim().to_owned();
            let made = self.with_src(|src| make_style(src, pos.line, pos.column, &name));
            match made.and_then(|text| self.write(&format!("стиль «{name}»"), text)) {
                Ok(()) => self.style_name = None,
                Err(e) => {
                    if let Some(o) = self.open.as_mut() {
                        o.note = Some(e);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_vars_are_found_and_set_keeping_comments() {
        let src = "// темы\ntheme Forge {\n    panel = #171A21E6   // фон окна\n    gap   = 14\n    big = var(gap) * 2\n}\ntheme Ice {\n    panel = #0E1C2CE6\n}\n";
        let vars = theme_vars(src);
        let names: Vec<(&str, &str, &str)> = vars
            .iter()
            .map(|v| (v.theme.as_str(), v.name.as_str(), &src[v.value.clone()]))
            .collect();
        assert_eq!(
            names,
            [
                ("Forge", "panel", "#171A21E6"),
                ("Forge", "gap", "14"),
                ("Forge", "big", "var(gap) * 2"),
                ("Ice", "panel", "#0E1C2CE6"),
            ]
        );
        let out = set_var(src, &vars[0], "#FF0000FF");
        assert!(
            out.contains("    panel = #FF0000FF   // фон окна\n"),
            "{out}"
        );
        assert_eq!(vars[1].line, 4);
    }

    #[test]
    fn engine_theme_and_styles_are_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let src = std::fs::read_to_string(dir.join("themes/base.rui")).unwrap();
        let vars = theme_vars(&src);
        assert!(
            vars.iter()
                .any(|v| v.theme == "Forge" && v.name == "accent")
        );
        let src = std::fs::read_to_string(dir.join("styles/demo.rui")).unwrap();
        let r = rules(&src);
        assert!(r.iter().any(|r| r.selector == "Button"));
        assert!(r.iter().any(|r| r.selector == "Button.danger"));
    }

    #[test]
    fn make_style_moves_look_and_keeps_the_picture() {
        let dir = std::env::temp_dir().join(format!("reyvec-make-style-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = "screen Main {\n    Column {\n        Rect().size(200, 100).background(#3A3F4A).radius(12).shadow(#00000080, 16, y: 6)\n            .hover { .background(#FF0000) }\n    }\n}\n";
        std::fs::write(dir.join("a.rui"), src).unwrap();
        let (before, ..) = load(&dir, "a.rui").unwrap();
        let el = before.element(&[0, 0]).unwrap();
        let (line, column) = (el.pos.line, el.pos.column);
        let look = el.look;
        let out = make_style(src, line, column, "card").unwrap();
        assert!(out.contains(".class(card)"), "{out}");
        assert!(
            out.contains("style card {\n    .background(#3A3F4A)"),
            "{out}"
        );
        assert!(
            out.contains(".size(200, 100)"),
            "размер остаётся у блока: {out}"
        );
        assert!(
            out.contains(".hover { .background(#FF0000) }"),
            "состояния остаются: {out}"
        );
        std::fs::write(dir.join("a.rui"), &out).unwrap();
        let (after, ..) = load(&dir, "a.rui").expect("новый текст читается");
        let el = after.element(&[0, 0]).unwrap();
        assert_eq!(el.look.background, look.background);
        assert_eq!(el.look.radius, look.radius);
        assert_eq!(el.look.shadow, look.shadow);
        assert!(
            make_style(&out, line, column, "card").is_err(),
            "имя занято"
        );
        assert!(
            make_style(src, line, column, "Card").is_err(),
            "с большой буквы — вид"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// «Сделать стилем…» мышью: имя, Enter — стиль в файле, у блока класс; Ctrl+Z одним
    /// шагом возвращает как было. Справа видно правило и что оно действует на блок.
    #[test]
    fn class_for_picks_the_class_a_rule_wants() {
        assert_eq!(super::class_for("title", "Text").as_deref(), Some("title"));
        assert_eq!(
            super::class_for("Button.danger", "Button").as_deref(),
            Some("danger")
        );
        assert_eq!(super::class_for("Button.danger", "Text"), None);
        assert_eq!(super::class_for("Button", "Button"), None);
        assert_eq!(super::class_for("Row > title", "Text"), None);
    }

    /// Раунд 10: во вкладке «Откуда» — стили блока и подходящие к нему; «Применить» даёт
    /// блоку класс стиля.
    #[test]
    fn fitting_style_is_applied_from_origins() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-fit-style-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить прямоугольник");
        bot.settle();
        bot.click("+ Тень");
        bot.settle();
        bot.click("Сделать стилем…");
        let field = bot
            .widgets
            .iter()
            .find(|w| {
                w.role == egui::accesskit::Role::TextInput
                    && w.value.is_empty()
                    && w.label.is_empty()
            })
            .expect("поле имени")
            .clone();
        bot.click_at(field.rect.center());
        bot.type_text("card");
        bot.settle();
        // Второй прямоугольник (он и выбран): стиль card к нему подходит.
        bot.click("Добавить прямоугольник");
        bot.settle();
        assert_eq!(read().matches(").class(card)").count(), 1, "{}", read());
        bot.click("Откуда");
        bot.find("ПОДХОДЯТ К БЛОКУ");
        bot.click("Применить");
        bot.settle();
        assert_eq!(read().matches(").class(card)").count(), 2, "{}", read());
        // Теперь стиль действует, а «подходящих» больше нет.
        assert!(bot.all("ПОДХОДЯТ К БЛОКУ").is_empty());
        bot.find("style card");
        // Проверка Е.1: у блока уже есть класс, «Применить» другой — класс заменён, а не
        // дописан; «+» — дописан.
        std::fs::write(&file, read() + "\nstyle Rect.flat { .opacity(0.9) }\n").unwrap();
        bot.settle();
        bot.click("Откуда");
        bot.find("ПОДХОДЯТ К БЛОКУ");
        bot.click("Применить");
        bot.settle();
        assert!(read().contains(".class(flat)"), "{}", read());
        assert!(!read().contains(".class(card, flat)"), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn make_style_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir =
            std::env::temp_dir().join(format!("reyvec-make-style-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Создать");
        bot.click("Создать экран");
        let file = dir.join("ui/new_screen.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        bot.click("Добавить прямоугольник");
        bot.settle();
        bot.click("+ Тень");
        bot.settle();
        let before = read();
        bot.click("Сделать стилем…");
        let field = bot
            .widgets
            .iter()
            .find(|w| {
                w.role == egui::accesskit::Role::TextInput
                    && w.value.is_empty()
                    && w.label.is_empty()
            })
            .expect("поле имени")
            .clone();
        bot.click_at(field.rect.center());
        bot.type_text("card");
        bot.settle();
        let after = read();
        assert!(after.contains("style card {"), "{after}");
        assert!(after.contains(".class(card)"), "{after}");
        // Раунд 10: стили блока — во вкладке «Откуда».
        bot.click("Откуда");
        bot.find("style card");
        bot.click("Вид");
        bot.frame(vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        bot.settle();
        assert_eq!(read(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
