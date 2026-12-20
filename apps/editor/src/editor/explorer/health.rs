//! «Здоровье проекта» (А.12): что занимает место и что можно убрать.
//!
//! Три списка: одинаковые файлы под разными именами (их можно свести в один — ссылки
//! перейдут на оставшийся), самые тяжёлые файлы и файлы, которые нигде не используются
//! (модели, картинки, звуки, шрифты, скрипты без единой ссылки). Удаление и сведение
//! уносят файлы в корзину проекта и отменяются Ctrl+Z.

use std::collections::BTreeMap;

use super::*;

/// Сколько тяжёлых файлов показывать.
const HEAVY: usize = 12;

/// Файл проекта в отчёте: путь, размер, сколько файлов на него ссылается.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub path: PathBuf,
    pub size: u64,
    pub users: usize,
}

/// Отчёт о проекте.
#[derive(Clone, Debug, Default)]
pub(crate) struct Report {
    /// Группы одинаковых файлов; первым — тот, что оставить (больше всего ссылок).
    pub same: Vec<Vec<Entry>>,
    pub heavy: Vec<Entry>,
    /// Нигде не используются, самые тяжёлые сверху.
    pub unused: Vec<Entry>,
    /// Ролики, которые игра не покажет (не AV1 или испорчены), и почему (Вд.5).
    pub bad_video: Vec<(Entry, String)>,
    /// Всего файлов и их размер.
    pub files: usize,
    pub total: u64,
}

/// Собрать отчёт по указателю ссылок `index`.
pub(crate) fn scan(project: &Path, index: &crate::editor::refs::Index) -> Report {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64)>, depth: usize) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            if pf::file_name(&p).starts_with('.') {
                continue;
            }
            if p.is_dir() {
                if depth < 12 {
                    walk(&p, out, depth + 1);
                }
            } else if let Ok(m) = e.metadata() {
                out.push((p, m.len()));
            }
        }
    }
    let mut all = Vec::new();
    for top in crate::editor::project::top_folders() {
        walk(&project.join(top), &mut all, 0);
    }
    all.sort();
    let entry = |p: &PathBuf, size: u64| Entry {
        users: crate::editor::refs::by_file(&index.users_of(p)).len(),
        path: p.clone(),
        size,
    };
    let mut report = Report {
        files: all.len(),
        total: all.iter().map(|(_, s)| s).sum(),
        ..Report::default()
    };
    // Одинаковые: сначала по размеру, потом по содержимому.
    let mut by_size: BTreeMap<u64, Vec<&PathBuf>> = BTreeMap::new();
    for (p, s) in &all {
        if *s > 0 {
            by_size.entry(*s).or_default().push(p);
        }
    }
    for (size, paths) in by_size.into_iter().rev() {
        if paths.len() < 2 {
            continue;
        }
        let mut groups: Vec<(Vec<u8>, Vec<Entry>)> = Vec::new();
        for p in paths {
            let Ok(bytes) = std::fs::read(p) else {
                continue;
            };
            match groups.iter_mut().find(|(b, _)| *b == bytes) {
                Some((_, g)) => g.push(entry(p, size)),
                None => groups.push((bytes, vec![entry(p, size)])),
            }
        }
        for (_, mut g) in groups {
            if g.len() > 1 {
                g.sort_by(|a, b| {
                    b.users
                        .cmp(&a.users)
                        .then(a.path.as_os_str().len().cmp(&b.path.as_os_str().len()))
                        .then(a.path.cmp(&b.path))
                });
                report.same.push(g);
            }
        }
    }
    let mut heavy: Vec<&(PathBuf, u64)> = all.iter().collect();
    heavy.sort_by_key(|e| std::cmp::Reverse(e.1));
    report.heavy = heavy
        .into_iter()
        .take(HEAVY)
        .map(|(p, s)| entry(p, *s))
        .collect();
    for (p, s) in &all {
        let (kind, _) = kind_of(&pf::file_name(p), false, false);
        if filter::is_asset(kind) && index.users_of(p).is_empty() {
            report.unused.push(Entry {
                path: p.clone(),
                size: *s,
                users: 0,
            });
        }
    }
    report
        .unused
        .sort_by(|a, b| b.size.cmp(&a.size).then(a.path.cmp(&b.path)));
    for (p, s) in &all {
        if reyvec_app::video::is_video_file(p)
            && let Err(e) = reyvec_app::video::Video::open(p)
        {
            report.bad_video.push((entry(p, *s), e.to_string()));
        }
    }
    report
}

/// Окно «Здоровье проекта».
#[derive(Debug, Default)]
pub(crate) struct Health {
    /// `None` — указатель ссылок ещё собирается.
    report: Option<Report>,
    /// Отмеченные к удалению из «не используются».
    picked: Vec<PathBuf>,
}

impl Explorer {
    pub(super) fn open_health(&mut self) {
        self.health = Some(Health::default());
    }

