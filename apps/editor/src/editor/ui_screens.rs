//! Пространство «Интерфейс» (шаг И.5а, `docs/game-ui.md`): экраны игры из папки `ui/`
//! проекта.
//!
//! Слева — файлы `.rui`, экраны выбранного файла и дерево его блоков. Посередине — сам
//! экран, нарисованный движком поверх сцены, как в игре (тот же проход «интерфейс», те же
//! буквы). Щелчок по экрану выбирает блок под мышью, выбранный обведён. Справа — свойства
//! выбранного блока и откуда взялось каждое (стиль с файлом и строкой или сам блок).
//! Файлы перечитываются, когда меняются: правка в VS Code сразу видна здесь. Правка мышью
//! с записью в файл — шаг И.5б.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use reyvec_text::GlyphAtlas;
use reyvec_ui::model::{Element, Kind};
use reyvec_ui::{Texts, UiDraw, UiScreen};

use super::theme::*;

/// Как часто смотреть, не поменялись ли файлы.
const POLL: Duration = Duration::from_millis(250);
/// Главный язык: его слова видны, если в другом языке ключа нет.
const MAIN_LANG: &str = "ru";

/// Слой для видеокарты: список рисования, атлас букв, ключ атласа.
pub(crate) type Layer<'a> = (&'a UiDraw, &'a GlyphAtlas, u64);

/// Открытый файл экрана.
struct Open {
    file: String,
    screen: Option<UiScreen>,
    /// Ошибка разбора: место и текст. Прежний экран (если был) остаётся виден.
    error: Option<String>,
    watched: Vec<(PathBuf, Option<SystemTime>)>,
    /// Растёт при каждом разборе: по нему видеокарта перезагружает атлас букв.
    key: u64,
    selected: Option<Vec<usize>>,
    hovered: Option<Vec<usize>>,
    /// Свёрнутые ветки дерева.
    closed: HashSet<Vec<usize>>,
    drawn: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct UiScreens {
    /// Папка `ui/` проекта.
    dir: Option<PathBuf>,
    /// Файлы `.rui` в ней (без подпапок: темы и стили лежат в `themes/`, `styles/`).
    files: Vec<String>,
    open: Option<Open>,
    checked: Option<Instant>,
}

impl UiScreens {
    /// Папка проекта; файлы и открытый экран перечитываются, если поменялись.
    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let dir = project.map(|p| p.join("ui"));
        if dir != self.dir {
            self.dir = dir;
            self.open = None;
            self.checked = None;
        }
        if self.checked.is_some_and(|t| t.elapsed() < POLL) {
            return;
        }
        self.checked = Some(Instant::now());
        self.files = self.dir.as_deref().map(rui_files).unwrap_or_default();
        if self.open.is_none()
            && let Some(first) = self.files.first().cloned()
        {
            self.open_file(&first);
        }
        let changed = self.open.as_ref().is_some_and(|o| {
            o.watched
                .iter()
                .any(|(p, at)| modified(p).is_some_and(|m| Some(m) != *at))
        });
        if changed && let Some(file) = self.open.as_ref().map(|o| o.file.clone()) {
            self.reload(&file);
        }
    }

    fn open_file(&mut self, file: &str) {
        self.open = Some(Open {
            file: file.to_owned(),
            screen: None,
            error: None,
            watched: Vec::new(),
            key: 0,
            selected: None,
            hovered: None,
            closed: HashSet::new(),
            drawn: None,
        });
        self.reload(file);
    }

