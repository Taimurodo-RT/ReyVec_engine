//! Проигрыватель диалога в «Сюжете» (Сю.4): разговор как в игре — реплики, варианты ответа,
//! «Дальше». Рядом — мир: значения в начале (их можно задать перед прогоном) и что
//! поменялось по ходу разговора, задания. Скрипты (`Выполнить`) и события игры здесь не
//! выполняются, только записываются в ленту.
//!
//! Прогон задания целиком (Сю.20): после конца разговора можно продолжить другим, мир
//! не сбрасывается — так проходится цепочка разговоров задания. Мир в любой момент можно
//! сохранить под именем («после руды») и потом начать с него. Сохранённые миры лежат в
//! `story/sostoyaniya.ron` — его читает только редактор.

use std::collections::BTreeMap;
use std::path::Path;

use egui::{Color32, Frame, Margin, RichText, Ui, vec2};
use reyvec_story::bridge::Stage;
use reyvec_story::{Generated, Node, QuestState, State, Status, Step, Story, Talk, Value};

use super::story_ui::{args_text, caption, lang_name, muted, parse_hex, value_edit, value_text};
use super::theme::*;

/// Запись ленты разговора.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Entry {
    /// Реплика: имя, цвет, текст, кто и в каком настроении (для портрета).
    Line(String, Color32, String, Face),
    /// Выбор игрока.
    Pick(String),
    /// Что случилось в мире или в игре (переменная, задание, событие, скрипт, пауза).
    Note(String),
    /// Прогон продолжился другим разговором (его заголовок).
    Next(String),
    /// Ошибка в данных диалога.
    Error(String),
    End,
}

/// Чей портрет у реплики (Сю.17).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Face {
    pub who: String,
    pub mood: Option<String>,
}

/// Картинка портрета: персонаж и настроение → текстура (нет картинок — `None`).
pub(crate) type Faces<'a> =
    dyn FnMut(&egui::Context, &str, Option<&str>) -> Option<egui::TextureId> + 'a;

/// Картинка проекта по пути от корня (фон сцены, Сю.24).
pub(crate) type Pictures<'a> = dyn FnMut(&egui::Context, &str) -> Option<egui::TextureId> + 'a;

/// Кадр сцены в «Тесте»: самая большая ширина.
const SHOT_W: f32 = 560.0;

/// Портрет у реплики в ленте.
const FACE: f32 = 44.0;

/// Файл сохранённых миров в папке `story/`.
pub(crate) const WORLDS_FILE: &str = "sostoyaniya.ron";

/// Сохранённые миры: имя → мир в виде сохранения сюжета (`Story::save`). Текстом, чтобы
/// при чтении `Story::restore` подогнал мир под нынешний сюжет (новые переменные и
/// задания — из начала игры, исчезнувшие выбрасываются).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Worlds(pub BTreeMap<String, String>);

