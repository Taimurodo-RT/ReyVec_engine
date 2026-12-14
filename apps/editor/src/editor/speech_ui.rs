//! Вкладка «Речь» (Рч.3, решение 0027): мастерская диалоговой системы `dlg-*` на всё окно.
//!
//! Вся логика — в `dlg-studio` (сборка и проблемы, превью с трассировкой, проверка правил,
//! словарь, матрица знаний); вкладка только рисует его ответы. Четыре страницы:
//!
//! - **Проверка** — проблемы набора с файлом и строкой; щелчок открывает файл;
//! - **Разговор** — превью: житель, доверие, своя реплика, ответ и «почему так» по шагам
//!   дизайн-документа, правила, которые подошли и не подошли;
//! - **Знания** — кто что знает: правда, слух, заблуждение;
//! - **Слова** — все формы слова по индексу Зализняка и непонятые фразы с добавлением синонима.
//!
//! Набор — папка `dialog/` проекта (там, где `layers.ron`), иначе набор движка
//! `engine:/dialog/ru` (его вкладка только показывает: синонимы пишутся в проект).

use std::path::{Path, PathBuf};

use dlg_studio::{Explain, Knows, Matrix, PreviewTurn, Severity, Studio, WordRow};
use egui::{Color32, RichText, Ui};

use super::tool::Request;

const RED: Color32 = Color32::from_rgb(0xe0, 0x6c, 0x6c);
const YELLOW: Color32 = Color32::from_rgb(0xd8, 0xb0, 0x4c);
const GREEN: Color32 = Color32::from_rgb(0x7c, 0xc0, 0x7c);
const GRAY: Color32 = Color32::from_rgb(0x90, 0x90, 0x98);

/// Страница вкладки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Problems,
    Talk,
    Knowledge,
    Words,
}

impl Page {
    const ALL: [Page; 4] = [Page::Problems, Page::Talk, Page::Knowledge, Page::Words];

    fn label(self) -> &'static str {
        match self {
            Page::Problems => "Проверка",
            Page::Talk => "Разговор",
            Page::Knowledge => "Знания",
            Page::Words => "Слова",
        }
    }
}

/// Строка журнала превью: кто сказал и что.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Said {
    pub who: String,
    pub text: String,
    /// Игрок, а не житель.
    pub hero: bool,
    pub lie: bool,
    pub rumor: bool,
}

#[derive(Default)]
pub(crate) struct SpeechUi {
    loaded_for: Option<PathBuf>,
    /// Открыт ли проект (без проекта показывается набор движка).
    opened: bool,
    pub(crate) content: PathBuf,
    /// Набор свой (папка проекта), а не движка.
    own: bool,
    pub(crate) studio: Option<Studio>,
    /// Набор не собрался или не открылся.
    pub(crate) error: Option<String>,
    pub(crate) page: Page,
    /// Жители набора: ключ и имя.
    pub(crate) people: Vec<(String, String)>,
    pub(crate) who: String,
    pub(crate) trust: i32,
    pub(crate) input: String,
    pub(crate) log: Vec<Said>,
    pub(crate) last: Option<PreviewTurn>,
    pub(crate) explain: Option<Explain>,
    pub(crate) matrix: Option<Matrix>,
    pub(crate) lemma: String,
    pub(crate) index: String,
    pub(crate) words: Option<Result<Vec<WordRow>, String>>,
    pub(crate) syn_key: String,
    pub(crate) syn_word: String,
    /// Итог последнего действия (пересборка, синоним) — строкой под заголовком.
    pub(crate) note: Option<(Color32, String)>,
}

/// Папка набора разговоров проекта: `dialog/` в проекте или выше, иначе полка движка.
/// Так же ищет песочница (`reyvec_dialog::find_content`).
pub(crate) fn find_content(project: Option<&Path>) -> (PathBuf, bool) {
    if let Some(dir) = project {
        for d in dir.ancestors() {
            let c = d.join("dialog");
            if c.join("layers.ron").is_file() {
                return (c, true);
            }
        }
    }
    (reyvec_files::engine_root().join("dialog").join("ru"), false)
}

impl SpeechUi {
    pub(crate) fn sync(&mut self, project: Option<&Path>) {
        let project = project.map(Path::to_path_buf);
        if self.opened && project == self.loaded_for {
            return;
        }
        self.opened = true;
        self.loaded_for = project;
        let (content, own) = find_content(self.loaded_for.as_deref());
        self.content = content;
        self.own = own;
        self.open();
    }

