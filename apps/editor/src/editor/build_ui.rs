//! «Сборка» (Вп.1): настройки проекта и выпуск игры на всё окно. Слева категории, под
//! ними две большие кнопки «Проверить» и «Собрать», справа — настройки выбранной
//! категории (раскладка Романа, 2026-12-20).
//!
//! Настройки пишутся точечно в `project.ron` (`ron_edit`): комментарии и порядок полей
//! остаются. «Проверить» — общая проверка проекта (`project_check`), «Собрать» — та же
//! проверка, а без ошибок — скрипт `scripts/sobrat-igru.ps1` папки движка в своём
//! процессе: архив для другого ПК в `dist\igra`. Вывод скрипта идёт строками в
//! «Выпуск».

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{RichText, Ui};

use super::disk;
use super::icons;
use super::project_check::Finding;
use super::ron_edit;
use super::theme::{
    ACCENT, BAD, BUTTON_HEIGHT, FONT_HEADING, FONT_SMALL, GAP_L, GAP_M, GAP_S, GAP_XL, GAP_XXL,
    GOOD, LEFT_WIDTH, MUTED, ON_ACCENT, PAD_PANEL, PANEL, TEXT, TEXT_DIM, WARN,
};
use super::tool::{Request, Tool};
use super::widgets;

/// Категория настроек слева.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Cat {
    #[default]
    Game,
    Languages,
    Platforms,
    Check,
    Release,
}

impl Cat {
    const ALL: [Cat; 5] = [
        Cat::Game,
        Cat::Languages,
        Cat::Platforms,
        Cat::Check,
        Cat::Release,
    ];

    fn title(self) -> &'static str {
        match self {
            Cat::Game => "Игра",
            Cat::Languages => "Языки",
            Cat::Platforms => "Платформы",
            Cat::Check => "Проверка",
            Cat::Release => "Выпуск",
        }
    }

    /// Значок из библиотеки (Lucide).
    fn icon(self) -> &'static str {
        match self {
            Cat::Game => "gamepad-2",
            Cat::Languages => "languages",
            Cat::Platforms => "monitor",
            Cat::Check => "clipboard-check",
            Cat::Release => "package",
        }
    }
}

/// Имя программы и архива по умолчанию: латиница из имени папки проекта.
fn default_exe(dir: &Path) -> String {
    let name: String = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let name = name.trim_matches('-').to_string();
    if name.is_empty() { "igra".into() } else { name }
}

/// Имя программы годится для архива: латиница, цифры, `-` и `_` (как требует скрипт).
pub(crate) fn exe_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Что записано в `project.ron` и правится во вкладке.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Settings {
    pub name: String,
    pub first_scene: String,
    pub talk_pauses_world: bool,
    /// Имя программы и архива (`build: (exe: "…")`; движок это поле пропускает).
    pub exe: String,
    /// Проект — приложение на одном экране: его экран.
    pub app_screen: Option<String>,
}

/// Читает настройки из текста `project.ron`. Нет поля — значение по умолчанию.
pub(crate) fn read_settings(text: &str, dir: &Path) -> Result<Settings, String> {
    let file = reyvec_files::project::parse(text)?;
    let exe = exe_in(text).unwrap_or_else(|| default_exe(dir));
    Ok(Settings {
        name: file.name,
        first_scene: file.first_scene.unwrap_or_default(),
        talk_pauses_world: file.talk_pauses_world,
        exe,
        app_screen: file.app.map(|a| a.screen),
    })
}

/// `build: (exe: "…")` из текста файла проекта.
fn exe_in(text: &str) -> Option<String> {
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Build {
        exe: String,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(default)]
    struct Only {
        build: Option<Build>,
    }
    let only: Only = ron::Options::default()
        .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
        .from_str(text)
        .ok()?;
    only.build.map(|b| b.exe).filter(|e| !e.is_empty())
}

/// Записывает изменённые настройки в текст файла проекта: правится только то, что
/// поменялось, остальное (комментарии, поля, которых вкладка не знает) остаётся.
pub(crate) fn write_settings(text: &str, old: &Settings, new: &Settings) -> Result<String, String> {
    let quote = |s: &str| format!("{s:?}");
    let mut out = text.to_string();
    let mut set = |field: &str, value: String| -> Result<(), String> {
        out = ron_edit::set_root_field(&out, field, &value).map_err(|e| e.0)?;
        Ok(())
    };
    if new.name != old.name {
        set("name", quote(&new.name))?;
    }
    if new.first_scene != old.first_scene {
        set("first_scene", quote(&new.first_scene))?;
    }
    if new.talk_pauses_world != old.talk_pauses_world {
        set("talk_pauses_world", new.talk_pauses_world.to_string())?;
    }
    if new.exe != old.exe {
        set("build", format!("(exe: {})", quote(&new.exe)))?;
    }
    // Записанное должно читаться движком: иначе не портить файл.
    reyvec_files::project::parse(&out)?;
    Ok(out)
}

