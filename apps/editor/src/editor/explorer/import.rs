//! Файлы из проводника Windows прямо в окно (А.3).
//!
//! Пока файлы несут над окном, поверх проводника видна подсказка, куда они лягут. Брошенные
//! копируются в открытую папку, а из корня и верхних стандартных папок — каждый в папку
//! своего вида (`assets/sounds`, `assets/pictures`…), как вставка из буфера: занятое имя получает « - копия», Ctrl+Z уносит копии в корзину.
//! Если среди них есть то, что движку неудобно (MP3 и FLAC, BMP, TGA, GIF, WebP, картинки
//! больше 2048 точек по стороне), сразу открывается окно «Конвертировать…» для них.
//!
//! Куда именно над окном отпустили, Windows во время переноса файлов не сообщает (мышь в это
//! время «у системы»), поэтому место одно — открытая папка.

use super::*;
use crate::editor::convert::{self, Media};

/// Картинка больше этой стороны — предложить уменьшить.
const BIG_SIDE: u32 = 2048;

/// Стоит ли предложить конвертацию этого файла и уменьшать ли картинку.
pub(super) fn wants_convert(path: &Path) -> Option<(Media, bool)> {
    let media = convert::media_of(path)?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match media {
        Media::Sound => matches!(ext.as_str(), "mp3" | "flac").then_some((media, false)),
        Media::Picture => {
            let big = image::image_dimensions(path).is_ok_and(|(w, h)| w.max(h) > BIG_SIDE);
            let odd = matches!(ext.as_str(), "bmp" | "tga" | "gif" | "webp");
            (big || odd).then_some((media, big))
        }
    }
}

impl Explorer {
    /// Брошенные в окно файлы: скопировать в открытую папку и, если надо, предложить
    /// конвертацию. Вызывается в начале кадра проводника.
    pub(super) fn take_drops(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        self.import(dropped);
    }

    /// Скопировать файлы снаружи в открытую папку. Если открыт корень проекта или верхняя
    /// стандартная папка (`assets`, `scenes`…), каждый файл едет в папку своего вида:
    /// звук в `assets/sounds`, картинка в `assets/pictures`, скрипт в `scenes/scripts`.
    pub(super) fn import(&mut self, files: Vec<PathBuf>) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.in_bin || self.label_view.is_some() {
            self.in_bin = false;
            self.label_view = None;
        }
        // Рабочая папка пака из IsoClay (С.9и): её модели — в scenes/models/<пак>.
        let (packs, files): (Vec<PathBuf>, Vec<PathBuf>) =
            files.into_iter().partition(|f| super::pack::is_pack(f));
        for p in &packs {
            self.take_pack(p);
        }
        if files.is_empty() {
            return;
        }
        let open = self.dir.clone();
        let by_kind = self.is_root(&open)
            || self.in_shelf(&open)
            || super::super::project::top_folders().any(|t| open == project.join(t));
        // Куда что: по порядку первого появления, чтобы перейти в папку первого файла.
        let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
        for f in &files {
            let dir = if by_kind {
                project.join(super::super::project::home_for(
                    &pf::file_name(f),
                    f.is_dir(),
                ))
            } else {
                open.clone()
            };
            match groups.iter_mut().find(|(d, _)| *d == dir) {
                Some((_, g)) => g.push(f.clone()),
                None => groups.push((dir, vec![f.clone()])),
            }
        }
        let mut made = Vec::new();
        for (dir, group) in &groups {
            if let Err(e) = std::fs::create_dir_all(dir) {
                self.say(
                    format!("Папка «{}» не создаётся: {e}", pf::file_name(dir)),
                    true,
                );
                break;
            }
            match pf::copy_into(&project, dir, group) {
                Ok(Done::Created(m)) => made.extend(m),
                Ok(_) => {}
                Err(e) => {
                    self.say(e, true);
                    break;
                }
            }
        }
        if made.is_empty() {
            return;
        }
        if let Some((first, _)) = groups.first()
            && *first != self.dir
        {
            self.go(first.clone());
        }
        self.redo.clear();
        self.remember_as(
            format!("перенос из Windows: {}", things_word(made.len())),
            Done::Created(made.clone()),
        );
        self.selected = made.clone();
        self.scroll_to = true;
        self.offer_convert(&made, made.len());
    }

    /// После переноса: если что-то движку неудобно, открыть «Конвертировать…» для этого.
    fn offer_convert(&mut self, made: &[PathBuf], count: usize) {
        let mut sounds = Vec::new();
        let mut pictures = Vec::new();
        let mut shrink = false;
        for p in made {
            match wants_convert(p) {
                Some((Media::Sound, _)) => sounds.push(p.clone()),
                Some((Media::Picture, big)) => {
                    pictures.push(p.clone());
                    shrink |= big;
                }
                None => {}
            }
        }
        let copied = format!("Скопировано из Windows: {}", things_word(count));
        // Окно конвертации — для одного вида: где таких файлов больше.
        let (group, what) = if sounds.len() >= pictures.len() {
            (sounds, "звук MP3 или FLAC")
        } else {
            (pictures, "картинка большая или в редком формате")
        };
        if group.is_empty() || self.converting_job.is_some() {
            return self.say(copied, false);
        }
        self.selected = group;
        self.ask_convert();
        if let Some(c) = &mut self.converting {
            c.shrink = shrink;
        }
        self.say(
            format!(
                "{copied}. Есть что конвертировать ({what}) — окно открыто, Esc — оставить как есть"
            ),
            false,
        );
    }

    /// Подсказка, пока файлы несут над окном.
    pub(super) fn drop_hint(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| i.raw.hovered_files.len());
        if hovering == 0 {
            return;
        }
        let by_kind = self.is_root(&self.dir)
            || self.in_shelf(&self.dir)
            || self.project.as_ref().is_some_and(|pr| {
                super::super::project::top_folders().any(|t| self.dir == pr.join(t))
            });
        let rect = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("explorer-drop-hint"),
        ));
        p.rect_filled(rect, 0.0, Color32::from_black_alpha(150));
        let card = Rect::from_center_size(rect.center(), vec2(460.0, 120.0));
        p.rect(
            card,
            RADIUS_L,
            PANEL,
            Stroke::new(2.0, ACCENT),
            egui::StrokeKind::Inside,
        );
        paint_glyph(&p, card.center() - vec2(0.0, 24.0), Glyph::Import, ACCENT);
        p.text(
            card.center() + vec2(0.0, 10.0),
            Align2::CENTER_CENTER,
            if by_kind {
                "Отпустите — разложить по папкам своего вида".to_string()
            } else {
                format!("Отпустите — скопировать в «{}»", pf::file_name(&self.dir))
            },
            FontId::proportional(FONT_HEADING),
            TEXT,
        );
        p.text(
            card.center() + vec2(0.0, 34.0),
            Align2::CENTER_CENTER,
            format!("Файлов: {hovering}"),
            FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
}