impl Worlds {
    pub(crate) fn load(story: &Path) -> Self {
        std::fs::read_to_string(story.join(WORLDS_FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self, story: &Path) -> std::io::Result<()> {
        let path = story.join(WORLDS_FILE);
        if self.0.is_empty() {
            if path.exists() {
                std::fs::remove_file(path)?;
            }
            return Ok(());
        }
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(std::io::Error::other)?;
        crate::editor::disk::write(
            path,
            format!(
                "// Сохранённые миры для прогона в «Сюжете»: читает только редактор.\n{text}\n"
            ),
        )
    }
}

/// Диалоги, которые сейчас касаются взятых заданий: двигают их событием `quest.*` (кроме
/// `quest.start`: задание уже взято) или проверяют в развилке. Первыми в списке
/// «продолжить».
pub(crate) fn related_dialogs(story: &Story, state: &State) -> Vec<String> {
    let active: Vec<&str> = state
        .quests
        .iter()
        .filter(|(_, q)| q.status == Status::Active)
        .map(|(id, _)| id.as_str())
        .collect();
    if active.is_empty() {
        return Vec::new();
    }
    let mentions = |n: &Node| match n {
        Node::Event { name, args, .. } => {
            name.starts_with("quest.")
                && name != "quest.start"
                && args
                    .iter()
                    .any(|a| matches!(a, Value::Text(t) if active.contains(&t.as_str())))
        }
        Node::Check { when, .. } => active.iter().any(|q| when.contains(q)),
        _ => false,
    };
    story
        .dialogs
        .iter()
        .filter(|(_, d)| d.nodes.iter().any(mentions))
        .map(|(id, _)| id.clone())
        .collect()
}

/// Состояние проигрывателя.
#[derive(Default)]
pub(crate) struct Player {
    /// Диалог, с которого начат прогон.
    pub(crate) dialog: String,
    talk: Option<Talk>,
    /// Мир сейчас.
    pub(crate) state: State,
    /// Мир в начале прогона (значения можно поменять до «Начать»).
    start: Option<State>,
    pub(crate) log: Vec<Entry>,
    /// Показанные варианты: текст и «уже выбирался».
    choices: Vec<(String, bool)>,
    /// Реплика без вариантов: ждём «Дальше».
    next: bool,
    runs: u64,
    /// Сохранённые миры (Сю.20).
    pub(crate) worlds: Worlds,
    /// Поле имени для «Сохранить мир».
    world_name: String,
    /// Выбранный в «Продолжить» диалог.
    then: String,
    /// Сколько разговоров в прогоне (больше одного — цепочка).
    chain: usize,
    /// Концовки, до которых дошли в прогонах с запуска редактора (Сю.25).
    reached: std::collections::BTreeSet<String>,
    /// Что разговор показывает экранам игры (ключи `story.*`): для «Как в игре» (МС.5).
    stage: Stage,
}

impl Player {
    /// Идёт ли разговор (есть что нажимать).
    pub(crate) fn active(&self) -> bool {
        self.talk.as_ref().is_some_and(|t| !t.ended())
    }

    /// Где сейчас разговор: (диалог, карточка) — для подсветки на схеме.
    pub(crate) fn at(&self) -> Option<(&str, &str)> {
        let t = self.talk.as_ref().filter(|_| self.active())?;
        Some((t.dialog.as_str(), t.node.as_str()))
    }

    /// Мир в начале: из сюжета, плюс переменные, добавленные с прошлого раза.
    fn start_state(&mut self, story: &Story) -> &mut State {
        let fresh = story.new_state();
        let s = self.start.get_or_insert_with(|| fresh.clone());
        for (k, v) in &fresh.vars {
            s.vars.entry(k.clone()).or_insert_with(|| v.clone());
        }
        s.vars.retain(|k, _| fresh.vars.contains_key(k));
        for (k, q) in fresh.quests {
            s.quests.entry(k).or_insert(q);
        }
        s
    }

    /// Начать диалог заново с мира «в начале».
    pub(crate) fn start(&mut self, story: &mut Story, dialog: &str) {
        let mut state = self.start_state(story).clone();
        self.runs += 1;
        // Каждый прогон — своё зерно, чтобы «наугад» и «процент» шли по-разному.
        state.seed = self.runs;
        self.state = state;
        self.dialog = dialog.to_string();
        self.log.clear();
        self.choices.clear();
        self.next = false;
        self.chain = 1;
        self.then.clear();
        self.stage.clear();
        match story.talk(dialog) {
            Ok(t) => {
                self.talk = Some(t);
                self.advance(story);
            }
            Err(e) => {
                self.talk = None;
                self.log.push(Entry::Error(e));
            }
        }
    }

    /// Начать «как будто игрок дошёл» (Сю.32): мир «в начале», потом без игрока сцены
    /// `before` по порядку, потом путь по диалогу до карточки `node`. Что подогнано —
    /// строками в ленте.
    pub(crate) fn start_at(
        &mut self,
        story: &mut Story,
        dialog: &str,
        before: &[String],
        node: Option<&str>,
    ) {
        let mut state = self.start_state(story).clone();
        self.runs += 1;
        state.seed = self.runs;
        self.dialog = dialog.to_string();
        self.log.clear();
        self.choices.clear();
        self.next = false;
        self.chain = 1;
        self.stage.clear();
        for d in before {
            let title = story
                .dialogs
                .get(d)
                .map_or_else(|| d.clone(), |x| x.title.clone());
            story.overhear(&mut state, d);
            self.log.push(Entry::Note(format!(
                "Сыграна раньше: «{title}» (ответы — первые видимые)"
            )));
        }
        let talk = match node {
            Some(n) => story.walk_to(&mut state, dialog, n).map(|(talk, notes)| {
                for note in notes {
                    self.log.push(Entry::Note(format!("Подогнано: {note}")));
                }
                self.log
                    .push(Entry::Note(format!("Начало с карточки #{n}")));
                talk
            }),
            None => story.talk(dialog),
        };
        self.state = state;
        match talk {
            Ok(t) => {
                self.talk = Some(t);
                self.advance(story);
            }
            Err(e) => {
                self.talk = None;
                self.log.push(Entry::Error(e));
            }
        }
    }

    /// Продолжить прогон другим разговором (Сю.20): мир остаётся каким был к концу
    /// прошлого, лента — тоже, с чертой между разговорами.
    pub(crate) fn continue_with(&mut self, story: &mut Story, dialog: &str) {
        if self.active() {
            return;
        }
        let title = story
            .dialogs
            .get(dialog)
            .map_or_else(|| dialog.to_string(), |d| d.title.clone());
        self.log.push(Entry::Next(title));
        // Следующий раз «Продолжить» снова предложит лучший по списку.
        self.then.clear();
        self.choices.clear();
        self.next = false;
        self.chain += 1;
        match story.talk(dialog) {
            Ok(t) => {
                self.talk = Some(t);
                self.advance(story);
            }
            Err(e) => {
                self.talk = None;
                self.log.push(Entry::Error(e));
            }
        }
    }

    /// Сохранить мир «сейчас» под именем (то же имя — заменить). Пустое имя — ничего.
    pub(crate) fn keep_world(&mut self, story: &Story, name: &str) -> bool {
        let name = name.trim();
        if name.is_empty() || self.talk.is_none() {
            return false;
        }
        let Ok(text) = story.save(&self.state) else {
            return false;
        };
        self.worlds.0.insert(name.to_string(), text);
        true
    }

    /// Взять сохранённый мир как «мир в начале». `false` — нет такого или не читается.
    pub(crate) fn use_world(&mut self, story: &Story, name: &str) -> bool {
        let Some(text) = self.worlds.0.get(name) else {
            return false;
        };
        let Ok(mut state) = story.restore(text) else {
            return false;
        };
        if let Some(s) = &self.start {
            state.lang = s.lang.clone();
        }
        self.start = Some(state);
        true
    }

    /// Нажат вариант `i`.
    pub(crate) fn choose(&mut self, story: &mut Story, i: usize) {
        let Some(talk) = &mut self.talk else { return };
        let Some((text, _)) = self.choices.get(i).cloned() else {
            return;
        };
        if talk.choose(i, &mut self.state) {
            self.stage.choose(i);
            self.log.push(Entry::Pick(text));
            self.choices.clear();
            self.advance(story);
        }
    }

    /// Нажато «Дальше».
    pub(crate) fn go_on(&mut self, story: &mut Story) {
        // Реплика экрана игры ещё печатается («Как в игре»): «Дальше» допечатывает её.
        if self.stage.typing() {
            self.stage.finish_typing();
            return;
        }
        // Печать стоит на `{w}` (ТК.6): «Дальше» печатает дальше.
        if self.stage.go_on() {
            return;
        }
        if self.next {
            self.next = false;
            self.stage.next();
            self.advance(story);
        }
    }

    /// Ведёт разговор до реплики или конца; всё, что случилось по пути, — в ленту.
    fn advance(&mut self, story: &mut Story) {
        let Some(talk) = &mut self.talk else { return };
        // Защита от диалога из одних событий по кругу.
        for _ in 0..1000 {
            let before = self.state.clone();
            let step = story.step(talk, &mut self.state);
            self.stage.set_shot(talk.shot.as_ref());
            self.log.extend(world_notes(story, &before, &self.state));
            self.reached.extend(self.state.endings.iter().cloned());
            match step {
                Step::Line(s) => {
                    self.stage.show(&s);
                    let color = parse_hex(&s.color).unwrap_or(TEXT);
                    let face = Face {
                        who: s.who.clone(),
                        mood: s.settings.mood.clone(),
                    };
                    let name = if s.name.is_empty() { s.who } else { s.name };
                    self.log.push(Entry::Line(name, color, s.text, face));
                    match &s.generated {
                        Some(Generated::Model(m)) => self
                            .log
                            .push(Entry::Note(format!("Реплику написала модель «{m}»"))),
                        Some(Generated::Fallback(None)) => self.log.push(Entry::Note(
                            "Живая реплика: модель не подключена, звучит запасной текст".into(),
                        )),
                        Some(Generated::Fallback(Some(e))) => self.log.push(Entry::Note(format!(
                            "Живая реплика: {e} — звучит запасной текст"
                        ))),
                        None => {}
                    }
                    if s.choices.is_empty() {
                        self.next = true;
                    } else {
                        self.choices = s.choices.into_iter().map(|c| (c.text, c.seen)).collect();
                    }
                    return;
                }
                Step::Event { name, args } => self.log.push(Entry::Note(format!(
                    "Событие для игры: {name}({})",
                    args_text(&args)
                ))),
                Step::Run { func, args } => self.log.push(Entry::Note(format!(
                    "Скрипт: {func}({}) — в проигрывателе не запускается",
                    args_text(&args)
                ))),
                Step::Wait { seconds } => self.log.push(Entry::Note(match seconds {
                    Some(s) => format!("Пауза {s} с"),
                    None => "Пауза до нажатия".into(),
                })),
                Step::Play { scene } => self.log.push(Entry::Note(format!(
                    "Игровая вставка: {scene} — в проигрывателе пропускается, сюжет идёт дальше"
                ))),
                Step::End => {
                    self.stage.end();
                    if let Some(e) = talk.error.take() {
                        self.log.push(Entry::Error(e));
                    }
                    self.log.push(Entry::End);
                    return;
                }
            }
        }
        self.log
            .push(Entry::Error("события идут по кругу без реплик".into()));
    }

    /// Кнопки над разговором: «Начать» / «Сначала» и язык. `dialog` — открытый сейчас
    /// диалог. Ставятся в строку заголовка нижней панели.
    pub(crate) fn controls(&mut self, ui: &mut Ui, story: &mut Story, dialog: Option<&str>) {
        {
            let target = dialog.unwrap_or(self.dialog.as_str()).to_string();
            let (icon, label) = if self.talk.is_some() {
                ("rotate-ccw", "Сначала")
            } else {
                ("play", "Начать")
            };
            if super::story_ui::icon_text(ui, icon, label, TEXT, !target.is_empty())
                .on_hover_text("Пройти диалог с мира «в начале»")
                .clicked()
            {
                self.start(story, &target);
            }
            let mut lang = self.start_state(story).lang.clone();
            let shown = if lang.is_empty() {
                "Основной язык".to_string()
            } else {
                lang_name(&lang)
            };
            let langs: Vec<String> = story.lang.keys().cloned().collect();
            crate::editor::widgets::combo("play-lang")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut lang, String::new(), "Основной язык");
                    for l in &langs {
                        ui.selectable_value(&mut lang, l.clone(), lang_name(l));
                    }
                });
            if let Some(s) = &mut self.start
                && s.lang != lang
            {
                s.lang = lang.clone();
                self.state.lang = lang;
            }
        }
    }

    /// Концовки, до которых дошли в «Тесте» с запуска редактора (Сю.25).
    pub(crate) fn endings_reached(&self) -> std::collections::BTreeSet<String> {
        let mut out = self.reached.clone();
        out.extend(self.state.endings.iter().cloned());
        out
    }

    /// Что разговор показывает экранам игры сейчас (МС.5 «Как в игре»).
    pub(crate) fn stage(&self) -> &Stage {
        &self.stage
    }

    /// То же для печати по буквам (МС.6): скорость и ход времени.
    pub(crate) fn stage_mut(&mut self) -> &mut Stage {
        &mut self.stage
    }

    /// Есть ли кадр сцены (Сю.24): разговор прошёл карточку «Сцена».
    pub(crate) fn has_shot(&self) -> bool {
        self.talk.as_ref().is_some_and(|t| t.shot.is_some())
    }

    /// Кадр сцены во всю `ui` (16:9 по высоте или ширине).
    pub(crate) fn shot_view(
        &self,
        ui: &mut Ui,
        story: &Story,
        faces: &mut Faces,
        pictures: &mut Pictures,
    ) {
        let Some(shot) = self.talk.as_ref().and_then(|t| t.shot.as_ref()) else {
            return;
        };
        let speaking = self.log.iter().rev().find_map(|e| match e {
            Entry::Line(_, _, _, face) => Some(face.who.as_str()),
            _ => None,
        });
        shot_frame(ui, story, shot, speaking, faces, pictures);
    }

    /// Лента разговора и варианты ответа.
    pub(crate) fn talk(
        &mut self,
        ui: &mut Ui,
        story: &mut Story,
        dialog: Option<&str>,
        faces: &mut Faces,
    ) {
        if self.talk.is_none() && self.log.is_empty() {
            muted(
                ui,
                "Нажмите «Начать»: диалог пойдёт как в игре. Справа можно задать, каким мир \
                 будет в начале.",
            );
        }
        if let (Some(d), Some(t)) = (dialog, &self.talk)
            && t.dialog != d
            && !t.ended()
        {
            muted(ui, &format!("Разговор сейчас в диалоге «{}»", t.dialog));
        }
        for e in &self.log {
            entry(ui, e, faces);
        }
        let mut pick = None;
        for (i, (text, seen)) in self.choices.iter().enumerate() {
            let color = if *seen { TEXT_DIM } else { TEXT };
            let b = egui::Button::new(RichText::new(format!("{}. {text}", i + 1)).color(color))
                .fill(SELECT_BG)
                .min_size(vec2(ui.available_width(), 0.0));
            let hint = if *seen {
                "Этот вариант уже выбирали"
            } else {
                "Выбрать"
            };
            if ui.add(b).on_hover_text(hint).clicked() {
                pick = Some(i);
            }
        }
        if let Some(i) = pick {
            self.choose(story, i);
        }
        if self.next
            && super::story_ui::icon_text(ui, "chevron-right", "Дальше", TEXT, true).clicked()
        {
            self.go_on(story);
        }
        if self.talk.as_ref().is_some_and(Talk::ended) {
            self.continue_row(ui, story);
        }
        // Цифры 1–9 выбирают вариант, пробел — «Дальше», как в игре.
        if !ui.ctx().memory(|m| m.focused().is_some()) {
            let keys = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
                egui::Key::Num7,
                egui::Key::Num8,
                egui::Key::Num9,
            ];
            let n = self.choices.len();
            let hit = ui.input(|i| keys.iter().take(n).position(|k| i.key_pressed(*k)));
            if let Some(i) = hit {
                self.choose(story, i);
            }
            if self.next && ui.input(|i| i.key_pressed(egui::Key::Space)) {
                self.go_on(story);
            }
        }
    }

    /// Разговор кончился: продолжить прогон другим (Сю.20). Первыми — диалоги взятых
    /// заданий.
    fn continue_row(&mut self, ui: &mut Ui, story: &mut Story) {
        let related = related_dialogs(story, &self.state);
        // Только что кончившийся разговор — в конец списка.
        let last = self
            .talk
            .as_ref()
            .map(|t| t.dialog.clone())
            .unwrap_or_default();
        let mut order: Vec<String> = related.iter().filter(|d| **d != last).cloned().collect();
        order.extend(
            story
                .dialogs
                .keys()
                .filter(|d| !order.contains(d) && **d != last)
                .cloned()
                .collect::<Vec<_>>(),
        );
        if story.dialogs.contains_key(&last) {
            order.push(last);
        }
        if order.is_empty() {
            return;
        }
        if !order.contains(&self.then) {
            self.then = order[0].clone();
        }
        let title = |d: &str| {
            story
                .dialogs
                .get(d)
                .map_or_else(|| d.to_string(), |x| x.title.clone())
        };
        ui.add_space(GAP_M);
        let mut go = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Продолжить:").color(TEXT_DIM));
            crate::editor::widgets::combo("play-then")
                .selected_text(title(&self.then))
                .width(200.0)
                .show_ui(ui, |ui| {
                    for d in &order {
                        let mut label = title(d);
                        if related.contains(d) {
                            label.push_str("  · задание");
                        }
                        ui.selectable_value(&mut self.then, d.clone(), label);
                    }
                });
            go = super::story_ui::icon_text(ui, "play", "Дальше", TEXT, true)
                .on_hover_text("Следующий разговор с тем же миром: так проходится задание целиком")
                .clicked();
        });
        if go {
            let then = self.then.clone();
            self.continue_with(story, &then);
        }
    }

    /// Сохранённые миры: сохранить нынешний, начать с сохранённого, удалить (Сю.20).
    /// Что поменялось — сразу на диск, если проект открыт.
    fn worlds_panel(&mut self, ui: &mut Ui, story: &Story, dir: Option<&Path>) {
        ui.add_space(GAP_L);
        caption(ui, "Сохранённые миры");
        let mut changed = false;
        if self.talk.is_some() {
            ui.horizontal(|ui| {
                ui.add(
                    crate::editor::widgets::line(&mut self.world_name)
                        .hint_text("после руды")
                        .desired_width(120.0),
                );
                if ui
                    .add_enabled(
                        !self.world_name.trim().is_empty(),
                        egui::Button::new("Сохранить мир"),
                    )
                    .on_hover_text("Запомнить мир «сейчас», чтобы потом начать с него")
                    .clicked()
                {
                    let name = std::mem::take(&mut self.world_name);
                    changed |= self.keep_world(story, &name);
                }
            });
        }
        if self.worlds.0.is_empty() {
            muted(
                ui,
                "Пока нет. Пройдите разговоры и сохраните мир под именем.",
            );
        }
        let mut use_it = None;
        let mut drop_it = None;
        for name in self.worlds.0.keys() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(name).color(TEXT));
                if ui
                    .add(crate::editor::widgets::mini("Начать с него"))
                    .on_hover_text("Сделать этот мир «миром в начале» прогона")
                    .clicked()
                {
                    use_it = Some(name.clone());
                }
                if ui.add(crate::editor::widgets::mini("Удалить")).clicked() {
                    drop_it = Some(name.clone());
                }
            });
        }
        if let Some(name) = use_it {
            self.use_world(story, &name);
        }
        if let Some(name) = drop_it {
            self.worlds.0.remove(&name);
            changed = true;
        }
        if changed
            && let Some(dir) = dir
            && let Err(e) = self.worlds.save(dir)
        {
            self.log
                .push(Entry::Error(format!("не сохранить миры: {e}")));
        }
    }

    /// Мир: значения в начале (правятся) и сейчас (что поменялось — цветом), задания,
    /// сохранённые миры.
    pub(crate) fn world(&mut self, ui: &mut Ui, story: &Story, dir: Option<&Path>) {
        let all = reyvec_story::endings::endings(story);
        if !all.is_empty() {
            let reached = self.endings_reached();
            let done: Vec<&str> = all
                .iter()
                .filter(|e| reached.contains(&e.title))
                .map(|e| e.title.as_str())
                .collect();
            caption(ui, &format!("Концовки: {} из {}", done.len(), all.len()));
            if !done.is_empty() {
                muted(ui, &done.join(", "));
            }
            ui.add_space(GAP_L);
        }
        self.worlds_panel(ui, story, dir);
        ui.add_space(GAP_L);
        let running = self.talk.is_some();
        caption(ui, "Мир в начале прогона");
        let start = self.start_state(story);
        egui::Grid::new("play-start")
            .num_columns(2)
            .spacing(vec2(GAP_M, GAP_S))
            .show(ui, |ui| {
                for (k, v) in &mut start.vars {
                    ui.label(
                        RichText::new(k)
                            .monospace()
                            .size(FONT_SMALL)
                            .color(TEXT_DIM),
                    );
                    value_edit(ui, v, k);
                    ui.end_row();
                }
            });
        if ui
            .button("Как в сюжете")
            .on_hover_text("Вернуть значения из «Мира»")
            .clicked()
        {
            self.start = None;
        }
        if !running {
            return;
        }
        ui.add_space(GAP_L);
        caption(ui, "Мир сейчас");
        let start = self.start.clone().unwrap_or_default();
        let mut any = false;
        for (k, v) in &self.state.vars {
            let was = start.vars.get(k);
            if was != Some(v) {
                any = true;
                let was = was.map_or("—".into(), value_text);
                ui.label(
                    RichText::new(format!("{k}: {was} → {}", value_text(v)))
                        .color(ACCENT)
                        .size(FONT_SMALL),
                );
            }
        }
        if !any {
            muted(ui, "Переменные не менялись");
        }
        ui.add_space(GAP_M);
        caption(ui, "Задания");
        for (id, q) in &self.state.quests {
            let title = story
                .quests
                .get(id)
                .map_or(id.as_str(), |q| q.title.as_str());
            ui.label(
                RichText::new(format!("{title}: {}", quest_text(q)))
                    .color(if q.status == Status::None {
                        MUTED
                    } else {
                        TEXT
                    })
                    .size(FONT_SMALL),
            );
        }
    }
}