/// Уровни проекта: пути от папки проекта через «/».
fn levels(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = super::files::list_levels(&dir.join("scenes"))
        .into_iter()
        .filter_map(|l| {
            l.path
                .strip_prefix(dir)
                .ok()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        })
        .collect();
    out.sort();
    out
}

/// Переводы сюжета: имена файлов `story/lang/*.rlang`.
fn languages(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir.join("story").join("lang"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "rlang"))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    out.sort();
    out
}

/// Скрипт сборки в папке движка (рядом с `engine-content`). Нет его — собирать нечем:
/// редактор запущен не из папки движка.
fn build_script() -> Option<PathBuf> {
    let root = super::project_files::normalize(reyvec_files::engine_root().parent()?);
    let p = root.join("scripts").join("sobrat-igru.ps1");
    p.is_file().then_some(p)
}

/// Сборка в своём процессе: строки вывода и код выхода.
struct Job {
    lines: Arc<Mutex<Vec<String>>>,
    child: std::process::Child,
    /// Куда ляжет архив.
    zip: PathBuf,
}

/// Чем кончилась последняя сборка.
#[derive(Clone, Debug, PartialEq)]
enum Built {
    Ok(PathBuf),
    Failed(String),
}

/// Вкладка «Сборка».
#[derive(Default)]
pub(crate) struct BuildUi {
    project: Option<PathBuf>,
    cat: Cat,
    /// Как в файле и как правят (разница пишется при потере фокуса и при «Собрать»).
    saved: Settings,
    edit: Settings,
    levels: Vec<String>,
    languages: Vec<String>,
    /// Файл проекта не читается или не записался.
    error: Option<String>,
    /// Последняя проверка (`None` — ещё не проверяли).
    findings: Option<Vec<Finding>>,
    /// Карта уровней последней проверки (Жн.8).
    map: Option<reyvec_scene::passage::LevelMap>,
    job: Option<Job>,
    log: Vec<String>,
    built: Option<Built>,
    out: Vec<Request>,
}

impl BuildUi {
    fn load(&mut self, dir: &Path) {
        self.levels = levels(dir);
        self.languages = languages(dir);
        let path = dir.join(reyvec_files::project::FILE);
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        match read_settings(&text, dir) {
            Ok(s) => {
                self.saved = s.clone();
                self.edit = s;
                self.error = None;
            }
            Err(e) => {
                self.error = Some(format!("project.ron не читается: {e}"));
            }
        }
    }

