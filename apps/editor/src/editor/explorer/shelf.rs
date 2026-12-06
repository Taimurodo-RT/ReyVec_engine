//! «Движок» (Дв.3): базовые файлы движка отдельным корнем над «Проектом», только для
//! чтения. Их смотрят, ищут, фильтруют, открывают на просмотр и копируют в проект
//! (Ctrl+C и Ctrl+V или перетаскивание на папку проекта — это копия, не перенос).
//! Переименовать, удалить, создать или вставить внутрь нельзя.
//!
//! Где полка — решает движок (`reyvec_files::engine_root`): `REYVEC_ENGINE_CONTENT`, иначе
//! папка `engine-content` рядом с программой, иначе в корне репозитория. Файлы на ней
//! игра и редактор называют `engine:/папка/файл` (Дв.4, `project_files::engine_file`).

use super::*;

/// Папка базовых файлов движка, если она есть.
pub(crate) fn shelf_root() -> Option<PathBuf> {
    pf::shelf_root()
}

impl Explorer {
    /// `p` — сама полка «Движок» или лежит в ней.
    pub(super) fn in_shelf(&self, p: &Path) -> bool {
        self.shelf
            .as_deref()
            .is_some_and(|s| p == s || pf::inside(p, s))
    }

    /// Сама полка «Движок».
    pub(super) fn is_shelf(&self, p: &Path) -> bool {
        self.shelf.as_deref() == Some(p)
    }
}

/// Что сказать, когда в «Движке» пытаются что-то поменять.
pub(super) const READ_ONLY: &str =
    "«Движок» только для чтения: скопируйте файл в проект (Ctrl+C, Ctrl+V или перетащите на папку)";

impl Explorer {
    /// Пункты меню файла про «Движок» (Дв.5): копия файла полки в проект и возврат копии
    /// к базовому файлу. Ссылки переписываются, всё отменяется одним Ctrl+Z.
    pub(super) fn base_menu_items(&mut self, ui: &mut Ui, item: &Item) {
        if item.folder || self.project.is_none() {
            return;
        }
        if self.in_shelf(&item.path) {
            if ui
                .button("Сделать копию в проекте")
                .on_hover_text(
                    "Копия ляжет в папку своего вида, ссылки engine:/ на этот файл \
                     перейдут на копию — её можно менять",
                )
                .clicked()
            {
                self.copy_from_base(&item.path);
                ui.close();
            }
        } else if pf::base_of(&item.path).is_some()
            && ui
                .button("Вернуть базовый из «Движка»")
                .on_hover_text(
                    "Ссылки на этот файл снова поведут в «Движок», сам файл уйдёт в корзину",
                )
                .clicked()
        {
            self.back_to_base(&item.path);
            ui.close();
        }
    }

    /// Скопировать файл полки в проект и перейти к копии.
    pub(super) fn copy_from_base(&mut self, base: &Path) {
        let Some(project) = self.project.clone() else {
            return;
        };
        match pf::copy_from_base(&project, base) {
            Ok((done, copy)) => {
                let n = swapped_refs(&done);
                self.did(done);
                self.say(
                    format!(
                        "Копия «{}» в проекте; ссылки переведены на неё в файлах: {n}",
                        pf::file_name(&copy)
                    ),
                    false,
                );
                self.show(vec![copy]);
            }
            Err(e) => self.say(e, true),
        }
    }

    /// Вернуть файл проекта к базовому файлу «Движка».
    pub(super) fn back_to_base(&mut self, copy: &Path) {
        let Some(project) = self.project.clone() else {
            return;
        };
        match pf::back_to_base(&project, copy) {
            Ok((done, _)) => {
                let n = swapped_refs(&done);
                self.did(done);
                self.say(
                    format!(
                        "«{}» снова из «Движка»; ссылки переведены в файлах: {n}",
                        pf::file_name(copy)
                    ),
                    false,
                );
            }
            Err(e) => self.say(e, true),
        }
    }
}

/// Сколько файлов с переписанными ссылками.
fn swapped_refs(done: &Done) -> usize {
    match done {
        Done::Swapped { refs, .. } => refs.len(),
        _ => 0,
    }
}
