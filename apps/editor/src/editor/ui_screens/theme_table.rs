//! Тема — открыть её файл (И.14д): таблица всех базовых видов блоков, нарисованная этой
//! темой, справа — переменные темы (цвет кнопкой, число полем). Правка пишется в файл
//! темы и сразу видна в таблице и на всех экранах с этой темой. Базовые стили
//! (`style Button { … }` внутри темы) правят в «Текстовом» режиме: квадратики цвета и
//! быстрые панели там же.
//!
//! Там же «Тема и стили экрана» в шестерёнке: какой файл темы (системный или свой) и
//! какой файл стилей поверх него подключает экран — строки `theme(…)` и `styles(…)` в
//! его `head`.

use std::ops::Range;

use super::styles::{Var, set_var, theme_vars};
use super::*;

/// Как называется экран таблицы (имя главного «файла» для ошибок и разбора).
const TABLE_SUFFIX: &str = ".таблица";

/// Файл — тема, а не экраны: `.ruit` или `.rui`, где есть `theme`, но нет экранов.
pub(super) fn is_theme_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("ruit") => true,
        Some("rui") => std::fs::read_to_string(path).is_ok_and(|t| {
            let starts = |w: &str| t.lines().any(|l| l.trim_start().starts_with(w));
            starts("theme ") && !starts("screen ") && !starts("layer ")
        }),
        _ => false,
    }
}

