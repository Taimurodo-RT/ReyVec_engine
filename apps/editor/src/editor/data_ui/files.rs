//! Ячейка «файл проекта» (Д.5): список файлов проекта для выбора, проверка, что файл
//! есть, и маленькие картинки для PNG, JPEG и других растровых картинок.
//!
//! Путь в ячейке — от папки проекта, через `/`: `assets/eda/yabloko.png`.

use std::path::{Path, PathBuf};

use egui::{Id, RichText, TextEdit, Ui};

use super::super::theme::*;

/// Больше файлов в списке выбора не держим: проект с тысячами файлов не тормозит.
const MAX_FILES: usize = 20_000;
/// Сторона маленькой картинки в памяти, пикселей.
const THUMB_PX: u32 = 64;

/// Папки проекта с ассетами игры (как у указателя ссылок `refs.rs`, без `data` и
/// `story`): код движка, сборка и документы в проекте движка в список не попадают.
const DIRS: [&str; 3] = ["assets", "scenes", "ui"];

/// Служебные папки внутри: скрытые.
fn skip_dir(name: &str) -> bool {
    name.starts_with('.')
}

/// Все файлы папок ассетов проекта для выбора в ячейке, путями от проекта, по алфавиту.
pub(super) fn scan(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack: Vec<PathBuf> = DIRS.iter().map(|d| root.join(d)).collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                if !skip_dir(&name) {
                    stack.push(e.path());
                }
            } else if kind.is_file()
                && !name.starts_with('.')
                && let Some(rel) = relative(root, &e.path())
                && out.len() < MAX_FILES
            {
                out.push(rel);
            }
        }
    }
    out.sort_by_key(|p| p.to_lowercase());
    out
}

/// Путь от проекта через `/`.
fn relative(root: &Path, p: &Path) -> Option<String> {
    Some(
        p.strip_prefix(root)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/"),
    )
}

/// Ошибка значения «файл проекта»: файла нет. Пустое и проект без папки не проверяются.
pub(super) fn problem(root: Option<&Path>, value: &str) -> Option<String> {
    let v = value.trim();
    let root = root?;
    if v.is_empty() {
        return None;
    }
    if Path::new(v).is_absolute() || v.contains("..") {
        return Some("нужен путь внутри проекта, например assets/yabloko.png".into());
    }
    (!root.join(v).is_file()).then(|| format!("в проекте нет файла «{v}»"))
}

/// Что за файл, словом для списка.
pub(super) fn kind_word(path: &str) -> &'static str {
    let p = path.to_lowercase();
    let ext = p.rsplit_once('.').map_or("", |(_, e)| e);
    if crate::editor::ext::is_model(&p) {
        "модель"
    } else if p.ends_with(".clay.ron") {
        "глина"
    } else if p.starts_with("scenes/") && matches!(ext, "ron" | "rscene" | "rspace" | "rlevel") {
        "сцена"
    } else {
        match ext {
            "png" | "jpg" | "jpeg" | "bmp" | "tga" | "gif" | "webp" => "картинка",
            "svg" => "вектор",
            "wav" | "ogg" | "mp3" | "flac" => "звук",
            "luau" => "скрипт",
            "rui" => "экран",
            _ => "файл",
        }
    }
}

fn is_raster(path: &str) -> bool {
    kind_word(path) == "картинка"
}

