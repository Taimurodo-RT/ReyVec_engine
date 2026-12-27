//! Вкладка «Ассеты»: дерево папок проекта слева, строка «крошек» (путь до открытой папки)
//! и плитки файлов справа. Рисунок SVG можно перетащить в сцену — появится предмет с ним.
//! Двойной щелчок по модели формы (`*.shape.ron`) открывает её на подставке «Форм» (М.2),
//! по уровню 2D или 3D — во «Мире». У уровня видно, 2D он или 3D, открыт ли он сейчас и
//! начинается ли с него игра; правая кнопка — «Открыть», «Сделать первой сценой»,
//! «Дублировать» и общие пункты файла. На плитке уровня, модели, экрана или рисунка — его
//! миниатюра (та же, что в проводнике).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

use super::menu;
use super::shapes::{EXTENSION, is_shape};
use super::theme::*;
use super::thumbs::{Thumbs, has_media_thumb};
use super::tool::Request;

/// Папки, которые показываются в дереве: сцены и ассеты проекта.
const ROOTS: [&str; 2] = ["scenes", "assets"];
/// Глубже не заходим: в проекте игры этого хватает, а случайная огромная папка не
/// подвесит редактор.
const MAX_DEPTH: usize = 8;

/// Папка проекта со вложенными папками и файлами.
#[derive(Debug, Default)]
pub(crate) struct Dir {
    pub name: String,
    pub dirs: Vec<Dir>,
    pub files: Vec<String>,
    /// Для каждого файла из `files`: уровень 3D (`true`), 2D (`false`) или не уровень.
    pub levels: Vec<Option<bool>>,
    /// Где папка на диске.
    pub path: PathBuf,
}

impl Dir {
    fn read(path: &Path, name: String, depth: usize) -> Self {
        let mut dir = Dir {
            name,
            path: path.to_owned(),
            ..Default::default()
        };
        let Ok(rd) = std::fs::read_dir(path) else {
            return dir;
        };
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if e.path().is_dir() {
                if depth < MAX_DEPTH {
                    dir.dirs.push(Dir::read(&e.path(), name, depth + 1));
                }
            } else {
                dir.files.push(name);
            }
        }
        dir.dirs.sort_by(|a, b| a.name.cmp(&b.name));
        dir.files.sort();
        // Уровень узнаётся по тексту файла; заготовки — не уровни.
        let prefabs = dir.name == PREFABS;
        dir.levels = dir
            .files
            .iter()
            .map(|f| {
                let level_ext = matches!(
                    f.to_lowercase().rsplit_once('.').map(|(_, e)| e),
                    Some("rscene" | "rspace" | "rlevel" | "ron")
                );
                (level_ext && !prefabs && !is_shape(f))
                    .then(|| super::files::level_kind(&path.join(f)))
                    .flatten()
            })
            .collect();
        dir
    }

    /// Вложенная папка по номерам: `[1, 0]` — первая папка во второй.
    pub(crate) fn at(&self, path: &[usize]) -> Option<&Dir> {
        path.iter().try_fold(self, |d, &i| d.dirs.get(i))
    }

    /// Имена папок от корня до `path`, корень первым.
    pub(crate) fn crumbs(&self, path: &[usize]) -> Vec<&str> {
        let mut out = vec![self.name.as_str()];
        let mut d = self;
        for &i in path {
            let Some(next) = d.dirs.get(i) else { break };
            out.push(&next.name);
            d = next;
        }
        out
    }
}

/// Состояние вкладки «Ассеты».
pub(crate) struct Assets {
    /// Корень «Проект»; `None`, если папка проекта не нашлась.
    root: Option<Dir>,
    /// Открытая папка (номера от корня).
    current: Vec<usize>,
    /// Раскрытые папки в дереве.
    open: HashSet<Vec<usize>>,
    /// Уровень, с которого начинается игра (`first_scene` в `project.ron`).
    first: Option<PathBuf>,
    /// Уровень, открытый сейчас во «Мире»: его плитка отмечена.
    pub(crate) now: Option<PathBuf>,
    /// Картинки плиток: уровни, модели, рисунки (те же, что у проводника, в `.thumbs`).
    thumbs: Thumbs,
}

