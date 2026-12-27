//! Быстрый просмотр по пробелу (А.1), как в проводнике Windows и Finder: выделил файл,
//! нажал пробел — посередине окно с самим файлом, редактор открывать не нужно.
//!
//! Картинка и рисунок SVG — крупно, звук — волна и «играть» (щелчок по волне — с этого
//! места), шрифт — образец букв трёх размеров, текст (скрипт, сцена, экран) — первые строки,
//! модель, сцена 3D и сетка glTF — большая миниатюра. Стрелки меняют выбранный файл, просмотр идёт за
//! ним. Пробел или Esc закрывают, Enter открывает файл в его редакторе.
//!
//! Файл читается в своём потоке ([`load`]): большая картинка или длинный звук не
//! задерживают кадр.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use egui::Vec2;

use super::player::Player;
use super::*;
use crate::editor::convert::{self, Pcm};

/// Картинку больше этой стороны уменьшаем: на экран всё равно больше не влезет.
const MAX_SIDE: u32 = 2048;
/// Большой снимок экрана `.rui` и сцены 2D — такой ширины (длинной стороны).
const BIG_SIDE: usize = 2560;
/// Во сколько раз можно приблизить картинку колесом.
const MAX_ZOOM: f32 = 32.0;
/// Рисунок SVG растеризуется в квадрат такой стороны.
const SVG_SIDE: u32 = 1024;
/// Сколько столбиков в волне звука.
const WAVE: usize = 600;
/// Сколько строк текста показывать и сколько байт читать.
const TEXT_LINES: usize = 300;
const TEXT_BYTES: u64 = 256 * 1024;

/// Что показать для файла: решается по имени, без чтения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    Folder,
    /// Модель формы или сцена 3D: большая миниатюра (Э.3).
    Model,
    /// Экран `.rui` и сцена 2D: свой большой снимок под просмотр, пока он готовится —
    /// миниатюра.
    Big,
    /// Ролик (Вд.5): свой проигрыватель с бегунком.
    Video,
    Picture,
    Svg,
    Sound,
    Font,
    Text,
    Nothing,
}

pub(super) fn want(path: &Path, kind: &str) -> Want {
    if path.is_dir() {
        return Want::Folder;
    }
    if kind == "модель формы" || kind == "рецепт" || kind == "сцена 3D" || kind == "3D-сетка"
    {
        return Want::Model;
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if kind == "сцена 2D" || ext == "rui" {
        return Want::Big;
    }
    if reyvec_app::video::is_video_file(path) {
        return Want::Video;
    }
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "tga" | "gif" | "webp" => Want::Picture,
        "svg" => Want::Svg,
        "wav" | "ogg" | "mp3" | "flac" | "rsound" => Want::Sound,
        "ttf" | "otf" => Want::Font,
        "luau" | "lua" | "ron" | "rscene" | "rlevel" | "rspace" | "rshape" | "rpart" | "ranim"
        | "rtable" | "rvars" | "rchar" | "rdlg" | "rquest" | "rplace" | "rlang" | "rui"
        | "ruit" | "ruis" | "txt" | "md" | "json" | "toml" | "csv" | "slang" | "rs" | "rhai"
        | "ini" | "cfg" | "log" => Want::Text,
        _ => Want::Nothing,
    }
}

/// Прочитанное потоком.
pub(super) enum Loaded {
    Picture(egui::ColorImage),
    Sound(Arc<Pcm>, Vec<[f32; 2]>),
    /// Байты шрифта и строки образца из его же букв.
    Font(Vec<u8>, Vec<String>),
    /// Первые строки и сколько строк всего (или больше, если файл не дочитан).
    Text(String, usize),
    Failed(String),
}