    /// Разобрать файл заново: экран, выбранный в нём, тема и язык сохраняются.
    fn reload(&mut self, file: &str) {
        let (Some(dir), Some(open)) = (self.dir.clone(), self.open.as_mut()) else {
            return;
        };
        open.key = open.key.wrapping_add(1);
        let main = dir.join(file);
        match load(&dir, file) {
            Ok((mut screen, langs)) => {
                if let Some(old) = &open.screen {
                    let lang = old.lang().to_owned();
                    let _ = screen.set_lang(&lang);
                    if let Some(t) = old.theme().map(str::to_owned) {
                        let _ = screen.set_theme(&t);
                    }
                    let name = old.current().to_owned();
                    screen.show(&name);
                }
                open.watched = screen
                    .files()
                    .iter()
                    .cloned()
                    .chain(langs)
                    .map(|p| {
                        let at = modified(&p);
                        (p, at)
                    })
                    .collect();
                if open
                    .selected
                    .as_ref()
                    .is_some_and(|p| screen.element(p).is_none())
                {
                    open.selected = None;
                }
                open.screen = Some(screen);
                open.error = None;
            }
            Err(e) => {
                if open.watched.is_empty() {
                    open.watched.push((main.clone(), modified(&main)));
                }
                for (path, at) in &mut open.watched {
                    *at = modified(path);
                }
                open.error = Some(e);
            }
        }
    }