    pub(super) fn health_dialog(&mut self, ctx: &egui::Context) {
        let (Some(mut h), Some(project)) = (self.health.take(), self.project.clone()) else {
            return;
        };
        if h.report.is_none() {
            match crate::editor::refs::current(&project) {
                Some(index) => h.report = Some(scan(&project, &index)),
                None => ctx.request_repaint(),
            }
        }
        let mut close = false;
        let mut show: Option<PathBuf> = None;
        let mut merge: Option<(PathBuf, Vec<PathBuf>)> = None;
        let mut delete = false;
        egui::Modal::new(egui::Id::unique("explorer-health")).show(ctx, |ui| {
            ui.set_width(720.0);
            heading(ui, "Здоровье проекта");
            ui.add_space(GAP_S);
            let Some(r) = &h.report else {
                ui.label(RichText::new("Ищу ссылки…").color(MUTED));
                close = ui.button("Закрыть").clicked();
                return;
            };
            ui.label(
                RichText::new(format!(
                    "{}, всего {}",
                    files_word(r.files),
                    size_text(r.total)
                ))
                .color(TEXT_DIM),
            );
            ui.add_space(GAP_M);
            let row = |ui: &mut Ui, e: &Entry, show: &mut Option<PathBuf>, rel: String| {
                ui.horizontal(|ui| {
                    let b = egui::Button::new(RichText::new(rel).color(SELECT))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE);
                    if ui.add(b).on_hover_text("Показать файл").clicked() {
                        *show = Some(e.path.clone());
                    }
                    ui.label(RichText::new(size_text(e.size)).small().color(TEXT_DIM));
                    let used = match e.users {
                        0 => "не используется".to_owned(),
                        n => format!("ссылок из файлов: {n}"),
                    };
                    ui.label(RichText::new(used).small().color(MUTED));
                });
            };
            egui::ScrollArea::vertical()
                .max_height(520.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    crate::editor::widgets::fold(format!("Одинаковые файлы: {}", r.same.len()))
                        .default_open(!r.same.is_empty())
                        .show(ui, |ui| {
                            if r.same.is_empty() {
                                ui.label(RichText::new("Нет").small().color(MUTED));
                            }
                            for g in &r.same {
                                for e in g {
                                    let rel = self.rel(&e.path).unwrap_or_default();
                                    row(ui, e, &mut show, rel);
                                }
                                if ui
                                    .button("Свести в один")
                                    .on_hover_text(format!(
                                        "Оставить «{}»: ссылки на остальные перейдут на него, \
                                         остальные — в корзину",
                                        pf::file_name(&g[0].path)
                                    ))
                                    .clicked()
                                {
                                    let others = g[1..].iter().map(|e| e.path.clone()).collect();
                                    merge = Some((g[0].path.clone(), others));
                                }
                                ui.add_space(GAP_M);
                            }
                        });
                    crate::editor::widgets::fold("Самые тяжёлые").show(ui, |ui| {
                        for e in &r.heavy {
                            let rel = self.rel(&e.path).unwrap_or_default();
                            row(ui, e, &mut show, rel);
                        }
                    });
                    if !r.bad_video.is_empty() {
                        crate::editor::widgets::fold(format!(
                            "Ролики, которые игра не покажет: {}",
                            r.bad_video.len()
                        ))
                        .default_open(true)
                        .show(ui, |ui| {
                            for (e, why) in &r.bad_video {
                                let rel = self.rel(&e.path).unwrap_or_default();
                                row(ui, e, &mut show, rel);
                                ui.label(RichText::new(why).small().color(WARN));
                            }
                        });
                    }
                    let unused_size: u64 = r.unused.iter().map(|e| e.size).sum();
                    crate::editor::widgets::fold(format!(
                        "Не используются нигде: {} ({})",
                        r.unused.len(),
                        size_text(unused_size)
                    ))
                    .default_open(!r.unused.is_empty())
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Модели, картинки, звуки, шрифты и скрипты, на которые не \
                                 ссылается ни одна сцена, модель, таблица, экран или скрипт. \
                                 Файл, который игра берёт по имени из кода, тоже попадёт сюда.",
                            )
                            .small()
                            .color(MUTED),
                        );
                        for e in &r.unused {
                            ui.horizontal(|ui| {
                                let mut on = h.picked.contains(&e.path);
                                if ui.checkbox(&mut on, "").changed() {
                                    if on {
                                        h.picked.push(e.path.clone());
                                    } else {
                                        h.picked.retain(|p| *p != e.path);
                                    }
                                }
                                let rel = self.rel(&e.path).unwrap_or_default();
                                row(ui, e, &mut show, rel);
                            });
                        }
                    });
                });
            ui.add_space(GAP_L);
            ui.horizontal(|ui| {
                let n = h.picked.len();
                let b = egui::Button::new(
                    RichText::new(format!("Удалить отмеченные ({n})")).color(ON_ACCENT),
                )
                .fill(BAD);
                if ui
                    .add_enabled(n > 0, b)
                    .on_hover_text("В корзину проекта, Ctrl+Z вернёт")
                    .clicked()
                {
                    delete = true;
                }
                if ui.button("Обновить").clicked() {
                    h.report = None;
                }
                if ui.button("Закрыть").clicked() {
                    close = true;
                }
            });
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                close = true;
            }
        });
        if let Some((keep, others)) = merge {
            match pf::merge_same(&project, &keep, &others) {
                Ok(done) => {
                    self.did(done);
                    self.say(
                        format!(
                            "Сведено в «{}»: {}",
                            pf::file_name(&keep),
                            files_word(others.len())
                        ),
                        false,
                    );
                }
                Err(e) => self.say(e, true),
            }
            crate::editor::refs::invalidate();
            h.report = None;
        }
        if delete {
            match pf::trash(&project, &h.picked) {
                Ok(done) => {
                    self.did(done);
                    self.say(format!("В корзину: {}", files_word(h.picked.len())), false);
                }
                Err(e) => self.say(e, true),
            }
            h.picked.clear();
            h.report = None;
        }
        if let Some(p) = show {
            close = true;
            if let Some(dir) = p.parent() {
                self.go(dir.to_path_buf());
                self.show(vec![p]);
            }
        }
        if !close {
            self.health = Some(h);
        }
    }
}
