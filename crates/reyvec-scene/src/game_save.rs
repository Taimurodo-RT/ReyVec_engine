//! Сохранение всей игры (Пр.5): на каком уровне герои и что поменялось на пройденных.
//!
//! Игра из нескольких уровней помнит каждый уровень, с которого герой ушёл: открытые
//! двери, сдвинутые ящики, собранное. Вернулся — уровень такой, каким его оставили.
//! Это память [`Levels`]: состояние уровня ([`SaveState`]) по его имени — пути файла
//! от папки проекта. Файл сохранения игры ([`GameSave`]) — та же память плюс нынешний
//! уровень целиком (с героями и сюжетом) и монеты.
//!
//! Уровень узнаётся по пути от папки проекта, а не по полному пути на диске: проект
//! переносится целиком, а мод позже сможет подменить файл уровня своим.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{SaveState, SceneWorld};

/// Что пишет файл сохранения игры.
pub const GAME_SAVE_FORMAT: &str = "reyvec-game";
/// Версия файла сохранения игры.
pub const GAME_SAVE_VERSION: u32 = 1;

/// Файл сохранения игры.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameSave {
    pub format: String,
    pub version: u32,
    /// Уровень, на котором сохранились: путь файла от папки проекта.
    pub level: String,
    /// Монеты (их считает хозяин игры).
    #[serde(default)]
    pub coins: u32,
    /// Уровни: нынешний — целиком, пройденные — без героев и сюжета.
    pub levels: BTreeMap<String, SaveState>,
}

impl GameSave {
    pub fn to_text(&self) -> String {
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).unwrap_or_default()
    }

    /// Разбирает файл сохранения игры; ошибка — словами для игрока.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let s: Self = ron::from_str(text).map_err(|e| {
            format!(
                "строка {}, столбец {}: {}",
                e.span.start.line,
                e.span.start.col,
                crate::russian(&e.code)
            )
        })?;
        if s.format != GAME_SAVE_FORMAT {
            return Err(format!(
                "format «{}», а нужно «{GAME_SAVE_FORMAT}»",
                s.format
            ));
        }
        if s.version == 0 || s.version > GAME_SAVE_VERSION {
            return Err(format!(
                "version {} — сохранение из другой версии движка, эта понимает {GAME_SAVE_VERSION}",
                s.version
            ));
        }
        if !s.levels.contains_key(&s.level) {
            return Err(format!("в сохранении нет уровня «{}»", s.level));
        }
        Ok(s)
    }
}

/// Память уровней одной игры: какой открыт и какими оставлены пройденные.
#[derive(Clone, Debug, Default)]
pub struct Levels {
    /// Нынешний уровень: путь файла от папки проекта; пусто — хозяин его не назвал
    /// (сцена открыта без проекта), тогда уровни не запоминаются.
    level: String,
    seen: BTreeMap<String, SaveState>,
}

impl Levels {
    /// Нынешний уровень.
    pub fn level(&self) -> &str {
        &self.level
    }

    /// Сколько пройденных уровней помним.
    pub fn seen(&self) -> usize {
        self.seen.len()
    }

    /// Игра начата заново с уровня `level`: пройденное забыто.
    pub fn fresh(&mut self, level: &str) {
        self.seen.clear();
        level.clone_into(&mut self.level);
    }

    /// Герой уходит с уровня `old` на уровень `level` в мир `new`: старый запоминается
    /// (без героев и сюжета — они идут дальше), а новый, если в нём уже были,
    /// становится таким, каким его оставили. Заметки — чего из запомненного в файле
    /// уровня больше нет.
    pub fn travel(
        &mut self,
        old: &mut SceneWorld,
        level: &str,
        new: &mut SceneWorld,
    ) -> Vec<String> {
        if !self.level.is_empty() {
            self.seen.insert(self.level.clone(), left(old.save()));
        }
        level.clone_into(&mut self.level);
        let Some(state) = self.seen.get(level) else {
            return Vec::new();
        };
        match new.load(state) {
            Ok(notes) => notes,
            // Запомненное не подошло (файл уровня переписали): уровень как из файла.
            Err(e) => vec![e],
        }
    }

    /// Сохранение игры сейчас: нынешний уровень `world` целиком и пройденные.
    pub fn save(&self, world: &mut SceneWorld, coins: u32) -> Result<GameSave, String> {
        if self.level.is_empty() {
            return Err("игра открыта без проекта: сохранять нечего".into());
        }
        let mut levels = self.seen.clone();
        let mut now = world.save();
        now.scene.clone_from(&self.level);
        levels.insert(self.level.clone(), now);
        Ok(GameSave {
            format: GAME_SAVE_FORMAT.into(),
            version: GAME_SAVE_VERSION,
            level: self.level.clone(),
            coins,
            levels,
        })
    }

    /// Кладёт сохранение игры: `world` — только что построенный мир уровня
    /// `save.level`. При ошибке память уровней не меняется.
    pub fn restore(
        &mut self,
        save: &GameSave,
        world: &mut SceneWorld,
    ) -> Result<Vec<String>, String> {
        let now = save
            .levels
            .get(&save.level)
            .ok_or_else(|| format!("в сохранении нет уровня «{}»", save.level))?;
        let notes = world.load(now)?;
        self.seen = save.levels.clone();
        self.seen.remove(&save.level);
        self.level.clone_from(&save.level);
        Ok(notes)
    }
}

/// Состояние уровня, с которого ушли: герои и сюжет идут дальше вместе с игроком.
fn left(mut state: SaveState) -> SaveState {
    state.hero = None;
    state.heroes.clear();
    state.story = None;
    state.progress = None;
    state
}
