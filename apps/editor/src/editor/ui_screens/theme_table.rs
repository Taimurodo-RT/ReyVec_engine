//! Тема — открыть её файл (И.14д): таблица всех базовых видов блоков, нарисованная этой
//! темой, справа — переменные темы (цвет кнопкой, число полем). Правка пишется в файл
//! темы и сразу видна в таблице и на всех экранах с этой темой. Щелчок по блоку
//! таблицы (И.14д2) — справа его базовый стиль (`style Button { … }` внутри темы) той же
//! карточкой, что «Своё у блока»: правка пишется в стиль темы. Текстом — в «Текстовом»
//! режиме, с квадратиками цвета и быстрыми панелями.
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
            starts("theme ") && !starts("screen ") && !starts("overlay ") && !starts("layer ")
        }),
        _ => false,
    }
}

/// Экран-таблица для файла темы `file` (путь от папки экрана): все виды блоков рядами,
/// подпись слева. Состояния: обычное и выключенное рядом, наведение — мышью.
pub(super) fn table_text(file: &str) -> String {
    let rows: [(&str, &str); PLAIN_ROWS] = [
        (
            "Текст",
            r#"Text("Обычный текст") Text("Крупный").text_size(36)"#,
        ),
        (
            "Значок",
            r#"Icon("star") Icon("heart").size(36) Button { Icon("settings") }"#,
        ),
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
    // Состояния (раунд 9): каждый вид блока во всех состояниях рядом, с подписью.
    for (name, block, states) in STATE_ROWS {
        s.push_str(&format!(
            "        Row(spacing: 28, align: start) {{ Text(\"{name}\").width(260).opacity(0.6)"
        ));
        for (state, label) in states {
            let block = if *state == "disabled" {
                format!("{block}.disabled()")
            } else {
                block.to_owned()
            };
            s.push_str(&format!(
                " Column(spacing: 6, align: center) {{ {block} Text(\"{label}\").text_size(16).opacity(0.5) }}"
            ));
        }
        s.push_str(" }\n");
    }
    s.push_str("    }.padding(48)\n}\n");
    s
}

/// Ряды состояний в таблице темы: вид блока, сам блок и его состояния с подписями.
/// `normal` — без состояния, `disabled` — модификатором, остальные показывает
/// [`UiScreen::preview_states`].
const STATE_ROWS: [StateRow; 4] = [
    (
        "Кнопка: состояния",
        r#"Button("Кнопка")"#,
        &[
            ("normal", "обычная"),
            ("hover", "под мышью"),
            ("pressed", "нажата"),
            ("focus", "в фокусе"),
            ("disabled", "выключена"),
        ],
    ),
    (
        "Переключатель: состояния",
        "Toggle($settings.theme_table.toggle)",
        &[
            ("normal", "обычный"),
            ("checked", "включён"),
            ("hover", "под мышью"),
            ("focus", "в фокусе"),
            ("disabled", "выключен"),
        ],
    ),
    (
        "Ползунок: состояния",
        "Slider($settings.theme_table.slider, from: 0, to: 1).width(200)",
        &[
            ("normal", "обычный"),
            ("hover", "под мышью"),
            ("dragged", "тянут"),
            ("focus", "в фокусе"),
            ("disabled", "выключен"),
        ],
    ),
    (
        "Поле ввода: состояния",
        r#"TextField($settings.theme_table.name).width(200)"#,
        &[
            ("normal", "обычное"),
            ("hover", "под мышью"),
            ("focus", "в фокусе"),
            ("disabled", "выключено"),
        ],
    ),
];

/// Ряд состояний: подпись, блок, состояния (имя модификатора и подпись под блоком).
type StateRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Какие блоки таблицы темы показать в состояниях: пути и биты для
/// [`UiScreen::preview_states`]. Ряды состояний идут после [`table_text`]-рядов `before`.
fn preview_paths(before: usize) -> Vec<(Vec<usize>, u16)> {
    let mut out = Vec::new();
    for (r, (_, _, states)) in STATE_ROWS.iter().enumerate() {
        for (k, (state, _)) in states.iter().enumerate() {
            if let Some(bit) = UiScreen::state_bit(state).filter(|_| *state != "disabled") {
                out.push((vec![0, before + r, 1 + k, 0], bit));
            }
        }
    }
    out
}

/// Сколько обычных рядов в таблице до рядов состояний.
const PLAIN_ROWS: usize = 10;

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
    .map(|mut screen| {
        screen.preview_states(preview_paths(PLAIN_ROWS));
        screen
    })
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
    for kind in ["theme", "styles", "script"] {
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

/// Конец `{ … }`, открытой на байте `open` (`}`), без кавычек и комментариев `//`.
fn closing(src: &str, open: usize) -> Option<usize> {
    let b = src.as_bytes();
    let (mut depth, mut i, mut in_str) = (0i32, open, false);
    while i < b.len() {
        match b[i] {
            b'"' if i == 0 || b[i - 1] != b'\\' => in_str = !in_str,
            b'/' if !in_str && b.get(i + 1) == Some(&b'/') => {
                i = src[i..].find('\n').map_or(b.len(), |n| i + n);
                continue;
            }
            b'{' if !in_str => depth += 1,
            b'}' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

/// Строка `word Имя {` на глубине скобок `depth` (считая от байта `from`) между байтами
/// `from` и `to`: байт начала слова и байт его `{`. Кавычки и `//` не считаются.
fn opener(
    src: &str,
    word: &str,
    name: Option<&str>,
    depth: i32,
    from: usize,
    to: usize,
) -> Option<(usize, usize)> {
    let mut d = 0;
    let mut at = from;
    for line in src[from..to].split_inclusive('\n') {
        let start = at;
        at += line.len();
        let code = line.split("//").next().unwrap_or(line);
        let t = code.trim_start();
        let named = |rest: &str| {
            let n = rest.trim_start().split(['{', ' ', '\t']).next();
            name.is_none_or(|want| n == Some(want))
        };
        if d == depth
            && let Some(rest) = t.strip_prefix(word)
            && rest.starts_with(char::is_whitespace)
            && named(rest)
            && let Some(b) = code.find('{')
        {
            return Some((start + (code.len() - t.len()), start + b));
        }
        d += super::styles::braces(code);
    }
    None
}

/// Тело темы `theme` (`None` — первой) в файле: от `{` до `}` (байты).
fn theme_span(src: &str, theme: Option<&str>) -> Option<(usize, usize)> {
    let (_, open) = opener(src, "theme", theme, 0, 0, src.len())?;
    Some((open, closing(src, open)?))
}

/// Образец полной темы: системная forge.
fn reference() -> &'static str {
    reyvec_ui::system_theme("forge").unwrap_or_default()
}

/// Виды блоков с базовым стилем в образце, по порядку.
fn reference_kinds() -> Vec<&'static str> {
    reference()
        .lines()
        .filter_map(|l| l.trim().strip_prefix("style "))
        .filter_map(|r| r.split(|c: char| !c.is_alphanumeric()).next())
        .filter(|k| !k.is_empty())
        .collect()
}

/// Чего не хватает теме `theme` файла `src` против образца: виды блоков без базового
/// стиля и переменные образца, которых у темы нет.
pub(super) fn coverage_gaps(src: &str, theme: Option<&str>) -> (Vec<String>, Vec<String>) {
    if theme_span(src, theme).is_none() {
        return (Vec::new(), Vec::new());
    }
    let have: Vec<String> = theme_vars(src)
        .into_iter()
        .filter(|v| theme.is_none_or(|t| v.theme == t))
        .map(|v| v.name)
        .collect();
    let kinds = reference_kinds()
        .into_iter()
        .filter(|k| base_style(src, theme, k).is_none())
        .map(str::to_owned)
        .collect();
    let names = theme_vars(reference())
        .into_iter()
        .map(|v| v.name)
        .filter(|n| !have.contains(n))
        .collect();
    (kinds, names)
}

/// Тема с дописанным недостающим: переменные и базовые стили — копии из образца,
/// перед закрывающей скобкой темы. `None` — темы нет.
pub(super) fn fill_gaps(src: &str, theme: Option<&str>) -> Option<String> {
    let (kinds, names) = coverage_gaps(src, theme);
    let (_, close) = theme_span(src, theme)?;
    let r = reference();
    let mut add = String::new();
    if !names.is_empty() {
        add.push_str("\n    // Дописано из системной темы forge.\n");
        for v in theme_vars(r)
            .into_iter()
            .filter(|v| names.contains(&v.name))
        {
            add.push_str(&format!("    {} = {}\n", v.name, &r[v.value]));
        }
    }
    for k in &kinds {
        let body = base_style(r, None, k).map_or("", |b| &r[b]).trim();
        if body.contains('\n') {
            let inner: String = body
                .lines()
                .map(|l| format!("        {}\n", l.trim()))
                .collect();
            add.push_str(&format!("    style {k} {{\n{inner}    }}\n"));
        } else if body.is_empty() {
            add.push_str(&format!("    style {k} {{ }}\n"));
        } else {
            add.push_str(&format!("    style {k} {{ {body} }}\n"));
        }
    }
    // Перед `}` темы, с новой строки.
    let line_start = src[..close].rfind('\n').map_or(0, |i| i + 1);
    let at = if src[line_start..close].trim().is_empty() {
        line_start
    } else {
        add.insert(0, '\n');
        close
    };
    Some(format!("{}{add}{}", &src[..at], &src[at..]))
}

/// Тело базового стиля `kind` темы: что между `{` и `}` (байты).
pub(super) fn base_style(
    src: &str,
    theme: Option<&str>,
    kind: &str,
) -> Option<std::ops::Range<usize>> {
    let (t0, t1) = theme_span(src, theme)?;
    // Со следующей строки после `theme X {`: стили темы — на глубине 0 от неё.
    let inner = t0 + src[t0..t1].find('\n')? + 1;
    let (_, open) = opener(src, "style", Some(kind), 0, inner, t1)?;
    Some(open + 1..closing(src, open)?)
}

/// Свои модификаторы базового стиля `kind` темы (без состояний `{ }`).
pub(super) fn base_own(src: &str, theme: Option<&str>, kind: &str) -> HashSet<String> {
    let Some(r) = base_style(src, theme, kind) else {
        return HashSet::new();
    };
    let virt = format!("X{}", &src[r]);
    reyvec_ui::edit::block_at(&virt, 1, 1)
        .map(|b| {
            b.mods
                .into_iter()
                .filter(|m| !m.inner)
                .map(|m| m.name)
                .collect()
        })
        .unwrap_or_default()
}

/// Текст файла темы после правок `edits` базового стиля `kind` (И.14д2). Стиля ещё нет —
/// он появляется последним в теме: `style Kind { }`.
pub(super) fn edit_base(
    src: &str,
    theme: Option<&str>,
    kind: &str,
    edits: &[Edit],
) -> Result<String, String> {
    if edits
        .iter()
        .any(|e| matches!(e, Edit::Text(_) | Edit::Actions(_)))
    {
        return Err("Текст и действия — у блоков экранов, не в стиле темы".into());
    }
    let mut text = src.to_owned();
    if base_style(&text, theme, kind).is_none() {
        let (_, close) = theme_span(&text, theme).ok_or("в файле нет темы")?;
        let line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
        text.insert_str(line_start, &format!("    style {kind} {{ }}\n"));
    }
    let r = base_style(&text, theme, kind).ok_or("стиль не нашёлся после правки")?;
    // Тело стиля — цепочка модификаторов: перед ней ставится имя «X», и правка идёт
    // как у блока на месте строка 1, столбец 1.
    let virt = format!("X{}", &text[r.clone()]);
    let pos = reyvec_ui::Pos {
        file: 0,
        line: 1,
        column: 1,
    };
    let done = super::style::edit_text(&virt, edits, pos)?;
    let mut body = done[1..].to_owned();
    if !body.starts_with(char::is_whitespace) {
        body.insert(0, ' ');
    }
    if !body.ends_with(char::is_whitespace) {
        body.push(' ');
    }
    text.replace_range(r, &body);
    Ok(text)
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
        let picked = open.selected.is_some();
        if picked {
            // Щёлкнули блок таблицы (И.14д2): его базовый стиль — карточкой «Стиля».
            self.edit_card(ui);
            ui.add_space(GAP_L);
        }
        heading(ui, "ТЕМА");
        if !picked {
            ui.label(
                RichText::new(
                    "Таблица показывает все виды блоков в этой теме. Щёлкните блок — здесь \
                     появится его базовый стиль. Цвета и числа темы — ниже.",
                )
                .small()
                .color(MUTED),
            );
        }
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
        // Полнота темы (раунд 6): всё ли у неё есть, что есть у системной forge —
        // базовые стили всех видов блоков и общие переменные.
        let (kinds, names) = coverage_gaps(&src, now.as_deref());
        let mut fill = false;
        if kinds.is_empty() && names.is_empty() {
            ui.add_space(GAP_M);
            ui.label(
                RichText::new("Тема полная: есть стили всех блоков и все общие переменные")
                    .small()
                    .color(GOOD),
            );
        } else {
            ui.add_space(GAP_M);
            heading(ui, "НЕ ХВАТАЕТ");
            let mut note = String::new();
            if !kinds.is_empty() {
                note.push_str(&format!("Стилей блоков: {}. ", kinds.join(", ")));
            }
            if !names.is_empty() {
                note.push_str(&format!("Переменных: {}.", names.join(", ")));
            }
            ui.label(RichText::new(note).small().color(WARN));
            ui.label(
                RichText::new(
                    "Без них блоки берут вид по умолчанию, а стили, которые ждут эти \
                     переменные, дают ошибку. Дописать — взять недостающее из системной \
                     темы forge, потом поменять под себя.",
                )
                .small()
                .color(MUTED),
            );
            fill = ui.button("Дописать недостающее").clicked();
        }
        if fill
            && let Some(text) = fill_gaps(&src, now.as_deref())
            && let Err(e) = self.put("тема: дописать недостающее", text)
            && let Some(o) = self.open.as_mut()
        {
            o.note = Some(e);
        }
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
        let mut list =
            |ui: &mut Ui, title: &str, kind: &'static str, now: Option<&String>, all: &[String]| {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [90.0, 20.0],
                        egui::Label::new(RichText::new(title).color(TEXT_DIM)),
                    );
                    crate::editor::widgets::combo(("ui-head", kind))
                        .width(200.0)
                        .selected_text(now.map_or("—", String::as_str))
                        .show_ui(ui, |ui| {
                            if ui.selectable_label(now.is_none(), "—").clicked() && now.is_some()
                            {
                                pick = Some((kind, None));
                            }
                            for t in all {
                                let on = now == Some(t);
                                if ui.selectable_label(on, t.as_str()).clicked() && !on {
                                    pick = Some((kind, Some(t.clone())));
                                }
                            }
                        });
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

    /// Полнота темы (раунд 6): чего нет против forge — видно и дописывается одной
    /// кнопкой, после чего тема полная и разбирается.
    #[test]
    fn theme_gaps_are_listed_and_filled() {
        let src = "theme Mine {\n    accent = #FF0000\n    style Text { }\n}\n";
        let (kinds, names) = coverage_gaps(src, Some("Mine"));
        assert!(kinds.contains(&"Button".to_owned()) && !kinds.contains(&"Text".to_owned()));
        assert!(names.contains(&"panel".to_owned()) && !names.contains(&"accent".to_owned()));
        let full = fill_gaps(src, Some("Mine")).unwrap();
        assert_eq!(
            coverage_gaps(&full, Some("Mine")),
            (vec![], vec![]),
            "{full}"
        );
        assert!(full.contains("accent = #FF0000"), "своё не тронуто");
        let screen = format!("{full}\nscreen S {{ Button(\"a\") }}\n");
        reyvec_ui::UiScreen::parse(&screen).unwrap();
        // У системной темы всё есть.
        assert_eq!(coverage_gaps(reference(), Some("Forge")), (vec![], vec![]));
    }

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
    fn base_styles_of_a_theme_are_edited_in_place() {
        let src = "// тема\ntheme A {\n    x = 1\n    style Button {\n        .padding(4) // поля\n        .hover { .background(#111111) }\n    }\n    style Text { }\n}\n\ntheme B {\n    style Button { .radius(2) }\n}\n";
        let set = |s: &str, theme: Option<&str>, kind: &str, e: Edit| {
            edit_base(s, theme, kind, &[e]).unwrap()
        };
        // Своё значение стиля меняется, состояние .hover остаётся последним.
        let t = set(
            src,
            Some("A"),
            "Button",
            Edit::Set("background", "#222222".into()),
        );
        assert!(
            t.contains("        .padding(4) // поля\n        .background(#222222)\n        .hover { .background(#111111) }"),
            "{t}"
        );
        assert_eq!(
            base_own(&t, Some("A"), "Button"),
            ["padding", "background"].map(String::from).into()
        );
        // Пустой стиль и стиль другой темы.
        let t = set(src, Some("A"), "Text", Edit::Set("font", "30".into()));
        assert!(t.contains("    style Text { .font(30) }"), "{t}");
        let t = set(src, Some("B"), "Button", Edit::Set("radius", "8".into()));
        assert!(t.contains("    style Button { .radius(8) }\n}"), "{t}");
        assert!(t.contains(".padding(4)"), "тема A не тронута: {t}");
        // Стиля вида ещё нет — он появляется последним в теме.
        let t = set(src, Some("B"), "Bar", Edit::Set("fill", "#FF0000".into()));
        assert!(
            t.contains("    style Button { .radius(2) }\n    style Bar { .fill(#FF0000) }\n}"),
            "{t}"
        );
        let t = set(src, Some("A"), "Button", Edit::Remove("padding"));
        assert!(!t.contains(".padding(4)") && t.contains(".hover {"), "{t}");
        assert!(edit_base(src, Some("A"), "Button", &[Edit::Text("a".into())]).is_err());
        // Системные темы правятся так же и читаются после правки.
        for name in ["forge", "light"] {
            let theme = reyvec_ui::system_theme(name).unwrap();
            let t = set(theme, None, "Button", Edit::Set("opacity", "0.9".into()));
            let screen = format!("{t}\nscreen S {{ Button(\"a\") }}");
            let ui = UiScreen::parse(&screen).expect("читается");
            assert!((ui.element(&[0]).unwrap().look.opacity - 0.9).abs() < 1e-4);
        }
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

    /// Таблица темы показывает состояния рядом (раунд 9): кнопка «под мышью» и
    /// «нажата» берут свои цвета из стиля темы, хотя мыши над ними нет.
    #[test]
    fn theme_table_shows_states_side_by_side() {
        let dir = std::env::temp_dir().join(format!("reyvec-theme-states-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("t.ruit"),
            "theme T {\n    style Button { .background(#101010) .hover { .background(#FF0000) } .pressed { .background(#00FF00) } }\n}\n",
        )
        .unwrap();
        let mut ui = load_table(&dir, "t.ruit", None).unwrap();
        ui.draw([1920.0, 1080.0]);
        let bg = |ui: &UiScreen, k: usize| {
            ui.element(&[0, PLAIN_ROWS, 1 + k, 0])
                .and_then(|e| e.look.background)
                .map(|c| c.to_srgb_array().map(|v| (v * 255.0).round() as u8))
        };
        assert_eq!(bg(&ui, 0), Some([0x10, 0x10, 0x10, 0xFF]), "обычная");
        // Слой состояния (МЭ.4) кладёт поверх немного цвета букв, поэтому смотрим, чей
        // цвет главный.
        let hover = bg(&ui, 1).unwrap();
        assert!(hover[0] > 200 && hover[1] < 60, "под мышью: {hover:?}");
        let pressed = bg(&ui, 2).unwrap();
        assert!(pressed[1] > 200 && pressed[0] < 60, "нажата: {pressed:?}");
        assert!(ui.problem().is_none(), "{:?}", ui.problem());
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
        bot.choose("По окну редактора", "4:3 — 1024×768");
        assert_eq!(bot.ui.ui_screens().frame, 3);
        assert_eq!(bot.ui.ui_screens().frame_size(), Some([1024.0, 768.0]));
        bot.find("Окно игры");
        bot.choose("themes/my", "system:forge");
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
        bot.choose("—", "styles/extra");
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
        // Цвета темы — из одного seed (МЭ.3), он и правится цветом.
        bot.find("Цвет темы seed");
        let gap = bot.numbers_right_of("gap", 0);
        bot.set_number(&gap[0], 12.0);
        let t = std::fs::read_to_string(&theme).unwrap();
        assert!(t.contains("gap          = 12"), "{t}");
        // Блоки таблицы мышью не добавляются: файл темы не тронут.
        let before = std::fs::read_to_string(&theme).unwrap();
        bot.click("Добавить текст");
        assert_eq!(std::fs::read_to_string(&theme).unwrap(), before);
        // И.14д2: щелчок по кнопке таблицы — справа её базовый стиль; правка — в тему.
        let at = bot.ui.ui_button_at("Ещё одна").expect("кнопка таблицы");
        bot.click_at(at);
        bot.settle();
        bot.find("БАЗОВЫЙ СТИЛЬ: Button");
        bot.click("+ Тень");
        bot.settle();
        let t = std::fs::read_to_string(&theme).unwrap();
        let body = base_style(&t, Some("Light"), "Button").expect("стиль кнопки");
        assert!(
            t[body].contains(".shadow(#00000080, 16, x: 0, y: 6)"),
            "{t}"
        );
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        let path = open.selected.clone().unwrap();
        let el = open.screen.as_ref().unwrap().element(&path).unwrap();
        assert!(el.look.shadow.is_some(), "таблица не перерисовалась");
        // Ctrl+Z возвращает тему, какой была.
        key(&mut bot, egui::Key::Escape, egui::Modifiers::NONE);
        key(&mut bot, egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(std::fs::read_to_string(&theme).unwrap(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