    /// Слой для видеокарты: экран, разложенный под окно просмотра `size` (пиксели).
    pub(crate) fn layer(&mut self, size: [f32; 2]) -> Option<Layer<'_>> {
        let open = self.open.as_mut()?;
        let screen = open.screen.as_mut()?;
        let now = Instant::now();
        let dt = open
            .drawn
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.1));
        open.drawn = Some(now);
        screen.advance(dt);
        let key = (open.key << 40) ^ screen.generation();
        let (draw, atlas) = screen.draw_with_atlas(size);
        Some((draw, atlas, key))
    }

    /// Левая вкладка «Экраны»: файлы, экраны файла, тема и язык, дерево блоков.
    pub(crate) fn list(&mut self, ui: &mut Ui) {
        let Some(dir) = self.dir.clone() else {
            ui.label(RichText::new("Проект не открыт").color(MUTED));
            return;
        };
        if self.files.is_empty() {
            ui.label(
                RichText::new(format!(
                    "В папке {} нет файлов .rui. Пример — ui/demo.rui движка.",
                    dir.display()
                ))
                .color(MUTED),
            );
            return;
        }
        heading(ui, "ФАЙЛЫ");
        let now = self.open.as_ref().map(|o| o.file.clone());
        let mut pick = None;
        for f in &self.files {
            if ui
                .selectable_label(now.as_deref() == Some(f), f.as_str())
                .on_hover_text(dir.join(f).display().to_string())
                .clicked()
            {
                pick = Some(f.clone());
            }
        }
        if let Some(f) = pick
            && now.as_deref() != Some(f.as_str())
        {
            self.open_file(&f);
        }
        let Some(Open {
            screen,
            error,
            selected,
            hovered,
            closed,
            ..
        }) = self.open.as_mut()
        else {
            return;
        };
        if let Some(e) = error {
            ui.add_space(GAP_L);
            ui.label(RichText::new(e.as_str()).color(BAD));
        }
        let Some(screen) = screen.as_mut() else {
            return;
        };
        ui.add_space(GAP_L);
        heading(ui, "ЭКРАНЫ ФАЙЛА");
        let names: Vec<String> = screen.names().map(str::to_owned).collect();
        let current = screen.current().to_owned();
        ui.horizontal_wrapped(|ui| {
            for n in &names {
                if ui.selectable_label(*n == current, n.as_str()).clicked() && *n != current {
                    screen.show(n);
                    screen.restart_enter();
                    *selected = None;
                    closed.clear();
                }
            }
        });
        // Тема и язык: как экран выглядит в других темах и как помещаются слова.
        let themes: Vec<String> = screen.themes().iter().map(|t| (*t).to_owned()).collect();
        let langs: Vec<(String, String)> = screen
            .languages()
            .map(|(c, n)| (c.to_owned(), n.to_owned()))
            .collect();
        ui.horizontal(|ui| {
            if !themes.is_empty() {
                let now = screen.theme().unwrap_or("—").to_owned();
                egui::ComboBox::from_id_salt("ui-theme")
                    .selected_text(format!("Тема: {now}"))
                    .show_ui(ui, |ui| {
                        for t in &themes {
                            if ui.selectable_label(*t == now, t.as_str()).clicked() {
                                let _ = screen.set_theme(t);
                            }
                        }
                    });
            }
            if langs.len() > 1 {
                let now = screen.lang().to_owned();
                let label = langs
                    .iter()
                    .find(|(c, _)| *c == now)
                    .map_or(now.clone(), |(_, n)| n.clone());
                egui::ComboBox::from_id_salt("ui-lang")
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        for (code, name) in &langs {
                            if ui.selectable_label(*code == now, name.as_str()).clicked() {
                                let _ = screen.set_lang(code);
                            }
                        }
                    });
            }
        });
        ui.add_space(GAP_L);
        heading(ui, "БЛОКИ");
        if let Some(root) = screen.root() {
            let mut path = Vec::new();
            for (i, child) in root.children.iter().enumerate() {
                path.push(i);
                let view = TreeView {
                    selected,
                    hovered,
                    closed,
                };
                tree(ui, child, &mut path, view, screen);
                path.pop();
            }
        }
    }

    /// Правая вкладка «Свойства элемента».
    pub(crate) fn props(&mut self, ui: &mut Ui) {
        let Some(open) = self.open.as_ref() else {
            ui.label(RichText::new("Файл экрана не открыт").color(MUTED));
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(path) = &open.selected else {
            ui.label(RichText::new("Щёлкните блок на экране или в дереве слева.").color(TEXT_DIM));
            return;
        };
        let Some(el) = screen.element(path) else {
            return;
        };
        ui.label(
            RichText::new(title(el, screen, path))
                .size(FONT_HEADING)
                .color(Color32::WHITE),
        );
        let file = screen.file_name(usize::from(el.pos.file)).unwrap_or("?");
        ui.label(
            RichText::new(format!("{file}, строка {}", el.pos.line))
                .small()
                .color(MUTED),
        );
        ui.add_space(GAP_L);
        let row = |ui: &mut Ui, name: &str, value: String| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).color(MUTED));
                ui.label(RichText::new(value).color(TEXT));
            });
        };
        if let Some(r) = screen.block_rect(path) {
            let scale = 1080.0 / screen_height(screen);
            row(
                ui,
                "Место и размер:",
                format!(
                    "{:.0}, {:.0} — {:.0} × {:.0}",
                    r[0] * scale,
                    r[1] * scale,
                    (r[2] - r[0]) * scale,
                    (r[3] - r[1]) * scale
                ),
            );
        } else {
            row(ui, "На экране:", "не виден".into());
        }
        if !el.classes.is_empty() {
            row(ui, "Классы:", el.classes.join(", "));
        }
        if let Some(id) = &el.id {
            row(ui, "Имя (.id):", id.clone());
        }
        if let Kind::Text(_) = &el.kind
            && let Some(t) = screen.text_inside(path)
        {
            row(ui, "Текст:", format!("«{t}»"));
        }
        if !el.actions.is_empty() {
            let acts: Vec<String> = el
                .actions
                .iter()
                .map(|a| format!("{}({})", a.name, a.args.len()))
                .collect();
            row(ui, "Нажатие:", acts.join(", "));
        }
        if let Some(b) = &el.bind {
            row(ui, "Связь:", format!("${}", b.path));
        }
        ui.add_space(GAP_L);
        heading(ui, "ОТКУДА ВЗЯЛОСЬ");
        if el.origins.is_empty() {
            ui.label(RichText::new("Свойств нет: всё как у блока по умолчанию.").color(MUTED));
        }
        // Последний источник победил: он сверху.
        let mut seen = HashSet::new();
        for (name, from) in el.origins.iter().rev() {
            let won = seen.insert(name.clone());
            let color = if won { TEXT } else { MUTED };
            ui.horizontal_wrapped(|ui| {
                let mut n = RichText::new(format!(".{name}")).monospace().color(color);
                if !won {
                    n = n.strikethrough();
                }
                ui.label(n);
                ui.label(RichText::new(from).small().color(MUTED));
            });
        }
        ui.add_space(GAP_L);
        ui.label(
            RichText::new("Правка свойств мышью с записью в файл — следующий шаг (И.5б).")
                .small()
                .color(MUTED),
        );
    }

    /// Окно просмотра: экран рисует движок, здесь — выбор щелчком и обводка. `ppp` —
    /// пикселей на точку интерфейса.
    pub(crate) fn view(&mut self, ui: &mut Ui, rect: Rect, ppp: f32) {
        let response = ui.allocate_rect(rect, Sense::click());
        let Some(open) = self.open.as_mut() else {
            hint(ui, rect, "В папке ui/ проекта нет файлов .rui");
            return;
        };
        let to_px = |p: egui::Pos2| [(p.x - rect.left()) * ppp, (p.y - rect.top()) * ppp];
        let to_rect = |r: [f32; 4]| {
            Rect::from_min_max(
                pos2(rect.left() + r[0] / ppp, rect.top() + r[1] / ppp),
                pos2(rect.left() + r[2] / ppp, rect.top() + r[3] / ppp),
            )
        };
        let Some(screen) = open.screen.as_ref() else {
            if let Some(e) = &open.error {
                hint(ui, rect, e);
            }
            return;
        };
        open.hovered = response.hover_pos().and_then(|p| screen.block_at(to_px(p)));
        if response.clicked() {
            open.selected = response
                .interact_pointer_pos()
                .and_then(|p| screen.block_at(to_px(p)));
            if let Some(p) = &open.selected {
                // Ветки до выбранного блока раскрыты.
                for n in 1..p.len() {
                    open.closed.remove(&p[..n]);
                }
            }
        }
        let painter = ui.painter_at(rect);
        if let Some(r) = open.hovered.as_ref().and_then(|p| screen.block_rect(p))
            && open.hovered != open.selected
        {
            painter.rect_stroke(
                to_rect(r),
                0,
                Stroke::new(1.0, SELECT.gamma_multiply(0.6)),
                StrokeKind::Outside,
            );
        }
        if let Some(r) = open.selected.as_ref().and_then(|p| screen.block_rect(p)) {
            painter.rect_stroke(to_rect(r), 0, Stroke::new(2.0, ACCENT), StrokeKind::Outside);
        }
        if let Some(e) = &open.error {
            let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 28.0));
            painter.rect_filled(bar, 0, Color32::from_rgba_unmultiplied(60, 16, 16, 230));
            painter.text(
                bar.left_center() + vec2(GAP_L, 0.0),
                egui::Align2::LEFT_CENTER,
                e,
                egui::FontId::proportional(FONT_BODY),
                BAD,
            );
        }
    }
}