/// Прочитать файл для просмотра. Работает в потоке, проверяется тестами.
pub(super) fn load(path: &Path, want: Want) -> Loaded {
    match want {
        Want::Picture => match picture(path) {
            Ok(img) => Loaded::Picture(img),
            Err(e) => Loaded::Failed(e),
        },
        Want::Svg => match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| reyvec_ui::image::UiVector::parse(&b))
        {
            Ok(v) => {
                let img = v.raster(SVG_SIDE, SVG_SIDE);
                let size = [img.size[0] as usize, img.size[1] as usize];
                Loaded::Picture(egui::ColorImage::from_rgba_unmultiplied(size, &img.pixels))
            }
            Err(e) => Loaded::Failed(format!("рисунок не читается: {e}")),
        },
        Want::Sound => match convert::read_sound(path) {
            Ok(pcm) => {
                let wave = convert::wave(&pcm, WAVE);
                Loaded::Sound(Arc::new(pcm), wave)
            }
            Err(e) => Loaded::Failed(e),
        },
        Want::Font => match std::fs::read(path) {
            Ok(b) if is_font(&b) => match crate::editor::thumbs::font_sample(&b) {
                Some(sample) => Loaded::Font(b, sample.lines),
                None => Loaded::Failed("в шрифте нет букв".into()),
            },
            Ok(_) => Loaded::Failed("это не шрифт TrueType или OpenType".into()),
            Err(e) => Loaded::Failed(e.to_string()),
        },
        Want::Text => {
            use std::io::Read;
            let mut bytes = Vec::new();
            let read =
                std::fs::File::open(path).and_then(|f| f.take(TEXT_BYTES).read_to_end(&mut bytes));
            if let Err(e) = read {
                return Loaded::Failed(e.to_string());
            }
            let text = String::from_utf8_lossy(&bytes);
            let total = text.lines().count();
            let head: Vec<&str> = text.lines().take(TEXT_LINES).collect();
            Loaded::Text(head.join("\n"), total)
        }
        Want::Big => match crate::editor::thumbs::big(path, BIG_SIDE) {
            Some(Ok(f)) => Loaded::Picture(egui::ColorImage::from_rgba_unmultiplied(
                [f.w, f.h],
                &f.rgba,
            )),
            Some(Err(e)) => Loaded::Failed(e),
            None => Loaded::Failed("снимка для этого файла нет".into()),
        },
        Want::Folder | Want::Model | Want::Video | Want::Nothing => Loaded::Failed(String::new()),
    }
}

fn picture(path: &Path) -> Result<egui::ColorImage, String> {
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| format!("картинка не читается: {e}"))?;
    let img = if img.width().max(img.height()) > MAX_SIDE {
        img.thumbnail(MAX_SIDE, MAX_SIDE)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        size,
        rgba.as_raw(),
    ))
}

/// Начало файла шрифта: TrueType, OpenType или сборник шрифтов.
fn is_font(b: &[u8]) -> bool {
    matches!(
        b.get(..4),
        Some([0, 1, 0, 0]) | Some(b"OTTO") | Some(b"true") | Some(b"ttcf")
    )
}

/// Что показано.
enum Body {
    Waiting,
    Picture(egui::TextureHandle),
    Sound(Arc<Pcm>, Vec<[f32; 2]>),
    /// Имя семейства шрифта в egui.
    /// Имя семейства шрифта в egui и строки образца.
    Font(String, Vec<String>),
    Text(String, usize),
    Failed(String),
}

/// Состояние быстрого просмотра.
#[derive(Default)]
pub(super) struct Look {
    pub(super) open: bool,
    /// Для какого файла показ и что в нём.
    shown: Option<(PathBuf, Want, BodySlot)>,
    loading: Option<(PathBuf, Receiver<Loaded>)>,
    /// Шрифты, уже отданные egui (по одному разу на файл).
    fonts: HashSet<PathBuf>,
    pub(super) player: Player,
    /// Приближение и сдвиг картинки (колесо и перетаскивание); новый файл — с начала.
    zoom: f32,
    pan: Vec2,
    /// Открытый ролик (Вд.5).
    reel: Option<super::reel::Reel>,
}

/// `Body` без `Default` — обёртка, чтобы `Look` собирался через `Default`.
struct BodySlot(Body);

impl Look {
    /// Какой файл показан сейчас (для тестов и окна).
    pub(super) fn shown(&self) -> Option<&Path> {
        self.shown.as_ref().map(|(p, ..)| p.as_path())
    }