/// Что попросили «Ассеты» за кадр.
#[derive(Default)]
pub(crate) struct Drawn {
    /// Модель или уровень, по которому дважды щёлкнули (или «Открыть» в меню).
    pub open: Option<PathBuf>,
    /// Общие просьбы файла: показать в «Ассетах», в проводнике, записи в «Консоль».
    pub requests: Vec<Request>,
}

/// Отметки плитки уровня.
#[derive(Clone, Copy, Default)]
struct Mark {
    /// Уровень 3D (`true`) или 2D (`false`); `None` — не уровень.
    level: Option<bool>,
    /// Открыт сейчас.
    now: bool,
    /// С него начинается игра.
    first: bool,
}

impl Assets {
    pub(crate) fn scan(project: Option<&Path>) -> Self {
        // Сразу открыты сцены: с них начинается работа.
        Self {
            root: read_root(project),
            current: vec![0],
            open: [vec![], vec![0], vec![1]].into(),
            first: project.and_then(super::project::first_scene),
            now: None,
            thumbs: Thumbs::new(project),
        }
    }

    /// Перечитать папки с диска; открытая папка остаётся, если она ещё есть. Картинки
    /// плиток остаются: изменившиеся файлы снимутся заново сами.
    pub(crate) fn rescan(&mut self, project: Option<&Path>) {
        if self.root.as_ref().map(|r| r.path.as_path()) != project {
            self.thumbs = Thumbs::new(project);
        }
        self.root = read_root(project);
        self.first = project.and_then(super::project::first_scene);
        if self
            .root
            .as_ref()
            .and_then(|r| r.at(&self.current))
            .is_none()
        {
            self.current = vec![0];
        }
    }

    /// Нашлась ли папка проекта и есть ли в ней хоть что-то.
    #[cfg(test)]
    pub(crate) fn root(&self) -> Option<&Dir> {
        self.root.as_ref()
    }

