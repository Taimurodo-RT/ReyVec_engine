//! Сводка главы (Сю.31): что в главе есть и что в ней ещё доделать.
//!
//! Кнопка «≡» у главы на доске (Сю.27) открывает рядом со столбцом карточку сводки:
//! сколько сцен, реплик и слов, сколько реплик без звука голоса, а ниже — список дел со
//! ссылками: ошибки и предупреждения проверки в сценах главы, сцены без строки «что
//! происходит» и без места, недопереведённые языки, задания, которые глава начинает, а
//! закончить их негде. Щелчок по делу открывает, где его делать.

use egui::{RichText, Stroke, Ui, vec2};
use reyvec_story::translate::{dialog_entries, text_in};
use reyvec_story::{Node, Problem, Story, Value};

use super::super::theme::*;
use super::board::{NO_CHAPTER, chapter_of};
use super::lanes::{Src, lanes};
use super::{Item, StoryUi, file_of, lang_name, muted, title_or_id};
use crate::editor::story_refs::Script;

/// Ширина карточки сводки.
const WIDTH: f32 = 300.0;

/// Дело из сводки: что сделать и где.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Todo {
    pub text: String,
    pub item: Item,
    /// Ошибка (красным), а не просто недоделка.
    pub bad: bool,
}

/// Сводка главы.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Summary {
    pub scenes: usize,
    /// Реплики и строки модели.
    pub lines: usize,
    /// Слова в репликах, вариантах ответа и запасных текстах модели.
    pub words: usize,
    /// Реплик без звука голоса (озвучка — Сю.22).
    pub no_voice: usize,
    /// Задания, которые глава начинает, и где они кончаются.
    pub quests: Vec<String>,
    pub todo: Vec<Todo>,
}

fn words(t: &str) -> usize {
    t.split_whitespace().count()
}

/// Имя главы для людей.
fn chapter_name(ch: &str) -> &str {
    if ch.is_empty() { NO_CHAPTER } else { ch }
}

/// Сводка главы `chapter` (`""` — диалоги без главы).
pub(super) fn summary(
    s: &Story,
    scripts: &[Script],
    problems: &[Problem],
    chapter: &str,
) -> Summary {
    let mut out = Summary::default();
    let dialogs: Vec<_> = s
        .dialogs
        .values()
        .filter(|d| chapter_of(s, &d.id) == chapter)
        .collect();
    out.scenes = dialogs.len();
    let mut started: Vec<String> = Vec::new();
    for d in &dialogs {
        let item = Item::Dialog(d.id.clone());
        let title = title_or_id(&d.title, &d.id);
        for n in &d.nodes {
            match n {
                Node::Line {
                    who,
                    text,
                    settings,
                    choices,
                    ..
                } => {
                    out.lines += 1;
                    out.words +=
                        words(text) + choices.iter().map(|c| words(&c.text)).sum::<usize>();
                    let under = s
                        .characters
                        .get(who)
                        .map(|c| c.lines.clone())
                        .unwrap_or_default();
                    if settings.over(&d.lines).over(&under).voice.is_none() {
                        out.no_voice += 1;
                    }
                }
                Node::Generate { fallback, .. } => {
                    out.lines += 1;
                    out.words += words(fallback);
                }
                Node::Event { name, args, .. } if name == "quest.start" => {
                    if let Some(Value::Text(q)) = args.first()
                        && !started.contains(q)
                    {
                        started.push(q.clone());
                    }
                }
                _ => {}
            }
        }
        // Проверка: сначала ошибки, потом предупреждения.
        let file = file_of(s, &item);
        let mut mine: Vec<&Problem> = problems.iter().filter(|p| p.file == file).collect();
        mine.sort_by_key(|p| p.warning);
        for p in mine {
            out.todo.push(Todo {
                text: format!("{} — {}", p.text, title),
                item: item.clone(),
                bad: !p.warning,
            });
        }
        if d.about.trim().is_empty() {
            out.todo.push(Todo {
                text: format!("«{title}»: не написано, что происходит"),
                item: item.clone(),
                bad: false,
            });
        }
        if d.place.trim().is_empty() {
            out.todo.push(Todo {
                text: format!("«{title}»: не указано место"),
                item: item.clone(),
                bad: false,
            });
        }
    }
    // Переводы.
    let entries: Vec<_> = dialogs.iter().flat_map(|d| dialog_entries(d)).collect();
    for code in s.lang.keys() {
        let missing = entries.iter().filter(|e| !text_in(s, e, code).1).count();
        if missing > 0 {
            out.todo.push(Todo {
                text: format!(
                    "{}: не переведено {missing} из {} строк",
                    lang_name(code),
                    entries.len()
                ),
                item: Item::Lang(code.clone()),
                bad: false,
            });
        }
    }
    // Задания, которые глава начинает: где они кончаются.
    for q in started {
        let title = s
            .quests
            .get(&q)
            .map_or_else(|| q.clone(), |x| title_or_id(&x.title, &x.id));
        let l = lanes(s, scripts, &q);
        let mut ends: Vec<String> = Vec::new();
        for src in &l.completers {
            let at = match src {
                Src::Dialog(d, _) => {
                    let ch = chapter_of(s, d);
                    if ch == chapter {
                        "в этой главе".to_string()
                    } else {
                        format!("в главе «{}»", chapter_name(&ch))
                    }
                }
                Src::Script(..) => "в скрипте".to_string(),
            };
            if !ends.contains(&at) {
                ends.push(at);
            }
        }
        if ends.is_empty() {
            out.todo.push(Todo {
                text: format!("Задание «{title}» начинается здесь, но нигде не заканчивается"),
                item: Item::Quest(q.clone()),
                bad: true,
            });
        } else {
            out.quests
                .push(format!("«{title}»: заканчивается {}", ends.join(", ")));
        }
    }
    out
}

