//! Пример данных игры для просмотра (И.13б).
//!
//! В игре значения `game.hero.hp`, `game.inventory.items` и другие кладёт сама игра. В
//! редакторе игры рядом нет, и без примера полоска здоровья пустая, сумка без ячеек, а
//! тексты с числами — с ошибкой «путь, которого игра не даёт». Здесь редактор сам находит
//! в тексте экрана пути к данным игры и списки `for … in …`, придумывает правдоподобные
//! значения и даёт их поменять в окне «Данные игры для просмотра». Значения проекта
//! хранятся в файле [`FILE`] рядом с проектом (в игру не попадают).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::*;

/// Файл примера в папке проекта.
pub(crate) const FILE: &str = ".primer-ekranov.ron";

/// Сколько элементов у нового списка.
const LIST_COUNT: usize = 6;
/// Больше элементов список в примере не держит.
const LIST_MAX: usize = 500;

/// Вид значения.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sort {
    Number,
    Flag,
    Text,
}

/// Значение примера.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Val {
    Number(f64),
    Flag(bool),
    Text(String),
}

impl Val {
    fn sort(&self) -> Sort {
        match self {
            Val::Number(_) => Sort::Number,
            Val::Flag(_) => Sort::Flag,
            Val::Text(_) => Sort::Text,
        }
    }

    /// Положить значение в экран; в тексте `#` — номер элемента списка (с 1).
    fn put(&self, screen: &mut UiScreen, path: &str, number: Option<usize>) {
        match self {
            Val::Number(v) => screen.set_number(path, *v),
            Val::Flag(v) => screen.set_flag(path, *v),
            Val::Text(t) => match number {
                // Цвет `#RRGGBB` — не номер элемента.
                Some(_) if super::quick::color_of(t).is_some() => screen.set_text(path, t),
                Some(n) => screen.set_text(path, &t.replace('#', &n.to_string())),
                None => screen.set_text(path, t),
            },
        }
    }
}

/// Список `for item in path`: сколько элементов и значения полей (одни на все элементы,
/// `#` в тексте — номер элемента).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ListVal {
    pub(crate) count: usize,
    #[serde(default)]
    pub(crate) fields: BTreeMap<String, Val>,
}

/// Что экран читает из игры: пути со значениями и списки с полями элементов. По порядку
/// первого появления в файле.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub(crate) values: Vec<(String, Sort)>,
    pub(crate) lists: Vec<(String, Vec<(String, Sort)>)>,
    /// Точки мира, за которыми идут блоки `.follow(путь)`: `story.say` — говорящий.
    pub(crate) points: Vec<String>,
}

impl Found {
    pub(crate) fn is_empty(&self) -> bool {
        self.values.is_empty() && self.lists.is_empty()
    }
}

/// Пример данных проекта (файл [`FILE`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Sample {
    #[serde(default)]
    pub(crate) values: BTreeMap<String, Val>,
    #[serde(default)]
    pub(crate) lists: BTreeMap<String, ListVal>,
}