    /// Рисует вкладку; отвечает, что открыть и что ещё попросили.
    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Drawn {
        let mut out = Drawn::default();
        self.thumbs.poll(ui.ctx());
        let now = ui.input(|i| i.time);
        let Some(root) = &self.root else {
            ui.label(RichText::new("Папка проекта не найдена").color(MUTED));
            return out;
        };
        let mut go = None;
        let mut opened = None;
        let mut first = None;
        let mut copy = None;
        let same = |a: &Option<PathBuf>, b: &Path| {
            a.as_deref().is_some_and(|a| {
                super::project_files::path_key(a) == super::project_files::path_key(b)
            })
        };
        let tree_width = 180.0_f32.min(ui.available_width() * 0.4);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(tree_width);
                egui::ScrollArea::vertical()
                    .id_salt("assets-tree")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        tree(
                            ui,
                            root,
                            &mut Vec::new(),
                            0,
                            &self.current,
                            &mut self.open,
                            &mut go,
                        );
                    });
            });
            ui.separator();
            ui.vertical(|ui| {
                crumbs(ui, root, &self.current, &mut go);
                ui.add_space(GAP_M);
                let dir = root.at(&self.current).unwrap_or(root);
                egui::ScrollArea::vertical()
                    .id_salt("assets-files")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        if dir.dirs.is_empty() && dir.files.is_empty() {
                            ui.label(RichText::new("Пусто").color(MUTED));
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP_XL, GAP_XL);
                            for (i, d) in dir.dirs.iter().enumerate() {
                                if tile(ui, &d.name, true, false, Mark::default(), None)
                                    .double_clicked()
                                {
                                    let mut p = self.current.clone();
                                    p.push(i);
                                    go = Some(p);
                                }
                            }
                            let prefabs = dir.name == PREFABS;
                            for (n, f) in dir.files.iter().enumerate() {
                                // Модель формы тащат в открытую сцену 3D (М.8б).
                                let drag = droppable(f) || is_shape(f) || (prefabs && is_prefab(f));
                                let file = dir.path.join(f);
                                let level = dir.levels.get(n).copied().flatten();
                                let mark = Mark {
                                    level,
                                    now: level.is_some() && same(&self.now, &file),
                                    first: level.is_some() && same(&self.first, &file),
                                };
                                let pic = (level.is_some() || has_thumb(f))
                                    .then(|| self.thumbs.get(&file, now, false))
                                    .flatten();
                                let r = tile(ui, f, false, drag, mark, pic);
                                if drag {
                                    r.dnd_set_drag_payload(AssetFile(dir.path.join(f)));
                                }
                                if is_shape(f) {
                                    let r = r.on_hover_text(
                                        "Модель формы: двойной щелчок — открыть на подставке; \
                                         в открытую сцену 3D её можно перетащить",
                                    );
                                    if r.double_clicked() {
                                        opened = Some(dir.path.join(f));
                                    }
                                } else if level.is_some() {
                                    // Уровень, 2D или 3D, открывается во «Мире».
                                    if r.double_clicked() {
                                        opened = Some(file.clone());
                                    }
                                    menu::show(&r, |m| {
                                        if m.item("folder-open", "Открыть")
                                            .enabled(!mark.now)
                                            .clicked()
                                        {
                                            opened = Some(file.clone());
                                        }
                                        if m.item("flag", "Сделать первой сценой")
                                            .hint("С этого уровня начнётся игра")
                                            .checked(mark.first)
                                            .enabled(!mark.first)
                                            .clicked()
                                        {
                                            first = Some(file.clone());
                                        }
                                        if m.item("copy", "Дублировать")
                                            .hint("Копия рядом: имя с «- копия»")
                                            .clicked()
                                        {
                                            copy = Some(file.clone());
                                        }
                                        menu::file_items(m, &file, &mut out.requests, false);
                                    });
                                }
                            }
                        });
                    });
            });
        });
        if let Some(p) = go {
            // Открыть папку — значит и раскрыть путь к ней в дереве.
            for n in 0..=p.len() {
                self.open.insert(p[..n].to_vec());
            }
            self.current = p;
        }
        let project = self.root.as_ref().map(|r| r.path.clone());
        if let (Some(file), Some(project)) = (first, &project) {
            match set_first_scene(project, &file) {
                Ok(()) => {
                    self.first = Some(file.clone());
                    out.requests.push(Request::Log(
                        GOOD,
                        format!(
                            "Игра начнётся с «{}»",
                            super::project_files::path_key(&file)
                        ),
                    ));
                }
                Err(e) => out.requests.push(Request::Log(BAD, e)),
            }
        }
        if let (Some(file), Some(project)) = (copy, &project) {
            let dir = file.parent().unwrap_or(project).to_path_buf();
            match super::project_files::copy_into(project, &dir, &[file]) {
                Ok(_) => out.requests.push(Request::FilesChanged),
                Err(e) => out.requests.push(Request::Log(BAD, e)),
            }
        }
        out.open = opened;
        out
    }
}

/// Корень «Проект»: папки сцен и ассетов; `None` без папки проекта.
fn read_root(project: Option<&Path>) -> Option<Dir> {
    project.map(|p| Dir {
        name: "Проект".into(),
        dirs: ROOTS
            .iter()
            .map(|r| Dir::read(&p.join(r), (*r).into(), 1))
            .collect(),
        files: Vec::new(),
        levels: Vec::new(),
        path: p.to_owned(),
    })
}

/// Записать в `project.ron` уровень, с которого начинается игра. Правится только поле
/// `first_scene`, комментарии и остальные поля остаются.
fn set_first_scene(project: &Path, file: &Path) -> Result<(), String> {
    let rel = file
        .strip_prefix(project)
        .map_err(|_| "Уровень не в папке проекта".to_owned())?
        .to_string_lossy()
        .replace('\\', "/");
    let path = project.join(super::project::FILE);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "()".to_owned());
    let out = super::ron_edit::set_root_field(&text, "first_scene", &format!("{rel:?}"))
        .map_err(|e| e.0)?;
    reyvec_files::project::parse(&out)?;
    super::disk::write(&path, out).map_err(|e| format!("Не записать {}: {e}", path.display()))
}