/// Выбор и свёрнутые ветки дерева.
struct TreeView<'a> {
    selected: &'a mut Option<Vec<usize>>,
    hovered: &'a Option<Vec<usize>>,
    closed: &'a mut HashSet<Vec<usize>>,
}

fn tree(ui: &mut Ui, el: &Element, path: &mut Vec<usize>, view: TreeView<'_>, s: &UiScreen) {
    let depth = path.len() - 1;
    let has_children = !el.children.is_empty();
    let closed = view.closed.contains(path.as_slice());
    let selected = view.selected.as_deref() == Some(path.as_slice());
    let hovered = view.hovered.as_deref() == Some(path.as_slice());
    ui.horizontal(|ui| {
        ui.add_space(depth as f32 * INDENT);
        let arrow = if !has_children {
            "  "
        } else if closed {
            "▸"
        } else {
            "▾"
        };
        if ui
            .add(egui::Label::new(RichText::new(arrow).color(MUTED)).sense(Sense::click()))
            .clicked()
            && has_children
        {
            if closed {
                view.closed.remove(path.as_slice());
            } else {
                view.closed.insert(path.clone());
            }
        }
        let mut text = RichText::new(title(el, s, path));
        if hovered && !selected {
            text = text.color(SELECT);
        }
        if !el.placement.visible {
            text = text.color(MUTED);
        }
        if ui.selectable_label(selected, text).clicked() {
            *view.selected = Some(path.clone());
        }
    });
    if has_children && !closed {
        for (i, child) in el.children.iter().enumerate() {
            path.push(i);
            tree(
                ui,
                child,
                path,
                TreeView {
                    selected: view.selected,
                    hovered: view.hovered,
                    closed: view.closed,
                },
                s,
            );
            path.pop();
        }
    }
}