    /// Открыть набор заново: превью, матрица и журнал — с чистого листа.
    fn open(&mut self) {
        self.log.clear();
        self.last = None;
        self.explain = None;
        self.words = None;
        match Studio::open(&self.content) {
            Ok(s) => {
                self.error = None;
                self.people = people(&s);
                if !self.people.iter().any(|(k, _)| *k == self.who) {
                    self.who = self.people.first().map(|p| p.0.clone()).unwrap_or_default();
                }
                self.studio = Some(s);
                self.trust = self.trust_now();
                self.matrix = self.studio.as_ref().map(Studio::knowledge);
            }
            Err(e) => {
                self.error = Some(e);
                self.studio = None;
                self.people.clear();
                self.matrix = None;
            }
        }
    }

    /// «Пересобрать» после правки файлов набора: превью продолжается на новом пакете.
    pub(crate) fn rebuild(&mut self) {
        let Some(s) = self.studio.as_mut() else {
            self.open();
            return;
        };
        self.note = Some(match s.rebuild() {
            Ok(()) => (GREEN, "Набор пересобран".to_string()),
            Err(e) => (RED, format!("Не собралось, превью на старом наборе: {e}")),
        });
        self.matrix = Some(s.knowledge());
    }

    fn trust_now(&self) -> i32 {
        let Some(s) = &self.studio else { return 0 };
        let w = &s.bench.world;
        w.id(&self.who).map_or(0, |id| w.trust_of(id, w.hero))
    }

    /// Начать превью-разговор с выбранным жителем.
    pub(crate) fn start(&mut self) {
        let Some(s) = self.studio.as_mut() else {
            return;
        };
        s.set_trust(&self.who, self.trust);
        self.log.clear();
        self.explain = None;
        let t = s.preview_start(&self.who);
        self.take(t);
    }

    /// Игрок сказал `text` в превью.
    pub(crate) fn say(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self.last.as_ref().is_none_or(|t| t.ended) {
            self.start();
        }
        let Some(s) = self.studio.as_mut() else {
            return;
        };
        self.explain = s.explain(&self.who, text).ok();
        self.log.push(Said {
            who: "Герой".into(),
            text: text.to_string(),
            hero: true,
            lie: false,
            rumor: false,
        });
        let t = s.preview_say(text);
        self.take(t);
    }

    fn take(&mut self, t: Result<PreviewTurn, String>) {
        match t {
            Ok(t) => {
                self.log.extend(t.lines.iter().map(|l| Said {
                    who: l.speaker.clone(),
                    text: l.text.clone(),
                    hero: false,
                    lie: l.lie,
                    rumor: l.rumor,
                }));
                self.last = Some(t);
                self.trust = self.trust_now();
                self.matrix = self.studio.as_ref().map(Studio::knowledge);
            }
            Err(e) => self.note = Some((RED, e)),
        }
    }

    /// Таблица форм для полей «слово» и «индекс».
    pub(crate) fn decline(&mut self) {
        let Some(s) = &self.studio else { return };
        self.words = Some(s.word_table(self.lemma.trim(), self.index.trim()));
    }

    /// Добавить синоним понятию прямо в файл набора и пересобрать.
    pub(crate) fn add_synonym(&mut self) {
        if !self.own {
            self.note = Some((
                YELLOW,
                "Набор движка только для просмотра: заведите папку dialog в проекте".into(),
            ));
            return;
        }
        let Some(s) = self.studio.as_mut() else {
            return;
        };
        self.note = Some(
            match s.add_synonym(self.syn_key.trim(), self.syn_word.trim()) {
                Ok(f) => (GREEN, format!("Синоним записан в {}", f.display())),
                Err(e) => (RED, e),
            },
        );
    }

    pub(crate) fn draw(&mut self, ui: &mut Ui) -> Vec<Request> {
        let mut out = Vec::new();
        ui.horizontal(|ui| {
            for p in Page::ALL {
                let label = match (p, self.studio.as_ref()) {
                    (Page::Problems, Some(s)) if !s.issues().is_empty() => {
                        format!("{} ({})", p.label(), s.issues().len())
                    }
                    _ => p.label().to_string(),
                };
                if ui.selectable_label(self.page == p, label).clicked() {
                    self.page = p;
                }
            }
            ui.separator();
            let whose = if self.own {
                "набор проекта"
            } else {
                "набор движка"
            };
            ui.label(RichText::new(format!("{whose}: {}", self.content.display())).color(GRAY));
            if ui.button("Пересобрать").clicked() {
                self.rebuild();
            }
        });
        if let Some((c, t)) = &self.note {
            ui.colored_label(*c, t);
        }
        ui.separator();
        if let Some(e) = &self.error {
            ui.colored_label(RED, format!("Набор не открылся: {e}"));
            return out;
        }
        match self.page {
            Page::Problems => self.problems(ui, &mut out),
            Page::Talk => self.talk(ui),
            Page::Knowledge => self.knowledge(ui),
            Page::Words => self.words_page(ui),
        }
        out
    }

