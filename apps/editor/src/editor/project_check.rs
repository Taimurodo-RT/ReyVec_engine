//! «Проверить проект»: все проверки разных редакторов разом, по всему проекту.
//!
//! Каждый редактор проверяет своё, пока его файл открыт. Здесь — сразу всё: уровни 2D и
//! 3D разбираются, модели форм тоже, скрипты Luau переводятся в байт-код (без запуска),
//! экраны интерфейса собираются, сюжет и таблицы данных проверяются, ссылки на файлы в
//! сценах, моделях и таблицах ведут к существующим файлам, экраны лежат в `ui/`.

use std::path::{Path, PathBuf};

use reyvec_ui::UiScreen;

/// Одна найденная проблема.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Finding {
    /// Ошибка (не заработает) или предупреждение (похоже, задумано не так).
    pub warning: bool,
    /// Раздел: «Уровни», «Модели», «Скрипты», «Экраны», «Сюжет», «Данные», «Прохождение»,
    /// «Ссылки», «Версии».
    pub area: &'static str,
    /// Файл (путь от папки проекта, через «/») и, если известна, строка.
    pub file: String,
    pub text: String,
    /// Куда ведёт щелчок: файл и, если известна, строка (К.4б).
    pub link: Option<Link>,
}

use super::link::Link;

