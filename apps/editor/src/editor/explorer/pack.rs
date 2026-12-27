//! Модели из пака в проект (С.9и). Рабочая папка пака (`packs/<имя>`, её делает IsoClay из
//! `.unitypackage`) лежит рядом с движком; её модели `.glb` едут в проект, в
//! `scenes/models/<имя пака>`, с теми же подпапками. Картинки уже внутри моделей, исходные
//! виды (`.glb.bak`) не едут.
//!
//! Взять можно двумя путями: меню папки «Модели из пака» (список рабочих папок рядом с
//! движком) или перенести саму папку пака в окно. Взять тот же пак ещё раз — модели,
//! поправленные в IsoClay с тех пор, заменяются, новые добавляются, остальное не трогается.

use super::*;
use reyvec_mesh_import::folder::{FILE, Folder, safe_name};

/// Папка пака: в ней лежит описание `pack.json`.
pub(super) fn is_pack(path: &Path) -> bool {
    path.is_dir() && path.join(FILE).is_file()
}

/// Где искать рабочие папки: `packs` в папке, откуда запущен редактор, и рядом с папкой
/// программы (`dist\..\packs` — корень репозитория, там же их пишет IsoClay).
fn roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(dir) = std::env::current_dir() {
        out.push(dir.join("packs"));
    }
    if let Some(exe) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_owned))
    {
        out.push(exe.join("packs"));
        if let Some(up) = exe.parent() {
            out.push(up.join("packs"));
        }
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    out.retain(|p| {
        let key = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        let fresh = p.is_dir() && !seen.contains(&key);
        seen.push(key);
        fresh
    });
    out
}

/// Рабочие папки паков рядом с движком: папка и имя для меню.
pub(super) fn packs() -> Vec<(PathBuf, String)> {
    packs_in(&roots())
}

fn packs_in(roots: &[PathBuf]) -> Vec<(PathBuf, String)> {
    let mut out: Vec<(PathBuf, String)> = roots
        .iter()
        .flat_map(|r| std::fs::read_dir(r).into_iter().flatten().flatten())
        .map(|e| e.path())
        // С точки начинается папка, которую IsoClay ещё пишет.
        .filter(|p| is_pack(p) && !pf::file_name(p).starts_with('.'))
        .map(|p| {
            let name = Folder::open(&p)
                .ok()
                .map(|f| f.name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| pf::file_name(&p));
            (p, name)
        })
        .collect();
    out.sort_by_key(|(_, n)| n.to_lowercase());
    out
}

/// Что сделал перенос пака.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Taken {
    /// Новые файлы и папки (для отмены).
    pub made: Vec<PathBuf>,
    /// Сколько моделей заменено поправленными в IsoClay.
    pub updated: usize,
    /// Сколько уже были такими же.
    pub same: usize,
}

/// Модели рабочей папки `folder` в папку `to`: подпапки те же, новые файлы — в `made`,
/// изменившиеся заменяются.
/// Содержимое `.gitignore` в папке пака.
const NO_GIT: &str = "# Модели из купленного пака: в git не класть.\n*\n";

pub(super) fn copy_pack(folder: &Folder, to: &Path) -> Result<Taken, String> {
    let mut taken = Taken::default();
    if !to.exists() {
        taken.made.push(to.to_path_buf());
    }
    for item in &folder.models {
        let dest = item
            .name
            .split('/')
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .fold(to.to_path_buf(), |p, s| p.join(s));
        let fail = |e: std::io::Error| format!("Не скопировать «{}»: {e}", item.name);
        if let Some(dir) = dest.parent() {
            // Новые подпапки — тоже в отмену (если сама папка пака не новая).
            let mut fresh = Vec::new();
            let mut d = dir.to_path_buf();
            while !d.exists() && d.starts_with(to) && d != to {
                fresh.push(d.clone());
                d = d.parent().map(Path::to_path_buf).unwrap_or_default();
            }
            std::fs::create_dir_all(dir).map_err(fail)?;
            if !taken.made.iter().any(|m| m.as_path() == to) {
                taken.made.extend(fresh.into_iter().rev());
            }
        }
        let bytes = std::fs::read(&item.path).map_err(fail)?;
        match std::fs::read(&dest) {
            Ok(old) if old == bytes => taken.same += 1,
            Ok(_) => {
                crate::editor::disk::write(&dest, &bytes).map_err(fail)?;
                taken.updated += 1;
            }
            Err(_) => {
                crate::editor::disk::write(&dest, &bytes).map_err(fail)?;
                if !taken.made.iter().any(|m| dest.starts_with(m)) {
                    taken.made.push(dest);
                }
            }
        }
    }
    // Модели паков куплены, раздавать их нельзя: папка сама просит git её не брать,
    // в каком бы репозитории ни лежал проект (репозиторий движка открытый).
    let ignore = to.join(".gitignore");
    if to.exists() && !ignore.exists() {
        crate::editor::disk::write(&ignore, NO_GIT)
            .map_err(|e| format!("Не записать {}: {e}", ignore.display()))?;
        if !taken.made.iter().any(|m| ignore.starts_with(m)) {
            taken.made.push(ignore);
        }
    }
    Ok(taken)
}

