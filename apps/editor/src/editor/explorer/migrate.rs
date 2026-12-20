//! «Скопировать в другой проект» и «Что использует» (А.10).
//!
//! Файл игры тянет за собой другие: сцена — картинки, скрипты и модели, экран — стили и
//! шрифты. «Что использует» показывает прямые ссылки выбранного файла (обратная сторона
//! «Где используется»). «Скопировать в другой проект» собирает выбранное вместе со всем,
//! что оно использует (и что использует то, и так далее), и кладёт в другой проект по тем
//! же путям — как «Migrate» в Unreal. Чужие файлы не перезаписываются: другой файл с тем
//! же путём только называется в окне. Файлы «Движка» (`engine:/…`) не копируются: они
//! есть у любого проекта.

use super::*;

/// Что будет при копировании в другой проект.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Plan {
    /// Откуда и куда скопировать.
    pub copy: Vec<(PathBuf, PathBuf)>,
    /// Уже лежат там такими же — пропускаются.
    pub same: usize,
    /// Там на этом месте другой файл — не трогается (путь от проекта).
    pub clash: Vec<String>,
    /// Ссылки на файлы «Движка»: копировать не нужно.
    pub engine: usize,
    /// Ссылки на файлы вне проекта: не копируются.
    pub outside: usize,
}

/// Прямые ссылки файла `file` проекта `project`: на какие файлы (без повторов).
pub(crate) fn uses_of(project: &Path, file: &Path) -> Vec<PathBuf> {
    if !crate::editor::refs::is_ref_text(file) {
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(file) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, t) in pf::refs_in(project, file, &text) {
        if t.is_file() && !out.contains(&t) {
            out.push(t);
        }
    }
    out
}

/// Выбранное и всё, что оно использует (по цепочке): файлы проекта по порядку, и сколько
/// ссылок ведут в «Движок» и за пределы проекта.
pub(crate) fn with_deps(project: &Path, items: &[PathBuf]) -> (Vec<PathBuf>, usize, usize) {
    fn files_in(p: &Path, out: &mut Vec<PathBuf>) {
        if p.is_dir() {
            let Ok(rd) = std::fs::read_dir(p) else {
                return;
            };
            let mut all: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            all.sort();
            for c in all {
                if !pf::file_name(&c).starts_with('.') {
                    files_in(&c, out);
                }
            }
        } else if p.is_file() {
            out.push(pf::normalize(p));
        }
    }
    let mut todo = Vec::new();
    for i in items {
        files_in(i, &mut todo);
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let (mut engine, mut outside) = (Vec::new(), Vec::new());
    while let Some(f) = todo.pop() {
        if seen.contains(&f) {
            continue;
        }
        for d in uses_of(project, &f) {
            let d = pf::normalize(&d);
            if pf::in_shelf(&d) {
                if !engine.contains(&d) {
                    engine.push(d);
                }
            } else if !pf::inside(&d, project) {
                if !outside.contains(&d) {
                    outside.push(d);
                }
            } else if !seen.contains(&d) {
                todo.push(d);
            }
        }
        seen.push(f);
    }
    seen.sort();
    (seen, engine.len(), outside.len())
}

/// Что сделать, чтобы скопировать `items` с зависимостями в проект `target`.
pub(crate) fn plan(project: &Path, items: &[PathBuf], target: &Path) -> Result<Plan, String> {
    if !crate::editor::project::is_project(target) {
        return Err("Эта папка — не проект ReyVec".into());
    }
    if pf::normalize(target) == pf::normalize(project) {
        return Err("Это тот же проект".into());
    }
    let (files, engine, outside) = with_deps(project, items);
    let mut plan = Plan {
        engine,
        outside,
        ..Plan::default()
    };
    for f in files {
        let Ok(rel) = f.strip_prefix(project) else {
            plan.outside += 1;
            continue;
        };
        let to = target.join(rel);
        if to.exists() {
            if std::fs::read(&to).ok() == std::fs::read(&f).ok() {
                plan.same += 1;
            } else {
                plan.clash.push(rel.to_string_lossy().replace('\\', "/"));
            }
        } else {
            plan.copy.push((f, to));
        }
    }
    Ok(plan)
}

/// Скопировать по плану. Ответ — сколько скопировано.
pub(crate) fn run(plan: &Plan) -> Result<usize, String> {
    for (from, to) in &plan.copy {
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Не создать папку: {e}"))?;
        }
        std::fs::copy(from, to)
            .map_err(|e| format!("Не скопировать «{}»: {e}", pf::file_name(from)))?;
    }
    Ok(plan.copy.len())
}

/// Окно «Скопировать в другой проект».
#[derive(Debug)]
pub(crate) struct Migrating {
    items: Vec<PathBuf>,
    /// Недавние проекты, кроме этого.
    recent: Vec<PathBuf>,
    target: String,
    /// Для какой папки посчитан план и сам план.
    plan: Option<(String, Result<Plan, String>)>,
}

/// Сколько путей показывать в списках окна.
const SHOWN: usize = 10;

impl Explorer {
    /// Открыть окно для выбранного.
    pub(super) fn ask_migrate(&mut self) {
        let Some(project) = self.project.clone() else {
            return;
        };
        if self.selected.is_empty() {
            return;
        }
        let here = pf::normalize(&project);
        let recent: Vec<PathBuf> =
            crate::editor::project::Recent::load(&crate::editor::project::recent_path())
                .projects
                .into_iter()
                .map(|r| pf::normalize(&r.path))
                .filter(|p| *p != here && crate::editor::project::is_project(p))
                .collect();
        let target = recent
            .first()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.migrating = Some(Migrating {
            items: self.selected.clone(),
            recent,
            target,
            plan: None,
        });
    }