fn rel(project: &Path, p: &Path) -> String {
    p.strip_prefix(project)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Файлы с окончанием `ext` в папке и вложенных (без скрытых), по пути.
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    fn walk(dir: &Path, ext: &str, depth: usize, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.filter_map(|e| e.ok()) {
            let p = e.path();
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if p.is_dir() {
                if depth < 10 {
                    walk(&p, ext, depth + 1, out);
                }
            } else if p.to_string_lossy().to_lowercase().ends_with(ext) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, ext, 0, &mut out);
    out.sort();
    out
}

/// Проверить весь проект.
pub(crate) fn check(project: &Path) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut add = |warning, area, file: String, text: String, link: Option<Link>| {
        out.push(Finding {
            warning,
            area,
            file,
            text,
            link,
        });
    };

    // Уровни: сцены 2D и 3D.
    for level in super::files::list_levels(&project.join("scenes")) {
        let p = level.path.clone();
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        let err = if level.three_d {
            reyvec_space::space_file::SpaceScene::parse_in(&text, p.parent()).err()
        } else {
            reyvec_scene::SceneFile::parse_in(&text, p.parent())
                .err()
                .map(|e| e.to_string())
        };
        if let Some(e) = err {
            add(false, "Уровни", rel(project, &p), e, Some(Link::file(p)));
        }
    }

    // Модели форм.
    for root in ["scenes", "assets"] {
        let roots = project.join(root);
        let models = files(&roots, super::ext::MODEL)
            .into_iter()
            .chain(files(&roots, super::ext::OLD_MODEL));
        for p in models {
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            if let Err(e) = reyvec_sdf::shape_model::ModelFile::parse(&text) {
                add(false, "Модели", rel(project, &p), e, Some(Link::file(p)));
            }
        }
    }

    // Скрипты: перевод в байт-код без запуска.
    let lua = mlua::Lua::new();
    for root in ["scenes", "assets", "ui"] {
        for p in files(&project.join(root), ".luau") {
            let Ok(text) = std::fs::read_to_string(&p) else {
                continue;
            };
            let name = super::project_files::file_name(&p);
            let problem = if root == "ui" {
                super::luau_text::check_screen(&lua, &name, &text)
            } else {
                super::luau_text::check(&lua, &name, &text)
            };
            if let Some(problem) = problem {
                let (file, link) = match problem.line {
                    0 => (rel(project, &p), Link::file(p)),
                    n => (format!("{}:{n}", rel(project, &p)), Link::line(p, n)),
                };
                add(false, "Скрипты", file, problem.text, Some(link));
            }
        }
    }

    // Экраны интерфейса: собираются ли, и лежат ли в ui/.
    let (inside, outside) = super::ui_screens::screen_files(project);
    for r in inside {
        let p = project.join(&r);
        let (Some(dir), Some(file)) = (p.parent(), p.file_name()) else {
            continue;
        };
        if let Err(e) = UiScreen::load(dir, &file.to_string_lossy()) {
            add(
                false,
                "Экраны",
                rel(project, &p),
                e.to_string(),
                Some(Link::file(p.clone())),
            );
        }
    }
    for r in outside {
        add(
            true,
            "Экраны",
            rel(project, &project.join(&r)),
            "экран вне папки ui/: игра его не видит («Интерфейс» → «Открыть» → «Перенести в ui/»)"
                .into(),
            Some(Link::file(project.join(&r))),
        );
    }

    // Сюжет и данные — их собственные проверки.
    let story_dir = project.join("story");
    if story_dir.is_dir() {
        let (mut story, mut problems) = reyvec_story::Story::load_dir(&story_dir);
        problems.extend(reyvec_story::check::check(&mut story));
        for p in problems {
            add(
                p.warning,
                "Сюжет",
                format!("story/{} · {}", p.file, p.place),
                p.text,
                Some(Link::file(story_dir.join(&p.file))),
            );
        }
    }
    let data_dir = project.join("data");
    if data_dir.is_dir() {
        let (data, mut problems) = reyvec_data::Data::load_dir(&data_dir);
        problems.extend(data.check());
        for p in problems {
            add(
                p.warning,
                "Данные",
                format!("data/{} · {}", p.file, p.place),
                p.text,
                Some(Link::file(data_dir.join(&p.file))),
            );
        }
    }

    // Прохождение (Жн.21): дойти ли до каждого уровня и до финиша, чего ждут проходы,
    // дойти ли по полу до «Мест», есть ли записанные прохождения.
    for n in reyvec_scene::passage::check(project) {
        let file = if n.file.is_empty() {
            "project.ron".to_owned()
        } else {
            n.file
        };
        let link = Link::file(project.join(&file));
        add(n.warning, "Прохождение", file, n.text, Some(link));
    }

    // Ссылки на файлы, которых нет.
    for (p, line, s) in super::project_files::broken_refs(project) {
        add(
            false,
            "Ссылки",
            format!("{}:{line}", rel(project, &p)),
            format!("ссылка на «{s}», а такого файла нет"),
            Some(Link::line(p, line)),
        );
    }
    // Файлы из более нового редактора (К.5а).
    for (p, text) in super::versions::newer(project) {
        add(false, "Версии", rel(project, &p), text, Some(Link::file(p)));
    }
    out.sort_by_key(|f| f.warning);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Пример движка чистый, а сломанная копия показывает каждую поломку своим разделом.
    #[test]
    fn example_is_clean_and_breakage_is_found() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let found = check(&root);
        let errors: Vec<_> = found.iter().filter(|f| !f.warning).collect();
        assert!(errors.is_empty(), "в примере ошибки: {errors:#?}");

        let dir = std::env::temp_dir().join(format!("reyvec-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["scenes/scripts", "ui", "other"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(
            dir.join("scenes/a.ron"),
            "(format: \"reyvec-scene\", version: 1, nodes: [(name: \"x\", script: \"scripts/нет.luau\")])",
        )
        .unwrap();
        std::fs::write(
            dir.join("scenes/b.ron"),
            "(format: \"reyvec-scene\", version: 1, nodes: [",
        )
        .unwrap();
        std::fs::write(
            dir.join("scenes/scripts/s.luau"),
            "function update(me, hero, dt)\n  if x then\n",
        )
        .unwrap();
        std::fs::write(dir.join("ui/bad.rui"), "screen Bad {\n    Nope(\n}\n").unwrap();
        std::fs::write(dir.join("other/out.rui"), "screen Out {\n}\n").unwrap();
        let found = check(&dir);
        let areas = |a: &str| found.iter().filter(|f| f.area == a).count();
        assert_eq!(areas("Уровни"), 1, "{found:#?}");
        assert_eq!(areas("Скрипты"), 1, "{found:#?}");
        assert_eq!(areas("Ссылки"), 1, "{found:#?}");
        assert_eq!(
            found
                .iter()
                .filter(|f| f.area == "Экраны" && !f.warning)
                .count(),
            1,
            "{found:#?}"
        );
        assert!(
            found
                .iter()
                .any(|f| f.area == "Экраны" && f.warning && f.file == "other/out.rui")
        );
        assert!(found.iter().all(|f| f.link.is_some()));
        // Битая ссылка ведёт прямо на строку, ошибка скрипта — тоже.
        let at = |a: &str| found.iter().find(|f| f.area == a).unwrap().link.clone();
        assert_eq!(at("Ссылки"), Some(Link::line(dir.join("scenes/a.ron"), 1)));
        assert!(matches!(
            at("Скрипты").unwrap().at,
            super::super::link::At::Line(_)
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Жн.21: у демо раздел «Прохождение» видит запертую кладовую ходов.
    #[test]
    fn demo_shows_the_passage_checks() {
        let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo");
        let found = check(&demo);
        assert!(
            found
                .iter()
                .any(|f| f.area == "Прохождение" && f.text.contains("klyuch_hody")),
            "{found:#?}"
        );
    }
}
