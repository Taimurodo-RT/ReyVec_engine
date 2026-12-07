//! Полка прочитанных файлов для панели свойств (раунд 6, пункт 8, хвост): панель
//! рисуется каждый кадр, а файлы стилей, языков и тем меняются редко. Каждый кадр
//! спрашивается только время и размер файла; текст читается заново, когда они поменялись.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// Отметка версии файла: время правки и размер.
type Stamp = (Option<SystemTime>, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok(), m.len()))
}

/// Прочитанные файлы и то, что из них выведено.
/// Что-то, выведенное из файла, и версия файла, из которой выведено.
type Kept<T> = RefCell<HashMap<PathBuf, (Stamp, Rc<T>)>>;

#[derive(Default)]
pub(crate) struct Shelf {
    texts: Kept<str>,
    rules: Kept<Vec<super::styles::Rule>>,
    dirs: Kept<Vec<(String, PathBuf)>>,
}

impl Shelf {
    /// Текст файла; `None` — файла нет или он не читается.
    pub(crate) fn text(&self, path: &Path) -> Option<Rc<str>> {
        let Some(now) = stamp(path) else {
            self.texts.borrow_mut().remove(path);
            return None;
        };
        if let Some((s, t)) = self.texts.borrow().get(path)
            && *s == now
        {
            return Some(t.clone());
        }
        let t: Rc<str> = std::fs::read_to_string(path).ok()?.into();
        self.texts
            .borrow_mut()
            .insert(path.to_path_buf(), (now, t.clone()));
        Some(t)
    }

    /// Правила `style …` файла.
    pub(crate) fn rules(&self, path: &Path) -> Option<Rc<Vec<super::styles::Rule>>> {
        let now = stamp(path)?;
        if let Some((s, r)) = self.rules.borrow().get(path)
            && *s == now
        {
            return Some(r.clone());
        }
        let r = Rc::new(super::styles::rules(&self.text(path)?));
        self.rules
            .borrow_mut()
            .insert(path.to_path_buf(), (now, r.clone()));
        Some(r)
    }

    /// Файлы языков в `ui/lang` (главный первым); список перечитывается, когда в папке
    /// что-то появилось или пропало.
    pub(crate) fn langs(&self, ui_dir: &Path) -> Rc<Vec<(String, PathBuf)>> {
        let dir = ui_dir.join("lang");
        let Some(now) = stamp(&dir) else {
            return Rc::default();
        };
        if let Some((s, l)) = self.dirs.borrow().get(&dir)
            && *s == now
        {
            return l.clone();
        }
        let l = Rc::new(super::langs::lang_files(ui_dir));
        self.dirs.borrow_mut().insert(dir, (now, l.clone()));
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_rereads_only_changed_files() {
        let dir = std::env::temp_dir().join(format!("reyvec-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("lang")).unwrap();
        let f = dir.join("s.rui");
        std::fs::write(&f, "style Text { .font(20) }\n").unwrap();
        let shelf = Shelf::default();
        let a = shelf.text(&f).unwrap();
        assert!(Rc::ptr_eq(&a, &shelf.text(&f).unwrap()), "не перечитан");
        assert_eq!(shelf.rules(&f).unwrap().len(), 1);
        // Размер другой — перечитан, даже если время то же.
        std::fs::write(&f, "style Text { .font(20) }\nstyle Button { .font(30) }\n").unwrap();
        assert_eq!(shelf.rules(&f).unwrap().len(), 2);
        assert!(shelf.text(&f).unwrap().contains("Button"));
        std::fs::remove_file(&f).unwrap();
        assert!(shelf.text(&f).is_none());
        assert!(shelf.langs(&dir).is_empty());
        std::fs::write(
            dir.join("lang/ru.rlang"),
            "(name: \"Русский\", texts: {})\n",
        )
        .unwrap();
        // Время папки на некоторых дисках грубое: свежий список всё равно не пуст, если
        // время поменялось; иначе проверить нечего.
        let l = shelf.langs(&dir);
        if !l.is_empty() {
            assert_eq!(l[0].0, "ru");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Замер (раунд 6, хвост пункта 8; release: 1,17 → 0,49 мс с выбором): сколько стоит кадр с выбранным блоком против кадра без выбора.
    #[test]
    #[ignore]
    fn props_frame_cost() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-props-perf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        let copy = |from: &std::path::Path, to: &std::path::Path| {
            std::process::Command::new("cp")
                .arg("-r")
                .arg(from)
                .arg(to)
                .status()
                .unwrap();
        };
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        copy(&root, &dir.join("ui"));
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.ui.ui_screens_mut().open_file("demo.rui");
        bot.settle();
        let time = |bot: &mut Bot, sel: Option<Vec<usize>>| {
            bot.ui.ui_screens_mut().open.as_mut().unwrap().selected = sel;
            bot.settle();
            let t = std::time::Instant::now();
            for _ in 0..100 {
                bot.frame(vec![]);
            }
            t.elapsed().as_secs_f64() * 10.0
        };
        let none = time(&mut bot, None);
        let some = time(&mut bot, Some(vec![0, 0]));
        let mut change = 0.0;
        for i in 0..20 {
            let t = std::time::Instant::now();
            bot.ui.ui_screens_mut().open.as_mut().unwrap().selected = Some(vec![0, i % 3]);
            bot.frame(vec![]);
            change += t.elapsed().as_secs_f64() * 1000.0 / 20.0;
        }
        eprintln!(
            "кадр без выбора {none:.3} мс, с выбором {some:.3} мс, смена выбора {change:.3} мс"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "замер: cargo test --release -p reyvec-editor add_frame_cost -- --ignored --nocapture"]
    fn add_frame_cost() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-add-perf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::process::Command::new("cp")
            .arg("-r")
            .arg(&root)
            .arg(dir.join("ui"))
            .status()
            .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.ui.ui_screens_mut().open_file("demo.rui");
        bot.settle();
        bot.ui.ui_screens_mut().open.as_mut().unwrap().selected = Some(vec![0]);
        bot.settle();
        for round in 0..3 {
            let t = std::time::Instant::now();
            let place = {
                let s = bot.ui.ui_screens_mut();
                let o = s.open.as_ref().unwrap();
                super::super::edit::default_place(o.screen.as_ref().unwrap(), o.selected.as_deref())
                    .unwrap()
            };
            bot.ui.ui_screens_mut().run(vec![super::super::Op::Insert(
                place,
                "Button(\"Кнопка\") { }".into(),
            )]);
            let run = t.elapsed().as_secs_f64() * 1000.0;
            let mut frames = Vec::new();
            for _ in 0..6 {
                let t = std::time::Instant::now();
                bot.frame(vec![]);
                frames.push(format!("{:.1}", t.elapsed().as_secs_f64() * 1000.0));
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            eprintln!(
                "вставка {round}: run {run:.2} мс, кадры после: {}",
                frames.join(" ")
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