/// Кадр визуальной новеллы, как его увидит игрок (Сю.24): фон, кто стоит слева, в центре,
/// справа (говорящий ярче), внизу — музыка и затемнение.
fn shot_frame(
    ui: &mut Ui,
    story: &Story,
    shot: &reyvec_story::Shot,
    speaking: Option<&str>,
    faces: &mut Faces,
    pictures: &mut Pictures,
) {
    let w = ui
        .available_width()
        .min(SHOT_W)
        .min(ui.available_height() * 16.0 / 9.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, w * 9.0 / 16.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, RADIUS_M, Color32::from_rgb(24, 26, 32));
    let full = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    match (!shot.background.is_empty())
        .then(|| pictures(ui.ctx(), &shot.background))
        .flatten()
    {
        Some(tex) => {
            p.image(tex, rect, cover_uv(ui.ctx(), tex, rect), Color32::WHITE);
        }
        None => {
            let text = if shot.background.is_empty() {
                "без фона".to_string()
            } else {
                format!("нет картинки «{}»", shot.background)
            };
            p.text(
                rect.center_top() + vec2(0.0, GAP_L),
                egui::Align2::CENTER_TOP,
                text,
                egui::FontId::proportional(FONT_SMALL),
                MUTED,
            );
        }
    }
    let stand_h = rect.height() * 0.78;
    for (spot, a) in shot.actors() {
        let x = match spot {
            reyvec_story::Spot::Left => 1.0 / 6.0,
            reyvec_story::Spot::Center => 0.5,
            reyvec_story::Spot::Right => 5.0 / 6.0,
        };
        let cx = rect.left() + rect.width() * x;
        let mood = (!a.mood.is_empty()).then_some(a.mood.as_str());
        let dim = speaking.is_some_and(|who| who != a.who);
        let tint = if dim {
            Color32::from_gray(140)
        } else {
            Color32::WHITE
        };
        let (name, color) = story
            .characters
            .get(&a.who)
            .map_or((a.who.clone(), BAD), |c| {
                (c.name.clone(), parse_hex(&c.color).unwrap_or(TEXT))
            });
        match faces(ui.ctx(), &a.who, mood) {
            Some(tex) => {
                let size = ui
                    .ctx()
                    .tex_manager()
                    .read()
                    .meta(tex)
                    .map_or([1, 1], |m| m.size);
                let aspect = size[0].max(1) as f32 / size[1].max(1) as f32;
                let sw = (stand_h * aspect).min(rect.width() / 3.0);
                let r = egui::Rect::from_min_max(
                    egui::pos2(cx - sw / 2.0, rect.bottom() - sw / aspect),
                    egui::pos2(cx + sw / 2.0, rect.bottom()),
                );
                p.image(tex, r, full, tint);
            }
            None => {
                let d = stand_h * 0.45;
                let r = egui::Rect::from_center_size(
                    egui::pos2(cx, rect.bottom() - d * 0.8),
                    vec2(d, d),
                );
                super::story_ui::portrait::medallion(ui, r, None, &name, color);
            }
        }
        p.text(
            egui::pos2(cx, rect.bottom() - 4.0),
            egui::Align2::CENTER_BOTTOM,
            &name,
            egui::FontId::proportional(FONT_SMALL),
            if dim { MUTED } else { color },
        );
    }
    let mut notes = Vec::new();
    if !shot.music.is_empty() {
        notes.push(format!("музыка: {}", shot.music));
    }
    for (word, v) in shot.numbers() {
        if v > 0.0 && word == "приближение" {
            notes.push(format!("{word} ×{v}"));
        } else if v > 0.0 {
            notes.push(format!("{word} {v} с"));
        }
    }
    if !notes.is_empty() {
        p.text(
            rect.left_top() + vec2(GAP_M, GAP_M),
            egui::Align2::LEFT_TOP,
            notes.join(" · "),
            egui::FontId::proportional(FONT_SMALL),
            TEXT,
        );
    }
}

