//! Правка на лету таблиц «Данные» и сюжета (Д.15).
//!
//! Мир читает папки `data/` и `story/` проекта, когда собирается из файла сцены. Раньше
//! правка таблицы или диалога доходила до запущенной игры только после пересохранения
//! сцены, а с ним сбрасывался весь уровень. Теперь мир сам раз в [`CHECK_STEPS`] шагов
//! смотрит, не поменялось ли что-то в этих папках ([`FolderWatch`]: имена, размеры и время
//! изменения файлов), и перечитывает только поменявшееся:
//!
//! - таблицы — заново кладутся скриптам (`data.*` в Luau) и виды блоков персонажей;
//! - сюжет — новые диалоги, задания и переменные, а состояние игры остаётся: переменные,
//!   задания и начатый разговор переносятся так же, как при смене уровня
//!   ([`super::SceneWorld::keep_story_from`]).
//!
//! Герой, двери, враги и всё остальное на уровне не трогаются.

use std::path::{Path, PathBuf};

use bevy_ecs::prelude::*;

use super::{ScriptRes, StoryEars};

/// Раз во сколько шагов логики смотреть папки (полсекунды).
pub(super) const CHECK_STEPS: u32 = 30;
/// Глубже этого папки не смотрятся (у данных и сюжета подпапки до 6 и 4 уровней).
const MAX_DEPTH: usize = 6;

/// Слежка за папкой без потоков и событий системы: отпечаток списка файлов.
#[derive(Debug)]
pub(crate) struct FolderWatch {
    dir: PathBuf,
    keep: fn(&Path) -> bool,
    stamp: u64,
}

impl FolderWatch {
    /// Слежка за файлами папки `dir`, для которых `keep` даёт `true`.
    pub(crate) fn new(dir: &Path, keep: fn(&Path) -> bool) -> Self {
        Self {
            dir: dir.to_path_buf(),
            keep,
            stamp: stamp_of(dir, keep),
        }
    }

    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Поменялось ли что-то с прошлого вызова (новый, удалённый, сохранённый файл).
    pub(crate) fn changed(&mut self) -> bool {
        let now = stamp_of(&self.dir, self.keep);
        if now == self.stamp {
            return false;
        }
        self.stamp = now;
        true
    }
}

/// Отпечаток FNV-1a: путь от папки, размер и время изменения каждого файла по порядку.
fn stamp_of(dir: &Path, keep: fn(&Path) -> bool) -> u64 {
    fn walk(dir: &Path, depth: usize, keep: fn(&Path) -> bool, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                if depth < MAX_DEPTH {
                    walk(&p, depth + 1, keep, out);
                }
            } else if keep(&p) {
                let when = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push(format!("{}|{}|{when}", p.display(), meta.len()));
            }
        }
    }
    let mut lines = Vec::new();
    walk(dir, 0, keep, &mut lines);
    lines.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in lines.join("\n").bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Файл сюжета: всё, кроме скрытых файлов (`.metki.ron` и копий редактора).
pub(crate) fn is_story_file(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| !n.starts_with('.'))
}

/// Какие папки проекта мир читает на лету.
#[derive(Resource, Default)]
pub(super) struct LiveFiles {
    pub(super) data: Option<FolderWatch>,
    pub(super) story: Option<FolderWatch>,
    pub(super) until_check: u32,
    /// Сколько раз что-то перечитано (для проверок и панели).
    pub(super) reloads: u32,
}

/// Читает таблицы папки и кладёт их скриптам.
/// Таблицы, которые перечитывает `live_files` одним параметром (у системы их много):
/// рецепты (Иг.4), уровни героя (Иг.6), герои с оружием (Иг.3), способности (Иг.2),
/// документы (Сц.6).
type Tables<'w, 's> = (
    ResMut<'w, super::craft::Recipes>,
    ResMut<'w, super::levelup::HeroLevels>,
    Query<'w, 's, &'static mut super::Player>,
    ResMut<'w, super::skills::Skills>,
    ResMut<'w, super::documents::Documents>,
);

pub(crate) fn load_data(
    scripts: &mut reyvec_script::Scripts,
    dir: &Path,
) -> (
    Items,
    super::matter::Materials,
    super::director::Happenings,
    super::craft::Recipes,
    super::levelup::HeroLevels,
    super::skills::Skills,
    super::documents::Documents,
) {
    let (data, problems) = reyvec_data::Data::load_dir(dir);
    for p in &problems {
        tracing::warn!("данные: {} {}: {}", p.file, p.place, p.text);
    }
    scripts.set_data(&data);
    let materials = super::matter::Materials::of(&data);
    let happenings = super::director::Happenings::of(&data);
    let recipes = super::craft::Recipes::of(&data);
    let levels = super::levelup::HeroLevels::of(&data);
    let skills = super::skills::Skills::of(&data);
    let documents = super::documents::Documents::of(&data);
    let mut items = Items::of(&data);
    // Значок (столбец `znachok`) — путь в проекте: папка проекта над папкой данных.
    if let Some(root) = dir.parent() {
        for item in std::sync::Arc::make_mut(&mut items.0).values_mut() {
            if !item.icon.is_empty() {
                let at = root.join(&item.icon);
                let at = std::path::absolute(&at).unwrap_or(at);
                item.icon = at.to_string_lossy().into_owned();
            }
        }
    }
    (
        items, materials, happenings, recipes, levels, skills, documents,
    )
}

