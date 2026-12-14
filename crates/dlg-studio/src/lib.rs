//! dlg-studio: всё, что нужно вкладке «Речь» редактора, но без интерфейса.
//!
//! Редактор (egui в ReyVec) только рисует то, что возвращают эти функции, поэтому
//! логику редактора можно проверять обычными тестами:
//!
//! - сборка содержимого и список проблем с файлом и строкой ([`Studio::issues`]);
//! - словарь: таблица всех форм слова по индексу ([`word_table`]);
//! - превью разговора с трассировкой по шагам ([`Studio::preview_say`]);
//! - проверка правил на примере фразы ([`Studio::explain`]);
//! - непонятые фразы и добавление синонима прямо в исходник ([`Studio::add_synonym`]);
//! - матрица «кто что знает» с правдой, слухами и заблуждениями ([`Studio::knowledge`]).

use std::path::{Path, PathBuf};

use dlg_core::RuleCheck;
use dlg_lang::{Case, Language, Number};
use dlg_testkit::{Bench, build_content};
use dlg_types::*;

// ---------------------------------------------------------------------------
// Проблемы сборки

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Hole,
}

/// Одна проблема содержимого: для списка в редакторе с переходом к строке.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    /// Файл относительно папки содержимого: `demo/world.ron`.
    pub file: Option<String>,
    pub line: Option<usize>,
    pub text: String,
    /// Строка исходника, если найдена.
    pub snippet: Option<String>,
}

impl Issue {
    /// Разобрать сообщение сборщика вида `file:line[:col]: текст\n    N | строка`.
    pub fn parse(severity: Severity, msg: &str) -> Issue {
        let (head, snippet) = match msg.split_once('\n') {
            Some((h, s)) => (h, s.split_once(" | ").map(|(_, t)| t.trim().to_string())),
            None => (msg, None),
        };
        let mut file = None;
        let mut line = None;
        let mut text = head.to_string();
        if let Some((f, rest)) = head.split_once(':')
            && f.ends_with(".ron")
        {
            file = Some(f.to_string());
            text = rest.trim_start().to_string();
            // «12: …» или «12:5: …»
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse() {
                line = Some(n);
                let after = &rest[digits.len()..];
                let after = after
                    .strip_prefix(':')
                    .map(|a| a.trim_start_matches(|c: char| c.is_ascii_digit()))
                    .unwrap_or(after);
                text = after.trim_start_matches(':').trim().to_string();
            }
        }
        Issue {
            severity,
            file,
            line,
            text,
            snippet,
        }
    }
}

// ---------------------------------------------------------------------------
// Словарь

/// Строка таблицы форм: падеж, единственное, множественное.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordRow {
    pub case: &'static str,
    pub sg: String,
    pub pl: String,
}

/// Все формы слова по индексу Зализняка — то, что автор видит при добавлении слова.
pub fn word_table(lang: &dyn Language, lemma: &str, index: &str) -> Result<Vec<WordRow>, String> {
    let p = lang.noun(lemma, index).map_err(|e| e.0)?;
    let mut rows: Vec<WordRow> = Case::ALL
        .iter()
        .map(|c| WordRow {
            case: c.tag(),
            sg: p.form(*c, Number::Sg).to_string(),
            pl: p.form(*c, Number::Pl).to_string(),
        })
        .collect();
    if p.forms.len() > 12 {
        rows.push(WordRow {
            case: Case::Loc.tag(),
            sg: p.form(Case::Loc, Number::Sg).to_string(),
            pl: p.form(Case::Loc, Number::Pl).to_string(),
        });
    }
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Трассировка

/// Раздел трассировки для окна «почему»: шаг и его строки.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceSection {
    pub step: &'static str,
    pub lines: Vec<String>,
}