/// Дерево папок: строка на папку, стрелка раскрывает, щелчок открывает.
fn tree(
    ui: &mut Ui,
    dir: &Dir,
    path: &mut Vec<usize>,
    depth: usize,
    current: &[usize],
    open: &mut HashSet<Vec<usize>>,
    go: &mut Option<Vec<usize>>,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let selected = path.as_slice() == current;
    if selected {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let is_open = open.contains(path.as_slice());
    let x = rect.left() + GAP_S + depth as f32 * INDENT;
    let arrow = Rect::from_min_size(pos2(x, rect.top()), vec2(INDENT, rect.height()));
    if !dir.dirs.is_empty() {
        let c = arrow.center();
        let s = Stroke::new(1.3, MUTED);
        let pts = if is_open {
            [
                c + vec2(-4.0, -2.0),
                c + vec2(0.0, 2.0),
                c + vec2(4.0, -2.0),
            ]
        } else {
            [
                c + vec2(-2.0, -4.0),
                c + vec2(2.0, 0.0),
                c + vec2(-2.0, 4.0),
            ]
        };
        ui.painter().line(pts.to_vec(), s);
    }
    let color = if selected { egui::Color32::WHITE } else { TEXT };
    ui.painter().text(
        pos2(arrow.right() + GAP_XS, rect.center().y),
        Align2::LEFT_CENTER,
        &dir.name,
        FontId::proportional(FONT_BODY),
        color,
    );
    if response.clicked() {
        let on_arrow = response
            .interact_pointer_pos()
            .is_some_and(|p| arrow.contains(p));
        if on_arrow {
            if !open.remove(path.as_slice()) {
                open.insert(path.clone());
            }
        } else {
            *go = Some(path.clone());
        }
    }
    if open.contains(path.as_slice()) {
        for (i, d) in dir.dirs.iter().enumerate() {
            path.push(i);
            tree(ui, d, path, depth + 1, current, open, go);
            path.pop();
        }
    }
}

/// Строка «крошек»: Проект › assets › svg. Щелчок по звену открывает эту папку.
fn crumbs(ui: &mut Ui, root: &Dir, current: &[usize], go: &mut Option<Vec<usize>>) {
    let names = root.crumbs(current);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP_XS;
        let last = names.len() - 1;
        for (n, name) in names.iter().enumerate() {
            if n > 0 {
                ui.label(RichText::new("›").color(MUTED));
            }
            let text = RichText::new(*name).color(if n == last { TEXT } else { TEXT_DIM });
            let button = egui::Button::new(text)
                .fill(egui::Color32::TRANSPARENT)
                .stroke(Stroke::NONE)
                .corner_radius(RADIUS_S);
            if ui.add(button).clicked() && n != last {
                *go = Some(current[..n].to_vec());
            }
        }
    });
}

/// Файл, который тащат из Ассетов в сцену.
#[derive(Clone, Debug)]
pub(crate) struct AssetFile(pub PathBuf);

/// Папка заготовок в `assets`.
pub(crate) const PREFABS: &str = "prefabs";

/// Файл — сцена 3D (формат `reyvec-space`), а не сцена 2D.
pub(crate) fn is_space_scene(path: &std::path::Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|t| t.contains("\"reyvec-space\""))
}

/// Заготовка: предмет, записанный в свой файл `.ron` в папке `assets/prefabs`.
fn is_prefab(name: &str) -> bool {
    name.to_lowercase().ends_with(".ron")
}

/// Такой файл можно бросить в сцену: рисунок SVG станет предметом.
fn droppable(name: &str) -> bool {
    let lower = name.to_lowercase();
    // Ур.13: сцена 3D тащится в открытый уровень и встаёт его частью.
    lower.ends_with(".svg") || lower.ends_with(".rspace")
}