impl Sample {
    /// Прочитать пример проекта (нет файла или он испорчен — пусто, значения придумаются).
    pub(crate) fn load(project: &Path) -> Self {
        std::fs::read_to_string(project.join(FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, project: &Path) -> Result<(), String> {
        let path = project.join(FILE);
        if self.values.is_empty() && self.lists.is_empty() {
            if path.exists() {
                std::fs::remove_file(&path).map_err(|e| format!("Пример не сохранён: {e}"))?;
            }
            return Ok(());
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(|e| format!("Пример не сохранён: {e}"))?;
        crate::editor::disk::write_soon(&path, text).map_err(|e| format!("Пример не сохранён: {e}"))
    }

    /// Значение пути: своё или придуманное.
    pub(crate) fn value(&self, found: &Found, path: &str, sort: Sort) -> Val {
        match self.values.get(path) {
            Some(v) => v.clone(),
            None => story_guess(path).unwrap_or_else(|| guess(path, sort, &found.values, false)),
        }
    }

    /// Число элементов списка: своё или [`LIST_COUNT`].
    pub(crate) fn count(&self, list: &str) -> usize {
        self.lists
            .get(list)
            .map(|l| l.count)
            .or_else(|| story_count(list))
            .unwrap_or(LIST_COUNT)
    }

    /// Значение поля элементов списка: своё или придуманное.
    pub(crate) fn field(
        &self,
        list: &str,
        field: &str,
        sort: Sort,
        fields: &[(String, Sort)],
    ) -> Val {
        match self.lists.get(list).and_then(|l| l.fields.get(field)) {
            Some(v) => v.clone(),
            None => story_guess(&format!("{list}.N.{field}"))
                .unwrap_or_else(|| guess(field, sort, fields, true)),
        }
    }

    /// Положить пример в экран. `all: false` — только пути, которых в экране ещё нет:
    /// новый экран получает всё, а то, что поменяли ползунком в «Симуляции», остаётся.
    pub(crate) fn apply(&self, found: &Found, screen: &mut UiScreen, all: bool) {
        // Точки `.follow`: в редакторе мира рядом нет — над серединой окна, чуть выше
        // центра, как голова персонажа в кадре (без точки блок не виден вовсе).
        if let Some(r) = screen.block_rect(&[]) {
            let at = [(r[0] + r[2]) * 0.5, r[1] + (r[3] - r[1]) * 0.45];
            for p in &found.points {
                screen.set_point(p, Some(at));
            }
        }
        for (path, sort) in &found.values {
            if all || screen.data().get(path).is_none() {
                self.value(found, path, *sort).put(screen, path, None);
            }
        }
        for (list, fields) in &found.lists {
            let count_path = format!("{list}.count");
            if !all && screen.data().get(&count_path).is_some() {
                continue;
            }
            let n = self.count(list).min(LIST_MAX);
            screen.set_count(list, n);
            for (field, sort) in fields {
                let v = self.field(list, field, *sort, fields);
                for i in 0..n {
                    v.put(screen, &format!("{list}.{i}.{field}"), Some(i + 1));
                }
            }
        }
    }
}

/// Пример разговора для экранов сюжета (МС.5): ключи `story.*` из
/// [`reyvec_story::bridge::KEYS`] получают значения, как в настоящем диалоге, — экран
/// «Сюжета» в редакторе выглядит живым, а не «Текст» и «12». Поля элементов списков —
/// путь с `N` (`story.choices.N.text`), `#` в тексте — номер элемента.
const STORY_SAMPLE: &[(&str, &str)] = &[
    ("story.role", "say"),
    ("story.say.who", "kuznec"),
    ("story.say.name", "Кузнец"),
    ("story.say.color", "#F5A54A"),
    (
        "story.say.text",
        "Меч будет готов к утру. Заходи на рассвете, и не опаздывай: горн ждать не любит.",
    ),
    ("story.say.mood", "spokoiny"),
    ("story.say.voice", ""),
    ("story.choices.N.text", "Вариант ответа #"),
    ("story.history.N.who", "kuznec"),
    ("story.history.N.name", "Кузнец"),
    ("story.history.N.text", "Реплика # из прошлого разговора."),
    ("story.heard.N.name", "Стражник"),
    ("story.heard.N.color", "#9FB8D8"),
    (
        "story.heard.N.text",
        "Слышал? Кузнец опять до ночи у горна.",
    ),
    ("story.quests.N.title", "Задание #"),
    (
        "story.quests.N.text",
        "Кузнец просил принести железо с рудника.",
    ),
    ("story.quests.N.status", "active"),
    ("story.problem", ""),
];

/// Да или нет у разговора: что идёт и ждёт игрока — «да», остальное — «нет».
const STORY_YES: &[&str] = &["story.talking", "story.say.waiting"];

/// Сколько элементов у списков разговора в примере.
fn story_count(list: &str) -> Option<usize> {
    match list {
        "story.choices" => Some(3),
        "story.history" => Some(5),
        "story.heard" => Some(2),
        "story.quests" => Some(2),
        _ => None,
    }
}

/// Вид ключа разговора по списку ключей сюжета.
fn story_sort(path: &str) -> Option<Sort> {
    use reyvec_story::bridge::{KEYS, Kind};
    let key = KEYS.iter().find(|k| k.path == path)?;
    Some(match key.kind {
        Kind::Text => Sort::Text,
        Kind::Flag => Sort::Flag,
        Kind::Number | Kind::Count => Sort::Number,
    })
}

/// Значение ключа разговора для примера; `None` — путь не из сюжета.
fn story_guess(path: &str) -> Option<Val> {
    if let Some((_, v)) = STORY_SAMPLE.iter().find(|(p, _)| *p == path) {
        return Some(Val::Text((*v).to_owned()));
    }
    match story_sort(path)? {
        Sort::Flag => Some(Val::Flag(STORY_YES.contains(&path))),
        Sort::Text => Some(Val::Text(String::new())),
        Sort::Number => None,
    }
}

/// Правдоподобное значение по имени: `hp_max` — 5 (здоровье сердцами), `hp` рядом с ним —
/// 3, другое `…_max` — 100, значение рядом с ним — 75, имя —
/// «Пример» (у элементов списка — «Пример #»).
fn guess(path: &str, sort: Sort, near: &[(String, Sort)], item: bool) -> Val {
    let last = path.rsplit('.').next().unwrap_or(path);
    match sort {
        Sort::Flag => Val::Flag(false),
        Sort::Text => {
            let word = match last {
                "name" | "title" => "Пример",
                "icon" => "images/icon.png",
                _ => "Текст",
            };
            Val::Text(if item {
                format!("{word} #")
            } else {
                word.to_owned()
            })
        }
        Sort::Number => {
            let max = format!("{path}_max");
            let v = if last == "hp_max" {
                5.0
            } else if last == "hp" && near.iter().any(|(p, _)| *p == max) {
                3.0
            } else if last.ends_with("max") {
                100.0
            } else if near.iter().any(|(p, _)| *p == max) {
                75.0
            } else if last.contains("count") || last.contains("amount") {
                3.0
            } else if last.contains("loading") || last.contains("progress") {
                0.6
            } else if last.contains("volume") {
                0.8
            } else if last.contains("scale") {
                1.0
            } else {
                12.0
            };
            Val::Number(v)
        }
    }
}

/// Последнее слово пути говорит, что это да или нет.
fn flag_name(last: &str) -> bool {
    last.starts_with("is_")
        || last.starts_with("has_")
        || matches!(
            last,
            "hurt"
                | "on"
                | "off"
                | "open"
                | "visible"
                | "enabled"
                | "music"
                | "dead"
                | "done"
                | "active"
                | "paused"
                | "shown"
                | "selected"
                | "locked"
        )
}

/// Последнее слово пути говорит, что это текст.
fn text_name(last: &str) -> bool {
    matches!(
        last,
        "name"
            | "title"
            | "text"
            | "label"
            | "icon"
            | "hint"
            | "state"
            | "status"
            | "place"
            | "quest"
            | "message"
            | "who"
            | "kind"
            | "description"
            | "image"
            | "tip"
    )
}

/// Слово файла со своим местом.
struct Word<'a> {
    text: &'a str,
    /// Байт сразу до слова и сразу после (без пробелов).
    before: &'a str,
    after: char,
}

/// Слова файла (буквы, цифры, `_` и `.`), без комментариев `//`.
fn words(src: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    for line in src.lines() {
        // Комментарий — `//` вне строки в кавычках.
        let mut in_str = false;
        let mut prev = '\0';
        let mut end = line.len();
        for (i, c) in line.char_indices() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            }
            if !in_str && c == '/' && prev == '/' {
                end = i - 1;
                break;
            }
            prev = c;
        }
        let code = &line[..end];
        let mut start = None;
        let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        for (i, c) in code.char_indices().chain([(code.len(), ' ')]) {
            match (start, is_word(c) && i < code.len()) {
                (None, true) => start = Some(i),
                (Some(s), false) => {
                    let text = code[s..i].trim_matches('.');
                    if !text.is_empty() {
                        let before = code[..s].trim_end();
                        let after = code[i..].trim_start().chars().next().unwrap_or(' ');
                        out.push(Word {
                            text,
                            before,
                            after,
                        });
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Вид значения по месту в файле и по имени.
fn sort_of(w: &Word<'_>, last: &str) -> Sort {
    let b = w.before;
    // `.toggle($путь)` и `.expand($путь)` переключают да/нет: с числом из примера окно в
    // «Симуляции» было открыто сразу и не закрывалось.
    let flag = ["Toggle($", ".toggle($", ".expand($"];
    let whole = ["when(", ".visible(", ".disabled("];
    if flag.iter().any(|f| b.ends_with(f))
        || b.ends_with('!')
        || (whole.iter().any(|f| b.ends_with(f)) && w.after == ')')
    {
        return Sort::Flag;
    }
    if ["Slider($", ".slide($", "Bar("]
        .iter()
        .any(|f| b.ends_with(f))
    {
        return Sort::Number;
    }
    if b.ends_with("TextField($") {
        return Sort::Text;
    }
    if flag_name(last) {
        Sort::Flag
    } else if text_name(last) {
        Sort::Text
    } else {
        Sort::Number
    }
}

/// Что экран читает из игры: пути `game.…`, `settings.…` и списки `for item in path`
/// с полями `item.…`.
pub(crate) fn find(src: &str) -> Found {
    let words = words(src);
    // Списки: `for имя in путь`.
    let mut lists: Vec<(String, String)> = Vec::new();
    for w in words.windows(4) {
        if w[0].text == "for" && w[2].text == "in" && reyvec_ui::data::is_path(w[3].text) {
            let path = w[3].text.to_owned();
            if !lists.iter().any(|(_, p)| *p == path) {
                lists.push((w[1].text.to_owned(), path));
            }
        }
    }
    let mut found = Found::default();
    for (_, path) in &lists {
        found.lists.push((path.clone(), Vec::new()));
    }
    for w in &words {
        let text = w.text;
        if w.before.ends_with(".follow(") && reyvec_ui::data::is_path(text) {
            if !found.points.iter().any(|p| p == text) {
                found.points.push(text.to_owned());
            }
            continue;
        }
        // Окно (`window.*`, Ад.2) экран знает сам — в примере его нет.
        if text.starts_with("window.") {
            continue;
        }
        if reyvec_ui::data::is_path(text) {
            // Сам список и его элементы задаёт список.
            if lists
                .iter()
                .any(|(_, l)| text == l || text.starts_with(&format!("{l}.")))
            {
                continue;
            }
            if !found.values.iter().any(|(p, _)| p == text) {
                let last = text.rsplit('.').next().unwrap_or(text);
                let sort = story_sort(text).unwrap_or_else(|| sort_of(w, last));
                found.values.push((text.to_owned(), sort));
            }
            continue;
        }
        // Поле элемента списка: `item.name`.
        // `item.index` и `item.number` — номер элемента, его подставляет сам экран.
        if let Some((item, field)) = text.split_once('.')
            && field != "index"
            && field != "number"
            && let Some(i) = lists.iter().position(|(n, _)| n == item)
        {
            let (list, fields) = &mut found.lists[i];
            if !fields.iter().any(|(f, _)| f == field) {
                let last = field.rsplit('.').next().unwrap_or(field);
                let sort =
                    story_sort(&format!("{list}.N.{field}")).unwrap_or_else(|| sort_of(w, last));
                fields.push((field.to_owned(), sort));
            }
        }
    }
    // Повтор без полей элемента — повтор по числу (`for heart in game.hero.hp_max`):
    // в примере это число, а не список.
    let (numbers, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut found.lists)
        .into_iter()
        .partition(|(_, fields)| fields.is_empty());
    found.lists = kept;
    for (path, _) in numbers {
        if !found.values.iter().any(|(p, _)| *p == path) {
            found.values.push((path, Sort::Number));
        }
    }
    found
}

/// Строка окна: путь коротко и поле значения. `true` — значение поменяли.
fn val_row(ui: &mut Ui, label: &str, v: &mut Val, hint: &str) -> (bool, bool) {
    ui.label(RichText::new(label).monospace())
        .on_hover_text(hint);
    let (changed, done) = match v {
        Val::Number(n) => {
            let r = ui.add(egui::DragValue::new(n).speed(0.5));
            (r.changed(), r.changed() && !r.dragged() || r.drag_stopped())
        }
        Val::Flag(f) => {
            let r = ui.checkbox(f, "");
            (r.changed(), r.changed())
        }
        Val::Text(t) => {
            let r = ui.add(crate::editor::widgets::line(t).desired_width(160.0));
            (r.changed(), r.changed())
        }
    };
    let mut sort = v.sort();
    let before = sort;
    crate::editor::widgets::combo(("sample-sort", label))
        .selected_text(match sort {
            Sort::Number => "число",
            Sort::Flag => "да/нет",
            Sort::Text => "текст",
        })
        .width(70.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut sort, Sort::Number, "число");
            ui.selectable_value(&mut sort, Sort::Flag, "да/нет");
            ui.selectable_value(&mut sort, Sort::Text, "текст");
        });
    ui.end_row();
    if sort != before {
        *v = match sort {
            Sort::Number => Val::Number(0.0),
            Sort::Flag => Val::Flag(false),
            Sort::Text => Val::Text(String::new()),
        };
        return (true, true);
    }
    (changed, done)
}

impl UiScreens {
    /// Значение данных игры в открытом экране (для тестов).
    #[cfg(test)]
    pub(crate) fn shown_value(&self, path: &str) -> Option<reyvec_ui::syntax::Value> {
        let screen = self.open.as_ref()?.screen.as_ref()?;
        screen.data().get(path).cloned()
    }

    /// Надпись выбранного блока, как её сейчас показывает холст (для тестов).
    #[cfg(test)]
    pub(crate) fn shown_text_of_chosen(&self) -> Option<String> {
        let open = self.open.as_ref()?;
        open.screen.as_ref()?.text_inside(open.selected.as_ref()?)
    }

    /// Что открытый экран читает из игры (считается заново, когда файл перечитали).
    pub(super) fn found(&mut self) -> Option<&Found> {
        let open = self.open.as_ref()?;
        let key = (open.id, open.key);
        if self.sample_found.as_ref().is_none_or(|(k, _)| *k != key) {
            self.sample_found = Some((key, find(&open.src)));
        }
        self.sample_found.as_ref().map(|(_, f)| f)
    }

    /// Положить пример в экран, который сейчас видно (и в экран-показ, пока тянут ручку).
    pub(super) fn feed_sample(&mut self) {
        let Some(found) = self.found().cloned() else {
            return;
        };
        let all = std::mem::take(&mut self.sample_dirty);
        if let Some(screen) = self.open.as_mut().and_then(|o| o.screen.as_mut()) {
            self.sample.apply(&found, screen, all);
        }
        if let Some((_, screen)) = self.preview.as_mut() {
            self.sample.apply(&found, screen, all);
        }
    }

    /// Окно «Данные игры для просмотра».
    pub(super) fn sample_window(&mut self, ctx: &egui::Context) {
        if !self.sample_open {
            return;
        }
        let found = self.found().cloned().unwrap_or_default();
        let mut open = true;
        let mut changed = false;
        let mut save = false;
        egui::Window::new("Данные игры для просмотра")
            .open(&mut open)
            .default_width(460.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "В игре эти значения даёт сама игра. Здесь — пример, чтобы экран \
                         выглядел как в игре. В игру пример не попадает.",
                    )
                    .color(MUTED),
                );
                ui.add_space(GAP_M);
                if found.is_empty() {
                    ui.label(
                        RichText::new("Этот экран не читает данных игры (game.…, settings.…, story.…)")
                            .color(MUTED),
                    );
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(520.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if !found.values.is_empty() {
                            egui::Grid::new("sample-values")
                                .num_columns(3)
                                .spacing([GAP_L, GAP_S])
                                .show(ui, |ui| {
                                    for (path, sort) in &found.values {
                                        let mut v = self.sample.value(&found, path, *sort);
                                        let hint = reyvec_story::bridge::KEYS
                                            .iter()
                                            .find(|k| k.path == path)
                                            .map_or(path.as_str(), |k| k.about);
                                        let (c, d) = val_row(ui, path, &mut v, hint);
                                        if c {
                                            self.sample.values.insert(path.clone(), v);
                                            changed = true;
                                        }
                                        save |= d;
                                    }
                                });
                        }
                        for (list, fields) in &found.lists {
                            ui.add_space(GAP_M);
                            ui.separator();
                            ui.label(RichText::new(format!("Список {list}")).strong());
                            egui::Grid::new(("sample-list", list.as_str()))
                                .num_columns(3)
                                .spacing([GAP_L, GAP_S])
                                .show(ui, |ui| {
                                    ui.label("Сколько элементов");
                                    let mut n = self.sample.count(list);
                                    let r = ui.add(egui::DragValue::new(&mut n).range(0..=LIST_MAX));
                                    ui.end_row();
                                    if r.changed() {
                                        self.sample.lists.entry(list.clone()).or_default().count = n;
                                        changed = true;
                                    }
                                    save |= r.changed() && !r.dragged() || r.drag_stopped();
                                    for (field, sort) in fields {
                                        let mut v = self.sample.field(list, field, *sort, fields);
                                        let (c, d) = val_row(
                                            ui,
                                            field,
                                            &mut v,
                                            "Одно значение на все элементы; # в тексте — номер элемента",
                                        );
                                        if c {
                                            let count = self.sample.count(list);
                                            let l = self.sample.lists.entry(list.clone()).or_default();
                                            l.count = count;
                                            l.fields.insert(field.clone(), v);
                                            changed = true;
                                        }
                                        save |= d;
                                    }
                                });
                        }
                    });
                ui.add_space(GAP_M);
                if ui
                    .button("Как в начале")
                    .on_hover_text("Забыть свои значения: редактор снова придумает их сам")
                    .clicked()
                {
                    for (path, _) in &found.values {
                        self.sample.values.remove(path);
                    }
                    for (list, _) in &found.lists {
                        self.sample.lists.remove(list);
                    }
                    changed = true;
                    save = true;
                }
            });
        if !open {
            self.sample_open = false;
        }
        if changed {
            self.sample_dirty = true;
        }
        if save
            && let Some(project) = self.project.clone()
            && let Err(e) = self.sample.save(&project)
        {
            self.said.push((BAD, e));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_game_paths_and_lists_in_screen_text() {
        let src = r#"
// game.hero.secret — в комментарии не считается
screen Hud {
    Text("\(game.hero.hp) / \(game.hero.hp_max)")
    Bar(game.hero.hp / game.hero.hp_max)
        .when(game.hero.hurt) { .fill(#FFB0A8) }
    Text(game.hero.name)
    Slider($settings.audio.volume)
    for item in game.inventory.items {
        Text(item.name)
        Text("\(item.count)").drag(item.index)
    }
}
"#;
        let f = find(src);
        let values: Vec<(&str, Sort)> = f.values.iter().map(|(p, s)| (p.as_str(), *s)).collect();
        assert_eq!(
            values,
            [
                ("game.hero.hp", Sort::Number),
                ("game.hero.hp_max", Sort::Number),
                ("game.hero.hurt", Sort::Flag),
                ("game.hero.name", Sort::Text),
                ("settings.audio.volume", Sort::Number),
            ]
        );
        assert_eq!(f.lists.len(), 1);
        assert_eq!(f.lists[0].0, "game.inventory.items");
        assert_eq!(
            f.lists[0].1,
            [
                ("name".to_owned(), Sort::Text),
                ("count".to_owned(), Sort::Number)
            ]
        );
    }

    #[test]
    fn guesses_look_like_a_game() {
        let f = find("screen A { Bar(game.hero.hp / game.hero.hp_max) }");
        let s = Sample::default();
        assert_eq!(
            s.value(&f, "game.hero.hp_max", Sort::Number),
            Val::Number(5.0)
        );
        assert_eq!(s.value(&f, "game.hero.hp", Sort::Number), Val::Number(3.0));
        let f = find("screen A { Bar(game.boss.mana / game.boss.mana_max) }");
        assert_eq!(
            s.value(&f, "game.boss.mana_max", Sort::Number),
            Val::Number(100.0)
        );
        assert_eq!(
            s.value(&f, "game.boss.mana", Sort::Number),
            Val::Number(75.0)
        );
        // Повтор по числу — число, а не список.
        let f = find(
            "screen A { for heart in game.hero.hp_max { Icon(\"ph:heart\").id(heart.number) } }",
        );
        assert!(f.lists.is_empty());
        assert_eq!(f.values, [("game.hero.hp_max".to_owned(), Sort::Number)]);
    }

    /// Стандартный экран разговора с полки движка в редакторе — с живым примером
    /// реплики, а не «Текст» и «12» (МС.5).
    #[test]
    fn story_screen_gets_a_dialog_sample() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/ui");
        let src = std::fs::read_to_string(dir.join("story.rui")).unwrap();
        let f = find(&src);
        let sort = |p: &str| f.values.iter().find(|(v, _)| v == p).map(|(_, s)| *s);
        assert_eq!(sort("story.say.waiting"), Some(Sort::Flag));
        assert_eq!(sort("story.skip"), Some(Sort::Flag));
        assert_eq!(sort("story.say.name"), Some(Sort::Text));
        let choices = f.lists.iter().find(|(l, _)| l == "story.choices").unwrap();
        assert!(
            choices.1.contains(&("seen".into(), Sort::Flag)),
            "{choices:?}"
        );
        let (mut say, ..) = load(&dir, "story.rui").expect("story.rui");
        let s = Sample::default();
        s.apply(&f, &mut say, true);
        say.draw([1920.0, 1080.0]);
        assert!(say.problem().is_none(), "{:?}", say.problem());
        use reyvec_ui::syntax::Value;
        let d = say.data();
        assert_eq!(d.get("story.say.name"), Some(&Value::Text("Кузнец".into())));
        assert_eq!(
            d.get("story.say.waiting"),
            Some(&Value::Name("true".into()))
        );
        assert_eq!(d.get("story.skip"), Some(&Value::Name("false".into())));
        assert_eq!(d.get("story.choices.count"), Some(&Value::Number(3.0)));
        assert_eq!(
            d.get("story.choices.1.text"),
            Some(&Value::Text("Вариант ответа 2".into()))
        );
        assert_eq!(
            d.get("story.choices.0.seen"),
            Some(&Value::Name("false".into()))
        );
        // Пузырь идёт за говорящим: в редакторе точка над серединой окна, и он виден.
        assert_eq!(f.points, ["story.say"]);
        assert!(say.show("Bubble"));
        say.draw([1920.0, 1080.0]);
        s.apply(&f, &mut say, false);
        let d = say.draw([1920.0, 1080.0]);
        assert!(!d.quads.is_empty(), "пузырь без точки пропал бы");
        let top = d.quads.iter().map(|q| q.rect[1]).fold(f32::MAX, f32::min);
        assert!((300.0..486.0).contains(&top), "пузырь над точкой: {top}");
        assert!(say.show("Say"));
        // Свои значения по-прежнему сильнее примера сюжета.
        let mut mine = Sample::default();
        mine.values
            .insert("story.say.name".into(), Val::Text("Мельник".into()));
        mine.apply(&f, &mut say, true);
        assert_eq!(
            say.data().get("story.say.name"),
            Some(&Value::Text("Мельник".into()))
        );
    }

    #[test]
    fn sample_fills_engine_screens_and_keeps_live_changes() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui");
        // HUD: здоровье и монеты без примера дают ошибку пути; с примером — нет.
        let (mut hud, ..) = load(&dir, "hud.rui").expect("hud.rui");
        let src = std::fs::read_to_string(dir.join("hud.rui")).unwrap();
        let f = find(&src);
        assert!(f.values.iter().any(|(p, _)| p == "game.hero.coins"));
        let mut s = Sample::default();
        s.apply(&f, &mut hud, false);
        hud.draw([1920.0, 1080.0]);
        assert!(hud.problem().is_none(), "{:?}", hud.problem());
        assert_eq!(
            hud.data().get("game.hero.hp"),
            Some(&reyvec_ui::syntax::Value::Number(3.0))
        );
        // Поменяли в «Симуляции» — пример без «all» не затирает.
        hud.set_number("game.hero.hp", 10.0);
        s.apply(&f, &mut hud, false);
        assert_eq!(
            hud.data().get("game.hero.hp"),
            Some(&reyvec_ui::syntax::Value::Number(10.0))
        );
        // Свои значения и списки; всё — перекладывает.
        s.values.insert("game.hero.hp".into(), Val::Number(30.0));
        s.apply(&f, &mut hud, true);
        assert_eq!(
            hud.data().get("game.hero.hp"),
            Some(&reyvec_ui::syntax::Value::Number(30.0))
        );
        // Сумка в demo.rui: список элементов с полями.
        let src = std::fs::read_to_string(dir.join("demo.rui")).unwrap();
        let f = find(&src);
        let (list, fields) = f
            .lists
            .iter()
            .find(|(l, _)| l == "game.inventory.items")
            .expect("сумка");
        assert!(!fields.is_empty());
        s.lists.insert(
            list.clone(),
            ListVal {
                count: 3,
                fields: fields
                    .iter()
                    .map(|(n, _)| (n.clone(), Val::Text("Вещь #".into())))
                    .collect(),
            },
        );
        let (mut demo, ..) = load(&dir, "demo.rui").expect("demo.rui");
        s.apply(&f, &mut demo, false);
        assert_eq!(
            demo.data().get("game.inventory.items.count"),
            Some(&reyvec_ui::syntax::Value::Number(3.0))
        );
        let (first, _) = &fields[0];
        assert_eq!(
            demo.data().get(&format!("game.inventory.items.2.{first}")),
            Some(&reyvec_ui::syntax::Value::Text("Вещь 3".into()))
        );
    }

    /// Шестерёнка → «Пример…»: окно со значениями; число поменяли — экран видит новое,
    /// файл примера записан в проект.
    #[test]
    fn sample_window_feeds_the_open_screen() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-sample-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/hud.rui"),
            "screen Hud {\n    Bar(game.hero.hp / game.hero.hp_max).size(300, 16)\n    \
             for item in game.bag {\n        Text(item.name)\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        bot.settle();
        let num = |v: f32| Some(reyvec_ui::syntax::Value::Number(v));
        assert_eq!(bot.ui.ui_screens().shown_value("game.hero.hp"), num(3.0));
        assert_eq!(bot.ui.ui_screens().shown_value("game.bag.count"), num(6.0));
        assert_eq!(
            bot.ui.ui_screens().shown_value("game.bag.5.name"),
            Some(reyvec_ui::syntax::Value::Text("Пример 6".into()))
        );
        bot.click("Настройки просмотра");
        bot.click("Пример…");
        bot.find("Данные игры для просмотра");
        let field = bot.numbers_right_of("game.hero.hp", 0)[0].clone();
        bot.set_number(&field, 20.0);
        bot.settle();
        assert_eq!(bot.ui.ui_screens().shown_value("game.hero.hp"), num(20.0));
        assert_eq!(
            Sample::load(&dir).values.get("game.hero.hp"),
            Some(&Val::Number(20.0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sample_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("reyvec-sample-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Sample::default();
        s.values.insert("game.hero.hp".into(), Val::Number(3.0));
        s.save(&dir).unwrap();
        assert_eq!(Sample::load(&dir), s);
        Sample::default().save(&dir).unwrap();
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