    /// Готов ли показ (файл прочитан), и что в нём словами: для тестов.
    #[cfg(test)]
    pub(super) fn state(&self) -> &'static str {
        match self.shown.as_ref().map(|(_, _, b)| &b.0) {
            None => "ничего",
            Some(Body::Waiting) => "читается",
            Some(Body::Picture(_)) => "картинка",
            Some(Body::Sound(..)) => "звук",
            Some(Body::Font(..)) => "шрифт",
            Some(Body::Text(..)) => "текст",
            Some(Body::Failed(_)) => "ошибка",
        }
    }

    pub(super) fn close(&mut self) {
        self.open = false;
        self.reel = None;
        self.player.stop();
    }

    /// Показать этот файл (если показан другой — начать читать).
    fn follow(&mut self, path: &Path, want: Want) {
        if self.shown().is_some_and(|p| p == path) {
            return;
        }
        self.player.stop();
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.reel = None;
        let needs_read = !matches!(
            want,
            Want::Folder | Want::Model | Want::Video | Want::Nothing
        );
        let body = if needs_read {
            Body::Waiting
        } else {
            Body::Failed(String::new())
        };
        self.shown = Some((path.to_path_buf(), want, BodySlot(body)));
        if needs_read {
            let (tx, rx) = channel();
            let p = path.to_path_buf();
            let spawned = std::thread::Builder::new()
                .name("просмотр".into())
                .spawn(move || {
                    let _ = tx.send(load(&p, want));
                });
            match spawned {
                Ok(_) => self.loading = Some((path.to_path_buf(), rx)),
                Err(e) => {
                    if let Some((.., b)) = &mut self.shown {
                        b.0 = Body::Failed(e.to_string());
                    }
                }
            }
        }
    }

    /// Забрать прочитанное потоком.
    fn poll(&mut self, ctx: &egui::Context) {
        let Some((path, rx)) = &self.loading else {
            return;
        };
        let Ok(loaded) = rx.try_recv() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            return;
        };
        let path = path.clone();
        self.loading = None;
        let Some((shown, _, slot)) = &mut self.shown else {
            return;
        };
        if *shown != path {
            return;
        }
        slot.0 = match loaded {
            Loaded::Picture(img) => {
                let small = img.size[0].max(img.size[1]) <= 256;
                let options = if small {
                    // Мелкая картинка (часто пиксельная) крупно — без размытия.
                    egui::TextureOptions::NEAREST
                } else {
                    egui::TextureOptions::LINEAR
                };
                Body::Picture(ctx.load_texture(format!("look:{}", path.display()), img, options))
            }
            Loaded::Sound(pcm, wave) => Body::Sound(pcm, wave),
            Loaded::Font(bytes, lines) => {
                let family = format!("look:{}", path.display());
                if self.fonts.insert(path.clone()) {
                    ctx.add_font(egui::epaint::text::FontInsert::new(
                        &family,
                        egui::FontData::from_owned(bytes),
                        vec![egui::epaint::text::InsertFontFamily {
                            family: egui::FontFamily::Name(family.clone().into()),
                            priority: egui::epaint::text::FontPriority::Highest,
                        }],
                    ));
                }
                Body::Font(family, lines)
            }
            Loaded::Text(t, n) => Body::Text(t, n),
            Loaded::Failed(e) => Body::Failed(e),
        };
        ctx.request_repaint();
    }
}

impl Explorer {
    /// Пробел: открыть или закрыть просмотр выбранного.
    pub(super) fn toggle_look(&mut self) {
        if self.look.open {
            self.look.close();
        } else if !self.selected.is_empty() {
            self.look.open = true;
        }
    }