/// Вид файла для плитки: подпись и цвет, чтобы файлы разных видов различались с
/// первого взгляда. `prefab` — файл из папки заготовок.
pub(crate) fn kind_of(name: &str, folder: bool, prefab: bool) -> (&'static str, Color32) {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        _ if folder => ("папка", ACCENT),
        _ if is_shape(&lower) => ("модель формы", FILE_SHAPE),
        // Фб.1б: рецепт генератора — тоже модель, только её строит генератор по ручкам.
        "rrecipe" => ("рецепт", FILE_SHAPE),
        "ron" if prefab => ("заготовка", KIND_SCRIPT),
        "ron" | "rscene" | "rspace" | "rlevel" => ("сцена", SELECT),
        "rtable" => ("таблица", SELECT),
        "ruit" => ("тема экранов", GOOD),
        "ruis" => ("стили экранов", GOOD),
        "rpart" => ("деталь", KIND_SCRIPT),
        "ranim" => ("позы", KIND_PLAYER),
        "rchar" | "rdlg" | "rquest" | "rvars" | "rplace" | "rlang" => ("сюжет", SELECT),
        "svg" => ("рисунок", GOOD),
        "png" | "jpg" | "jpeg" | "webp" | "ktx2" => ("картинка", FILE_IMAGE),
        "glb" | "gltf" | "obj" => ("3D-сетка", KIND_PLAYER),
        "wav" | "ogg" | "mp3" | "flac" => ("звук", FILE_SOUND),
        "rsound" => ("звук по рецепту", FILE_SOUND),
        "webm" | "mkv" | "mp4" | "m4v" | "mov" => ("видео", FILE_VIDEO),
        "ttf" | "otf" => ("шрифт", FILE_FONT),
        "slang" | "rs" | "lua" | "luau" | "rhai" => ("код", BAD),
        _ => ("файл", MUTED),
    }
}

/// Цвет вида «видео» (Вд.5).
const FILE_VIDEO: Color32 = Color32::from_rgb(96, 165, 250);
/// Имя под плиткой: до двух строк по `per_line` знаков, лишнее — «…». Конец имени
/// (у сцен «2.rscene» и есть разница) виден, пока имя влезает в две строки.
fn name_lines(name: &str, per_line: usize) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= per_line {
        return vec![name.to_owned()];
    }
    // Перенос по пробелу, если он не слишком близко к началу.
    let cut = chars[..=per_line]
        .iter()
        .rposition(|c| *c == ' ')
        .filter(|&k| k >= per_line / 2);
    // Без пробела — перед окончанием файла: «masterskaya-1» и «.rscene».
    let dot = chars[..=per_line]
        .iter()
        .rposition(|c| *c == '.')
        .filter(|&k| k >= per_line / 2);
    let (first, rest) = match (cut, dot) {
        (Some(k), _) => (&chars[..k], &chars[k + 1..]),
        (None, Some(k)) => (&chars[..k], &chars[k..]),
        (None, None) => (&chars[..per_line], &chars[per_line..]),
    };
    let first: String = first.iter().collect();
    let second: String = if rest.len() <= per_line {
        rest.iter().collect()
    } else {
        rest[..per_line - 1].iter().chain(['…'].iter()).collect()
    };
    vec![first, second]
}

/// Мелкая подпись на тёмной плашке: читается и поверх картинки.
fn chip(painter: &egui::Painter, at: egui::Pos2, align: Align2, text: &str, color: Color32) {
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        FontId::proportional(FONT_SMALL - 1.5),
        color,
    );
    let rect = align
        .anchor_size(at, galley.size())
        .expand2(vec2(GAP_XS, 1.0));
    painter.rect_filled(rect, RADIUS_S, CARD.gamma_multiply(0.85));
    painter.galley(rect.min + vec2(GAP_XS, 1.0), galley, color);
}

/// У файла бывает картинка на плитке: модель формы, экран, рисунок, звук, шрифт, сетка.
/// Уровни отмечаются отдельно (по содержимому, а не по имени).
fn has_thumb(name: &str) -> bool {
    is_shape(name)
        || reyvec_sdf::recipe::is_recipe_file(name)
        || name.to_lowercase().ends_with(".rui")
        || has_media_thumb(name)
}

