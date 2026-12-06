//! Настройки импорта файла в свойствах (А.14): записка `<имя>.<расш>.rset` рядом с
//! файлом (`reyvec_files::import`). Нет записки — умолчания. Показываются только те
//! настройки, которые игра уже понимает: у картинки — как рисовать крупнее размера
//! (сглаживать или пиксели) и до скольких точек уменьшить при загрузке; у модели
//! (glb/gltf) — размер и какая ось смотрит вверх. Записка ездит
//! с файлом: перенос, переименование, удаление и копия (`project_files`), в плитках её
//! не видно.

use reyvec_files::import::{self, Filter, ImportSettings, MeshSettings, Up};

use super::*;

/// Самая большая сторона по умолчанию, когда включают «Уменьшать».
const MAX_SIDE: u32 = 1024;

impl Explorer {
    /// Настройки импорта выбранного файла (картинки).
    pub(super) fn import_settings(&mut self, ui: &mut Ui, item: &Item) {
        if item.folder || self.in_shelf(&item.path) {
            return;
        }
        let now = match import::settings_of(&item.path) {
            Ok(Some(ImportSettings::Image(s))) => {
                let mut s2 = s;
                Self::in_game(ui);
                image_fields(ui, &mut s2);
                (s2 != s).then_some(ImportSettings::Image(s2))
            }
            Ok(Some(ImportSettings::Mesh(s))) => {
                let mut s2 = s;
                Self::in_game(ui);
                mesh_fields(ui, &mut s2);
                (s2 != s).then_some(ImportSettings::Mesh(s2))
            }
            Ok(Some(ImportSettings::Sound(_)) | None) => None,
            Err(e) => {
                Self::in_game(ui);
                ui.label(RichText::new(format!("Записка настроек не читается: {e}")).color(WARN));
                None
            }
        };
        if let Some(s) = now {
            match save(&item.path, &s) {
                Ok(()) => {
                    self.thumbs.stale(&item.path);
                    self.out.push(Out::FilesChanged);
                }
                Err(e) => self.say(e, true),
            }
        }
    }

    fn in_game(ui: &mut Ui) {
        ui.add_space(GAP_M);
        ui.label(RichText::new("В игре").color(TEXT).strong());
    }
}

/// Картинка: сглаживать или пиксели, уменьшать при загрузке.
fn image_fields(ui: &mut Ui, s: &mut import::ImageSettings) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Крупнее размера").color(TEXT_DIM));
        ui.radio_value(&mut s.filter, Filter::Smooth, "сглаживать")
            .on_hover_text("Фото, рисунки, плавные переходы");
        ui.radio_value(&mut s.filter, Filter::Pixel, "пиксели")
            .on_hover_text("Пиксельная графика остаётся чёткой, без размытия");
    });
    ui.horizontal(|ui| {
        let mut on = s.max_side.is_some();
        if ui
            .checkbox(&mut on, "Уменьшать при загрузке до")
            .on_hover_text("Файл не меняется: игра сама уменьшит картинку и займёт меньше памяти. Картинка без заданного размера в экране станет меньше и на экране")
            .changed()
        {
            s.max_side = on.then_some(MAX_SIDE);
        }
        let mut side = s.max_side.unwrap_or(MAX_SIDE);
        if ui
            .add_enabled(
                on,
                egui::DragValue::new(&mut side)
                    .range(16..=16384)
                    .suffix(" точек"),
            )
            .changed()
        {
            s.max_side = Some(side);
        }
    });
}

/// Модель: размер и какая ось смотрит вверх. Сцена «3D» читает их при загрузке.
fn mesh_fields(ui: &mut Ui, s: &mut MeshSettings) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Размер").color(TEXT_DIM));
        ui.add(
            egui::DragValue::new(&mut s.scale)
                .range(0.001..=1000.0)
                .speed(0.01)
                .prefix("× "),
        )
        .on_hover_text("Умножается на размер, заданный в сцене");
    });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Вверх смотрит ось").color(TEXT_DIM));
        ui.radio_value(&mut s.up, Up::Y, "Y")
            .on_hover_text("Как в glTF по умолчанию");
        ui.radio_value(&mut s.up, Up::Z, "Z")
            .on_hover_text("Модели из Blender и программ, где верх — Z: модель встанет на ноги");
    });
    ui.label(
        RichText::new("Открытая сцена «3D» увидит это, когда её перечитают")
            .color(TEXT_DIM)
            .small(),
    );
}

/// Записать настройки: умолчания убирают записку.
pub(super) fn save(file: &Path, s: &ImportSettings) -> Result<(), String> {
    let note = import::note_path(file);
    if s.is_default() {
        return match std::fs::remove_file(&note) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("Настройки не записаны: {e}"))
            }
            _ => Ok(()),
        };
    }
    crate::editor::disk::write(&note, import::to_text(s))
        .map_err(|e| format!("Настройки не записаны: {e}"))
}