    /// Окно просмотра поверх проводника (рисуется последним).
    pub(super) fn look_window(&mut self, ctx: &egui::Context) {
        if !self.look.open {
            return;
        }
        let Some(path) = self.selected.last().cloned() else {
            self.look.close();
            return;
        };
        let item = self
            .items
            .iter()
            .find(|i| i.path == path)
            .cloned()
            .or_else(|| Item::read(path.clone()));
        let Some(item) = item else {
            self.look.close();
            return;
        };
        let want = want(&path, item.kind);
        self.look.follow(&path, want);
        self.look.poll(ctx);
        let screen = ctx.content_rect();
        let size = vec2(
            (screen.width() * 0.62).clamp(360.0, 1100.0),
            (screen.height() * 0.72).clamp(300.0, 820.0),
        );
        let mut close = false;
        let mut open = false;
        egui::Window::new("Быстрый просмотр")
            .id(egui::Id::unique("explorer-look"))
            .title_bar(false)
            .resizable(false)
            .collapsible(false)
            .fixed_size(size)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            .frame(
                Frame::window(&ctx.global_style())
                    .fill(PANEL)
                    .inner_margin(PAD_CARD)
                    .stroke(Stroke::new(LINE, BORDER_STRONG)),
            )
            .show(ctx, |ui| {
                ui.set_min_size(size);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(pf::file_name(&path))
                            .size(FONT_HEADING)
                            .color(TEXT)
                            .strong(),
                    );
                    ui.label(RichText::new(item.kind).color(item.color));
                    let mut facts = Vec::new();
                    if !item.folder {
                        facts.push(size_text(item.size));
                    }
                    if let Some(a) = self.about_of(&path) {
                        facts.push(a);
                    }
                    if !facts.is_empty() {
                        ui.label(RichText::new(facts.join(" · ")).color(MUTED));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if named_icon(
                            ui,
                            Glyph::Close,
                            22.0,
                            "Закрыть",
                            "Закрыть (пробел, Esc)",
                            true,
                        )
                        .clicked()
                        {
                            close = true;
                        }
                        if ui
                            .button("Открыть")
                            .on_hover_text("Открыть в редакторе (Enter)")
                            .clicked()
                        {
                            open = true;
                        }
                    });
                });
                ui.add_space(GAP_L);
                let now = ui.input(|i| i.time);
                self.look_body(ui, &path, want, &item, now);
            });
        if close {
            self.look.close();
        }
        if open {
            self.look.close();
            self.open_item(&path);
        }
    }

    /// Строка «ширина × высота» или «длительность, частота» для картинок и звуков.
    fn about_of(&mut self, path: &Path) -> Option<String> {
        if let Some((p, a)) = &self.about
            && p == path
        {
            return a.clone();
        }
        let a = convert::about(path);
        self.about = Some((path.to_path_buf(), a.clone()));
        a
    }

    fn look_body(&mut self, ui: &mut Ui, path: &Path, want: Want, item: &Item, now: f64) {
        let area = ui.available_rect_before_wrap();
        match want {
            Want::Folder => {
                let (mut files, mut dirs) = (0, 0);
                for p in read_dir(path) {
                    if pf::file_name(&p).starts_with('.') {
                        continue;
                    }
                    if p.is_dir() {
                        dirs += 1;
                    } else {
                        files += 1;
                    }
                }
                centered_note(
                    ui,
                    &format!(
                        "Папка: {}, {}. Enter — открыть",
                        files_word(files),
                        plural_dirs(dirs)
                    ),
                );
                return;
            }
            Want::Model => {
                match self.thumbs.get(path, now, true) {
                    Some(tex) => self.look.zoomable(ui, area, tex, [1.0, 1.0], false),
                    None => centered_note(ui, "Снимок модели готовится…"),
                }
                return;
            }
            Want::Big
                if self
                    .look
                    .shown
                    .as_ref()
                    .is_some_and(|(_, _, b)| matches!(b.0, Body::Waiting)) =>
            {
                // Пока большой снимок готовится — миниатюра.
                match self.thumbs.get(path, now, true) {
                    Some(tex) => fit_texture(ui, area, tex, [1.0, 1.0], false),
                    None => centered_note(ui, "Снимок готовится…"),
                }
                return;
            }
            Want::Video => {
                let reel = self
                    .look
                    .reel
                    .get_or_insert_with(|| super::reel::Reel::open(path));
                reel.ui(ui, area);
                return;
            }
            Want::Nothing => {
                centered_note(
                    ui,
                    &format!(
                        "Для вида «{}» просмотра пока нет. Enter — открыть",
                        item.kind
                    ),
                );
                return;
            }
            _ => {}
        }
        let Some((_, _, slot)) = &self.look.shown else {
            return;
        };
        match &slot.0 {
            Body::Waiting => centered_note(ui, "Читается…"),
            Body::Failed(e) => {
                ui.centered_and_justified(|ui| {
                    ui.label(RichText::new(e).color(BAD));
                });
            }
            Body::Picture(tex) => {
                let s = tex.size();
                let checker = want == Want::Picture;
                let id = tex.id();
                self.look
                    .zoomable(ui, area, id, [s[0] as f32, s[1] as f32], checker);
            }
            Body::Font(family, lines) => {
                let family = egui::FontFamily::Name(family.clone().into());
                let lines = lines.clone();
                egui::ScrollArea::vertical()
                    .id_salt("look-font")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        for size in [16.0, 28.0, 48.0] {
                            for line in &lines {
                                ui.label(
                                    RichText::new(line)
                                        .font(egui::FontId::new(size, family.clone()))
                                        .color(TEXT),
                                );
                            }
                            ui.add_space(GAP_XL);
                        }
                    });
            }
            Body::Text(text, total) => {
                let more = total.saturating_sub(TEXT_LINES);
                let text = text.clone();
                egui::ScrollArea::both()
                    .id_salt("look-text")
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(text)
                                .monospace()
                                .size(FONT_MONO)
                                .color(TEXT_DIM),
                        );
                        if more > 0 {
                            ui.add_space(GAP_L);
                            ui.label(
                                RichText::new(format!("… и ещё строк: {more}. Enter — открыть"))
                                    .color(MUTED),
                            );
                        }
                    });
            }
            Body::Sound(pcm, wave) => {
                let (pcm, wave) = (pcm.clone(), wave.clone());
                self.sound_view(ui, area, &pcm, &wave);
            }
        }
    }

    fn sound_view(&mut self, ui: &mut Ui, area: Rect, pcm: &Arc<Pcm>, wave: &[[f32; 2]]) {
        let playing = self.look.player.playing(pcm);
        let progress = self.look.player.progress(pcm);
        if playing {
            ui.ctx().request_repaint();
        }
        let frames = pcm.data.len() / usize::from(pcm.channels.max(1));
        let secs = frames as f32 / pcm.rate.max(1) as f32;
        ui.horizontal(|ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
            let p = ui.painter();
            p.circle_filled(r.center(), 17.0, if resp.hovered() { HOVER } else { CARD });
            p.circle_stroke(r.center(), 17.0, Stroke::new(LINE, ACCENT));
            let c = r.center();
            if playing {
                p.rect_filled(Rect::from_center_size(c, vec2(11.0, 11.0)), 1.0, ACCENT);
            } else {
                p.add(egui::Shape::convex_polygon(
                    vec![
                        c + vec2(-4.0, -7.0),
                        c + vec2(8.0, 0.0),
                        c + vec2(-4.0, 7.0),
                    ],
                    ACCENT,
                    Stroke::NONE,
                ));
            }
            let resp = resp.on_hover_text(if playing { "Стоп" } else { "Играть" });
            if resp.clicked() {
                if playing {
                    self.look.player.stop();
                } else {
                    self.look.player.play(pcm.clone(), 0.0);
                }
            }
            ui.label(
                RichText::new(format!("{} / {}", clock(secs * progress), clock(secs)))
                    .color(TEXT_DIM),
            );
            if let Some(e) = &self.look.player.error {
                ui.label(RichText::new(format!("Звук не играет: {e}")).color(BAD));
            }
        });
        ui.add_space(GAP_L);
        let top = ui.cursor().top();
        let rect = Rect::from_min_max(pos2(area.left(), top), pos2(area.right(), area.bottom()));
        let resp = ui.allocate_rect(rect, Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, RADIUS_M, CARD);
        let mid = rect.center().y;
        let half = rect.height() * 0.45;
        let n = wave.len().max(1);
        let w = rect.width() / n as f32;
        for (i, [lo, hi]) in wave.iter().enumerate() {
            let x = rect.left() + (i as f32 + 0.5) * w;
            let done = (i as f32 + 0.5) / n as f32 <= progress;
            let col = if done {
                ACCENT
            } else {
                FILE_SOUND.gamma_multiply(0.55)
            };
            p.line_segment(
                [pos2(x, mid - hi * half), pos2(x, mid - lo * half - 1.0)],
                Stroke::new(w.max(1.0), col),
            );
        }
        if progress > 0.0 {
            let x = rect.left() + rect.width() * progress;
            p.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.5, TEXT),
            );
        }
        let resp = resp.on_hover_text("Щелчок — играть с этого места");
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let from = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            self.look.player.play(pcm.clone(), from);
        }
    }
}

