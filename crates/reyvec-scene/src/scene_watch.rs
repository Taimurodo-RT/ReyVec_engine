//! Слежка за файлом сцены (Ар.4г): после сохранения [`SceneWatcher::poll`] отдаёт новый
//! текст. Слежка идёт через хранилище файлов ([`reyvec_assets::Assets::watch`]): та же
//! правка сразу отмечает устаревшими модели в хранилище игры, и вторая слежка за папкой
//! не нужна.
//!
//! Следим за папкой, а не за самим файлом: многие редакторы сохраняют через новый файл и
//! переименование, и слежка за старым файлом при этом теряется. Сохранение часто идёт
//! несколькими записями подряд, поэтому текст читается, когда записи стихли на
//! [`SceneWatcher::QUIET`].
//!
//! Что считается правкой сцены: сам файл; файлы, которые сцена прочитала
//! ([`SceneWatcher::set_files`], для 3D — `SpaceScene::model_files`, где бы они ни лежали);
//! у сцены 3D — всё, что берёт хранилище игры ([`Assets::uses_file`], Ар.4г-2): модели
//! glTF с записками и внешними буферами и картинками, модели форм `.rshape`, в том числе
//! файлы, которых ещё нет (сцена ссылается — файл создали — сцена перечитана). Виды файлов,
//! которые ещё читаются мимо хранилища, считаются по окончанию в папке сцены: черновики
//! IsoClay, детали, позы, наборы блоков, рецепты, кисти мира.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reyvec_assets::{Assets, DiskChange, Watch};

use crate::ext;

/// Следит за файлом сцены и за тем, что она прочитала.
pub struct SceneWatcher {
    path: PathBuf,
    models: bool,
    assets: Arc<Assets>,
    /// Папка сцены первой, потом папки прочитанных файлов вне её.
    watches: Vec<Watch>,
    files: Vec<PathBuf>,
    /// Список, как его дали в последний раз (сравнение без выделения памяти: хозяин
    /// зовёт [`Self::set_files`] каждый кадр).
    given: Vec<PathBuf>,
    pending: Option<Instant>,
}

impl std::fmt::Debug for SceneWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SceneWatcher({})", self.path.display())
    }
}

impl SceneWatcher {
    /// Сколько ждать тишины после последней записи в файл.
    pub const QUIET: Duration = Duration::from_millis(120);

    /// Сцена 2D: правкой считаются сам файл, детали, позы и наборы тайлов рядом.
    pub fn new(path: &Path) -> Result<Self, String> {
        Self::with_assets(path, false, Assets::with_workers(0))
    }

    /// То же для файла сцены «3D» (8.14): сохранение модели glTF (`.glb`, `.gltf`,
    /// `.bin`) или модели форм (`.shape.ron`, М.0) в его папке или вложенных папках тоже
    /// считается сохранением сцены — сцена перечитывается вместе с моделями. Так же —
    /// черновик модели, открытой в IsoClay (`.live`, С.3б): правка видна до сохранения.
    pub fn with_models(path: &Path) -> Result<Self, String> {
        Self::with_assets(path, true, Assets::with_workers(0))
    }

    /// Слежка через хранилище игры `assets`: правки сразу отмечают устаревшими его
    /// записи (модели сцены 3D, производные от них).
    pub fn with_assets(path: &Path, models: bool, assets: Arc<Assets>) -> Result<Self, String> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let watch = assets.watch(&dir)?;
        tracing::info!(
            "Слежу за файлом сцены {}: после сохранения сцена обновится сама",
            path.display()
        );
        Ok(Self {
            path,
            models,
            assets,
            watches: vec![watch],
            files: Vec::new(),
            given: Vec::new(),
            pending: None,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Хранилище, через которое идёт слежка.
    pub fn assets(&self) -> &Arc<Assets> {
        &self.assets
    }

    /// Файлы, которые прочитала сцена: их правка тоже перечитывает сцену. Файл вне
    /// папки сцены — и за его папкой следим. Тот же список второй раз ничего не делает.
    pub fn set_files(&mut self, files: &[PathBuf]) {
        if files == self.given.as_slice() {
            return;
        }
        self.given = files.to_vec();
        let files: Vec<PathBuf> = files
            .iter()
            .map(|f| std::path::absolute(f).unwrap_or_else(|_| f.clone()))
            .collect();
        for f in &files {
            let Some(dir) = f.parent() else { continue };
            if self.watches.iter().any(|w| f.starts_with(w.dir())) {
                continue;
            }
            match self.assets.watch(dir) {
                Ok(w) => self.watches.push(w),
                Err(e) => tracing::warn!("Не следить за {}: {e}", dir.display()),
            }
        }
        self.files = files;
    }

    /// Новый текст файла, если его сохранили и записи стихли. Ошибка чтения тоже
    /// приходит сюда (её стоит показать человеку).
    pub fn poll(&mut self) -> Option<Result<String, String>> {
        let now = Instant::now();
        let changes: Vec<DiskChange> = self.watches.iter().flat_map(Watch::take_changes).collect();
        if changes.iter().any(|c| self.counts(c)) {
            self.pending = Some(now);
        }
        let since = self.pending?;
        if now.duration_since(since) < Self::QUIET {
            return None;
        }
        self.pending = None;
        Some(
            std::fs::read_to_string(&self.path)
                .map_err(|e| format!("не прочитать {}: {e}", self.path.display())),
        )
    }

    /// Считается ли правка файла правкой сцены.
    fn counts(&self, change: &DiskChange) -> bool {
        let p = change.path.as_path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        // Черновик модели, открытой в IsoClay (С.3б): правка, появление и удаление
        // (IsoClay сохранил или закрыл модель) — всё перечитывается.
        let live = self.models && reyvec_sdf::model_live::is_live_file(name);
        // Файл, который берёт хранилище сцены 3D: правка, появление и удаление.
        let stored = self.models && self.assets.uses_file(p);
        if change.removed {
            return live || stored;
        }
        if live || stored || p == self.path || self.files.iter().any(|f| f == p) {
            return true;
        }
        // Файл в папке сцены (или вложенной) по окончанию.
        if !p.starts_with(self.watches[0].dir()) {
            return false;
        }
        // Модели glTF и `.rshape` здесь не нужны: их видит хранилище (выше).
        let model = self.models
            && (reyvec_sdf::recipe::is_recipe_file(name)
                // Набор блоков (Кб.4): правка правил перестраивает уровень.
                || reyvec_space::space_file::is_kit_file(name)
                // Кисть мира (Кс.2): правка правил перезаполняет зоны.
                || reyvec_space::brush::is_brush_file(name));
        // Готовые детали (9.11б) из папки `parts` рядом со сценой.
        let part = p
            .extension()
            .is_some_and(|e| e == ext::PART || e == ext::OLD)
            && p.parent()
                .and_then(Path::file_name)
                .is_some_and(|d| d == "parts");
        // Набор тайлов 2D (Кб.10) — тот же `.rkit`, что у блоков 3D; файлы поз (9.13а).
        model || part || reyvec_blocks::is_kit_file(name) || ext::is_anim_file(name)
    }
}