    fn problems(&mut self, ui: &mut Ui, out: &mut Vec<Request>) {
        let Some(s) = &self.studio else { return };
        if s.issues().is_empty() {
            ui.colored_label(GREEN, "Проблем нет: набор собирается без ошибок и дыр.");
            return;
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for i in s.issues() {
                ui.horizontal_wrapped(|ui| {
                    let (c, name) = match i.severity {
                        Severity::Error => (RED, "Ошибка"),
                        Severity::Warning => (YELLOW, "Предупреждение"),
                        Severity::Hole => (GRAY, "Дыра"),
                    };
                    ui.colored_label(c, name);
                    if let Some(f) = &i.file {
                        let place = match i.line {
                            Some(n) => format!("{f}:{n}"),
                            None => f.clone(),
                        };
                        if ui.link(place).on_hover_text("Открыть файл").clicked() {
                            out.push(Request::OpenFile(self.content.join(f)));
                        }
                    }
                    ui.label(&i.text);
                });
                if let Some(sn) = &i.snippet {
                    ui.label(RichText::new(sn).monospace().color(GRAY));
                }
                ui.add_space(4.0);
            }
        });
    }

    fn talk(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label("Житель");
            let shown = self
                .people
                .iter()
                .find(|(k, _)| *k == self.who)
                .map_or(self.who.clone(), |(k, n)| format!("{n} ({k})"));
            let mut picked = None;
            egui::ComboBox::from_id_salt("speech_who")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (k, n) in &self.people {
                        if ui
                            .selectable_label(*k == self.who, format!("{n} ({k})"))
                            .clicked()
                        {
                            picked = Some(k.clone());
                        }
                    }
                });
            if let Some(k) = picked {
                self.who = k;
                self.trust = self.trust_now();
                self.last = None;
                self.log.clear();
            }
            ui.label("Доверие к герою");
            if ui
                .add(egui::Slider::new(&mut self.trust, -100..=100))
                .changed()
                && let Some(s) = self.studio.as_mut()
            {
                s.set_trust(&self.who, self.trust);
            }
            if ui.button("Начать разговор").clicked() {
                self.start();
            }
        });
        let mut send = None;
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.heading("Разговор");
            egui::ScrollArea::vertical()
                .id_salt("speech_log")
                .max_height(ui.available_height() - 80.0)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for l in &self.log {
                        let mut t = RichText::new(format!("{}: {}", l.who, l.text));
                        if l.hero {
                            t = t.color(GRAY);
                        }
                        let r = ui.label(t);
                        if l.lie {
                            r.on_hover_text("Ложь: житель знает правду, но говорит иное");
                        } else if l.rumor {
                            r.on_hover_text("Слух: житель знает это с чужих слов");
                        }
                    }
                });
            if let Some(t) = &self.last {
                if !t.choices.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for c in &t.choices {
                            if ui.button(c).clicked() {
                                send = Some(c.clone());
                            }
                        }
                    });
                }
                if !t.topics.is_empty() {
                    ui.label(RichText::new(format!("Темы: {}", t.topics.join(", "))).color(GRAY));
                }
            }
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.input)
                        .hint_text("Спросить своими словами…")
                        .desired_width(ui.available_width() - 90.0),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Сказать").clicked() || enter {
                    send = Some(std::mem::take(&mut self.input));
                    r.request_focus();
                }
            });
            let ui = &mut cols[1];
            ui.heading("Почему так");
            egui::ScrollArea::vertical()
                .id_salt("speech_why")
                .show(ui, |ui| self.why(ui));
        });
        if let Some(text) = send {
            self.say(&text);
        }
    }

    fn why(&self, ui: &mut Ui) {
        let Some(t) = &self.last else {
            ui.label(
                RichText::new("Начните разговор: здесь будет разбор каждого хода.").color(GRAY),
            );
            return;
        };
        for sec in &t.trace {
            egui::CollapsingHeader::new(sec.step)
                .default_open(true)
                .show(ui, |ui| {
                    for l in &sec.lines {
                        ui.label(RichText::new(l).monospace());
                    }
                });
        }
        if !t.effects.is_empty() {
            egui::CollapsingHeader::new("Эффекты для игры")
                .default_open(true)
                .show(ui, |ui| {
                    for e in &t.effects {
                        ui.label(RichText::new(e).monospace());
                    }
                });
        }
        if let Some(x) = &self.explain {
            egui::CollapsingHeader::new("Правила для последней фразы")
                .default_open(true)
                .show(ui, |ui| {
                    ui.label(format!("Фрейм: {}", x.frame));
                    if let Some(w) = &x.winner {
                        ui.colored_label(GREEN, format!("Победит: {w}"));
                    }
                    for r in &x.rules {
                        let (c, verdict) = if r.passed {
                            (GREEN, "подошло")
                        } else {
                            (GRAY, "нет")
                        };
                        let why: Vec<String> = r
                            .conds
                            .iter()
                            .filter(|(_, ok)| !ok || r.passed)
                            .map(|(cond, ok)| format!("{cond}{}", if *ok { "" } else { " — нет" }))
                            .collect();
                        ui.colored_label(
                            c,
                            format!("{} [слой {}] {verdict}: {}", r.key, r.layer, why.join("; ")),
                        );
                    }
                });
        }
    }

    fn knowledge(&mut self, ui: &mut Ui) {
        let Some(m) = &self.matrix else { return };
        ui.horizontal(|ui| {
            ui.colored_label(GREEN, "правда");
            ui.colored_label(YELLOW, "слух");
            ui.colored_label(RED, "заблуждение");
            ui.colored_label(GRAY, "— не знает");
        });
        egui::ScrollArea::both().show(ui, |ui| {
            egui::Grid::new("speech_matrix")
                .striped(true)
                .show(ui, |ui| {
                    ui.label("");
                    for p in &m.people {
                        ui.label(RichText::new(p).strong());
                    }
                    ui.end_row();
                    for (ti, topic) in m.topics.iter().enumerate() {
                        ui.label(topic);
                        for row in &m.cells {
                            let (c, t) = match row.get(ti).copied().unwrap_or(Knows::No) {
                                Knows::Truth => (GREEN, "правда"),
                                Knows::Rumor => (YELLOW, "слух"),
                                Knows::Wrong => (RED, "заблуждение"),
                                Knows::No => (GRAY, "—"),
                            };
                            ui.colored_label(c, t);
                        }
                        ui.end_row();
                    }
                });
        });
    }

    fn words_page(&mut self, ui: &mut Ui) {
        ui.heading("Формы слова");
        ui.horizontal(|ui| {
            ui.label("Слово");
            ui.add(egui::TextEdit::singleline(&mut self.lemma).desired_width(160.0));
            ui.label("Индекс");
            ui.add(
                egui::TextEdit::singleline(&mut self.index)
                    .hint_text("мо 3a")
                    .desired_width(100.0),
            );
            if ui.button("Просклонять").clicked() {
                self.decline();
            }
        });
        match &self.words {
            Some(Ok(rows)) => {
                egui::Grid::new("speech_forms")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.label(RichText::new("падеж").strong());
                        ui.label(RichText::new("ед. число").strong());
                        ui.label(RichText::new("мн. число").strong());
                        ui.end_row();
                        for r in rows {
                            ui.label(r.case);
                            ui.label(&r.sg);
                            ui.label(&r.pl);
                            ui.end_row();
                        }
                    });
            }
            Some(Err(e)) => {
                ui.colored_label(RED, e);
            }
            None => {}
        }
        ui.separator();
        ui.heading("Непонятые фразы");
        let unknown = self
            .studio
            .as_ref()
            .map(Studio::unrecognized)
            .unwrap_or_default();
        if unknown.is_empty() {
            ui.label(
                RichText::new("Пока нет: они появятся после разговоров в превью.").color(GRAY),
            );
        }
        for (phrase, hints) in &unknown {
            ui.label(format!("«{phrase}»: {}", hints.join(", ")));
        }
        ui.horizontal(|ui| {
            ui.label("Синоним");
            ui.add(egui::TextEdit::singleline(&mut self.syn_word).desired_width(140.0));
            ui.label("для понятия");
            ui.add(
                egui::TextEdit::singleline(&mut self.syn_key)
                    .hint_text("demo.baron")
                    .desired_width(160.0),
            );
            if ui.button("Добавить").clicked() {
                self.add_synonym();
            }
        });
    }

    pub(crate) fn save_dirty(&mut self) {}

    pub(crate) fn has_unsaved(&self) -> bool {
        false
    }
}