/// Текст посередине области.
fn centered_note(ui: &mut Ui, text: &str) {
    ui.centered_and_justified(|ui| {
        ui.label(RichText::new(text).color(MUTED));
    });
}

/// Картинка, вписанная в область с сохранением пропорций; под прозрачным — шашечки.
impl Look {
    /// Картинка с приближением: колесо приближает к курсору, перетаскивание двигает,
    /// двойной щелчок возвращает целиком.
    fn zoomable(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        tex: egui::TextureId,
        size: [f32; 2],
        checker: bool,
    ) {
        let r = ui.allocate_rect(area, Sense::click_and_drag());
        if r.double_clicked() {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        if r.dragged() {
            self.pan += r.drag_delta();
        }
        if let Some(at) = r.hover_pos() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                let z = (self.zoom * (scroll * 0.004).exp()).clamp(1.0, MAX_ZOOM);
                // Точка под курсором остаётся на месте.
                let mid = area.center() + self.pan;
                self.pan += (at - mid) * (1.0 - z / self.zoom);
                self.zoom = z;
            }
        }
        if self.zoom <= 1.0 {
            self.zoom = 1.0;
            self.pan = Vec2::ZERO;
        }
        draw_texture(ui, area, tex, size, checker, self.zoom, self.pan);
        let hint = if self.zoom > 1.0 {
            format!("×{:.1} · двойной щелчок — целиком", self.zoom)
        } else {
            "колесо — приблизить, мышью — двигать".to_string()
        };
        {
            ui.painter().text(
                area.right_bottom() - vec2(GAP_S, GAP_S),
                Align2::RIGHT_BOTTOM,
                hint,
                egui::FontId::proportional(FONT_SMALL),
                MUTED,
            );
        }
    }
}

