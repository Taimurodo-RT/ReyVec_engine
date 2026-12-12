//! Портреты персонажей в «Сюжете» (Сю.17): картинки из `story/characters/<id>/`.
//!
//! Кэш читает папки персонажей не чаще раза в секунду, картинки грузит при первом показе
//! и уменьшает до 256 точек по большей стороне — для листа, карточки реплики и
//! проигрывателя хватает. Поменяли файл на диске — картинка перечитается сама.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{Align2, Color32, FontId, Rect, Stroke, TextureId, Ui, vec2};
use reyvec_story::portraits::{self, Mood};

use super::super::menu;
use super::super::theme::*;
use super::character::mix;

/// Сторона, до которой уменьшаем картинку.
const SIDE: u32 = 256;
/// Фон сцены уменьшается до такой стороны.
const PICTURE_SIDE: u32 = 1024;
/// Как часто перечитывать папки, секунды.
const RESCAN: f64 = 1.0;

/// Картинки портретов: списки настроений и загруженные текстуры.
#[derive(Default)]
pub(super) struct Portraits {
    /// Папка сюжета, для которой собраны списки.
    story: Option<PathBuf>,
    /// Настроения персонажа.
    moods: HashMap<String, Vec<Mood>>,
    /// Текстура файла и время записи файла, с которого она снята.
    textures: HashMap<PathBuf, (Option<SystemTime>, Option<egui::TextureHandle>)>,
    scanned: Option<f64>,
}

impl Portraits {
    /// Перечитать папки персонажей, если пора (или сменилась папка сюжета).
    pub(super) fn refresh<'a>(
        &mut self,
        story: &Path,
        ids: impl Iterator<Item = &'a String>,
        now: f64,
    ) {
        let same = self.story.as_deref() == Some(story);
        if same && self.scanned.is_some_and(|t| now - t < RESCAN && now >= t) {
            return;
        }
        self.story = Some(story.to_path_buf());
        self.scanned = Some(now);
        self.moods = ids
            .map(|id| (id.clone(), portraits::moods(story, id)))
            .filter(|(_, m)| !m.is_empty())
            .collect();
        // Файл поменялся — забыть текстуру, при показе загрузится заново.
        self.textures
            .retain(|file, (when, _)| file.exists() && modified(file) == *when);
    }

    /// Сразу перечитать при следующем `refresh` (добавили или удалили картинку).
    pub(super) fn dirty(&mut self) {
        self.scanned = None;
    }

    /// Настроения персонажа по алфавиту.
    pub(super) fn moods(&self, id: &str) -> &[Mood] {
        self.moods.get(id).map_or(&[], Vec::as_slice)
    }

    /// Картинка персонажа для настроения (или «обычная»), если есть.
    pub(super) fn face(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        mood: Option<&str>,
    ) -> Option<TextureId> {
        let file = portraits::pick(self.moods(id), mood)?.file.clone();
        self.texture(ctx, &file)
    }

    /// Текстура файла: грузится при первом показе.
    pub(super) fn texture(&mut self, ctx: &egui::Context, file: &Path) -> Option<TextureId> {
        self.texture_sized(ctx, file, SIDE)
    }

    /// Фон сцены (Сю.24): путь от корня проекта, картинка крупнее портрета.
    pub(super) fn picture(&mut self, ctx: &egui::Context, path: &str) -> Option<TextureId> {
        let root = self.story.as_deref()?.parent()?.to_path_buf();
        let file = root.join(path);
        if !file.is_file() {
            return None;
        }
        self.texture_sized(ctx, &file, PICTURE_SIDE)
    }

    fn texture_sized(&mut self, ctx: &egui::Context, file: &Path, side: u32) -> Option<TextureId> {
        let entry = self.textures.entry(file.to_path_buf()).or_insert_with(|| {
            let tex = load(file, side).map(|img| {
                ctx.load_texture(
                    format!("портрет {}", file.display()),
                    img,
                    egui::TextureOptions::LINEAR,
                )
            });
            if let Err(e) = &tex {
                tracing::warn!("Портрет «{}» не открылся: {e}", file.display());
            }
            (modified(file), tex.ok())
        });
        entry.1.as_ref().map(egui::TextureHandle::id)
    }
}