/// Предметы проекта (Жн.2): таблица `predmety` из «Данных» по именам строк.
#[derive(bevy_ecs::prelude::Resource, Clone, Default)]
pub(crate) struct Items(
    pub(crate) std::sync::Arc<std::collections::BTreeMap<String, reyvec_data::items::Item>>,
);

impl Items {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(std::sync::Arc::new(
            reyvec_data::items::items(data)
                .into_iter()
                .map(|i| (i.id.clone(), i))
                .collect(),
        ))
    }
}

/// Читает сюжет папки: сюжет и имена предметов, чьи сигналы он слушает (9.14).
/// Незнакомые сигналы заданий — в ошибки сюжета.
pub(super) fn load_story(dir: &Path) -> (reyvec_story::Story, Vec<String>, Vec<String>) {
    let (story, problems) = reyvec_story::Story::load_dir(dir);
    for p in &problems {
        tracing::warn!("сюжет: {} {}: {}", p.file, p.place, p.text);
    }
    let mut ears = Vec::new();
    let mut wrong = Vec::new();
    for e in story.scene_ears() {
        if crate::Signal::parse(&e.signal).is_none() {
            let all: Vec<&str> = crate::Signal::ALL.iter().map(|s| s.name()).collect();
            wrong.push(format!(
                "в заданиях сигнал «{}» — такого нет; есть: {}",
                e.signal,
                all.join(", ")
            ));
        }
        ears.push(e.from.clone());
    }
    (story, ears, wrong)
}

/// Шаг мира: раз в [`CHECK_STEPS`] шагов перечитывает поменявшиеся таблицы и сюжет.
pub(super) fn live_files(
    mut live: ResMut<LiveFiles>,
    mut res: ResMut<ScriptRes>,
    mut ears: ResMut<StoryEars>,
    mut items: ResMut<Items>,
    mut materials: ResMut<super::matter::Materials>,
    mut happenings: ResMut<super::director::Happenings>,
    // Рецепты (Иг.4), уровни героя (Иг.6) и герои с оружием (Иг.3) — одним параметром
    // (у системы их много).
    (mut recipes, mut levels, mut players, mut skills, mut documents): Tables,
) {
    let live = &mut *live;
    if live.data.is_none() && live.story.is_none() {
        return;
    }
    live.until_check = live.until_check.saturating_sub(1);
    if live.until_check > 0 {
        return;
    }
    live.until_check = CHECK_STEPS;
    if let Some(w) = live.data.as_mut()
        && w.changed()
    {
        tracing::info!(
            "таблицы «Данные» поменялись: перечитываю {}",
            w.dir().display()
        );
        // Режиссёры уровня берут строки событий при сборке: новая таблица событий —
        // со следующего открытия уровня.
        (
            *items,
            *materials,
            *happenings,
            *recipes,
            *levels,
            *skills,
            *documents,
        ) = load_data(&mut res.scripts, w.dir());
        // Бой таблицей (Иг.3): удар оружия в руках — по новой строке сразу.
        for mut p in &mut players {
            let Some((id, _)) = p.held.clone() else {
                continue;
            };
            if let Some(w) = items.0.get(&*id).and_then(|i| i.weapon) {
                p.take_weapon(&id, w);
            }
        }
        live.reloads += 1;
    }
    if let Some(w) = live.story.as_mut()
        && w.changed()
    {
        let Some(host) = res.scripts.story().cloned() else {
            return;
        };
        tracing::info!("сюжет поменялся: перечитываю {}", w.dir().display());
        let (story, new_ears, wrong) = load_story(w.dir());
        let mut h = reyvec_script::lock_story(&host);
        // Состояние игры — в новый сюжет: переменные, задания; начатый разговор остаётся.
        match h.save().and_then(|text| story.restore(&text)) {
            Ok(state) => {
                h.story = story;
                h.state = state;
                for p in wrong {
                    h.problem(p);
                }
                ears.0 = new_ears.into_iter().collect();
                live.reloads += 1;
            }
            Err(e) => tracing::warn!("сюжет на лету не перечитан: {e}"),
        }
    }
}