    pub(super) fn migrate_dialog(&mut self, ctx: &egui::Context) {
        let (Some(mut m), Some(project)) = (self.migrating.take(), self.project.clone()) else {
            return;
        };
        if m.plan.as_ref().is_none_or(|(t, _)| *t != m.target) {
            let target = PathBuf::from(m.target.trim());
            m.plan = Some((m.target.clone(), plan(&project, &m.items, &target)));
        }
        let (mut go, mut close) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("explorer-migrate")).show(ctx, |ui| {
            ui.set_width(480.0);
            let what = if m.items.len() == 1 {
                format!("«{}»", pf::file_name(&m.items[0]))
            } else {
                things_word(m.items.len())
            };
            heading(ui, &format!("Скопировать {what} в другой проект"));
            ui.add_space(GAP_S);
            ui.label(
                RichText::new("Вместе со всем, что оно использует: картинки, скрипты, модели…")
                    .small()
                    .color(MUTED),
            );
            ui.add_space(GAP_L);
            if !m.recent.is_empty() {
                ui.label(RichText::new("Недавние проекты").color(TEXT_DIM));
                for p in &m.recent {
                    let text = p.to_string_lossy().into_owned();
                    let name = pf::file_name(p);
                    if ui
                        .selectable_label(m.target == text, name)
                        .on_hover_text(&text)
                        .clicked()
                    {
                        m.target = text;
                    }
                }
                ui.add_space(GAP_M);
            }
            ui.label(RichText::new("Папка проекта").color(TEXT_DIM));
            ui.add(crate::editor::widgets::line(&mut m.target).desired_width(f32::INFINITY));
            ui.add_space(GAP_L);
            let mut ready = false;
            match m.plan.as_ref().map(|(_, p)| p) {
                Some(Ok(p)) => {
                    ready = !p.copy.is_empty();
                    let line = if p.copy.is_empty() {
                        "Копировать нечего".to_owned()
                    } else {
                        format!("Будет скопировано: {}", files_word(p.copy.len()))
                    };
                    ui.label(RichText::new(line).color(TEXT).strong());
                    for (from, _) in p.copy.iter().take(SHOWN) {
                        let rel = self.rel(from).unwrap_or_else(|| pf::file_name(from));
                        ui.label(RichText::new(rel).small().color(TEXT_DIM));
                    }
                    if p.copy.len() > SHOWN {
                        ui.label(
                            RichText::new(format!("и ещё {}", p.copy.len() - SHOWN))
                                .small()
                                .color(MUTED),
                        );
                    }
                    if p.same > 0 {
                        ui.label(
                            RichText::new(format!(
                                "Уже есть там такими же: {} — пропущу",
                                files_word(p.same)
                            ))
                            .small()
                            .color(MUTED),
                        );
                    }
                    if !p.clash.is_empty() {
                        ui.add_space(GAP_S);
                        ui.label(
                            RichText::new(format!(
                                "Там уже есть другие файлы с теми же путями ({}) — не трону:",
                                p.clash.len()
                            ))
                            .color(WARN),
                        );
                        for c in p.clash.iter().take(SHOWN) {
                            ui.label(RichText::new(c).small().color(WARN));
                        }
                    }
                    if p.engine > 0 {
                        ui.label(
                            RichText::new(format!(
                                "Файлы «Движка»: {} — они есть в любом проекте",
                                p.engine
                            ))
                            .small()
                            .color(MUTED),
                        );
                    }
                    if p.outside > 0 {
                        ui.label(
                            RichText::new(format!(
                                "Ссылки за пределы проекта: {} — не копирую",
                                p.outside
                            ))
                            .small()
                            .color(WARN),
                        );
                    }
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(BAD));
                }
                None => {}
            }
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                let b =
                    egui::Button::new(RichText::new("Скопировать").color(ON_ACCENT)).fill(ACCENT);
                if ui.add_enabled(ready, b).clicked() {
                    go = true;
                }
                if ui.button("Отмена").clicked() {
                    close = true;
                }
            });
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
        });
        if modal.should_close() {
            close = true;
        }
        if go {
            if let Some((_, Ok(p))) = &m.plan {
                match run(p) {
                    Ok(n) => self.say(
                        format!(
                            "Скопировано в «{}»: {}",
                            pf::file_name(Path::new(m.target.trim())),
                            files_word(n)
                        ),
                        false,
                    ),
                    Err(e) => self.say(e, true),
                }
            }
        } else if !close {
            self.migrating = Some(m);
        }
    }

    /// «Что использует» в свойствах файла: прямые ссылки, щелчок — показать файл.
    pub(super) fn uses_list(&mut self, ui: &mut Ui, file: &Path) {
        let Some(project) = self.project.clone() else {
            return;
        };
        let uses = uses_of(&project, file);
        if uses.is_empty() {
            ui.label(
                RichText::new("Ни на какие файлы не ссылается")
                    .small()
                    .color(MUTED),
            );
            return;
        }
        for u in uses {
            let text = if pf::in_shelf(&u) {
                crate::editor::link::Link::file(u.clone()).text(None)
            } else {
                self.rel(&u).unwrap_or_else(|| pf::file_name(&u))
            };
            let r = ui.add(
                egui::Button::new(RichText::new(text).color(SELECT))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE),
            );
            if r.on_hover_text("Показать этот файл").clicked()
                && let Some(dir) = u.parent()
            {
                self.go(dir.to_path_buf());
                self.show(vec![u]);
            }
        }
    }
}