/// Маленькая картинка растрового файла; читается один раз и лежит в памяти egui, пока
/// файл не сохранят заново.
pub(super) fn thumb(ctx: &egui::Context, root: &Path, rel: &str) -> Option<egui::TextureHandle> {
    if !is_raster(rel) {
        return None;
    }
    let abs = root.join(rel);
    let stamp = std::fs::metadata(&abs).and_then(|m| m.modified()).ok()?;
    let key = Id::unique(("data-thumb", &abs, stamp));
    if let Some(have) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(key)) {
        return have;
    }
    let tex = image::open(&abs).ok().map(|img| {
        let small = if img.width() > THUMB_PX || img.height() > THUMB_PX {
            img.thumbnail(THUMB_PX, THUMB_PX)
        } else {
            img
        }
        .to_rgba8();
        let size = [small.width() as usize, small.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
        ctx.load_texture(format!("данные {rel}"), color, egui::TextureOptions::LINEAR)
    });
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

/// Картинка стороной `side` (или пустое место того же размера, если картинки нет).
pub(super) fn show_thumb(ui: &mut Ui, root: Option<&Path>, rel: &str, side: f32) {
    let tex = root.and_then(|r| thumb(ui.ctx(), r, rel));
    match tex {
        Some(t) => {
            let [w, h] = t.size();
            let k = side / w.max(h).max(1) as f32;
            ui.add(egui::Image::new((
                t.id(),
                egui::vec2(w as f32 * k, h as f32 * k),
            )))
            .on_hover_ui(|ui| {
                let k = 2.0 * THUMB_PX as f32 / w.max(h).max(1) as f32;
                ui.add(egui::Image::new((
                    t.id(),
                    egui::vec2(w as f32 * k, h as f32 * k),
                )));
                ui.label(RichText::new(rel).monospace().size(FONT_SMALL));
            });
        }
        None => {
            ui.allocate_space(egui::vec2(side, side));
        }
    }
}

/// Меню выбора файла (значок папки): поиск и список. Возвращает выбранный путь.
pub(super) fn picker(
    ui: &mut Ui,
    salt: Id,
    root: Option<&Path>,
    files: &[String],
    current: &str,
) -> Option<String> {
    let mut picked = None;
    let open = super::icon(ui, "folder-open", "Выбрать файл проекта");
    let menu =
        egui::Popup::menu(&open).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    menu.show(|ui| {
        let Some(root) = root else {
            ui.label(RichText::new("Проект не открыт").color(MUTED));
            return;
        };
        let qid = salt.with("query");
        let mut q: String = ui.data(|d| d.get_temp(qid)).unwrap_or_default();
        ui.add(
            TextEdit::singleline(&mut q)
                .hint_text("Найти файл")
                .desired_width(320.0),
        )
        .request_focus();
        ui.data_mut(|d| d.insert_temp(qid, q.clone()));
        let found = filter(files, &q);
        if found.is_empty() {
            ui.label(RichText::new("Ничего не нашлось").color(MUTED));
        }
        egui::ScrollArea::vertical()
            .max_height(360.0)
            .show(ui, |ui| {
                for f in found.iter().take(300) {
                    let on = f.as_str() == current;
                    let clicked = ui
                        .horizontal(|ui| {
                            show_thumb(ui, Some(root), f, 22.0);
                            let r = ui.selectable_label(on, RichText::new(f.as_str()).monospace());
                            ui.label(RichText::new(kind_word(f)).color(MUTED).size(FONT_SMALL));
                            r.clicked()
                        })
                        .inner;
                    if clicked {
                        picked = Some(f.to_string());
                        ui.close();
                    }
                }
                if found.len() > 300 {
                    ui.label(
                        RichText::new(format!("и ещё {} — уточните поиск", found.len() - 300))
                            .color(MUTED)
                            .size(FONT_SMALL),
                    );
                }
            });
    });
    picked
}

/// Файлы, где есть все слова запроса (без учёта регистра).
pub(super) fn filter<'a>(files: &'a [String], q: &str) -> Vec<&'a String> {
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    files
        .iter()
        .filter(|f| {
            let f = f.to_lowercase();
            words.iter().all(|w| f.contains(w.as_str()))
        })
        .collect()
}

/// Папка проекта, если она есть.
pub(super) fn root_of(project: Option<&Path>) -> Option<PathBuf> {
    project.filter(|p| p.is_dir()).map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("reyvec-data-files-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in [
            "assets/eda/yabloko.png",
            "assets/zvuki/hrust.ogg",
            "assets/m.shape.ron",
            "scenes/kuznica.ron",
            "data/eda.rtable",
            "story/kuznec.ron",
            ".thumbs/assets/m.shape.ron.png",
            "target/x.png",
        ] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, b"").unwrap();
        }
        // Настоящая картинка 2×1: красная и синяя точки.
        image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255])
            .unwrap()
            .save(dir.join("assets/eda/yabloko.png"))
            .unwrap();
        dir
    }

    #[test]
    fn scan_lists_assets_without_service_folders() {
        let dir = project();
        assert_eq!(
            scan(&dir),
            [
                "assets/eda/yabloko.png",
                "assets/m.shape.ron",
                "assets/zvuki/hrust.ogg",
                "scenes/kuznica.ron",
            ]
        );
        let all = scan(&dir);
        let names: Vec<&str> = filter(&all, "ZVUKI ogg")
            .iter()
            .map(|s| s.as_str())
            .collect();
        assert_eq!(names, ["assets/zvuki/hrust.ogg"], "все слова, без регистра");
        assert_eq!(kind_word("assets/m.shape.ron"), "модель");
        assert_eq!(kind_word("scenes/kuznica.ron"), "сцена");
        assert_eq!(kind_word("assets/eda/yabloko.PNG"), "картинка");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_a_problem() {
        let dir = project();
        assert_eq!(problem(Some(&dir), "assets/eda/yabloko.png"), None);
        assert_eq!(problem(Some(&dir), ""), None, "пустое — не ошибка");
        assert_eq!(problem(None, "net.png"), None, "без проекта не проверяем");
        assert_eq!(
            problem(Some(&dir), "assets/net.png").as_deref(),
            Some("в проекте нет файла «assets/net.png»")
        );
        assert!(problem(Some(&dir), "../chuzhoe.png").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn raster_thumb_is_read_once() {
        let dir = project();
        let ctx = egui::Context::default();
        let t = thumb(&ctx, &dir, "assets/eda/yabloko.png").expect("картинка");
        assert_eq!(t.size(), [2, 1], "маленькую картинку не растягиваем");
        let again = thumb(&ctx, &dir, "assets/eda/yabloko.png").unwrap();
        assert_eq!(t.id(), again.id(), "второй раз — из памяти");
        assert!(thumb(&ctx, &dir, "assets/zvuki/hrust.ogg").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