/// Экран-таблица для файла темы `file` (путь от папки экрана): все виды блоков рядами,
/// подпись слева. Состояния: обычное и выключенное рядом, наведение — мышью.
pub(super) fn table_text(file: &str) -> String {
    let rows: [(&str, &str); 9] = [
        ("Текст", r#"Text("Обычный текст") Text("Крупный").font(36)"#),
        (
            "Кнопка",
            r#"Button("Кнопка") Button("Выключена").disabled() Button("Ещё одна")"#,
        ),
        ("Полоска", "Bar(0.65).width(260)"),
        (
            "Ползунок",
            "Slider($settings.theme_table.slider, from: 0, to: 1).width(260)",
        ),
        ("Переключатель", "Toggle($settings.theme_table.toggle)"),
        (
            "Поле ввода",
            "TextField($settings.theme_table.name).width(300)",
        ),
        ("Прямоугольник", "Rect().size(120, 56)"),
        (
            "Столбец и строка",
            r#"Column { Text("один") Text("два") } Row { Text("три") Text("четыре") }"#,
        ),
        (
            "Сетка, стопка, прокрутка",
            r#"Grid(columns: 2) { Text("1") Text("2") Text("3") Text("4") } Stack { Rect().size(40) Text("·") } Scroll { Text("строка") Text("строка") }.height(60) Spacer()"#,
        ),
    ];
    let mut s = format!(
        "// Таблица темы «{file}» — её не пишут в файл, она только показывает тему.\nhead {{ theme(\"{file}\") }}\n\nscreen Тема {{\n    Column(spacing: 22) {{\n"
    );
    for (name, body) in rows {
        s.push_str(&format!(
            "        Row(spacing: 28) {{ Text(\"{name}\").width(260).opacity(0.6) {body} }}\n"
        ));
    }
    s.push_str("    }.padding(48)\n}\n");
    s
}

/// Разобрать таблицу темы `dir/file`.
pub(super) fn load_table(
    dir: &Path,
    file: &str,
    theme_text: Option<&str>,
) -> Result<UiScreen, String> {
    let main = format!("{file}{TABLE_SUFFIX}");
    let table = table_text(file);
    match theme_text {
        // Тему дали текстом (правка не записана): читается она, остальное — с диска.
        Some(t) => {
            let mut read = |p: &str| {
                if p == file {
                    Ok(t.to_owned())
                } else {
                    std::fs::read_to_string(dir.join(p)).map_err(|e| e.to_string())
                }
            };
            UiScreen::parse_with(&table, &main, &mut read).map_err(|e| show(&e, file))
        }
        None => UiScreen::load_text(dir, &main, &table).map_err(|e| show(&e, file)),
    }
}

/// Что подключает `head` файла экрана: путь темы и пути стилей, как написаны.
pub(super) fn head_of(src: &str) -> (Option<String>, Vec<String>) {
    let Some((_, body)) = head_span(src) else {
        return (None, Vec::new());
    };
    let mut theme = None;
    let mut styles = Vec::new();
    for (kind, path, _) in includes(&src[body]) {
        match kind {
            "theme" if theme.is_none() => theme = Some(path),
            "styles" => styles.push(path),
            _ => {}
        }
    }
    (theme, styles)
}

/// Где `head { … }`: весь блок и его тело (байты).
fn head_span(src: &str) -> Option<(Range<usize>, Range<usize>)> {
    let mut at = 0;
    for line in src.split_inclusive('\n') {
        let t = line.trim_start();
        if t.starts_with("//") || t.is_empty() {
            at += line.len();
            continue;
        }
        if !t.starts_with("head") {
            return None;
        }
        let start = at + (line.len() - t.len());
        let open = start + src[start..].find('{')?;
        let close = open + src[open..].find('}')?;
        return Some((start..close + 1, open + 1..close));
    }
    None
}

/// Строки `theme("…")` и `styles("…")` тела `head`: вид, путь и место в теле.
fn includes(body: &str) -> Vec<(&'static str, String, Range<usize>)> {
    let mut out = Vec::new();
    for kind in ["theme", "styles"] {
        let pat = format!("{kind}(\"");
        let mut from = 0;
        while let Some(i) = body[from..].find(&pat) {
            let s = from + i;
            let p0 = s + pat.len();
            let Some(len) = body[p0..].find("\")") else {
                break;
            };
            out.push((kind, body[p0..p0 + len].to_owned(), s..p0 + len + 2));
            from = p0 + len + 2;
        }
    }
    out.sort_by_key(|(.., r)| r.start);
    out
}

/// Новый текст файла экрана: в `head` тема `theme` (`None` — убрать) или первый файл
/// стилей `styles` (`None` — убрать все). Нет `head` — он появляется в начале файла.
pub(super) fn set_head(src: &str, kind: &str, path: Option<&str>) -> String {
    let line = |p: &str| format!("{kind}(\"{p}\")");
    let Some((block, body)) = head_span(src) else {
        let Some(p) = path else {
            return src.to_owned();
        };
        return format!("head {{ {} }}\n\n{src}", line(p));
    };
    let inner = &src[body.clone()];
    let found: Vec<Range<usize>> = includes(inner)
        .into_iter()
        .filter(|(k, ..)| *k == kind)
        .map(|(.., r)| r)
        .collect();
    let mut new_inner = inner.to_owned();
    match (found.first(), path) {
        (Some(r), Some(p)) => new_inner.replace_range(r.clone(), &line(p)),
        (Some(_), None) => {
            for r in found.iter().rev() {
                new_inner.replace_range(r.clone(), "");
            }
        }
        (None, Some(p)) => {
            // Тема — первой строкой, стили — последними.
            if kind == "theme" {
                new_inner = format!(" {}{}", line(p), new_inner.trim_end_matches(' '));
                if !new_inner.ends_with(char::is_whitespace) {
                    new_inner.push(' ');
                }
            } else {
                let t = new_inner.trim_end().to_owned();
                new_inner = format!("{t} {} ", line(p));
            }
        }
        (None, None) => {}
    }
    let tidy: String = new_inner
        .split(' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let new_inner = if new_inner.contains('\n') {
        new_inner
    } else if tidy.is_empty() {
        " ".to_owned()
    } else {
        format!(" {tidy} ")
    };
    if new_inner.trim().is_empty() {
        // Пустой head не нужен.
        let mut end = block.end;
        while src[end..].starts_with('\n') {
            end += 1;
        }
        return format!("{}{}", &src[..block.start], &src[end..]);
    }
    format!("{}{new_inner}{}", &src[..body.start], &src[body.end..])
}

/// Файлы темы или стилей проекта (пути от `ui/` без расширения) по папке `folder`.
fn files_in(ui_dir: &Path, folder: &str, theme: bool) -> Vec<String> {
    all_rui_files(ui_dir)
        .into_iter()
        .filter(|p| p.starts_with(folder))
        .filter(|p| {
            let full = ui_dir.join(p);
            if theme {
                is_theme_file(&full)
            } else {
                !is_theme_file(&full) && !has_screen(&full)
            }
        })
        .map(|p| p.with_extension("").to_string_lossy().replace('\\', "/"))
        .collect()
}

impl UiScreens {
    /// Открыта таблица темы.
    pub(crate) fn theme_table(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.table)
    }

    /// Справа у таблицы темы: переменные темы, которая видна в таблице.
    pub(super) fn theme_props(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let path = Self::path_of(open);
        let now = open
            .screen
            .as_ref()
            .and_then(|s| s.theme())
            .map(str::to_owned);
        heading(ui, "ТЕМА");
        ui.label(
            RichText::new(
                "Таблица показывает все виды блоков в этой теме. Цвета и числа темы — здесь; \
                 базовые стили (style Button { … } внутри темы) — в «Текстовом» режиме.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(GAP_M);
        let src = std::fs::read_to_string(&path).unwrap_or_default();
        let vars: Vec<Var> = theme_vars(&src)
            .into_iter()
            .filter(|v| now.as_ref().is_none_or(|t| *t == v.theme))
            .collect();
        let mut change: Option<(Var, String)> = None;
        egui::Grid::new("theme-vars")
            .num_columns(2)
            .spacing([GAP_L, GAP_S])
            .show(ui, |ui| {
                for v in &vars {
                    let raw = src[v.value.clone()].to_owned();
                    ui.label(v.name.as_str());
                    if let Some([r, g, b, a]) = super::styles::parse_hex(&raw) {
                        let mut c = Color32::from_rgba_unmultiplied(r, g, b, a);
                        let resp = egui::color_picker::color_edit_button_srgba(
                            ui,
                            &mut c,
                            egui::color_picker::Alpha::OnlyBlend,
                        );
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::Role::Button,
                                true,
                                format!("Цвет темы {}", v.name),
                            )
                        });
                        if resp.changed() {
                            change =
                                Some((v.clone(), reyvec_ui::edit::hex(c.to_srgba_unmultiplied())));
                        }
                    } else if let Ok(mut n) = raw.parse::<f32>() {
                        if ui
                            .add(egui::DragValue::new(&mut n).speed(0.5).max_decimals(2))
                            .changed()
                        {
                            change = Some((v.clone(), reyvec_ui::edit::number(n)));
                        }
                    } else {
                        ui.label(RichText::new(raw).monospace().color(TEXT_DIM))
                            .on_hover_text("Формула — правится в «Текстовом» режиме");
                    }
                    ui.end_row();
                }
            });
        if let Some((v, value)) = change {
            let text = set_var(&src, &v, &value);
            if let Err(e) = self.put(&format!("тема: {}", v.name), text)
                && let Some(o) = self.open.as_mut()
            {
                o.note = Some(e);
            }
        }
    }

    /// В шестерёнке: файл темы и файл стилей экрана (пишутся в его `head`).
    pub(super) fn screen_head_settings(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            return;
        };
        if open.table || open.screen.is_none() {
            return;
        }
        let Some(ui_dir) = self.dir.clone() else {
            return;
        };
        let (theme, styles) = head_of(&open.src);
        let mut themes: Vec<String> = reyvec_ui::SYSTEM_THEMES
            .iter()
            .map(|(n, _)| format!("{}{n}", reyvec_ui::SYSTEM))
            .collect();
        themes.extend(files_in(&ui_dir, "themes", true));
        let style_files = files_in(&ui_dir, "styles", false);
        let mut pick: Option<(&str, Option<String>)> = None;
        ui.add_space(GAP_M);
        heading(ui, "ТЕМА И СТИЛИ ЭКРАНА");
        ui.label(
            RichText::new("Пишется в head файла: тема снизу, файл стилей поверх неё")
                .small()
                .color(MUTED),
        );
        // Списком, а не выпадающим списком: он внутри всплывающего окна шестерёнки.
        let mut list =
            |ui: &mut Ui, title: &str, kind: &'static str, now: Option<&String>, all: &[String]| {
                ui.label(RichText::new(title).color(TEXT_DIM));
                ui.horizontal_wrapped(|ui| {
                    if ui.selectable_label(now.is_none(), "—").clicked() && now.is_some() {
                        pick = Some((kind, None));
                    }
                    for t in all {
                        let on = now == Some(t);
                        if ui.selectable_label(on, t.as_str()).clicked() && !on {
                            pick = Some((kind, Some(t.clone())));
                        }
                    }
                });
            };
        list(ui, "Файл темы", "theme", theme.as_ref(), &themes);
        list(ui, "Файл стилей", "styles", styles.first(), &style_files);
        if let Some((kind, path)) = pick {
            let Some(open) = self.open.as_ref() else {
                return;
            };
            // Путь в head — от папки экрана, а списки — от `ui/`.
            let rel = path.map(|p| {
                if p.starts_with(reyvec_ui::SYSTEM) {
                    return p;
                }
                let up = open
                    .dir
                    .strip_prefix(&ui_dir)
                    .map_or(0, |r| r.components().count());
                format!("{}{p}", "../".repeat(up))
            });
            let text = set_head(&open.src, kind, rel.as_deref());
            let label = if kind == "theme" {
                "тема экрана"
            } else {
                "стили экрана"
            };
            if let Err(e) = self.write(label, text)
                && let Some(o) = self.open.as_mut()
            {
                o.note = Some(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn head_lines_change_one_by_one() {
        let src = "// Меню\nhead { theme(\"themes/base\") styles(\"styles/demo\") styles(\"styles/b\") }\n\nscreen A { Text(\"a\") }\n";
        assert_eq!(
            head_of(src),
            (
                Some("themes/base".into()),
                vec!["styles/demo".into(), "styles/b".into()]
            )
        );
        let t = set_head(src, "theme", Some("system:light"));
        assert!(
            t.contains(
                "head { theme(\"system:light\") styles(\"styles/demo\") styles(\"styles/b\") }"
            ),
            "{t}"
        );
        let t = set_head(src, "styles", Some("styles/hud"));
        assert!(
            t.contains("theme(\"themes/base\") styles(\"styles/hud\") styles(\"styles/b\")"),
            "{t}"
        );
        let t = set_head(src, "styles", None);
        assert!(t.contains("head { theme(\"themes/base\") }"), "{t}");
        // Убрали всё — head уходит.
        let t = set_head(&set_head(src, "styles", None), "theme", None);
        assert_eq!(t, "// Меню\nscreen A { Text(\"a\") }\n");
        // Нет head — появляется в начале; тема встаёт первой.
        let bare = "screen A { Text(\"a\") }\n";
        let t = set_head(bare, "styles", Some("styles/s"));
        assert_eq!(
            t,
            "head { styles(\"styles/s\") }\n\nscreen A { Text(\"a\") }\n"
        );
        let t = set_head(&t, "theme", Some("system:forge"));
        assert!(
            t.starts_with("head { theme(\"system:forge\") styles(\"styles/s\") }"),
            "{t}"
        );
        assert_eq!(set_head(bare, "theme", None), bare);
    }

    #[test]
    fn theme_files_and_table_screen() {
        let dir = std::env::temp_dir().join(format!("reyvec-theme-table-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(
            dir.join("themes/t.ruit"),
            reyvec_ui::system_theme("light").unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("themes/old.rui"), "theme Old { a = #000000 }").unwrap();
        std::fs::write(dir.join("menu.rui"), "screen M { Text(\"a\") }").unwrap();
        assert!(is_theme_file(&dir.join("themes/t.ruit")));
        assert!(is_theme_file(&dir.join("themes/old.rui")));
        assert!(!is_theme_file(&dir.join("menu.rui")));
        assert_eq!(files_in(&dir, "themes", true), ["themes/old", "themes/t"]);
        // Таблица собирается в любой системной теме и в теме проекта.
        let ui = load_table(&dir.join("themes"), "t.ruit", None).unwrap();
        assert_eq!(ui.theme(), Some("Light"));
        let ui = load_table(&dir.join("themes"), "old.rui", None).unwrap();
        assert_eq!(ui.theme(), Some("Old"));
        // Правка, ещё не записанная: тема берётся из текста.
        let e = load_table(&dir.join("themes"), "t.ruit", Some("theme T { a = }")).err();
        assert!(e.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn key(bot: &mut crate::editor::mouse_build::Bot, key: egui::Key, modifiers: egui::Modifiers) {
        bot.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        bot.settle();
    }

    #[test]
    fn theme_table_and_screen_head_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-theme-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui/themes")).unwrap();
        std::fs::create_dir_all(dir.join("ui/styles")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let theme = dir.join("ui/themes/my.ruit");
        std::fs::write(&theme, reyvec_ui::system_theme("light").unwrap()).unwrap();
        std::fs::write(
            dir.join("ui/styles/extra.ruis"),
            "style big { .font(40) }\n",
        )
        .unwrap();
        let menu = dir.join("ui/menu.rui");
        std::fs::write(
            &menu,
            "head { theme(\"themes/my\") }\n\nscreen ThemedMenu {\n    Button(\"Играть\")\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.click("Открыть");
        bot.click("ThemedMenu");
        // Шестерёнка: тема и стили экрана пишутся в head.
        bot.click("Настройки просмотра");
        // Выбор в шестерёнке не закрывает её (раньше выпадающий список закрывал).
        bot.click("4:3 — 1024×768");
        assert_eq!(bot.ui.ui_screens().frame, 3);
        bot.click("system:forge");
        let src = std::fs::read_to_string(&menu).unwrap();
        assert!(src.starts_with("head { theme(\"system:forge\") }"), "{src}");
        assert_eq!(
            bot.ui
                .ui_screens()
                .open
                .as_ref()
                .unwrap()
                .screen
                .as_ref()
                .unwrap()
                .theme(),
            Some("Forge")
        );
        bot.click("styles/extra");
        let src = std::fs::read_to_string(&menu).unwrap();
        assert!(
            src.contains("theme(\"system:forge\") styles(\"styles/extra\")"),
            "{src}"
        );
        // Ctrl+Z возвращает прежний head.
        key(&mut bot, egui::Key::Escape, egui::Modifiers::NONE);
        key(&mut bot, egui::Key::Z, egui::Modifiers::COMMAND);
        let src = std::fs::read_to_string(&menu).unwrap();
        assert!(src.starts_with("head { theme(\"system:forge\") }"), "{src}");
        // Файл темы открывается таблицей: справа переменные, правка пишется в тему.
        bot.click("Текстовый");
        bot.click("my.ruit");
        bot.click("Визуальный");
        assert!(bot.ui.ui_screens().theme_table());
        bot.find("ТЕМА");
        bot.find("Цвет темы accent");
        let radius = bot.numbers_right_of("radius", 0);
        bot.set_number(&radius[0], 12.0);
        let t = std::fs::read_to_string(&theme).unwrap();
        assert!(t.contains("radius       = 12"), "{t}");
        // Блоки таблицы мышью не правятся: файл темы не тронут.
        let before = std::fs::read_to_string(&theme).unwrap();
        bot.click("Добавить текст");
        assert_eq!(std::fs::read_to_string(&theme).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