fn modified(file: &Path) -> Option<SystemTime> {
    std::fs::metadata(file).and_then(|m| m.modified()).ok()
}

/// Прочитать и уменьшить картинку.
fn load(file: &Path, side: u32) -> Result<egui::ColorImage, String> {
    let img = image::open(file).map_err(|e| e.to_string())?;
    let img = if img.width() > side || img.height() > side {
        img.thumbnail(side, side)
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

/// Квадрат картинки по центру: портрет не сплющивается в круге.
pub(crate) fn square_uv(ctx: &egui::Context, tex: TextureId) -> Rect {
    let size = ctx
        .tex_manager()
        .read()
        .meta(tex)
        .map_or([1, 1], |m| m.size);
    let (w, h) = (size[0].max(1) as f32, size[1].max(1) as f32);
    if w > h {
        let k = h / w;
        Rect::from_min_max(
            egui::pos2((1.0 - k) / 2.0, 0.0),
            egui::pos2((1.0 + k) / 2.0, 1.0),
        )
    } else {
        // Высокая картинка: берём верх, где обычно лицо.
        let k = w / h;
        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, k))
    }
}

/// Круглый портрет в `rect`: картинка, а без неё — инициалы на цветном круге.
pub(crate) fn medallion(ui: &Ui, rect: Rect, face: Option<TextureId>, name: &str, color: Color32) {
    let p = ui.painter();
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0;
    let ring = (r * 0.06).clamp(1.5, 3.0);
    match face {
        Some(tex) => {
            let inner = Rect::from_center_size(c, vec2(r * 2.0, r * 2.0));
            egui::Image::new((tex, inner.size()))
                .uv(square_uv(ui.ctx(), tex))
                .corner_radius(r)
                .paint_at(ui, inner);
            p.circle_stroke(c, r - ring / 2.0, Stroke::new(ring, color));
        }
        None => {
            p.circle_filled(c, r, mix(CARD, color, 0.28));
            p.circle_filled(c, r * 0.82, mix(BG, color, 0.18));
            p.circle_stroke(c, r - ring / 2.0, Stroke::new(ring, color));
            p.text(
                c,
                Align2::CENTER_CENTER,
                initials(name),
                FontId::proportional(r * 0.72),
                Color32::WHITE,
            );
        }
    }
}

/// Что попросила карточка «Портреты».
#[derive(Default)]
pub(super) struct CardOut {
    /// Открыть папку портретов в проводнике.
    pub open_folder: bool,
    /// Показать картинку в проводнике.
    pub reveal: Option<PathBuf>,
}

/// Сторона плитки портрета в карточке.
const TILE: f32 = 64.0;