fn fit_texture(ui: &mut Ui, area: Rect, tex: egui::TextureId, size: [f32; 2], checker: bool) {
    ui.allocate_rect(area, Sense::hover());
    draw_texture(ui, area, tex, size, checker, 1.0, Vec2::ZERO);
}

/// Нарисовать картинку вписанной в `area`, приближенной в `zoom` раз и сдвинутой на `pan`.
fn draw_texture(
    ui: &mut Ui,
    area: Rect,
    tex: egui::TextureId,
    size: [f32; 2],
    checker: bool,
    zoom: f32,
    pan: Vec2,
) {
    let (w, h) = (size[0].max(1.0), size[1].max(1.0));
    let k = (area.width() / w).min(area.height() / h);
    // Мелкую картинку увеличиваем не больше чем в 8 раз.
    let k = k.min(8.0) * zoom;
    let r = Rect::from_center_size(area.center() + pan, vec2(w * k, h * k));
    let p = ui.painter_at(area);
    if checker {
        let cell = 12.0;
        p.rect_filled(r, 0.0, Color32::from_gray(58));
        let (cols, rows) = (
            (r.width() / cell).ceil() as i32,
            (r.height() / cell).ceil() as i32,
        );
        if cols * rows <= 40_000 {
            for y in 0..rows {
                for x in 0..cols {
                    if (x + y) % 2 == 0 {
                        let c = Rect::from_min_size(
                            pos2(r.left() + x as f32 * cell, r.top() + y as f32 * cell),
                            vec2(cell, cell),
                        )
                        .intersect(r);
                        p.rect_filled(c, 0.0, Color32::from_gray(44));
                    }
                }
            }
        }
    }
    p.image(
        tex,
        r,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// «1:05» из секунд.
fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

fn plural_dirs(n: usize) -> String {
    format!("{n} {}", plural(n, "папка", "папки", "папок"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn wants_by_name() {
        let k = |n: &str| want(Path::new(n), "");
        assert_eq!(k("a.PNG"), Want::Picture);
        assert_eq!(k("a.svg"), Want::Svg);
        assert_eq!(k("a.ogg"), Want::Sound);
        assert_eq!(k("a.otf"), Want::Font);
        assert_eq!(k("door.luau"), Want::Text);
        assert_eq!(k("a.bin"), Want::Nothing);
        assert_eq!(want(Path::new("x.shape.ron"), "модель формы"), Want::Model);
        assert_eq!(k("menu.rui"), Want::Big);
        assert_eq!(want(Path::new("room.rscene"), "сцена 2D"), Want::Big);
        assert_eq!(k("intro.webm"), Want::Video);
        assert_eq!(k("intro.MP4"), Want::Video);
    }

    /// Экран и сцена 2D в просмотре — свой большой снимок, а не растянутая миниатюра:
    /// экран 16:9 без полос, сцена целиком по своим пропорциям.
    #[test]
    fn screens_and_2d_scenes_get_a_big_picture() {
        let r = repo();
        let Loaded::Picture(img) = load(&r.join("ui/demo.rui"), Want::Big) else {
            panic!("экран");
        };
        assert_eq!(img.size, [BIG_SIDE, BIG_SIDE * 9 / 16]);
        let Loaded::Picture(img) = load(&r.join("scenes/earth-hills.rscene"), Want::Big) else {
            panic!("сцена");
        };
        let long = img.size[0].max(img.size[1]);
        assert!(
            long == BIG_SIDE && img.size[0] > img.size[1],
            "{:?}",
            img.size
        );
        assert!(matches!(
            load(&r.join("CLAUDE.md"), Want::Big),
            Loaded::Failed(_)
        ));
    }

    #[test]
    fn pictures_svg_fonts_text_and_sound_load() {
        let r = repo();
        let Loaded::Picture(img) = load(&r.join("ui/images/anvil.png"), Want::Picture) else {
            panic!("картинка");
        };
        assert!(img.size[0] > 0 && img.size[1] > 0);
        let Loaded::Picture(svg) = load(&r.join("assets/svg/shapes.svg"), Want::Svg) else {
            panic!("рисунок");
        };
        assert_eq!(svg.size, [SVG_SIDE as usize, SVG_SIDE as usize]);
        assert!(svg.pixels.iter().any(|p| p.a() > 0), "рисунок не пустой");
        assert!(matches!(
            load(
                &r.join("engine-content/fonts/Inter-Regular.otf"),
                Want::Font
            ),
            Loaded::Font(..)
        ));
        assert!(matches!(
            load(&r.join("ui/images/anvil.png"), Want::Font),
            Loaded::Failed(_)
        ));
        let Loaded::Text(t, n) = load(&r.join("CLAUDE.md"), Want::Text) else {
            panic!("текст");
        };
        assert!(t.starts_with("# ReyVec") && n > 5);
        let Loaded::Sound(pcm, wave) = load(&r.join("apps/editor/testdata/ton.mp3"), Want::Sound)
        else {
            panic!("звук");
        };
        assert!(pcm.rate > 0 && wave.len() == WAVE);
        assert!(
            wave.iter().any(|[lo, hi]| *hi > 0.05 && *lo < -0.05),
            "у тона есть волна"
        );
        assert!(matches!(
            load(&r.join("CLAUDE.md"), Want::Sound),
            Loaded::Failed(_)
        ));
    }
}