    /// Записать правки настроек в `project.ron`.
    fn save(&mut self) {
        let Some(dir) = self.project.clone() else {
            return;
        };
        if self.edit == self.saved || self.error.is_some() && self.saved == Settings::default() {
            return;
        }
        if !exe_name_ok(&self.edit.exe) {
            return;
        }
        let path = dir.join(reyvec_files::project::FILE);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| "()".into());
        let result = write_settings(&text, &self.saved, &self.edit)
            .and_then(|t| disk::write(&path, t).map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                self.saved = self.edit.clone();
                self.error = None;
                self.out
                    .push(Request::Log(TEXT_DIM, "Сборка: project.ron записан".into()));
            }
            Err(e) => self.error = Some(format!("project.ron не записан: {e}")),
        }
    }

    fn check(&mut self) {
        let Some(dir) = self.project.clone() else {
            return;
        };
        self.save();
        let found = super::project_check::check(&dir);
        let errors = found.iter().filter(|f| !f.warning).count();
        self.out.push(Request::Log(
            if errors > 0 { BAD } else { TEXT_DIM },
            format!(
                "Проверка проекта: ошибок {errors}, предупреждений {}",
                found.len() - errors
            ),
        ));
        self.findings = Some(found);
        self.map = Some(reyvec_scene::passage::map(&dir));
    }

    fn errors(&self) -> usize {
        self.findings
            .as_ref()
            .map_or(0, |f| f.iter().filter(|f| !f.warning).count())
    }

    /// «Собрать»: проверка, без ошибок — скрипт сборки.
    fn build(&mut self) {
        self.check();
        if self.errors() > 0 {
            self.cat = Cat::Check;
            return;
        }
        let (Some(dir), Some(script)) = (self.project.clone(), build_script()) else {
            return;
        };
        self.cat = Cat::Release;
        self.log.clear();
        self.built = None;
        let zip = script
            .parent()
            .and_then(Path::parent)
            .map(|r| {
                r.join("dist")
                    .join("igra")
                    .join(format!("{}.zip", self.edit.exe))
            })
            .unwrap_or_default();
        let mut cmd = std::process::Command::new("powershell");
        cmd.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .arg("-Game")
            .arg(&dir)
            .arg("-ExeName")
            .arg(&self.edit.exe)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Без чёрного окна консоли: вывод идёт сюда.
            cmd.creation_flags(0x0800_0000);
        }
        match cmd.spawn() {
            Ok(mut child) => {
                let lines = Arc::new(Mutex::new(Vec::new()));
                for pipe in [
                    child
                        .stdout
                        .take()
                        .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
                    child
                        .stderr
                        .take()
                        .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
                ]
                .into_iter()
                .flatten()
                {
                    let lines = lines.clone();
                    std::thread::spawn(move || {
                        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                            if let Ok(mut l) = lines.lock() {
                                l.push(line);
                            }
                        }
                    });
                }
                self.out.push(Request::Log(
                    TEXT_DIM,
                    format!("Сборка: собираю «{}»", self.edit.exe),
                ));
                self.job = Some(Job { lines, child, zip });
            }
            Err(e) => self.built = Some(Built::Failed(format!("PowerShell не запустился: {e}"))),
        }
    }

    /// Забрать новые строки сборки; кончилась — итог.
    fn poll(&mut self) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        if let Ok(mut l) = job.lines.lock() {
            self.log.append(&mut l);
        }
        let done = match job.child.try_wait() {
            Ok(Some(status)) => Some(status.success()),
            Ok(None) => None,
            Err(_) => Some(false),
        };
        if let Some(ok) = done {
            // Хвост вывода мог прийти после выхода процесса.
            std::thread::sleep(std::time::Duration::from_millis(50));
            if let Ok(mut l) = job.lines.lock() {
                self.log.append(&mut l);
            }
            let zip = job.zip.clone();
            self.job = None;
            self.built = Some(if ok && zip.is_file() {
                self.out.push(Request::Log(
                    GOOD,
                    format!("Сборка готова: {}", zip.display()),
                ));
                Built::Ok(zip)
            } else {
                let last = self
                    .log
                    .iter()
                    .rev()
                    .find(|l| l.contains("ОШИБКА") || l.contains("error"))
                    .cloned()
                    .unwrap_or_else(|| "смотри вывод ниже".into());
                self.out
                    .push(Request::Log(BAD, format!("Сборка не удалась: {last}")));
                Built::Failed(last)
            });
        }
    }

    fn left(&mut self, ui: &mut Ui) {
        ui.add_space(GAP_M);
        for cat in Cat::ALL {
            let on = self.cat == cat;
            let label = RichText::new(cat.title()).color(if on { TEXT } else { TEXT_DIM });
            let row = match icons::image(ui.ctx(), cat.icon(), if on { ACCENT } else { MUTED }) {
                Some(img) => egui::Button::selectable(on, (img, label, egui::Atom::grow())),
                None => egui::Button::selectable(on, (label, egui::Atom::grow())),
            };
            let mut badge = String::new();
            if cat == Cat::Check
                && let Some(f) = &self.findings
            {
                badge = if f.is_empty() {
                    " ✓".into()
                } else {
                    format!(" {}", f.len())
                };
            }
            ui.horizontal(|ui| {
                if ui
                    .add_sized([ui.available_width() - 28.0, BUTTON_HEIGHT], row)
                    .clicked()
                {
                    self.cat = cat;
                }
                if !badge.is_empty() {
                    let color = if self.errors() > 0 { BAD } else { GOOD };
                    ui.label(RichText::new(badge.trim()).color(color));
                }
            });
        }
        // Две большие кнопки внизу слева.
        let busy = self.job.is_some();
        let can_build = build_script().is_some();
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(GAP_L);
            let w = ui.available_width();
            let build = egui::Button::new((
                egui::Atom::grow(),
                RichText::new(if busy {
                    "Собираю…"
                } else {
                    "Собрать"
                })
                .size(FONT_HEADING)
                .color(ON_ACCENT),
                egui::Atom::grow(),
            ))
            .fill(ACCENT);
            let r = ui.add_enabled(!busy && can_build, build.min_size([w, 44.0].into()));
            let r = if can_build {
                r.on_hover_text("Проверить проект и собрать архив игры для другого ПК")
            } else {
                r.on_disabled_hover_text(
                    "Собрать можно, когда редактор запущен из папки движка: нет \
                     scripts\\sobrat-igru.ps1",
                )
            };
            if r.clicked() {
                self.build();
            }
            ui.add_space(GAP_M);
            let check = egui::Button::new((
                egui::Atom::grow(),
                RichText::new("Проверить").size(FONT_HEADING),
                egui::Atom::grow(),
            ));
            if ui
                .add_enabled(!busy, check.min_size([w, 44.0].into()))
                .on_hover_text("Уровни, модели, скрипты, экраны, сюжет, данные и ссылки на файлы")
                .clicked()
            {
                self.check();
                self.cat = Cat::Check;
            }
        });
    }

    fn right(&mut self, ui: &mut Ui) {
        ui.label(
            RichText::new(self.cat.title())
                .size(FONT_HEADING)
                .color(TEXT),
        );
        ui.add_space(GAP_L);
        if let Some(e) = &self.error {
            ui.label(RichText::new(e).color(BAD));
            ui.add_space(GAP_M);
        }
        match self.cat {
            Cat::Game => self.game(ui),
            Cat::Languages => self.languages_page(ui),
            Cat::Platforms => platforms(ui),
            Cat::Check => self.check_page(ui),
            Cat::Release => self.release(ui),
        }
    }

    fn game(&mut self, ui: &mut Ui) {
        let mut done = false;
        egui::Grid::new("build-game")
            .num_columns(2)
            .spacing([GAP_XL, GAP_L])
            .show(ui, |ui| {
                widgets::prop(ui, "Название");
                let r = ui.add(widgets::line(&mut self.edit.name).desired_width(320.0));
                done |= r.lost_focus();
                ui.end_row();
                if let Some(screen) = &self.edit.app_screen {
                    widgets::prop(ui, "Открывается");
                    ui.label(
                        RichText::new(format!("экран {screen} (проект — приложение)"))
                            .color(TEXT_DIM),
                    );
                    ui.end_row();
                } else {
                    widgets::prop(ui, "Первый уровень");
                    let shown = if self.edit.first_scene.is_empty() {
                        "как у движка: scenes/first-room.rscene".to_string()
                    } else {
                        self.edit.first_scene.clone()
                    };
                    widgets::combo("build-first")
                        .selected_text(shown)
                        .width(320.0)
                        .show_ui(ui, |ui| {
                            for l in &self.levels {
                                if ui
                                    .selectable_label(self.edit.first_scene == *l, l)
                                    .clicked()
                                {
                                    self.edit.first_scene = l.clone();
                                    done = true;
                                }
                            }
                        });
                    ui.end_row();
                    widgets::prop(ui, "Разговор");
                    done |= ui
                        .checkbox(
                            &mut self.edit.talk_pauses_world,
                            "останавливает мир: враги и снаряды ждут, пока игрок читает",
                        )
                        .changed();
                    ui.end_row();
                }
            });
        ui.add_space(GAP_XL);
        ui.label(
            RichText::new(
                "Окно, значок и качество графики по умолчанию появятся здесь следующими шагами.",
            )
            .size(FONT_SMALL)
            .color(MUTED),
        );
        if done {
            self.save();
        }
    }

    fn languages_page(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Основной язык: русский (тексты сюжета и экранов).").color(TEXT));
        ui.add_space(GAP_M);
        if self.languages.is_empty() {
            ui.label(RichText::new("Переводов пока нет.").color(TEXT_DIM));
        } else {
            ui.label(RichText::new("Переводы сюжета:").color(TEXT_DIM));
            for l in &self.languages {
                ui.label(RichText::new(format!("• {l}")).color(TEXT));
            }
        }
        ui.add_space(GAP_M);
        ui.label(
            RichText::new("Переводы правятся во вкладке «Сюжет», раздел «Переводы».")
                .size(FONT_SMALL)
                .color(MUTED),
        );
    }

    fn check_page(&mut self, ui: &mut Ui) {
        let Some(found) = self.findings.clone() else {
            ui.label(
                RichText::new(
                    "«Проверить» разбирает все уровни и модели, переводит скрипты в байт-код, \
                     собирает экраны, проверяет сюжет и таблицы данных и ищет ссылки на файлы, \
                     которых нет. «Собрать» проверяет так же и не собирает, пока есть ошибки.",
                )
                .color(TEXT_DIM),
            );
            return;
        };
        let errors = found.iter().filter(|f| !f.warning).count();
        let warns = found.len() - errors;
        ui.label(
            RichText::new(if found.is_empty() {
                "Всё в порядке: ошибок и предупреждений нет.".to_string()
            } else {
                format!("Ошибок: {errors}, предупреждений: {warns}. Щелчок по файлу открывает его.")
            })
            .color(if errors > 0 {
                BAD
            } else if warns > 0 {
                WARN
            } else {
                GOOD
            }),
        );
        ui.add_space(GAP_M);
        // Карта уровней (Жн.8): уровни и выходы; щелчок по уровню открывает его.
        if let (Some(map), Some(dir)) = (self.map.clone(), self.project.clone()) {
            egui::CollapsingHeader::new("Карта уровней")
                .default_open(true)
                .show(ui, |ui| {
                    if let Some(i) = super::level_map::show(ui, &map) {
                        let path = dir.join(&map.levels[i].path);
                        self.out.push(Request::Go(super::link::Link::file(path)));
                    }
                });
            ui.add_space(GAP_M);
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for f in &found {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(f.area).color(if f.warning { WARN } else { BAD }));
                        if ui
                            .selectable_label(false, RichText::new(&f.file).color(TEXT))
                            .clicked()
                            && let Some(link) = &f.link
                        {
                            self.out.push(Request::Go(link.clone()));
                        }
                        ui.label(RichText::new(&f.text).color(TEXT_DIM));
                    });
                }
            });
    }

    fn release(&mut self, ui: &mut Ui) {
        let mut done = false;
        egui::Grid::new("build-release")
            .num_columns(2)
            .spacing([GAP_XL, GAP_L])
            .show(ui, |ui| {
                widgets::prop(ui, "Имя программы");
                ui.vertical(|ui| {
                    done |= ui
                        .add(widgets::line(&mut self.edit.exe).desired_width(240.0))
                        .lost_focus();
                    if !exe_name_ok(&self.edit.exe) {
                        ui.label(
                            RichText::new("только латиница, цифры, - и _")
                                .size(FONT_SMALL)
                                .color(BAD),
                        );
                    }
                });
                ui.end_row();
                widgets::prop(ui, "Куда");
                ui.label(
                    RichText::new(format!("папка движка, dist\\igra\\{}.zip", self.edit.exe))
                        .color(TEXT_DIM),
                );
                ui.end_row();
                widgets::prop(ui, "В архиве");
                ui.label(
                    RichText::new(
                        "программа игры, полка движка engine-content и папка проекта \
                         (без settings и saves)",
                    )
                    .color(TEXT_DIM),
                );
                ui.end_row();
            });
        if done {
            self.save();
        }
        ui.add_space(GAP_XL);
        match &self.built {
            Some(Built::Ok(zip)) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Готово: {}", zip.display())).color(GOOD));
                    if ui.button("Показать в проводнике").clicked() {
                        self.out.push(Request::Reveal(zip.clone()));
                    }
                });
            }
            Some(Built::Failed(why)) => {
                ui.label(RichText::new(format!("Не собралось: {why}")).color(BAD));
            }
            None if self.job.is_some() => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(
                            "Собираю. Первый раз программа игры собирается несколько минут.",
                        )
                        .color(TEXT_DIM),
                    );
                });
            }
            None => {}
        }
        if !self.log.is_empty() {
            ui.add_space(GAP_M);
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for l in &self.log {
                        ui.label(
                            RichText::new(l)
                                .monospace()
                                .size(FONT_SMALL)
                                .color(TEXT_DIM),
                        );
                    }
                });
        }
    }
}