/// Карточка «Портреты» на листе персонажа: плитки настроений, щелчок делает настроение
/// обычным для персонажа (`usual`). `true` — `usual` поменяли.
pub(super) fn card(
    ui: &mut Ui,
    moods: &[Mood],
    faces: &[Option<TextureId>],
    usual: &mut Option<String>,
    name: &str,
    color: Color32,
    out: &mut CardOut,
) -> bool {
    let mut changed = false;
    let shown = portraits::pick(moods, usual.as_deref()).map(|m| m.name.clone());
    if moods.is_empty() {
        ui.label(
            egui::RichText::new(
                "Картинок пока нет: портрет рисуется буквами. Перетащите сюда картинки \
                 (PNG, JPG) или положите их в папку персонажа: имя файла — настроение \
                 (obychno.png, zloy.png, rad.png).",
            )
            .color(TEXT_DIM)
            .size(FONT_BODY),
        );
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP_M, GAP_M);
            for (m, face) in moods.iter().zip(faces) {
                let on = shown.as_deref() == Some(m.name.as_str());
                let (rect, r) =
                    ui.allocate_exact_size(vec2(TILE + 12.0, TILE + 26.0), egui::Sense::click());
                if on || r.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        RADIUS_M,
                        if on { mix(CARD, color, 0.22) } else { HOVER },
                    );
                }
                let pic = Rect::from_center_size(
                    egui::pos2(rect.center().x, rect.min.y + 6.0 + TILE / 2.0),
                    vec2(TILE, TILE),
                );
                medallion(ui, pic, *face, name, if on { color } else { BORDER });
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.max.y - 10.0),
                    Align2::CENTER_CENTER,
                    &m.name,
                    FontId::proportional(FONT_SMALL),
                    if on { TEXT } else { TEXT_DIM },
                );
                let r = r.on_hover_text(format!(
                    "Реплика с настроением «{}» покажет эту картинку. Щелчок — сделать её \
                     обычной для персонажа.",
                    m.name
                ));
                if r.clicked() && usual.as_deref() != Some(m.name.as_str()) {
                    *usual = Some(m.name.clone());
                    changed = true;
                }
                menu::show(&r, |menu| {
                    if menu
                        .item("circle-check", "Сделать обычной")
                        .enabled(usual.as_deref() != Some(m.name.as_str()))
                        .clicked()
                    {
                        *usual = Some(m.name.clone());
                        changed = true;
                    }
                    if menu
                        .item("folder-search", "Показать в проводнике Windows")
                        .clicked()
                    {
                        out.reveal = Some(m.file.clone());
                    }
                });
            }
        });
    }
    ui.add_space(GAP_S);
    if ui.button("Открыть папку портретов").clicked() {
        out.open_folder = true;
    }
    changed
}

/// Скопировать перетащенные картинки в папку персонажа. Имя файла — настроение; занятое
/// имя не перезаписывается, а получает номер. Возвращает, сколько скопировано.
pub(super) fn take_dropped(story: &Path, id: &str, files: &[PathBuf]) -> std::io::Result<usize> {
    let folder = portraits::folder(story, id);
    let mut n = 0;
    for f in files.iter().filter(|f| portraits::is_picture(f)) {
        std::fs::create_dir_all(&folder)?;
        let ext = f
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "png".into());
        let mood = portraits::mood_of_file(f);
        let mut to = folder.join(format!("{mood}.{ext}"));
        let mut k = 2;
        while to.exists() {
            to = folder.join(format!("{mood}_{k}.{ext}"));
            k += 1;
        }
        std::fs::copy(f, &to)?;
        n += 1;
    }
    Ok(n)
}

