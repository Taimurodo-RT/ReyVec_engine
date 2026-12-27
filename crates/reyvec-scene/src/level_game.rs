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
    /// Какой по счёту лист уровня играет (С.7г): на нём герой.
    active: usize,
    /// Связь играющего листа с объёмом.
    link: Option<crate::SheetLink>,
    /// Файл уровня, если мир открыт из него (а не из отдельных файлов сцен).
    world: Option<WorldFile>,
    /// Почта частей мира (шаг С.2): провода между листом и объёмом.
    post: std::sync::Arc<crate::bridge::Post>,
}

impl Game {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ведомые часы (Бп.1, прогон быстрее жизни): лист и объём шагают ровно по времени
    /// кадров, кадр ждёт их.
    pub fn set_lockstep(&mut self, on: bool) {
        self.flat.set_lockstep(on);
        self.space.set_lockstep(on);
    }

    /// Мир открыт из файла уровня: лист встаёт на место из него. Листов в файле может
    /// быть несколько: играет первый, на другие герой переходит проводом `Enter`
    /// ([`Self::wants_sheet`], [`Self::enter_sheet`]).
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
        self.space.set_sheet_link(link.clone());
        self.link = link;
        self.active = 0;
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

    /// Лист, на который герой входит (С.7г): на играющем листе сработал провод `Enter`
    /// к предмету другого листа уровня. Номер листа в файле уровня.
    pub fn wants_sheet(&self) -> Option<usize> {
        let world = self.world.as_ref()?;
        let others: Vec<(usize, &str)> = world
            .sheets
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != self.active)
            .map(|(k, s)| (k, s.name.as_str()))
            .collect();
        let names: Vec<&str> = others.iter().map(|(_, n)| *n).collect();
        self.post.entered(&names).map(|i| others[i].0)
    }

    /// Игра переходит на лист номер `k` файла уровня (С.7г): связь с объёмом и ящик почты
    /// теперь его. Возвращает путь к файлу сцены этого листа — его хозяин открывает как
    /// другой файл ([`Game2d::switch_file`]); герой встанет у предмета, к которому вёл
    /// провод. `None` — такого листа нет.
    pub fn enter_sheet(&mut self, k: usize) -> Option<std::path::PathBuf> {
        let world = self.world.as_ref()?;
        let entry = world.sheets.get(k)?;
        let path = world.path_of(&entry.file);
        self.sheet = entry.sheet();
        self.active = k;
        tracing::info!("Уровень: герой входит на лист «{}»", self.sheet.name);
        if let Some(link) = &self.link {
            link.move_to(self.sheet.clone());
            // Объём режет сечение нового листа в своём потоке: недолго ждём, чтобы герой
            // не появился над пустотой.
            let started = std::time::Instant::now();
            while self.space.running()
                && !link.ready()
                && started.elapsed() < std::time::Duration::from_millis(100)
            {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        self.flat.set_next_mailbox(crate::bridge::Mailbox::new(
            &self.sheet.name,
            self.post.clone(),
        ));
        Some(path)
    }

    /// Состояние связи листа с объёмом одной строкой — для следа автопроверок
    /// (`REYVEC_TRACE_HERO`): по ней видно, есть ли под героем сечение объёма.
    pub fn trace(&self) -> String {
        let link = match &self.link {
            Some(l) => {
                let (still, moving) = l.pieces();
                format!(
                    "связь есть (готова: {}, кусков сечения {still} + {moving})",
                    l.ready()
                )
            }
            None => "связи с объёмом нет".to_owned(),
        };
        format!(
            "лист {} «{}», {link}, физика объёма {}, шагов листа {}, ошибок проводов {}",
            self.active,
            self.sheet.name,
            if self.space.running() {
                "идёт"
            } else {
                "не идёт"
            },
            self.flat.logic().map_or(0, |l| l.steps()),
            self.post.problems().len(),
        )
    }

    /// Какой по счёту лист уровня играет.
    pub fn active_sheet(&self) -> usize {
        self.active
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

    /// С.7г: письмо `Enter` листу, на котором героя нет, — игра хочет на него перейти;
    /// после перехода играет он, и обратно зовёт уже письмо первому листу.
    #[test]
    fn an_enter_letter_takes_the_game_to_another_sheet() {
        use crate::bridge::Far;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join("two-paths.rlevel")).expect("файл уровня");
        let mut game = Game::new();
        game.set_world(WorldFile::parse_in(&text, Some(&dir)).expect("уровень"));
        assert_eq!(game.wants_sheet(), None);
        let letter = |action| Far {
            to: "вход".into(),
            action,
            signal: crate::Signal::Entered,
            from: "дорожка/дверь".into(),
        };
        // Обычный провод на другой лист героя не переносит.
        game.post.send("вглубь", letter(crate::WireAction::Show));
        assert_eq!(game.wants_sheet(), None);
        game.post.send("вглубь", letter(crate::WireAction::Enter));
        assert_eq!(game.wants_sheet(), Some(1));
        let path = game.enter_sheet(1).expect("лист есть");
        assert!(path.ends_with("sheet/path-b.rscene"), "{}", path.display());
        assert_eq!(game.sheet().name, "вглубь");
        assert_eq!(game.sheet().at, [8.0, 0.0, 0.0]);
        assert_eq!(game.active_sheet(), 1);
        assert_eq!(game.wants_sheet(), None, "свой ящик лист разберёт сам");
        game.post.send("дорожка", letter(crate::WireAction::Enter));
        assert_eq!(game.wants_sheet(), Some(0));
        assert_eq!(game.enter_sheet(7), None);
    }

    /// Уровень-пример из `scenes/worlds` читается, и его части — настоящие файлы сцен.
    #[test]
    fn the_example_world_and_its_parts_read() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenes/worlds");
        let text = std::fs::read_to_string(dir.join("door-room.rlevel")).expect("файл уровня");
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
