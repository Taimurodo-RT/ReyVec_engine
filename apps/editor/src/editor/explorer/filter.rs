//! Фильтр проводника (А.5): по виду файла, по метке, по дате изменения.
//!
//! Включённый фильтр ищет и во вложенных папках открытой (как поиск): «Звуки» в корне —
//! все звуки проекта. Кнопка «Фильтр» в полосе команд горит, пока фильтр включён, рядом —
//! «×», снять всё. Фильтр живёт, пока его не сняли: переход в другую папку его не сбрасывает.
//!
//! «Не используются нигде» (А.4) — ассеты (модели, сетки, картинки, рисунки, звуки,
//! шрифты, скрипты), на которые не ссылается ни один файл проекта, по указателю ссылок
//! каркаса (`refs.rs`). Сцены, таблицы и заметки сюжета сюда не попадают: их никто и не
//! должен упоминать. «Со ссылками на пропавшее» — файлы, в которых есть ссылка на файл,
//! которого нет (`project_files::broken_refs`).

use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use super::*;
use crate::editor::labels::{COLORS, COUNT, Stage};

/// Группа видов файлов для фильтра.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Group {
    Models,
    Scenes,
    Pictures,
    Sounds,
    Video,
    Code,
    Fonts,
    Tables,
    Other,
}

impl Group {
    pub(super) const ALL: [Group; 9] = [
        Group::Models,
        Group::Scenes,
        Group::Pictures,
        Group::Sounds,
        Group::Video,
        Group::Code,
        Group::Fonts,
        Group::Tables,
        Group::Other,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Group::Models => "Модели и сетки",
            Group::Scenes => "Сцены",
            Group::Pictures => "Картинки и рисунки",
            Group::Sounds => "Звуки",
            Group::Video => "Видео",
            Group::Code => "Скрипты и код",
            Group::Fonts => "Шрифты",
            Group::Tables => "Таблицы данных",
            Group::Other => "Остальное",
        }
    }

    /// В какую группу попадает вид файла (`Item::kind`).
    pub(super) fn of(kind: &str) -> Group {
        match kind {
            "модель формы" | "3D-сетка" | "заготовка" => Group::Models,
            "сцена" | "сцена 2D" | "сцена 3D" => Group::Scenes,
            "картинка" | "рисунок" => Group::Pictures,
            "звук" => Group::Sounds,
            "видео" => Group::Video,
            "код" => Group::Code,
            "шрифт" => Group::Fonts,
            "таблица" => Group::Tables,
            _ => Group::Other,
        }
    }
}

/// Когда менялся.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Age {
    #[default]
    Any,
    Day,
    Week,
    Month,
}

impl Age {
    const ALL: [Age; 4] = [Age::Any, Age::Day, Age::Week, Age::Month];

    fn label(self) -> &'static str {
        match self {
            Age::Any => "Когда угодно",
            Age::Day => "За сутки",
            Age::Week => "За неделю",
            Age::Month => "За месяц",
        }
    }

    fn span(self) -> Option<Duration> {
        let day = 24 * 60 * 60;
        match self {
            Age::Any => None,
            Age::Day => Some(Duration::from_secs(day)),
            Age::Week => Some(Duration::from_secs(7 * day)),
            Age::Month => Some(Duration::from_secs(30 * day)),
        }
    }
}

/// Что показывать.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Filter {
    /// Виды (пусто — любые).
    pub(super) groups: Vec<Group>,
    /// Метка (нет — любая или без меток).
    pub(super) label: Option<u8>,
    pub(super) age: Age,
    /// Только ассеты, на которые никто не ссылается (А.4).
    pub(super) unused: bool,
    /// Только файлы со ссылками на пропавшие файлы (А.4).
    pub(super) broken: bool,
    /// Ступень готовности (Фб.6): нет — любая; `Some(None)` — без отметки.
    pub(super) stage: Option<Option<Stage>>,
}