/// Плитка файла или папки: цветная полоса и подпись по виду файла; если у файла есть
/// картинка (`pic`), она занимает верх плитки, вид файла — подписью в углу.
fn tile(
    ui: &mut Ui,
    name: &str,
    folder: bool,
    drag: bool,
    mark: Mark,
    pic: Option<egui::TextureId>,
) -> egui::Response {
    let sense = if drag {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(96.0, 104.0), sense);
    let thumb = Rect::from_min_size(rect.min, vec2(rect.width(), 64.0));
    let prefab = drag && !droppable(name);
    let (kind, color) = kind_of(name, folder, prefab);
    let kind = match mark.level {
        Some(true) => "уровень 3D",
        Some(false) => "уровень 2D",
        None => kind,
    };
    let fill = if response.hovered() { HOVER } else { CARD };
    let painter = ui.painter();
    // Открытый сейчас уровень обведён цветом выбора.
    let (border, width) = if mark.now {
        (ACCENT, 2.0)
    } else {
        (BORDER_STRONG, LINE)
    };
    painter.rect(
        thumb,
        RADIUS_M,
        fill,
        Stroke::new(width, border),
        egui::StrokeKind::Inside,
    );
    // Цвет вида: лёгкая заливка и полоса сверху.
    painter.rect_filled(thumb.shrink(LINE), RADIUS_M, color.gamma_multiply(0.08));
    let band = Rect::from_min_size(
        thumb.min + vec2(LINE, LINE),
        vec2(thumb.width() - 2.0 * LINE, 3.0),
    );
    painter.rect_filled(
        band,
        egui::CornerRadius {
            nw: RADIUS_M - 1,
            ne: RADIUS_M - 1,
            sw: 0,
            se: 0,
        },
        color,
    );
    if let Some(pic) = pic {
        // Картинка квадратная, место под неё шире: середина по высоте (как «заполнить»).
        let inner = thumb.shrink(LINE);
        let cut = (1.0 - inner.height() / inner.width()) * 0.5;
        egui::Image::new((pic, inner.size()))
            .uv(Rect::from_min_max(pos2(0.0, cut), pos2(1.0, 1.0 - cut)))
            .corner_radius(RADIUS_M - 1)
            .paint_at(ui, inner);
        // Полоса вида поверх картинки, вид — подписью на плашке внизу.
        painter.rect_filled(
            band,
            egui::CornerRadius {
                nw: RADIUS_M - 1,
                ne: RADIUS_M - 1,
                sw: 0,
                se: 0,
            },
            color,
        );
        chip(
            painter,
            inner.left_bottom() + vec2(GAP_XS, -GAP_XS),
            Align2::LEFT_BOTTOM,
            kind,
            MUTED,
        );
    }
    let ext = if folder {
        "папка".to_owned()
    } else if is_shape(name) {
        EXTENSION.to_owned()
    } else {
        name.rsplit_once('.')
            .map_or_else(String::new, |(_, e)| format!(".{e}"))
    };
    let lift = if folder { 0.0 } else { 6.0 };
    if pic.is_none() {
        painter.text(
            thumb.center() - vec2(0.0, lift),
            Align2::CENTER_CENTER,
            ext,
            FontId::monospace(FONT_SMALL),
            color,
        );
    }
    if !folder && pic.is_none() {
        painter.text(
            thumb.center() + vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            kind,
            FontId::proportional(FONT_SMALL - 1.5),
            MUTED,
        );
    }
    // Игра начинается с этого уровня: флажок в углу.
    if mark.first {
        super::icons::paint_sized(
            painter,
            thumb.left_top() + vec2(12.0, 14.0),
            12.0,
            "flag",
            GOOD,
        );
    }
    if mark.now {
        chip(
            painter,
            thumb.right_top() + vec2(-GAP_S, 12.0),
            Align2::RIGHT_CENTER,
            "открыт",
            ACCENT,
        );
    }
    let line_h = FONT_SMALL + 2.0;
    for (i, line) in name_lines(name, 15).into_iter().enumerate() {
        ui.painter().text(
            pos2(
                rect.left() + GAP_XS,
                thumb.bottom() + GAP_M + i as f32 * line_h,
            ),
            Align2::LEFT_TOP,
            line,
            FontId::proportional(FONT_SMALL),
            if mark.now { TEXT } else { TEXT_DIM },
        );
    }
    let hint = if folder {
        format!("{name}\nДвойной щелчок — открыть папку")
    } else if drag && name.to_lowercase().ends_with(".rspace") {
        format!(
            "{name}\nСцена 3D: двойной щелчок — открыть; перетащите в открытый уровень — \
             встанет его частью"
        )
    } else if drag && droppable(name) {
        format!("{name}\nПеретащите в сцену — появится предмет с этим рисунком")
    } else if drag {
        format!("{name}\nЗаготовка: перетащите в сцену — появится такой же предмет")
    } else if mark.level.is_some() {
        let mut s = format!(
            "{name}\n{}: двойной щелчок — открыть во «Мире»",
            capital(kind)
        );
        if mark.first {
            s.push_str("\nС него начинается игра");
        }
        if mark.now {
            s.push_str("\nОткрыт сейчас");
        }
        s.push_str("\nПравая кнопка — меню");
        s
    } else {
        format!("{name}\n{}", capital(kind))
    };
    response.on_hover_text(hint)
}