/// Часть картинки, которая закрывает `rect` без сплющивания (лишнее по краям срезается).
fn cover_uv(ctx: &egui::Context, tex: egui::TextureId, rect: egui::Rect) -> egui::Rect {
    let size = ctx
        .tex_manager()
        .read()
        .meta(tex)
        .map_or([1, 1], |m| m.size);
    let img = size[0].max(1) as f32 / size[1].max(1) as f32;
    let want = rect.width() / rect.height().max(1.0);
    if img > want {
        let k = want / img;
        egui::Rect::from_min_max(
            egui::pos2((1.0 - k) / 2.0, 0.0),
            egui::pos2((1.0 + k) / 2.0, 1.0),
        )
    } else {
        let k = img / want;
        egui::Rect::from_min_max(
            egui::pos2(0.0, (1.0 - k) / 2.0),
            egui::pos2(1.0, (1.0 + k) / 2.0),
        )
    }
}

fn entry(ui: &mut Ui, e: &Entry, faces: &mut Faces) {
    match e {
        Entry::Line(name, color, text, face) => {
            let pic = faces(ui.ctx(), &face.who, face.mood.as_deref());
            Frame::NONE
                .fill(CARD)
                .corner_radius(RADIUS_M)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_top(|ui| {
                        if pic.is_some() {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(FACE, FACE), egui::Sense::hover());
                            super::story_ui::portrait::medallion(ui, rect, pic, name, *color);
                            ui.add_space(GAP_S);
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(name).color(*color).strong());
                            ui.label(RichText::new(text).color(TEXT));
                        });
                    });
                });
        }
        Entry::Pick(text) => {
            ui.label(RichText::new(format!("— {text}")).color(SELECT).italics());
        }
        Entry::Note(text) => {
            ui.label(
                RichText::new(format!("· {text}"))
                    .color(MUTED)
                    .size(FONT_SMALL),
            );
        }
        Entry::Error(text) => {
            ui.label(RichText::new(format!("Ошибка: {text}")).color(BAD));
        }
        Entry::End => {
            ui.label(RichText::new("Конец разговора").color(MUTED).italics());
        }
        Entry::Next(title) => {
            ui.add_space(GAP_M);
            ui.separator();
            ui.label(
                RichText::new(format!("Дальше: «{title}»"))
                    .color(ACCENT)
                    .strong(),
            );
        }
    }
}