/// Что фильтру нужно знать о проекте целиком (собирается один раз на перечитывание).
#[derive(Default)]
pub(super) struct Facts {
    /// Указатель ссылок (`None` — ещё собирается).
    pub(super) index: Option<Arc<crate::editor::refs::Index>>,
    /// Файлы со ссылками на пропавшее (ключи путей).
    pub(super) broken: HashSet<String>,
}

/// Может ли на такой файл кто-то ссылаться (для «не используются нигде»).
pub(super) fn is_asset(kind: &str) -> bool {
    matches!(
        Group::of(kind),
        Group::Models | Group::Pictures | Group::Sounds | Group::Video | Group::Fonts | Group::Code
    )
}

impl Filter {
    pub(super) fn active(&self) -> bool {
        *self != Filter::default()
    }

    /// Сколько условий включено (для кнопки «Фильтр · 2»).
    fn count(&self) -> usize {
        usize::from(!self.groups.is_empty())
            + usize::from(self.label.is_some())
            + usize::from(self.age != Age::Any)
            + usize::from(self.unused)
            + usize::from(self.broken)
            + usize::from(self.stage.is_some())
    }

    /// Проходит ли файл. Папки фильтр не показывает: он ищет файлы.
    pub(super) fn keeps(
        &self,
        item: &Item,
        marks: &[u8],
        stage: Option<Stage>,
        now: SystemTime,
        facts: &Facts,
    ) -> bool {
        if item.folder {
            return false;
        }
        if let Some(want) = self.stage
            && stage != want
        {
            return false;
        }
        if self.unused {
            if !is_asset(item.kind) {
                return false;
            }
            // Указатель ещё собирается: пока не показываем никого (список скажет «Ищу ссылки…»).
            let Some(index) = &facts.index else {
                return false;
            };
            if !index.users_of(&item.path).is_empty() {
                return false;
            }
        }
        if self.broken && !facts.broken.contains(&pf::path_key(&item.path)) {
            return false;
        }
        if !self.groups.is_empty() && !self.groups.contains(&Group::of(item.kind)) {
            return false;
        }
        if let Some(l) = self.label
            && !marks.contains(&l)
        {
            return false;
        }
        if let Some(span) = self.age.span() {
            let fresh = item
                .modified
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|ago| ago <= span)
                // Время файла в будущем (часы сбились) — считаем свежим.
                || item.modified.is_some_and(|m| m > now);
            if !fresh {
                return false;
            }
        }
        true
    }
}

impl Explorer {
    /// Оставить в списке только то, что проходит фильтр.
    pub(super) fn apply_filter(&self, items: &mut Vec<Item>) {
        let now = SystemTime::now();
        let facts = self.facts();
        items.retain(|i| {
            self.filter
                .keeps(i, &self.marks(&i.path), self.stage(&i.path), now, &facts)
        });
    }

    /// Указатель ссылок и файлы с пропавшими ссылками — только если фильтр о них спрашивает.
    fn facts(&self) -> Facts {
        let Some(project) = &self.project else {
            return Facts::default();
        };
        Facts {
            index: self
                .filter
                .unused
                .then(|| crate::editor::refs::current(project))
                .flatten(),
            broken: if self.filter.broken {
                pf::broken_refs(project)
                    .into_iter()
                    .map(|(f, ..)| pf::path_key(&f))
                    .collect()
            } else {
                HashSet::new()
            },
        }
    }

    /// Указатель ссылок ещё собирается, а фильтр «не используются» включён.
    pub(super) fn waiting_for_refs(&self) -> bool {
        self.filter.unused
            && self
                .project
                .as_ref()
                .is_some_and(|p| crate::editor::refs::current(p).is_none())
    }

    /// Все файлы открытой папки и вложенных, которые проходят фильтр (не больше
    /// `SEARCH_LIMIT`: считаются только подошедшие).
    pub(super) fn filtered_walk(&self) -> Vec<Item> {
        let now = SystemTime::now();
        let facts = self.facts();
        let mut out = Vec::new();
        let mut stack = vec![(self.dir.clone(), 0usize)];
        while let Some((dir, depth)) = stack.pop() {
            for p in read_dir(&dir) {
                if out.len() >= SEARCH_LIMIT {
                    return out;
                }
                let Some(item) = Item::read(p) else {
                    continue;
                };
                if item.folder {
                    if depth < 10 {
                        stack.push((item.path, depth + 1));
                    }
                } else if self.filter.keeps(
                    &item,
                    &self.marks(&item.path),
                    self.stage(&item.path),
                    now,
                    &facts,
                ) {
                    out.push(item);
                }
            }
        }
        out
    }

