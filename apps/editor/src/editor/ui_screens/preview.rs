//! Экран `.rui` для других вкладок (МС.5 «Как в игре», просьба «Сюжета»): реплика в
//! «Тесте» рисуется настоящим экраном своей роли с ключами `story.*` от проигрывателя.
//! Рисует движок, как экран «Интерфейса»: вкладка отдаёт слой [`Preview::layer`]
//! оболочке (`EditorUi::ui_layer`), та кладёт его под egui в свой прямоугольник.

use super::*;
use reyvec_ui::syntax::Value;
use std::time::SystemTime;

/// Какой экран файла показать.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// Экран с ролью `.role(…)`: `say`, `choice`, `bubble`…
    Role(String),
    /// Экран по имени.
    Screen(String),
    /// Первый экран файла (экран в мире, монитор на уровне: так его показывает игра).
    First,
}

/// Экран `.rui` с данными, готовый к рисованию движком.
pub(crate) struct Preview {
    ui_dir: PathBuf,
    file: Option<PathBuf>,
    source: Option<Source>,
    /// Когда файл менялся при последней загрузке: поправили — грузится заново.
    stamp: Option<SystemTime>,
    screen: Option<UiScreen>,
    problem: Option<String>,
    data: Vec<(String, Value)>,
}

/// Экраны сюжета с полки движка: их берёт игра, если в проекте нет `ui/story.rui`.
const SHELF_STORY: &str = include_str!("../../../../../engine-content/ui/story.rui");

impl Preview {
    /// Показ для проекта с папкой интерфейса `ui_dir` (`<проект>/ui`).
    pub(crate) fn new(ui_dir: impl Into<PathBuf>) -> Self {
        Self {
            ui_dir: ui_dir.into(),
            file: None,
            source: None,
            stamp: None,
            screen: None,
            problem: None,
            data: Vec::new(),
        }
    }

    /// Что показывать. `file` — путь к `.rui`; без него — `ui/story.rui` проекта, а нет
    /// его — экраны сюжета с полки движка.
    pub(crate) fn set_source(&mut self, source: Source, file: Option<&Path>) {
        let file = file.map(Path::to_path_buf);
        if self.source.as_ref() != Some(&source) || self.file != file {
            self.source = Some(source);
            self.file = file;
            self.screen = None;
        }
    }

    /// Данные экрана: пары «ключ — значение» (`story.say.text` → текст). Числа, тексты
    /// и да/нет; остальное — текстом.
    pub(crate) fn set_data(&mut self, data: &[(String, Value)]) {
        if self.data == data {
            return;
        }
        self.data = data.to_vec();
        if let Some(s) = &mut self.screen {
            put(s, &self.data);
        }
    }

    /// Почему экрана нет или что в нём не так: текст для вкладки.
    pub(crate) fn problem(&self) -> Option<String> {
        self.problem.clone().or_else(|| {
            self.screen
                .as_ref()
                .and_then(|s| s.problem().map(|e| e.to_string()))
        })
    }

    /// Экран, разложенный под `size` пикселей, для движка; `None` — показать нечего.
    pub(crate) fn layer(&mut self, size: [f32; 2]) -> Option<Layer<'_>> {
        self.refresh();
        let screen = self.screen.as_mut()?;
        let (draw, atlas) = screen.draw_with_atlas(size);
        let key = atlas.stamp();
        Some((draw, atlas, key))
    }

    /// Экран печатает реплику по буквам (МС.6): в файле есть ключ `story.say.shown`.
    pub(crate) fn types_letters(&self) -> bool {
        const KEY: &str = "story.say.shown";
        match self.path() {
            Some(p) => std::fs::read_to_string(p).is_ok_and(|t| t.contains(KEY)),
            None => SHELF_STORY.contains(KEY),
        }
    }

    /// Файл, который читается сейчас: свой, `ui/story.rui` проекта или `None` — полка.
    fn path(&self) -> Option<PathBuf> {
        self.file.clone().or_else(|| {
            let own = self.ui_dir.join("story.rui");
            own.is_file().then_some(own)
        })
    }

    /// Загружает экран заново, если его нет или файл поменялся.
    fn refresh(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let path = self.path();
        let stamp = path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
        if self.screen.is_some() && stamp == self.stamp {
            return;
        }
        self.stamp = stamp;
        self.screen = None;
        let loaded = match &path {
            Some(p) => match (p.parent(), p.file_name()) {
                (Some(dir), Some(name)) => load(dir, &name.to_string_lossy()).map(|(s, ..)| s),
                _ => Err(format!("{}: не файл", p.display())),
            },
            None => UiScreen::load_text(&self.ui_dir, "story.rui", SHELF_STORY)
                .map_err(|e| e.to_string()),
        };
        let mut screen = match loaded {
            Ok(s) => s,
            Err(e) => {
                self.problem = Some(e);
                return;
            }
        };
        let name = match &source {
            Source::Role(r) => screen.screen_with_role(r).map(str::to_owned),
            Source::Screen(n) => Some(n.clone()),
            Source::First => None,
        };
        let shown = source == Source::First || name.as_deref().is_some_and(|n| screen.show(n));
        if !shown {
            self.problem = Some(match &source {
                Source::Role(r) => format!("в файле нет экрана с ролью {r}"),
                Source::Screen(n) => format!("в файле нет экрана {n}"),
                Source::First => unreachable!("первый экран показан всегда"),
            });
            return;
        }
        put(&mut screen, &self.data);
        self.problem = None;
        self.screen = Some(screen);
    }
}

/// Кладёт данные в экран.
fn put(screen: &mut UiScreen, data: &[(String, Value)]) {
    for (k, v) in data {
        match v {
            Value::Number(n) => screen.set_number(k, f64::from(*n)),
            Value::Text(t) => screen.set_text(k, t),
            Value::Name(n) if n == "true" || n == "false" => screen.set_flag(k, n == "true"),
            other => screen.set_text(k, &reyvec_ui::data::show(other)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Без своего `ui/story.rui` реплика рисуется экраном полки с ролью say, свой файл
    /// главнее, его правка видна без перезапуска.
    #[test]
    fn preview_draws_the_say_screen_with_story_keys() {
        let dir = std::env::temp_dir().join(format!("reyvec-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Preview::new(&dir);
        assert!(
            p.layer([1920.0, 1080.0]).is_none(),
            "без источника показа нет"
        );
        p.set_source(Source::Role("say".into()), None);
        p.set_data(&[
            ("story.talking".into(), Value::Name("true".into())),
            ("story.say.name".into(), Value::Text("Кузнец".into())),
            (
                "story.say.text".into(),
                Value::Text("Подковы готовы.".into()),
            ),
        ]);
        let quads = p.layer([1920.0, 1080.0]).map(|(d, ..)| d.quads.len());
        assert!(quads.is_some_and(|n| n > 0), "{:?}", p.problem());
        // Свой файл проекта главнее полки.
        std::fs::write(
            dir.join("story.rui"),
            "screen Mine { Text(\"\\(story.say.text)\") }.role(say)\n",
        )
        .unwrap();
        p.set_source(Source::Role("say".into()), None);
        p.screen = None;
        assert!(p.layer([1920.0, 1080.0]).is_some());
        assert_eq!(p.screen.as_ref().unwrap().current(), "Mine");
        p.set_source(Source::Role("phone".into()), None);
        assert!(p.layer([1920.0, 1080.0]).is_none());
        assert!(p.problem().unwrap().contains("ролью phone"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