/// Слово с большой буквы.
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_kinds_have_their_own_colours() {
        let kinds = [
            kind_of("стеллаж.rshape", false, false),
            kind_of("first-room.rscene", false, false),
            kind_of("ящик.ron", false, true),
            kind_of("hero.SVG", false, false),
            kind_of("table.glb", false, false),
            kind_of("музыка.ogg", false, false),
            kind_of("scenes", true, false),
        ];
        assert_eq!(kinds[0].0, "модель формы");
        assert_eq!(kinds[1].0, "сцена");
        assert_eq!(kinds[2].0, "заготовка");
        assert_eq!(kinds[3].0, "рисунок");
        for (i, a) in kinds.iter().enumerate() {
            for b in &kinds[i + 1..] {
                assert_ne!(a.1, b.1, "{} и {} одного цвета", a.0, b.0);
            }
        }
        assert_eq!(kind_of("дуб.rrecipe", false, false).0, "рецепт");
        assert_eq!(capital("звук"), "Звук");
    }

    fn project() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn project_tree_has_scenes_and_assets() {
        let a = Assets::scan(Some(&project()));
        let root = a.root().expect("папка проекта");
        let names: Vec<_> = root.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ROOTS);
        assert!(root.dirs[0].files.iter().any(|f| f == "first-room.rscene"));
        assert!(Assets::scan(None).root().is_none());
    }

    #[test]
    fn long_names_take_two_lines_and_keep_their_end() {
        assert_eq!(name_lines("лес.rscene", 15), ["лес.rscene"]);
        // Разница двух сцен — в конце имени: она видна.
        assert_eq!(
            name_lines("новая сцена 2.rscene", 15),
            ["новая сцена", "2.rscene"]
        );
        assert_eq!(
            name_lines("masterskaya-1.rscene", 15),
            ["masterskaya-1", ".rscene"]
        );
        let long = name_lines("очень длинное имя уровня номер 7.rscene", 15);
        assert_eq!(long.len(), 2);
        assert!(long[1].ends_with('…'));
        assert_eq!(long[1].chars().count(), 15);
    }

    #[test]
    fn first_scene_is_written_into_the_project_file() {
        let dir = std::env::temp_dir().join(format!("reyvec-first-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join(super::super::project::FILE),
            "// мой проект\n(\n    name: \"Лес\",\n    first_scene: \"scenes/a.rscene\",\n)\n",
        )
        .unwrap();
        set_first_scene(&dir, &dir.join("scenes").join("b.rscene")).unwrap();
        let text = std::fs::read_to_string(dir.join(super::super::project::FILE)).unwrap();
        assert!(text.contains("first_scene: \"scenes/b.rscene\""), "{text}");
        assert!(
            text.contains("// мой проект"),
            "комментарий остался: {text}"
        );
        assert!(set_first_scene(&dir, Path::new("C:/elsewhere/c.rscene")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crumbs_follow_path() {
        let root = Dir {
            name: "Проект".into(),
            dirs: vec![Dir {
                name: "assets".into(),
                dirs: vec![Dir {
                    name: "svg".into(),
                    ..Default::default()
                }],
                files: vec![],
                ..Default::default()
            }],
            files: vec![],
            ..Default::default()
        };
        assert_eq!(root.crumbs(&[]), ["Проект"]);
        assert_eq!(root.crumbs(&[0, 0]), ["Проект", "assets", "svg"]);
        // Путь, которого больше нет (папку удалили), обрезается.
        assert_eq!(root.crumbs(&[0, 5]), ["Проект", "assets"]);
        assert_eq!(root.at(&[0, 0]).map(|d| d.name.as_str()), Some("svg"));
        assert!(root.at(&[3]).is_none());
    }
}