    /// Кнопка «Фильтр» с меню и «×» рядом (в полосе команд, справа налево).
    pub(super) fn filter_button(&mut self, ui: &mut Ui) {
        let before = self.filter.clone();
        if self.filter.active() && icon(ui, Glyph::Close, "Снять фильтр", true).clicked()
        {
            self.filter = Filter::default();
        }
        let text = if self.filter.active() {
            RichText::new(format!("Фильтр · {}", self.filter.count())).color(ACCENT)
        } else {
            RichText::new("Фильтр")
        };
        ui.menu_button(text, |ui| {
            ui.label(RichText::new("Вид").color(MUTED).small());
            for g in Group::ALL {
                let mut on = self.filter.groups.contains(&g);
                if ui.checkbox(&mut on, g.label()).changed() {
                    if on {
                        self.filter.groups.push(g);
                    } else {
                        self.filter.groups.retain(|x| *x != g);
                    }
                }
            }
            ui.separator();
            ui.label(RichText::new("Метка").color(MUTED).small());
            if ui.radio(self.filter.label.is_none(), "Любая").clicked() {
                self.filter.label = None;
            }
            for i in 0..COUNT as u8 {
                let name = self.labels.name(i as usize);
                let r = ui.radio(self.filter.label == Some(i), format!("    {name}"));
                // Цветной кружок метки перед названием.
                let c = r.rect.left_center() + vec2(26.0, 0.0);
                ui.painter().circle_filled(c, 5.0, COLORS[i as usize]);
                if r.clicked() {
                    self.filter.label = Some(i);
                }
            }
            ui.separator();
            ui.label(RichText::new("Готовность").color(MUTED).small());
            let counts = self.labels.stage_counts();
            if ui.radio(self.filter.stage.is_none(), "Любая").clicked() {
                self.filter.stage = None;
            }
            for (s, n) in Stage::ALL.into_iter().zip(counts) {
                let text = RichText::new(format!("{} · {n}", s.label())).color(s.color());
                if ui
                    .radio(self.filter.stage == Some(Some(s)), text)
                    .on_hover_text(s.hint())
                    .clicked()
                {
                    self.filter.stage = Some(Some(s));
                }
            }
            if ui
                .radio(self.filter.stage == Some(None), "Без отметки")
                .clicked()
            {
                self.filter.stage = Some(None);
            }
            ui.separator();
            ui.label(RichText::new("Ссылки").color(MUTED).small());
            ui.checkbox(&mut self.filter.unused, "Не используются нигде")
                .on_hover_text(
                    "Модели, картинки, звуки, шрифты и скрипты, на которые не ссылается ни \
                     одна сцена, модель, таблица, экран или скрипт проекта",
                );
            ui.checkbox(&mut self.filter.broken, "Со ссылками на пропавшие файлы")
                .on_hover_text("Файлы, где упомянут файл, которого больше нет");
            ui.separator();
            ui.label(RichText::new("Изменён").color(MUTED).small());
            for a in Age::ALL {
                if ui.radio(self.filter.age == a, a.label()).clicked() {
                    self.filter.age = a;
                }
            }
            ui.separator();
            ui.label(
                RichText::new("Фильтр ищет и во вложенных папках")
                    .color(MUTED)
                    .small(),
            );
            if ui
                .add_enabled(self.filter.active(), egui::Button::new("Снять фильтр"))
                .clicked()
            {
                self.filter = Filter::default();
                ui.close();
            }
        })
        .response
        .on_hover_text("Показать только нужные файлы: по виду, метке, дате");
        if self.filter != before {
            self.listed_at = None;
        }
    }
}