fn quest_text(q: &QuestState) -> String {
    let status = match q.status {
        Status::None => "не взято",
        Status::Active => "идёт",
        Status::Done => "выполнено",
        Status::Failed => "провалено",
    };
    if q.stage.is_empty() {
        status.into()
    } else {
        format!("{status}, стадия «{}»", q.stage)
    }
}

/// Что поменялось в мире за шаг: переменные и задания.
fn world_notes(story: &Story, before: &State, after: &State) -> Vec<Entry> {
    let mut out = Vec::new();
    for (k, v) in &after.vars {
        let was = before.vars.get(k);
        if was != Some(v) {
            let was = was.map_or("—".into(), value_text);
            out.push(Entry::Note(format!("{k}: {was} → {}", value_text(v))));
        }
    }
    for (id, q) in &after.quests {
        if before.quests.get(id) != Some(q) {
            let title = story
                .quests
                .get(id)
                .map_or(id.as_str(), |q| q.title.as_str());
            out.push(Entry::Note(format!("Задание «{title}»: {}", quest_text(q))));
        }
    }
    // Память и отношения (Сю.9).
    let empty = reyvec_story::memory::Memory::default();
    for (npc, m) in &after.memory {
        let was = before.memory.get(npc).unwrap_or(&empty);
        let name = story
            .characters
            .get(npc)
            .map_or(npc.as_str(), |c| c.name.as_str());
        for f in &m.facts {
            if was.facts.iter().all(|w| w.key != f.key) {
                out.push(Entry::Note(format!(
                    "{name} запомнил: {} ({}, важность {})",
                    if f.text.is_empty() { &f.key } else { &f.text },
                    f.key,
                    f.importance
                )));
            }
        }
        for f in &was.facts {
            if !m.knows(&f.key) {
                out.push(Entry::Note(format!("{name} забыл: {}", f.key)));
            }
        }
        for (whom, n) in &m.relations {
            let before = was.relation(whom);
            if before != *n {
                out.push(Entry::Note(format!(
                    "{name} → {whom}: отношение {before} → {n}"
                )));
            }
        }
    }
    for e in after.endings.difference(&before.endings) {
        out.push(Entry::Note(format!("концовка «{e}» пройдена")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_story::Value;

    fn story() -> Story {
        Story::from_texts(reyvec_story::EXAMPLE).0
    }

    fn lines(p: &Player) -> Vec<String> {
        p.log
            .iter()
            .filter_map(|e| match e {
                Entry::Line(_, _, t, _) => Some(t.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn play_from_a_card_after_earlier_scenes() {
        let mut s = story();
        let mut p = Player::default();
        // Приветствие сыграно раньше (первый ответ — «Мне нужен меч»: задание взято),
        // руда — с карточки «etap»: руду уже отдали по пути (переменная hero.ruda).
        p.start_at(
            &mut s,
            "kuznec.ruda",
            &["kuznec.privet".into()],
            Some("etap"),
        );
        let notes: Vec<&String> = p
            .log
            .iter()
            .filter_map(|e| match e {
                Entry::Note(n) => Some(n),
                _ => None,
            })
            .collect();
        assert!(notes[0].contains("Сыграна раньше"), "{notes:?}");
        assert!(
            notes.iter().any(|n| n.contains("Начало с карточки #etap")),
            "{notes:?}"
        );
        assert_eq!(p.dialog, "kuznec.ruda");
        // Приветствие взяло задание: мир это помнит.
        assert_ne!(
            p.state.quests["mech"].status,
            reyvec_story::Status::None,
            "{:?}",
            p.log
        );
        // Нет такой карточки — ошибка в ленте, а не паника.
        p.start_at(&mut s, "kuznec.ruda", &[], Some("net"));
        assert!(p.log.iter().any(|e| matches!(e, Entry::Error(_))));
    }

    #[test]
    fn first_meeting_takes_the_sword_quest() {
        let mut s = story();
        let mut p = Player::default();
        p.start(&mut s, "kuznec.privet");
        // Незнакомы: сначала «чужак», потом «что нужно».
        assert!(p.next, "{:?}", p.log);
        assert!(lines(&p)[0].contains("чужак"));
        assert!(
            p.log
                .iter()
                .any(|e| matches!(e, Entry::Note(n) if n.contains("kuznec.znakom")))
        );
        p.go_on(&mut s);
        assert_eq!(p.choices.len(), 2, "руды нет — варианта «принёс руду» нет");
        p.choose(&mut s, 0);
        assert!(lines(&p).last().unwrap().contains("Меч?"));
        p.go_on(&mut s);
        assert!(p.log.contains(&Entry::End), "{:?}", p.log);
        assert!(!p.active());
        assert_eq!(s.quest_state(&p.state, "mech").status, Status::Active);
        assert!(
            p.log
                .iter()
                .any(|e| matches!(e, Entry::Note(n) if n.contains("Меч для героя")))
        );
    }

    /// Пройти приветствие: «Мне нужен меч» — задание взято.
    fn take_the_quest(s: &mut Story, p: &mut Player) {
        p.start(s, "kuznec.privet");
        p.go_on(s);
        p.choose(s, 0);
        p.go_on(s);
        assert!(!p.active(), "{:?}", p.log);
    }

    #[test]
    fn quest_run_continues_with_the_same_world() {
        let mut s = story();
        let mut p = Player::default();
        take_the_quest(&mut s, &mut p);
        // Диалоги задания «mech» — первыми.
        let related = related_dialogs(&s, &p.state);
        assert!(related.contains(&"kuznec.ruda".to_string()), "{related:?}");
        assert!(
            !related.contains(&"uchenik.privet".to_string()),
            "{related:?}"
        );
        let before = p.log.len();
        p.continue_with(&mut s, "kuznec.ruda");
        assert_eq!(p.chain, 2);
        // Лента не стёрта, разговор пошёл дальше, а задание всё ещё взято.
        assert!(p.log.len() > before);
        assert!(matches!(&p.log[before], Entry::Next(_)), "{:?}", p.log);
        assert_eq!(s.quest_state(&p.state, "mech").status, Status::Active);
        // Пока разговор идёт, продолжить нельзя.
        if p.active() {
            let n = p.log.len();
            p.continue_with(&mut s, "uchenik.privet");
            assert_eq!(p.log.len(), n);
        }
    }

    #[test]
    fn saved_world_becomes_the_start() {
        let mut s = story();
        let mut p = Player::default();
        assert!(!p.keep_world(&s, "рано"), "до прогона мира «сейчас» нет");
        take_the_quest(&mut s, &mut p);
        assert!(!p.keep_world(&s, "  "));
        assert!(p.keep_world(&s, "после встречи"));
        // Новый прогон с сохранённого мира: задание уже взято.
        p.start(&mut s, "uchenik.privet");
        assert_eq!(s.quest_state(&p.state, "mech").status, Status::None);
        assert!(p.use_world(&s, "после встречи"));
        p.start(&mut s, "kuznec.ruda");
        assert_eq!(s.quest_state(&p.state, "mech").status, Status::Active);
        assert!(!p.use_world(&s, "нет такого"));
        // На диск и обратно.
        let dir = std::env::temp_dir().join(format!("reyvec-worlds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        p.worlds.save(&dir).unwrap();
        assert_eq!(Worlds::load(&dir), p.worlds);
        // Пустой список — файла нет.
        Worlds::default().save(&dir).unwrap();
        assert!(!dir.join(WORLDS_FILE).exists());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn start_values_change_the_path() {
        let mut s = story();
        let mut p = Player::default();
        p.start_state(&s)
            .vars
            .insert("kuznec.znakom".into(), Value::Bool(true));
        p.start(&mut s, "kuznec.privet");
        assert!(lines(&p)[0].starts_with("А, "), "{:?}", p.log);
        // Сброс к сюжету — снова незнакомы.
        p.start = None;
        p.start(&mut s, "kuznec.privet");
        assert!(lines(&p)[0].contains("чужак"));
    }

    #[test]
    fn highlight_follows_the_talk() {
        let mut s = story();
        let mut p = Player::default();
        p.start(&mut s, "kuznec.privet");
        assert_eq!(p.at(), Some(("kuznec.privet", "chuzhak")));
        p.go_on(&mut s);
        assert_eq!(p.at(), Some(("kuznec.privet", "vopros")));
    }

    #[test]
    fn live_line_without_a_model_says_the_fallback() {
        let mut s = story();
        let mut p = Player::default();
        p.start(&mut s, "kuznec.privet");
        p.go_on(&mut s);
        let last = p.choices.len() - 1;
        p.choose(&mut s, last);
        assert!(
            lines(&p).last().unwrap().contains("руками не трогай"),
            "{:?}",
            p.log
        );
        assert!(
            p.log
                .iter()
                .any(|e| matches!(e, Entry::Note(n) if n.contains("модель не подключена")))
        );
    }
}