/// Строка блока: вид, классы и надпись — `Button.danger «Выйти»`.
fn title(el: &Element, s: &UiScreen, path: &[usize]) -> String {
    let classes: String = el.classes.iter().map(|c| format!(".{c}")).collect();
    let text = match &el.kind {
        Kind::Text(_) => s.text_inside(path),
        _ if el.interactive => s.text_inside(path),
        _ => None,
    };
    let mut t = format!("{}{classes}", el.type_name);
    if let Some(id) = &el.id {
        t.push_str(&format!(" #{id}"));
    }
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let short: String = text.chars().take(28).collect();
        let more = if text.chars().count() > 28 { "…" } else { "" };
        t.push_str(&format!(" «{short}{more}»"));
    }
    t
}

/// Высота окна, под которое разложен экран (для размеров в пикселях экрана 1920×1080).
fn screen_height(s: &UiScreen) -> f32 {
    s.root()
        .and_then(|_| s.block_rect(&[]))
        .map_or(1080.0, |r| (r[3] - r[1]).max(1.0))
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(FONT_SMALL).color(MUTED));
}

fn hint(ui: &Ui, rect: Rect, text: &str) {
    ui.painter_at(rect).text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(FONT_BODY),
        TEXT_DIM,
    );
}

/// Экран с языками из `ui/lang` и файлы языков (за ними тоже следим).
fn load(dir: &Path, file: &str) -> Result<(UiScreen, Vec<PathBuf>), String> {
    let mut screen = UiScreen::load(dir, file).map_err(|e| show(&e, file))?;
    let lang_dir = dir.join("lang");
    let mut langs = Vec::new();
    if lang_dir.is_dir() {
        let texts = Texts::load(&lang_dir, MAIN_LANG).map_err(|e| show(&e, file))?;
        langs = texts.files().to_vec();
        screen.set_texts(texts).map_err(|e| show(&e, file))?;
        // Язык по умолчанию — главный.
        let _ = screen.set_lang(MAIN_LANG);
    }
    Ok((screen, langs))
}

fn show(e: &reyvec_ui::UiError, file: &str) -> String {
    match e {
        reyvec_ui::UiError::File { .. } => e.to_string(),
        _ => format!("{file}: {e}"),
    }
}

/// Файлы `.rui` папки по алфавиту.
fn rui_files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| e.path().is_file())
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.ends_with(".rui"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn engine_ui_folder_opens_and_blocks_are_picked() {
        let mut s = UiScreens::default();
        s.sync(Some(&project()));
        assert!(s.files.iter().any(|f| f == "pause.rui"), "{:?}", s.files);
        s.open_file("pause.rui");
        let open = s.open.as_ref().unwrap();
        assert!(open.error.is_none(), "{:?}", open.error);
        assert!(s.layer([1920.0, 1080.0]).is_some());
        let screen = s.open.as_ref().unwrap().screen.as_ref().unwrap();
        // Посередине экрана паузы — окно меню, а не затемнение.
        let at = screen.block_at([960.0, 540.0]).unwrap();
        let el = screen.element(&at).unwrap();
        assert_ne!(
            at,
            vec![0],
            "под серединой не только затемнение: {}",
            el.type_name
        );
        assert!(!title(el, screen, &at).is_empty());
        // Свойства знают, откуда взялись: окно получило фон из стиля panel.
        let window = screen.element(&[1]).unwrap();
        assert!(
            window
                .origins
                .iter()
                .any(|(n, from)| n == "background" && from.contains("panel")),
            "{:?}",
            window.origins
        );
    }
}