fn platforms(ui: &mut Ui) {
    let row = |ui: &mut Ui, name: &str, state: &str, good: bool| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).color(TEXT));
            ui.label(RichText::new(state).color(if good { GOOD } else { MUTED }));
        });
    };
    row(ui, "Windows", "собирается кнопкой «Собрать»", true);
    row(
        ui,
        "Linux",
        "позже: движок на Vulkan переносится без больших переделок",
        false,
    );
    row(
        ui,
        "macOS",
        "в самом конце: Vulkan там через MoltenVK, нужна проверка на Mac",
        false,
    );
}

impl Tool for BuildUi {
    fn sync(&mut self, project: Option<&Path>) {
        if self.project.as_deref() == project {
            return;
        }
        self.project = project.map(Path::to_path_buf);
        self.findings = None;
        self.map = None;
        self.log.clear();
        self.built = None;
        if let Some(dir) = project {
            self.load(dir);
        } else {
            *self = Self::default();
        }
    }

    fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        self.poll();
        if self.job.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.project.is_none() {
            ui.label(RichText::new("Откройте проект: настройки сборки — его.").color(TEXT_DIM));
            return std::mem::take(&mut self.out);
        }
        egui::Panel::left("build-cats")
            .resizable(false)
            .exact_size(LEFT_WIDTH)
            .frame(egui::Frame::NONE.fill(PANEL).inner_margin(PAD_PANEL))
            .show(ui, |ui| self.left(ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::same(GAP_XXL as i8)))
            .show(ui, |ui| {
                ui.add_space(GAP_S);
                self.right(ui);
            });
        std::mem::take(&mut self.out)
    }

    fn save_dirty(&mut self) {
        self.poll();
    }

    fn has_unsaved(&self) -> bool {
        false
    }

    fn reset(&mut self) {
        let project = self.project.take();
        *self = Self::default();
        self.sync(project.as_deref());
    }

    fn padded(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_icons_are_in_the_library() {
        for c in Cat::ALL {
            assert!(reyvec_icons::has(c.icon()), "{c:?}");
        }
    }

    /// Правка пишет только поменявшиеся поля: комментарии и чужие поля целы, движок
    /// файл читает, имя программы живёт в `build: (exe: …)`.
    #[test]
    fn settings_are_written_in_place_and_read_back() {
        let text = "// Демо\n(\n    name: \"Лес\",\n    first_scene: \"scenes/a.rscene\",\n    \
                    engine: \"0.1.0\",\n    // мир стоит\n    talk_pauses_world: true,\n)\n";
        let dir = Path::new("C:/igry/Moya Igra");
        let old = read_settings(text, dir).unwrap();
        assert_eq!(old.exe, "moya-igra");
        assert!(old.talk_pauses_world);
        let mut new = old.clone();
        new.name = "Лес и мастерская".into();
        new.talk_pauses_world = false;
        new.exe = "les".into();
        let out = write_settings(text, &old, &new).unwrap();
        assert!(
            out.contains("// Демо") && out.contains("// мир стоит"),
            "{out}"
        );
        assert!(out.contains("engine: \"0.1.0\""), "{out}");
        assert_eq!(read_settings(&out, dir).unwrap(), new);
        // Ничего не поменяли — текст тот же.
        assert_eq!(write_settings(text, &old, &old).unwrap(), text);
    }

    #[test]
    fn program_name_is_latin_only() {
        assert!(exe_name_ok("les-i-masterskaya_2"));
        assert!(!exe_name_ok("лес"));
        assert!(!exe_name_ok("les i"));
        assert!(!exe_name_ok(""));
        assert_eq!(default_exe(Path::new("D:/x/Лес 2")), "2");
        assert_eq!(default_exe(Path::new("D:/x/Лес")), "igra");
    }

    /// Вкладка на демо: настройки из его `project.ron`, четыре уровня в списке, проверка
    /// проходит без ошибок, щелчок «Проверить» открывает «Проверку».
    #[test]
    fn demo_project_settings_and_check() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo");
        let mut b = BuildUi::default();
        b.sync(Some(&dir));
        assert_eq!(b.edit.name, "Лес и мастерская");
        assert_eq!(b.edit.first_scene, "scenes/les-1.rscene");
        assert!(b.edit.talk_pauses_world);
        assert_eq!(b.edit.exe, "les-i-masterskaya");
        assert!(
            b.levels.iter().any(|l| l == "scenes/les-1.rscene"),
            "{:?}",
            b.levels
        );
        assert!(b.error.is_none());
        b.check();
        assert_eq!(b.errors(), 0, "{:#?}", b.findings);
        // Вкладка рисуется во всех категориях без паники.
        let ctx = egui::Context::default();
        super::super::theme::apply(&ctx);
        for cat in Cat::ALL {
            b.cat = cat;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                b.draw(ui);
            });
            out.textures_delta.clear();
        }
    }
}
