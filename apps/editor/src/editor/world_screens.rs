//! Экраны интерфейса в мире в окне уровня (монитор, табло, телефон): редактор рисует их
//! так же, как игра, — каждый `ui/<имя>.rui` в свою картинку, а 3D кладёт её на стекло.
//! Без этого в редакторе на мониторе была бы тёмная заглушка, и выбранный экран было бы
//! видно только в игре. Кнопки на экранах в окне редактора не нажимаются: это правка
//! уровня, а не игра.

use std::path::{Path, PathBuf};

use super::ui_screens::preview::{Preview, Source};

/// Экраны в мире, которые просит открытый уровень.
#[derive(Default)]
pub(crate) struct WorldScreens {
    /// Имя экрана, размер его картинки и сам экран.
    list: Vec<(String, [u32; 2], Preview)>,
    /// Папка `ui`, из которой они прочитаны.
    dir: Option<PathBuf>,
}

impl WorldScreens {
    /// Экраны под `wanted` (имя и размер картинки, как их просит сцена) из папки `ui_dir`,
    /// готовые для видеокарты. Лишние забываются, поправленный файл читается заново.
    pub(crate) fn frame(
        &mut self,
        ui_dir: &Path,
        wanted: &[(String, [u32; 2])],
    ) -> Vec<reyvec_gpu::WorldUi<'_>> {
        if self.dir.as_deref() != Some(ui_dir) {
            self.list.clear();
            self.dir = Some(ui_dir.to_path_buf());
        }
        self.list
            .retain(|(n, px, _)| wanted.iter().any(|(w, p)| w == n && p == px));
        for (name, pixels) in wanted {
            if !self.list.iter().any(|(n, _, _)| n == name) {
                let mut p = Preview::new(ui_dir);
                let file = reyvec_space::screen_file(name);
                p.set_source(Source::First, Some(&ui_dir.join(format!("{file}.rui"))));
                self.list.push((name.clone(), *pixels, p));
            }
        }
        self.list
            .iter_mut()
            .filter_map(|(name, pixels, p)| {
                let (draw, atlas, key) = p.layer([pixels[0] as f32, pixels[1] as f32])?;
                Some(reyvec_gpu::WorldUi {
                    name,
                    draw: draw.paint(),
                    atlas,
                    key,
                    pixels: *pixels,
                })
            })
            .collect()
    }

    /// Просит ли уровень хоть один экран (после прошлого [`Self::frame`]).
    pub(crate) fn any(&self) -> bool {
        !self.list.is_empty()
    }
}

/// Папка `ui`, из которой сцена в папке `scene_dir` берёт экраны: как
/// [`super::space_edit::screens_for_scene`].
pub(crate) fn ui_dir_for(scene_dir: &Path) -> Option<PathBuf> {
    let up = || scene_dir.ancestors().take(6);
    up().find(|d| d.join("project.ron").is_file())
        .or_else(|| up().find(|d| d.join("ui").is_dir()))
        .map(|d| d.join("ui"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Монитор с экраном `menu` получает картинку из `ui/menu.rui`; правка экрана видна,
    /// сцена без экранов — пусто.
    #[test]
    fn level_screens_are_drawn_from_the_ui_folder() {
        let dir = std::env::temp_dir().join(format!("reyvec-world-ui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(dir.join("project.ron"), "()").unwrap();
        std::fs::write(
            dir.join("ui/menu.rui"),
            "screen Main { Column { Text(\"Меню\") Button(\"Играть\") } }\n",
        )
        .unwrap();
        let ui = ui_dir_for(&dir.join("scenes")).unwrap();
        assert_eq!(ui, dir.join("ui"));
        let mut w = WorldScreens::default();
        let wanted = vec![("menu".to_owned(), [640, 360])];
        let list = w.frame(&ui, &wanted);
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].name, list[0].pixels), ("menu", [640, 360]));
        assert!(!list[0].draw.quads.is_empty());
        assert!(w.any());
        // Второй монитор с тем же экраном — свой экран из того же файла.
        let two = vec![
            ("menu".to_owned(), [640, 360]),
            ("menu#2".to_owned(), [320, 180]),
        ];
        let list = w.frame(&ui, &two);
        assert_eq!(list.len(), 2);
        assert_eq!((list[1].name, list[1].pixels), ("menu#2", [320, 180]));
        assert!(!list[1].draw.quads.is_empty());
        // Нет файла — нет картинки (на стекле останется заглушка), без ошибки.
        let missing = vec![("нет".to_owned(), [64, 64])];
        assert!(w.frame(&ui, &missing).is_empty());
        assert!(w.frame(&ui, &[]).is_empty());
        assert!(!w.any());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