impl StoryUi {
    /// Карточка сводки рядом со столбцом главы. Возвращает, что открыть.
    pub(super) fn summary_column(&mut self, ui: &mut Ui, chapter: &str) -> Option<Item> {
        let sum = summary(&self.story, &self.scripts, &self.problems, chapter);
        let mut open = None;
        egui::Frame::new()
            .fill(PANEL)
            .stroke(Stroke::new(LINE, BORDER))
            .corner_radius(RADIUS_M)
            .inner_margin(vec2(GAP_L, GAP_L))
            .show(ui, |ui| {
                ui.vertical(|ui| self.summary_body(ui, chapter, &sum, &mut open));
            });
        open
    }

    fn summary_body(&self, ui: &mut Ui, chapter: &str, sum: &Summary, open: &mut Option<Item>) {
        ui.set_width(WIDTH);
        ui.label(
            RichText::new(format!("Сводка: {}", chapter_name(chapter)))
                .strong()
                .color(TEXT)
                .size(FONT_BODY + 2.0),
        );
        ui.add_space(GAP_S);
        muted(
            ui,
            &format!(
                "Сцен: {} · реплик: {} · слов: {}",
                sum.scenes, sum.lines, sum.words
            ),
        );
        if sum.no_voice > 0 {
            muted(ui, &format!("Без звука голоса: {} реплик", sum.no_voice));
        }
        for q in &sum.quests {
            muted(ui, q);
        }
        ui.add_space(GAP_M);
        if sum.todo.is_empty() {
            ui.horizontal(|ui| {
                super::mark(ui, "check", GOOD);
                ui.label(RichText::new("Доделывать нечего").color(GOOD));
            });
        } else {
            ui.label(
                RichText::new(format!("Доделать: {}", sum.todo.len()))
                    .color(TEXT)
                    .size(FONT_SMALL + 1.0),
            );
        }
        for t in &sum.todo {
            let (icon, color) = if t.bad {
                ("circle-exclamation-point", BAD)
            } else {
                ("circle", ACCENT)
            };
            let r = ui
                .horizontal(|ui| {
                    super::mark(ui, icon, color);
                    ui.add(
                        egui::Button::new(RichText::new(&t.text).color(if t.bad {
                            BAD
                        } else {
                            TEXT
                        }))
                        .frame(false)
                        .wrap(),
                    )
                })
                .inner
                .on_hover_text("Открыть");
            if r.clicked() {
                *open = Some(t.item.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_counts_lines_and_lists_what_to_finish() {
        let (s, problems) = Story::from_texts(reyvec_story::EXAMPLE);
        let sum = summary(&s, &[], &problems, "");
        assert_eq!(sum.scenes, s.dialogs.len());
        assert!(sum.lines > 10 && sum.words > sum.lines, "{sum:?}");
        // В примере нет звука голоса — все реплики без него.
        assert!(sum.no_voice > 0);
        // «Меч для героя» начинается и кончается в приветствии кузнеца.
        assert!(
            sum.quests.iter().any(|q| q.contains("в этой главе")),
            "{:?}",
            sum.quests
        );
        // Английский переведён не весь — дело со ссылкой на перевод.
        if s.lang.contains_key("en") {
            assert!(sum.todo.iter().any(|t| t.item == Item::Lang("en".into())));
        }
        // Глава, которой нет, — пустая сводка.
        assert_eq!(summary(&s, &[], &problems, "Нет такой"), Summary::default());
    }

    #[test]
    fn quest_that_never_ends_is_a_red_todo() {
        let (mut s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        // Убираем «отдал меч» — задание «Меч» больше нигде не кончается.
        for d in s.dialogs.values_mut() {
            for n in &mut d.nodes {
                if let Node::Event { name, .. } = n
                    && name == "quest.complete"
                {
                    *name = "memory.forget".into();
                }
            }
        }
        let sum = summary(&s, &[], &[], "");
        assert!(
            sum.todo
                .iter()
                .any(|t| t.bad && t.item == Item::Quest("mech".into())),
            "{:?}",
            sum.todo
        );
    }
}