impl Explorer {
    /// Взять модели рабочей папки пака `dir` в проект, в `scenes/models/<имя пака>`.
    pub(super) fn take_pack(&mut self, dir: &Path) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let folder = match Folder::open(dir) {
            Ok(f) => f,
            Err(e) => {
                self.say(e, true);
                return;
            }
        };
        if folder.models.is_empty() {
            self.say(format!("В паке «{}» нет моделей", folder.name), true);
            return;
        }
        let name = if folder.name.is_empty() {
            pf::file_name(dir)
        } else {
            folder.name.clone()
        };
        let to = project.join("scenes").join("models").join(safe_name(&name));
        let taken = match copy_pack(&folder, &to) {
            Ok(t) => t,
            Err(e) => {
                self.say(e, true);
                return;
            }
        };
        let added = folder.models.len() - taken.updated - taken.same;
        let text = match (added, taken.updated) {
            (0, 0) => format!("Пак «{name}»: модели в проекте уже такие же"),
            (a, 0) => format!("Пак «{name}»: в проекте {}", things_word(a)),
            (0, u) => format!("Пак «{name}»: обновлено из IsoClay {}", things_word(u)),
            (a, u) => format!(
                "Пак «{name}»: добавлено {}, обновлено из IsoClay {}",
                things_word(a),
                things_word(u)
            ),
        };
        self.say(text, false);
        if !taken.made.is_empty() {
            self.redo.clear();
            self.remember_as(
                format!("модели из пака «{name}»"),
                Done::Created(taken.made),
            );
        } else {
            self.out.push(Out::FilesChanged);
            self.refresh();
        }
        self.go(to);
    }

    /// Пункт меню папки: рабочие папки паков рядом с движком.
    pub(super) fn pack_menu(&mut self, m: &mut Menu<'_>) {
        let all = packs();
        if all.is_empty() {
            m.item("package", "Модели из пака")
                .hint("Сначала возьмите пак .unitypackage в работу в IsoClay")
                .enabled(false)
                .clicked();
            return;
        }
        m.sub("package", "Модели из пака", |m| {
            for (dir, name) in &all {
                if m.item("box", name.clone())
                    .hint("Модели в scenes/models; поправленные в IsoClay обновятся")
                    .clicked()
                {
                    self.take_pack(dir);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("reyvec-pack-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn pack(root: &Path) -> PathBuf {
        let dir = root.join("мебель");
        std::fs::create_dir_all(dir.join("modeli/стулья")).unwrap();
        std::fs::write(
            dir.join(FILE),
            r#"{"format": "reyvec-pack", "version": 1, "name": "Мебель", "skipped": []}"#,
        )
        .unwrap();
        std::fs::write(dir.join("modeli/стол.glb"), b"stol").unwrap();
        std::fs::write(dir.join("modeli/стулья/стул.glb"), b"stul").unwrap();
        std::fs::write(dir.join("modeli/стол.glb.bak"), b"old").unwrap();
        dir
    }

    #[test]
    fn pack_models_are_copied_then_updated() {
        let root = temp("copy");
        let dir = pack(&root);
        assert!(is_pack(&dir));
        assert_eq!(
            packs_in(std::slice::from_ref(&root)),
            [(dir.clone(), "Мебель".into())]
        );
        let folder = Folder::open(&dir).unwrap();
        let to = root.join("проект/scenes/models/Мебель");
        let taken = copy_pack(&folder, &to).unwrap();
        // Новая папка пака — одна запись для отмены; исходный вид не едет.
        assert_eq!(taken.made, std::slice::from_ref(&to));
        assert_eq!(std::fs::read(to.join("стулья/стул.glb")).unwrap(), b"stul");
        assert!(!to.join("стол.glb.bak").exists());
        assert_eq!(
            std::fs::read_to_string(to.join(".gitignore")).unwrap(),
            NO_GIT
        );
        // Стол поправили в IsoClay, добавили шкаф: стол заменён, шкаф новый, стул тот же.
        std::fs::write(dir.join("modeli/стол.glb"), b"stol 2").unwrap();
        std::fs::write(dir.join("modeli/шкаф.glb"), b"shkaf").unwrap();
        let folder = Folder::open(&dir).unwrap();
        let taken = copy_pack(&folder, &to).unwrap();
        assert_eq!(taken.updated, 1);
        assert_eq!(taken.same, 1);
        assert_eq!(taken.made, [to.join("шкаф.glb")]);
        assert_eq!(std::fs::read(to.join("стол.glb")).unwrap(), b"stol 2");
        let _ = std::fs::remove_dir_all(&root);
    }
}