/// Жители набора (у кого есть личное состояние): ключ и имя.
fn people(s: &Studio) -> Vec<(String, String)> {
    let pack = s.bench.sys.pack();
    pack.personas
        .iter()
        .map(|p| (pack.concept(p.who).key.clone(), s.bench.world.name(p.who)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Pos2, Rect, vec2};

    fn engine_set() -> SpeechUi {
        let mut s = SpeechUi::default();
        s.sync(None);
        assert!(s.error.is_none(), "{:?}", s.error);
        s
    }

    fn frame(ctx: &egui::Context, s: &mut SpeechUi) -> Vec<Request> {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0))),
            ..Default::default()
        };
        let mut req = Vec::new();
        let mut out = ctx.run_ui(input, |ui| {
            req = s.draw(ui);
        });
        out.textures_delta.clear();
        req
    }

    #[test]
    fn opens_the_engine_set_without_a_project() {
        let s = engine_set();
        assert!(!s.own);
        assert!(s.content.ends_with("dialog/ru"));
        assert!(
            s.people
                .iter()
                .any(|(k, n)| k == "demo.guard" && n == "Бран")
        );
        assert!(s.matrix.as_ref().is_some_and(|m| !m.topics.is_empty()));
    }

    #[test]
    fn preview_answers_and_explains() {
        let mut s = engine_set();
        s.who = "demo.guard".into();
        s.trust = 10;
        s.start();
        assert!(!s.log.is_empty(), "житель поздоровался");
        s.say("кому ты служишь?");
        let reply = s.log.last().unwrap();
        assert!(!reply.hero && reply.text.contains("служу"), "{reply:?}");
        let t = s.last.as_ref().unwrap();
        assert!(
            t.trace.iter().any(|sec| sec.step.starts_with("2.")),
            "разбор в трассировке"
        );
        let x = s.explain.as_ref().unwrap();
        assert!(x.frame.contains("core.serves"), "{}", x.frame);
        assert!(x.winner.is_some());

        // Доверие 40: стражник сразу просит помочь; кнопка выбора — та же реплика текстом.
        s.trust = 40;
        s.start();
        let choice = s.last.as_ref().unwrap().choices.first().cloned();
        assert_eq!(choice.as_deref(), Some("Помогу"), "{:?}", s.log);
        s.say("Помогу");
        let t = s.last.as_ref().unwrap();
        assert!(
            s.log.last().unwrap().text.contains("мельниц"),
            "{:?}",
            s.log
        );
        assert!(
            t.effects.iter().any(|e| e.contains("SetVar")),
            "{:?}",
            t.effects
        );
    }

    #[test]
    fn word_table_declines_by_index() {
        let mut s = engine_set();
        s.lemma = "стражник".into();
        s.index = "мо 3a".into();
        s.decline();
        let rows = s.words.clone().unwrap().unwrap();
        assert!(rows.iter().any(|r| r.sg == "стражника"), "{rows:?}");
        assert!(rows.iter().any(|r| r.pl == "стражники"), "{rows:?}");
    }

    #[test]
    fn engine_set_is_read_only_for_synonyms() {
        let mut s = engine_set();
        s.syn_key = "demo.baron".into();
        s.syn_word = "господин".into();
        s.add_synonym();
        assert_eq!(s.note.as_ref().map(|n| n.0), Some(YELLOW));
    }

    /// Свой набор проекта: синоним пишется в его файл, и после пересборки слово понятно.
    #[test]
    fn project_set_takes_a_synonym() {
        let tmp = std::env::temp_dir().join(format!("rech3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        copy_dir(
            &reyvec_files::engine_root().join("dialog/ru"),
            &tmp.join("dialog"),
        );
        let mut s = SpeechUi::default();
        s.sync(Some(&tmp));
        assert!(s.own && s.error.is_none(), "{:?}", s.error);
        s.syn_key = "demo.baron".into();
        s.syn_word = "господарь".into();
        s.add_synonym();
        assert_eq!(s.note.as_ref().map(|n| n.0), Some(GREEN), "{:?}", s.note);
        let world = std::fs::read_to_string(tmp.join("dialog/demo/world.ron")).unwrap();
        assert!(world.contains("господарь"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for e in std::fs::read_dir(from).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                copy_dir(&p, &to.join(e.file_name()));
            } else {
                std::fs::copy(&p, to.join(e.file_name())).unwrap();
            }
        }
    }

    #[test]
    fn every_page_draws() {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let mut s = engine_set();
        s.start();
        s.say("где барон?");
        s.lemma = "барон".into();
        s.index = "мо 1a".into();
        s.decline();
        for p in Page::ALL {
            s.page = p;
            frame(&ctx, &mut s);
            frame(&ctx, &mut s);
        }
    }
}