/// Первые буквы имени (до двух слов): «Кузнец Борис» → «КБ».
pub(super) fn initials(name: &str) -> String {
    let s: String = name
        .split_whitespace()
        .take(2)
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if s.is_empty() { "?".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_load_small_and_reload_when_changed() {
        let dir = std::env::temp_dir().join(format!("reyvec-faces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = portraits::folder(&dir, "kuznec");
        std::fs::create_dir_all(&f).unwrap();
        let big = image::RgbaImage::from_pixel(600, 300, image::Rgba([200, 80, 40, 255]));
        big.save(f.join("zloy.png")).unwrap();
        let img = load(&f.join("zloy.png"), SIDE).unwrap();
        assert_eq!(img.size, [256, 128]);

        let ctx = egui::Context::default();
        let ids = ["kuznec".to_string(), "uchenik".to_string()];
        let mut p = Portraits::default();
        p.refresh(&dir, ids.iter(), 0.0);
        assert_eq!(p.moods("kuznec").len(), 1);
        assert!(p.moods("uchenik").is_empty());
        assert!(p.face(&ctx, "kuznec", Some("rad")).is_some());
        assert!(p.face(&ctx, "uchenik", None).is_none());

        // Новая картинка видна после перечитывания.
        big.save(f.join("rad.png")).unwrap();
        p.refresh(&dir, ids.iter(), 0.5);
        assert_eq!(p.moods("kuznec").len(), 1, "раньше секунды не перечитываем");
        p.dirty();
        p.refresh(&dir, ids.iter(), 0.6);
        assert_eq!(p.moods("kuznec").len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl egui::DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }
        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    #[test]
    fn portraits_are_dropped_drawn_checked_and_moved() {
        use super::super::{Item, StoryUi};
        use reyvec_story::rename::Kind;
        let tmp = std::env::temp_dir().join(format!("reyvec-story-faces-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let story = tmp.join("story");
        // Картинки «с рабочего стола».
        let desk = tmp.join("desk");
        std::fs::create_dir_all(&desk).unwrap();
        let pic = image::RgbaImage::from_pixel(40, 60, image::Rgba([90, 120, 200, 255]));
        // Настроения примера: spokoiny у кузнеца, dobryi в репликах; zloy — лишнее.
        for n in ["spokoiny.png", "dobryi.png", "zloy.png"] {
            pic.save(desk.join(n)).unwrap();
        }
        std::fs::write(desk.join("zametka.txt"), "не картинка").unwrap();

        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi, drop: Vec<PathBuf>| {
            let raw = egui::RawInput {
                dropped_files: drop
                    .into_iter()
                    .map(|p| std::sync::Arc::new(Dropped(p)) as egui::DroppedFileHandle)
                    .collect(),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        ui.open(Item::Character("kuznec".into()), false);
        frame(&mut ui, Vec::new());
        assert!(ui.portraits.moods("kuznec").is_empty());
        // Перетащили на лист кузнеца четыре файла: картинки легли в его папку.
        frame(
            &mut ui,
            ["spokoiny.png", "dobryi.png", "zloy.png", "zametka.txt"]
                .iter()
                .map(|n| desk.join(n))
                .collect(),
        );
        let names: Vec<&str> = ui
            .portraits
            .moods("kuznec")
            .iter()
            .map(|m| m.name.as_str())
            .collect();
        assert_eq!(names, ["dobryi", "spokoiny", "zloy"]);
        assert!(!story.join("characters/kuznec/zametka.txt").exists());
        // То же имя ещё раз не затирает картинку, а получает номер.
        frame(&mut ui, vec![desk.join("zloy.png")]);
        assert!(story.join("characters/kuznec/zloy_2.png").exists());

        // Лист, схема диалога и проигрыватель рисуются с картинкой.
        frame(&mut ui, Vec::new());
        ui.open(Item::Dialog("kuznec.privet".into()), false);
        frame(&mut ui, Vec::new());
        ui.preview_play("kuznec.privet");
        frame(&mut ui, Vec::new());

        // Настроение без картинки — предупреждение проверки.
        let d = ui.story.dialogs.get_mut("kuznec.privet").unwrap();
        let reyvec_story::Node::Line { settings, .. } = d
            .nodes
            .iter_mut()
            .find(|n| matches!(n, reyvec_story::Node::Line { who, .. } if who == "kuznec"))
            .unwrap()
        else {
            unreachable!()
        };
        settings.mood = Some("grustno".into());
        let problems = super::super::mood_problems(&ui.story, &story);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].warning && problems[0].text.contains("grustno"));
        settings_ok(&mut ui);

        // Переименовали кузнеца — папка портретов переехала.
        ui.rename(Kind::Character, "kuznec", "boris");
        assert!(story.join("characters/boris/zloy.png").exists());
        assert!(!story.join("characters/kuznec").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Вернуть настроение, которое есть: проверка молчит.
    fn settings_ok(ui: &mut super::super::StoryUi) {
        let d = ui.story.dialogs.get_mut("kuznec.privet").unwrap();
        for n in &mut d.nodes {
            if let reyvec_story::Node::Line { settings, .. } = n {
                settings.mood = Some("zloy".into());
            }
        }
        let dir = ui.dir.clone().unwrap();
        assert!(super::super::mood_problems(&ui.story, &dir).is_empty());
    }
}