/// Разложить трассировку хода по шагам дизайн-документа.
pub fn group_trace(trace: &Trace) -> Vec<TraceSection> {
    let step_of = |sec: &str| -> &'static str {
        match sec {
            "контекст" => "1. Контекст персонажа",
            "разбор" | "фрейм" => "2. Разбор ввода",
            "маршрут" | "сцена" => "3. Менеджер разговора",
            "правила" => "3. Выбор правила",
            "решение" | "врата" | "факты" => "4. Решение персонажа",
            "шаблон" | "фраза" | "добавка" | "новость" | "микросюжет" => {
                "5. Фраза"
            }
            "отделка" => "6. Отделка",
            _ => "Прочее",
        }
    };
    let mut out: Vec<TraceSection> = Vec::new();
    for (sec, line) in &trace.entries {
        let step = step_of(sec);
        match out.last_mut() {
            Some(s) if s.step == step => s.lines.push(line.clone()),
            _ => out.push(TraceSection {
                step,
                lines: vec![line.clone()],
            }),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Превью и проверка

#[derive(Clone, Debug, Default)]
pub struct PreviewLine {
    pub speaker: String,
    pub text: String,
    pub lie: bool,
    pub rumor: bool,
}

/// Ход превью: реплики, трассировка по шагам, эффекты для игры, подсказки.
#[derive(Clone, Debug, Default)]
pub struct PreviewTurn {
    pub lines: Vec<PreviewLine>,
    pub trace: Vec<TraceSection>,
    pub effects: Vec<String>,
    pub topics: Vec<String>,
    pub choices: Vec<String>,
    pub ended: bool,
}

#[derive(Clone, Debug)]
pub struct Explain {
    pub frame: String,
    pub rules: Vec<RuleCheck>,
    /// Какое правило победит (первое прошедшее; при равенстве решает зерно).
    pub winner: Option<String>,
}

/// Кто что знает: клетка матрицы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knows {
    No,
    /// Знает правду.
    Truth,
    /// Знает правду со слов (слух, достоверность ниже 90).
    Rumor,
    /// Верит неправде (заблуждение или чужая ложь).
    Wrong,
}

#[derive(Clone, Debug)]
pub struct Matrix {
    pub people: Vec<String>,
    /// Темы-строки: «барон — где — ?».
    pub topics: Vec<String>,
    pub cells: Vec<Vec<Knows>>,
}

/// Состояние редактора.
pub struct Studio {
    pub content: PathBuf,
    pub bench: Bench,
    issues: Vec<Issue>,
    conv: Option<ConvId>,
}

impl Studio {
    pub fn open(content: &Path) -> Result<Studio, String> {
        let bench = Bench::new(content, 1)?;
        let mut s = Studio {
            content: content.to_path_buf(),
            bench,
            issues: Vec::new(),
            conv: None,
        };
        s.collect_issues();
        Ok(s)
    }

    fn collect_issues(&mut self) {
        let dirs = match dlg_build::layer_dirs(&self.content) {
            Ok(d) => d,
            Err(e) => {
                self.issues = vec![Issue::parse(Severity::Error, &e)];
                return;
            }
        };
        let r = dlg_build::build_from_dirs(&dirs).report;
        let mut v: Vec<Issue> = r
            .errors
            .iter()
            .map(|m| Issue::parse(Severity::Error, m))
            .chain(
                r.warnings
                    .iter()
                    .map(|m| Issue::parse(Severity::Warning, m)),
            )
            .chain(r.holes.iter().map(|m| Issue::parse(Severity::Hole, m)))
            .collect();
        v.sort_by_key(|i| i.severity);
        self.issues = v;
    }

    pub fn issues(&self) -> &[Issue] {
        &self.issues
    }

    /// Пересобрать после правки файлов. При успехе пакет подменяется в превью
    /// с сохранением состояния; при ошибках превью остаётся на старом пакете.
    pub fn rebuild(&mut self) -> Result<(), String> {
        self.collect_issues();
        let (pack, _) = build_content(&self.content)?;
        self.bench.world.set_pack(pack.clone());
        self.bench.sys.swap_pack(pack)
    }

    /// Формы слова, как их собрал пакет.
    pub fn concept_forms(&self, key: &str) -> Option<Vec<WordRow>> {
        let pack = self.bench.sys.pack();
        let c = pack.concept(pack.concept_by_key(key)?);
        let rows = Case::ALL
            .iter()
            .enumerate()
            .map(|(i, cs)| WordRow {
                case: cs.tag(),
                sg: c.name.forms[i].clone(),
                pl: c.name.forms[6 + i].clone(),
            })
            .collect();
        Some(rows)
    }

    pub fn word_table(&self, lemma: &str, index: &str) -> Result<Vec<WordRow>, String> {
        word_table(self.bench.sys.language(), lemma, index)
    }

    pub fn set_trust(&mut self, who: &str, v: i32) {
        self.bench.set_trust(who, v);
    }

    fn turn(&mut self, t: &Turn) -> PreviewTurn {
        self.bench.world.apply(&t.effects);
        let w = &self.bench.world;
        PreviewTurn {
            lines: t
                .lines
                .iter()
                .map(|l| PreviewLine {
                    speaker: w.name(l.speaker),
                    text: l.text.clone(),
                    lie: l.marks.lie.is_some(),
                    rumor: l.marks.rumor,
                })
                .collect(),
            trace: t.trace.as_ref().map(group_trace).unwrap_or_default(),
            effects: t
                .effects
                .iter()
                .filter(|e| e.owner() == EffectOwner::Engine)
                .map(|e| format!("{e:?}"))
                .collect(),
            topics: t.hints.topics.iter().map(|(_, l)| l.clone()).collect(),
            choices: t.hints.choices.iter().map(|(_, l)| l.clone()).collect(),
            ended: t.ended,
        }
    }

    /// Начать превью-разговор с персонажем (ключ понятия).
    pub fn preview_start(&mut self, who: &str) -> Result<PreviewTurn, String> {
        let id = self
            .bench
            .world
            .id(who)
            .ok_or_else(|| format!("нет персонажа «{who}»"))?;
        self.bench.sys.trace = true;
        if let Some(c) = self.conv.take() {
            let t = self.bench.send(c, PlayerInput::Bye);
            self.bench.world.apply(&t.effects);
        }
        let hero = self.bench.world.hero;
        let (c, t) = self
            .bench
            .sys
            .begin(&self.bench.world, id, hero, ConvMode::Spoken);
        self.conv = Some(c);
        Ok(self.turn(&t))
    }

    pub fn preview_say(&mut self, text: &str) -> Result<PreviewTurn, String> {
        let c = self.conv.ok_or("разговор не начат")?;
        let t = self
            .bench
            .sys
            .input(&self.bench.world, c, PlayerInput::Text(text.into()));
        let out = self.turn(&t);
        if out.ended {
            self.conv = None;
        }
        Ok(out)
    }

    /// Какие правила подходят к фразе и почему остальные — нет.
    pub fn explain(&self, who: &str, text: &str) -> Result<Explain, String> {
        let id = self
            .bench
            .world
            .id(who)
            .ok_or_else(|| format!("нет персонажа «{who}»"))?;
        let (frame, rules) =
            self.bench
                .sys
                .explain_rules(&self.bench.world, id, self.bench.world.hero, text);
        let pack = self.bench.sys.pack();
        let key =
            |c: Option<ConceptId>| c.map_or("—".to_string(), |c| pack.concept(c).key.clone());
        let frame = format!(
            "акт {}, предмет {}, отношение {}, объект {}",
            frame.act.map_or("—", |a| a.name_ru()),
            key(frame.subject),
            frame
                .relation
                .map_or("—".into(), |r| pack.relation(r).key.clone()),
            key(frame.object)
        );
        let winner = rules.iter().find(|r| r.passed).map(|r| r.key.clone());
        Ok(Explain {
            frame,
            rules,
            winner,
        })
    }

    pub fn unrecognized(&self) -> Vec<(String, Vec<String>)> {
        self.bench.sys.unrecognized_report()
    }

    /// Добавить синоним понятию прямо в исходный файл слоя и пересобрать.
    /// Возвращает изменённый файл.
    pub fn add_synonym(&mut self, key: &str, word: &str) -> Result<PathBuf, String> {
        let file = find_concept_file(&self.content, key)?;
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let new = insert_synonym(&text, key, word)?;
        std::fs::write(&file, new).map_err(|e| e.to_string())?;
        self.rebuild()?;
        Ok(file)
    }

    /// Матрица знаний: персонажи × (субъект, отношение) по фактам мира.
    pub fn knowledge(&self) -> Matrix {
        let sys = &self.bench.sys;
        let pack = sys.pack();
        let w = &self.bench.world;
        let people: Vec<CharId> = pack.personas.iter().map(|p| p.who).collect();
        let mut keys: Vec<FactKey> = Vec::new();
        for f in &w.truth {
            if !keys.contains(&f.key()) {
                keys.push(f.key());
            }
        }
        let topics = keys
            .iter()
            .map(|k| {
                format!(
                    "{} — {}",
                    pack.concept(k.subject).key,
                    pack.relation(k.relation).key
                )
            })
            .collect();
        let cells = people
            .iter()
            .map(|p| {
                let known = sys.knowledge_of(*p);
                keys.iter()
                    .map(|k| {
                        let truth: Vec<&Fact> = w.truth.iter().filter(|f| f.key() == *k).collect();
                        let mine: Vec<&Fact> = known.iter().filter(|f| f.key() == *k).collect();
                        if mine.is_empty() {
                            Knows::No
                        } else if mine
                            .iter()
                            .any(|m| truth.iter().any(|t| t.object == m.object))
                        {
                            if mine.iter().all(|m| m.certainty >= 90) {
                                Knows::Truth
                            } else {
                                Knows::Rumor
                            }
                        } else {
                            Knows::Wrong
                        }
                    })
                    .collect()
            })
            .collect();
        Matrix {
            people: people.iter().map(|p| w.name(*p)).collect(),
            topics,
            cells,
        }
    }
}

fn find_concept_file(content: &Path, key: &str) -> Result<PathBuf, String> {
    let needle = format!("key: \"{key}\"");
    for dir in dlg_build::layer_dirs(content)? {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "ron"))
            .collect();
        files.sort();
        for f in files {
            if std::fs::read_to_string(&f).is_ok_and(|t| t.contains(&needle)) {
                return Ok(f);
            }
        }
    }
    Err(format!("понятие «{key}» не найдено в исходниках"))
}

/// Вставить синоним в запись понятия: в существующий `syn: [...]` или новым полем.
pub fn insert_synonym(text: &str, key: &str, word: &str) -> Result<String, String> {
    let needle = format!("key: \"{key}\"");
    let start = text
        .find(&needle)
        .ok_or_else(|| format!("нет записи «{key}»"))?;
    // Граница записи: следующая запись понятия или конец списка.
    let rest = &text[start + needle.len()..];
    let end_rel = rest.find("(key: ").unwrap_or(rest.len());
    let entry = &rest[..end_rel];
    let quoted = format!("\"{word}\"");
    if entry.contains(&quoted) {
        return Err(format!("у «{key}» уже есть «{word}»"));
    }
    let abs = start + needle.len();
    if let Some(p) = entry.find("syn: [") {
        let at = abs + p + "syn: [".len();
        return Ok(format!("{}{quoted}, {}", &text[..at], &text[at..]));
    }
    Ok(format!("{}, syn: [{quoted}]{}", &text[..abs], &text[abs..]))
}
