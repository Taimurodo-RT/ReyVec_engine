//! Один мир уровня (шаг С.1, `docs/world-merge.md`): объём и листы в одной игре.
//!
//! Пока это две прежние игры под одной крышей: [`Game2d`] играет лист, [`Game3d`] —
//! объём. Хозяин знает, где лист стоит в объёме, и связывает их (С.3): то, что объём
//! пересекает плоскостью листа, — твёрдое мира листа ([`crate::SheetLink`]).

use reyvec_frame::Sheet;

use crate::{Game2d, Game3d, WorldFile};

/// Игра уровня: лист ([`Self::flat`]) и объём ([`Self::space`]).
#[derive(Default)]
pub struct Game {
    /// Мир листа: плоская сцена «из файла».
    pub flat: Game2d,
    /// Физика и логика объёма: сцена «3D».
    pub space: Game3d,
    /// Где лист стоит в объёме.
    sheet: Sheet,
    /// Файл уровня, если мир открыт из него (а не из отдельных файлов сцен).
    world: Option<WorldFile>,
    /// Почта частей мира (шаг С.2): провода между листом и объёмом.
    post: std::sync::Arc<crate::bridge::Post>,
}

impl Game {
    pub fn new() -> Self {
        Self::default()
    }

    /// Мир открыт из файла уровня: лист встаёт на место из него. Листов в файле может
    /// быть несколько, но играет пока первый (остальные — с шага С.3).
    pub fn set_world(&mut self, world: WorldFile) {
        self.sheet = world
            .sheets
            .first()
            .map(crate::SheetEntry::sheet)
            .unwrap_or_default();
        // Лист и объём связаны, только если в уровне есть оба.
        let link = (world.space.is_some() && !world.sheets.is_empty())
            .then(|| crate::SheetLink::new(self.sheet.clone()));
        self.flat.set_sheet_link(link.clone());
        self.space.set_sheet_link(link);
        if world.sheets.len() > 1 {
            tracing::warn!(
                "Уровень: листов {}, пока играет только первый («{}»)",
                world.sheets.len(),
                self.sheet.name
            );
        }
        self.world = Some(world);
        self.connect_mail();
    }

    /// Ящики листа и объёма на общей почте (шаг С.2): провода `объём/имя` с листа и
    /// `лист/имя` из объёма. Зовётся, когда лист получил имя (файл уровня), до загрузки
    /// файлов сцен: ящик получают миры, принятые после.
    pub fn connect_mail(&mut self) {
        use crate::bridge::Mailbox;
        self.flat
            .set_mailbox(Mailbox::new(&self.sheet.name, self.post.clone()));
        self.space
            .set_mailbox(Mailbox::new(reyvec_frame::SPACE_NAME, self.post.clone()));
    }

    /// Провода через границу листа и объёма, которые не сработали (нет предмета, не то
    /// действие), с начала игры.
    pub fn wire_problems(&self) -> Vec<String> {
        self.post.problems()
    }

    /// Где лист стоит в объёме. Без файла уровня — как 2.5D-вид ставил уровень всегда.
    pub fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    /// Файл уровня, из которого открыт мир.
    pub fn world(&self) -> Option<&WorldFile> {
        self.world.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_world_file_puts_the_sheet_in_its_place() {
        let mut game = Game::new();
        assert_eq!(game.sheet(), &Sheet::default());
        let world = WorldFile::parse(
            r#"(format: "reyvec-world", version: 1, space: "a.ron",
                sheets: [(name: "цех", file: "b.ron", at: (1.0, 2.0, 3.0), scale: 2.0)])"#,
        )
        .expect("уровень");
        game.set_world(world);
        assert_eq!(game.sheet().name, "цех");
        assert_eq!(game.sheet().at, [1.0, 2.0, 3.0]);
        assert_eq!(game.sheet().scale, 2.0);
        assert!(game.world().is_some());
    }

    /// Уровень-пример из `scenes/worlds` читается, и его части — настоящие файлы сцен.
    #[test]
    fn the_example_world_and_its_parts_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join("door-room.ron")).expect("файл уровня");
        let world = WorldFile::parse_in(&text, Some(&dir)).expect("уровень");
        let space = world.space_path().expect("объём");
        let space_text = std::fs::read_to_string(&space).expect("файл объёма");
        reyvec_space::SpaceScene::parse_in(&space_text, space.parent()).expect("объём читается");
        for sheet in &world.sheets {
            let path = world.path_of(&sheet.file);
            let sheet_text = std::fs::read_to_string(&path).expect("файл листа");
            crate::SceneFile::parse_in(&sheet_text, path.parent()).expect("лист читается");
        }
    }
}
