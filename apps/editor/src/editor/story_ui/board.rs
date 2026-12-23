//! Доска глав (Сю.27): сюжет целиком, как пробковая доска писателя.
//!
//! Главы — столбцы: это папки первого уровня в `story/dialogs/` (Сю.18), диалоги без
//! папки — в столбце «Без главы». Сцена — карточка диалога: портрет того, кто говорит,
//! название, место и одна строка «что происходит» (`Dialog::about`, `Dialog::place`; игра
//! их не читает). Карточку тащат мышью внутри главы и в другую главу — файл диалога
//! переезжает в папку главы. Щелчок выбирает карточку (у выбранной можно поправить строку
//! и место), двойной щелчок открывает диалог. Порядок глав и сцен хранится в
//! `story/doska.ron` — его читает только редактор.

use std::collections::BTreeMap;
use std::path::Path;

use egui::{Align2, FontId, Pos2, Rect, RichText, Sense, Stroke, TextEdit, Ui, vec2};
use reyvec_story::Node;
use serde::{Deserialize, Serialize};

use super::super::menu;
use super::super::theme::*;
use super::folders::sub_of;
use super::{Folder, Item, StoryUi, Wide, file_of, muted, parse_hex, portrait, title_or_id};

/// Файл порядка доски в папке сюжета.
pub(super) const FILE: &str = "doska.ron";
/// Ширина столбца главы.
const COLUMN: f32 = 270.0;
/// Портрет на карточке.
const FACE: f32 = 40.0;
/// Имя столбца диалогов без папки.
pub(super) const NO_CHAPTER: &str = "Без главы";

/// Порядок глав и сцен на доске.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct BoardFile {
    /// Главы слева направо (имена папок); новых здесь нет — они встают в конец.
    pub chapters: Vec<String>,
    /// Сцены главы сверху вниз (имена диалогов в коде); глава без папки — `""`.
    pub scenes: BTreeMap<String, Vec<String>>,
}

impl BoardFile {
    pub(super) fn load(story: &Path) -> Self {
        std::fs::read_to_string(story.join(FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub(super) fn save(&self, story: &Path) -> std::io::Result<()> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(std::io::Error::other)?;
        crate::editor::disk::write(
            story.join(FILE),
            format!("// Порядок доски глав «Сюжета»: читает только редактор.\n{text}\n"),
        )
    }
}

/// Тащимая карточка сцены.
#[derive(Clone, Debug)]
struct Dragged(String);

/// Столбец доски: глава и её сцены по порядку.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Column {
    pub chapter: String,
    pub scenes: Vec<String>,
}

/// Глава диалога: первая папка его пути (`Глава 1/Кузня` → `Глава 1`).
pub(super) fn chapter_of(s: &reyvec_story::Story, id: &str) -> String {
    let sub = sub_of(s, &Item::Dialog(id.into()));
    sub.split('/').next().unwrap_or("").to_string()
}

/// Столбцы доски: главы по порядку из файла, затем новые по алфавиту; сцены — по порядку
/// из файла, затем остальные по названию. «Без главы» — первым, если там что-то есть.
pub(super) fn columns(
    s: &reyvec_story::Story,
    folders: &[String],
    order: &BoardFile,
) -> Vec<Column> {
    let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in s.dialogs.keys() {
        by.entry(chapter_of(s, id)).or_default().push(id.clone());
    }
    let mut chapters: Vec<String> = order
        .chapters
        .iter()
        .filter(|c| folders.contains(c) || by.contains_key(*c))
        .cloned()
        .collect();
    let mut rest: Vec<String> = folders
        .iter()
        .filter(|f| !f.contains('/'))
        .chain(by.keys().filter(|c| !c.is_empty()))
        .filter(|c| !chapters.contains(c))
        .cloned()
        .collect();
    rest.sort_by_key(|c| c.to_lowercase());
    rest.dedup();
    chapters.extend(rest);
    if by.contains_key("") {
        chapters.insert(0, String::new());
    }
    chapters
        .into_iter()
        .map(|chapter| {
            let mut ids = by.remove(&chapter).unwrap_or_default();
            let known = order.scenes.get(&chapter).cloned().unwrap_or_default();
            ids.sort_by_key(|id| {
                let pos = known.iter().position(|k| k == id).unwrap_or(usize::MAX);
                let title = s
                    .dialogs
                    .get(id)
                    .map(|d| title_or_id(&d.title, &d.id).to_lowercase())
                    .unwrap_or_default();
                (pos, title)
            });
            Column {
                chapter,
                scenes: ids,
            }
        })
        .collect()
}

/// Кто главный в сцене: первый говорящий не герой (или герой, если больше никого).
fn lead(d: &reyvec_story::Dialog) -> Option<String> {
    let mut who = d.nodes.iter().filter_map(|n| match n {
        Node::Line { who, .. } | Node::Generate { who, .. } => Some(who.clone()),
        _ => None,
    });
    let all: Vec<String> = who.by_ref().collect();
    all.iter()
        .find(|w| *w != "hero")
        .or(all.first())
        .cloned()
        .or_else(|| d.with.first().cloned())
}

impl StoryUi {
    /// Доска глав на всё место посередине.
    pub(super) fn board_view(&mut self, ui: &mut Ui) {
        if self.chapter_typed.is_some() {
            self.chapter_text_view(ui);
            return;
        }
        if self.storyboard.is_some() {
            self.storyboard_view(ui);
            return;
        }
        let folders = self.subdirs.get("dialogs").cloned().unwrap_or_default();
        let full = columns(&self.story, &folders, &self.board);
        let cols = self.lens_columns(&full);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Доска глав")
                    .size(super::FONT_H2)
                    .strong()
                    .color(TEXT),
            );
            ui.add_space(GAP_L);
            muted(
                ui,
                "Главы — папки диалогов. Тащите карточки мышью; двойной щелчок открывает сцену.",
            );
        });
        ui.add_space(GAP_M);
        let mut drop: Option<(String, usize)> = None;
        let mut open = None;
        let mut open_item = None;
        let mut play = None;
        let mut text = None;
        let mut new_scene = None;
        let mut changed = None;
        let dragging = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
        egui::ScrollArea::both()
            .id_salt("story-board")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP_L;
                    for col in &cols {
                        let (hit, add, ch) = self.board_column(ui, col, dragging.as_deref());
                        if let Some(at) = hit {
                            drop = Some((col.chapter.clone(), full_index(&full, col, at)));
                        }
                        if add {
                            new_scene = Some(col.chapter.clone());
                        }
                        if let Some(c) = ch {
                            match c {
                                CardAct::Open(id) => open = Some(id),
                                CardAct::Edited(id) => changed = Some(id),
                                CardAct::Play(id) => play = Some(id),
                                CardAct::Text(ch) => text = Some(ch),
                                CardAct::Storyboard(ch) => self.open_storyboard(&ch),
                            }
                        }
                        if self.board_summary.as_deref() == Some(col.chapter.as_str())
                            && let Some(item) = self.summary_column(ui, &col.chapter)
                        {
                            open_item = Some(item);
                        }
                    }
                    let add = egui::Button::new(RichText::new("+ глава").color(GOOD))
                        .min_size(vec2(COLUMN * 0.6, 36.0))
                        .stroke(Stroke::new(LINE, BORDER));
                    if ui
                        .add(add)
                        .on_hover_text("Новая глава — папка в «Диалогах»")
                        .clicked()
                    {
                        self.ask_new_folder(Folder::Dialogs);
                    }
                });
            });
        // Тащимая карточка — под мышью.
        if let (Some(d), Some(p)) = (&dragging, ui.ctx().pointer_hover_pos()) {
            let title = self
                .story
                .dialogs
                .get(&d.0)
                .map(|d| title_or_id(&d.title, &d.id))
                .unwrap_or_default();
            let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("board-drag"));
            let painter = ui.ctx().layer_painter(layer);
            let r = Rect::from_min_size(p + vec2(12.0, 8.0), vec2(COLUMN - 40.0, 30.0));
            painter.rect_filled(r, RADIUS_M, CARD.gamma_multiply(0.95));
            painter.rect_stroke(
                r,
                RADIUS_M,
                Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Inside,
            );
            painter.text(
                r.left_center() + vec2(10.0, 0.0),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(FONT_BODY),
                TEXT,
            );
        }
        if let Some((chapter, at)) = drop
            && let Some(d) = egui::DragAndDrop::take_payload::<Dragged>(ui.ctx())
        {
            self.board_move(&d.0, &chapter, at);
        }
        if let Some(id) = changed {
            self.edited(&Item::Dialog(id), self.now);
        }
        if let Some(chapter) = new_scene {
            self.create(Folder::Dialogs);
            if let Some(item @ Item::Dialog(_)) = self.current() {
                self.move_item(&item, &chapter);
                if let Item::Dialog(id) = &item {
                    self.board_sel = Some(id.clone());
                }
            }
            self.wide = Wide::Board;
        }
        if let Some(id) = play {
            self.play_from(&id, None);
        }
        if let Some(ch) = text {
            self.open_chapter_text(&ch);
        }
        if let Some(id) = open {
            open_item = Some(Item::Dialog(id));
        }
        if let Some(item) = open_item {
            self.wide = Wide::Off;
            self.open(item, false);
        }
    }

    /// Столбец главы. Возвращает: куда бросили тащимую карточку (номер места), нажали ли
    /// «+ сцена», что сделали с карточкой.
    fn board_column(
        &mut self,
        ui: &mut Ui,
        col: &Column,
        dragging: Option<&Dragged>,
    ) -> (Option<usize>, bool, Option<CardAct>) {
        let mut act = None;
        let mut add = false;
        let mut tops = Vec::new();
        let inner = ui.vertical(|ui| {
            ui.set_width(COLUMN);
            let name = if col.chapter.is_empty() {
                NO_CHAPTER
            } else {
                col.chapter.as_str()
            };
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(name)
                        .strong()
                        .color(TEXT)
                        .size(FONT_BODY + 2.0),
                );
                ui.label(
                    RichText::new(col.scenes.len().to_string())
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
                let on = self.board_summary.as_deref() == Some(col.chapter.as_str());
                if super::icon_only(
                    ui,
                    if on { "list-x" } else { "list-checks" },
                    "Сводка главы: сколько написано и что доделать",
                )
                .clicked()
                {
                    self.board_summary = if on { None } else { Some(col.chapter.clone()) };
                }
                if super::icon_only(
                    ui,
                    "file-text",
                    "Глава одним текстом: все сцены подряд, как пьеса",
                )
                .clicked()
                {
                    act = Some(CardAct::Text(col.chapter.clone()));
                }
                if super::icon_only(
                    ui,
                    "clapperboard",
                    "Раскадровка: все кадры новеллы главы лентой",
                )
                .clicked()
                {
                    act = Some(CardAct::Storyboard(col.chapter.clone()));
                }
                if let Some(first) = col.scenes.first()
                    && super::icon_only(
                        ui,
                        "play",
                        "Сыграть главу: прошлые главы сыграются сами, эта — с первой сцены",
                    )
                    .clicked()
                {
                    act = Some(CardAct::Play(first.clone()));
                }
            });
            ui.add_space(GAP_S);
            for id in &col.scenes {
                let r = self.scene_card(ui, id);
                tops.push(r.rect.center().y);
                if r.drag_started() {
                    egui::DragAndDrop::set_payload(ui.ctx(), Dragged(id.clone()));
                }
                if menu::right_clicked(&r) {
                    self.board_sel = Some(id.clone());
                }
                menu::show(&r, |m| {
                    if m.item("square-pen", "Открыть").clicked() {
                        act = Some(CardAct::Open(id.clone()));
                    }
                    if m.item("play", "Сыграть отсюда")
                        .hint("Сцены, что стоят раньше, сыграются сами; эта — с начала")
                        .clicked()
                    {
                        act = Some(CardAct::Play(id.clone()));
                    }
                });
                if r.double_clicked() {
                    act = Some(CardAct::Open(id.clone()));
                } else if r.clicked() {
                    self.board_sel = Some(id.clone());
                }
                if self.board_sel.as_deref() == Some(id) && self.scene_edit(ui, id) {
                    act = Some(CardAct::Edited(id.clone()));
                }
                ui.add_space(GAP_S);
            }
            if col.scenes.is_empty() {
                muted(ui, "Пока пусто: перетащите сюда сцену или создайте новую.");
            }
            let b = egui::Button::new(RichText::new("+ сцена").color(GOOD)).frame(false);
            if ui
                .add(b)
                .on_hover_text("Новый диалог в этой главе")
                .clicked()
            {
                add = true;
            }
        });
        // Весь столбец принимает карточку; место — по высоте мыши среди карточек.
        let rect = inner.response.rect.expand2(vec2(GAP_S, GAP_S));
        let mut hit = None;
        if dragging.is_some()
            && let Some(p) = ui.ctx().pointer_hover_pos()
            && rect.contains(p)
        {
            let at = tops.iter().filter(|y| **y < p.y).count();
            ui.painter().rect_stroke(
                rect,
                RADIUS_M,
                Stroke::new(1.5, ACCENT),
                egui::StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                hit = Some(at);
            }
        }
        (hit, add, act)
    }

    /// Карточка сцены: портрет, название, место, «что происходит», сколько реплик.
    fn scene_card(&mut self, ui: &mut Ui, id: &str) -> egui::Response {
        let Some(d) = self.story.dialogs.get(id) else {
            return ui.label("");
        };
        let title = title_or_id(&d.title, &d.id);
        let about = d.about.clone();
        let lines = d
            .nodes
            .iter()
            .filter(|n| matches!(n, Node::Line { .. } | Node::Generate { .. }))
            .count();
        let lead = lead(d);
        let place = self.story.locations.get(&d.place).map(|l| {
            (
                title_or_id(&l.name, &l.id),
                parse_hex(&l.color).unwrap_or(TEXT_DIM),
            )
        });
        let bad_place = !d.place.is_empty() && place.is_none();
        let file = file_of(&self.story, &Item::Dialog(id.into()));
        let problems = self.problems.iter().filter(|p| p.file == file).count();
        let (who_name, who_color) = lead
            .as_ref()
            .and_then(|w| self.story.characters.get(w))
            .map(|c| (c.name.clone(), parse_hex(&c.color).unwrap_or(TEXT_DIM)))
            .unwrap_or_else(|| ("?".into(), TEXT_DIM));
        let face = lead
            .as_ref()
            .and_then(|w| self.portraits.face(ui.ctx(), w, None));
        let selected = self.board_sel.as_deref() == Some(id);

        let height = 92.0;
        let (rect, r) = ui.allocate_exact_size(vec2(COLUMN, height), Sense::click_and_drag());
        let p = ui.painter();
        let accent = place.as_ref().map_or(who_color, |(_, c)| *c);
        p.rect_filled(rect, RADIUS_M, if r.hovered() { HOVER } else { CARD });
        p.rect_filled(
            Rect::from_min_size(rect.min, vec2(4.0, rect.height())),
            RADIUS_M,
            accent,
        );
        p.rect_stroke(
            rect,
            RADIUS_M,
            Stroke::new(
                if selected { 1.5 } else { LINE },
                if selected { ACCENT } else { BORDER },
            ),
            egui::StrokeKind::Inside,
        );
        let face_rect = Rect::from_min_size(rect.min + vec2(12.0, 10.0), vec2(FACE, FACE));
        portrait::medallion(ui, face_rect, face, &who_name, who_color);
        let x = face_rect.max.x + 10.0;
        let clip = p.with_clip_rect(rect.shrink(4.0));
        clip.text(
            Pos2::new(x, rect.min.y + 12.0),
            Align2::LEFT_TOP,
            &title,
            FontId::proportional(FONT_BODY + 1.0),
            TEXT,
        );
        let (place_text, place_color) = match (&place, bad_place) {
            (Some((n, c)), _) => (n.clone(), *c),
            (None, true) => (format!("{}?", d.place), BAD),
            (None, false) => ("место не задано".into(), MUTED),
        };
        super::super::icons::paint_sized(
            &clip,
            Pos2::new(x + 6.0, rect.min.y + 41.0),
            12.0,
            "map-pin",
            place_color,
        );
        clip.text(
            Pos2::new(x + 16.0, rect.min.y + 34.0),
            Align2::LEFT_TOP,
            place_text,
            FontId::proportional(FONT_SMALL),
            place_color,
        );
        let (text, color) = if about.trim().is_empty() {
            ("Что происходит? Щёлкните и допишите".to_string(), MUTED)
        } else {
            (about, TEXT_DIM)
        };
        clip.text(
            Pos2::new(rect.min.x + 12.0, rect.min.y + 58.0),
            Align2::LEFT_TOP,
            text,
            FontId::proportional(FONT_SMALL),
            color,
        );
        let foot = if problems > 0 {
            (format!("реплик: {lines} · замечаний: {problems}"), BAD)
        } else {
            (format!("реплик: {lines}"), MUTED)
        };
        clip.text(
            Pos2::new(rect.max.x - 10.0, rect.max.y - 8.0),
            Align2::RIGHT_BOTTOM,
            foot.0,
            FontId::proportional(FONT_SMALL - 1.0),
            foot.1,
        );
        r.on_hover_text("Щелчок — выбрать и поправить, двойной — открыть, тащите — переложить")
    }

    /// Правка выбранной карточки: строка «что происходит» и место. `true` — поменяли.
    fn scene_edit(&mut self, ui: &mut Ui, id: &str) -> bool {
        let places: Vec<(String, String)> = self
            .story
            .locations
            .values()
            .map(|l| (l.id.clone(), title_or_id(&l.name, &l.id)))
            .collect();
        let Some(d) = self.story.dialogs.get_mut(id) else {
            return false;
        };
        let mut changed = false;
        ui.add_space(GAP_XS);
        changed |= ui
            .add(
                TextEdit::multiline(&mut d.about)
                    .desired_rows(2)
                    .desired_width(COLUMN)
                    .hint_text("Что происходит в сцене, одной строкой"),
            )
            .changed();
        let shown = places.iter().find(|(pid, _)| *pid == d.place).map_or_else(
            || {
                if d.place.is_empty() {
                    "место —".to_string()
                } else {
                    format!("{}?", d.place)
                }
            },
            |(_, n)| n.clone(),
        );
        crate::editor::widgets::combo(("board-place", id))
            .width(COLUMN - 8.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(&mut d.place, String::new(), "— не важно")
                    .changed();
                for (pid, name) in &places {
                    changed |= ui
                        .selectable_value(&mut d.place, pid.clone(), name)
                        .changed();
                }
            });
        changed
    }

    /// Переложить сцену `id` в главу `chapter` на место `at` и запомнить порядок.
    pub(super) fn board_move(&mut self, id: &str, chapter: &str, at: usize) {
        let folders = self.subdirs.get("dialogs").cloned().unwrap_or_default();
        let from = chapter_of(&self.story, id);
        if from != chapter {
            self.move_item(&Item::Dialog(id.into()), chapter);
        }
        let cols = columns(&self.story, &folders, &self.board);
        let mut order: BoardFile = BoardFile {
            chapters: cols
                .iter()
                .filter(|c| !c.chapter.is_empty())
                .map(|c| c.chapter.clone())
                .collect(),
            scenes: cols.into_iter().map(|c| (c.chapter, c.scenes)).collect(),
        };
        let list = order.scenes.entry(chapter.to_string()).or_default();
        // Своё старое место не считается: иначе карточка встанет на одну ниже.
        let old = list.iter().position(|s| s == id);
        list.retain(|s| s != id);
        let at = match old {
            Some(o) if o < at => at - 1,
            _ => at,
        };
        list.insert(at.min(list.len()), id.to_string());
        self.board = order;
        if let Some(dir) = &self.dir
            && let Err(e) = self.board.save(dir)
        {
            self.out.push(super::StoryOut::Log(
                BAD,
                format!("Сюжет: порядок доски не записался: {e}"),
            ));
        }
    }
}

impl StoryUi {
    /// Столбцы под линзой (Сю.28): глава — только её столбец, персонаж — только его сцены.
    fn lens_columns(&self, full: &[Column]) -> Vec<Column> {
        match &self.lens {
            None => full.to_vec(),
            Some(super::lens::Lens::Chapter(ch)) => {
                full.iter().filter(|c| c.chapter == *ch).cloned().collect()
            }
            Some(super::lens::Lens::Character(_)) => full
                .iter()
                .map(|c| Column {
                    chapter: c.chapter.clone(),
                    scenes: c
                        .scenes
                        .iter()
                        .filter(|id| self.in_lens(&Item::Dialog((*id).clone())))
                        .cloned()
                        .collect(),
                })
                .filter(|c| !c.scenes.is_empty())
                .collect(),
        }
    }
}

/// Место среди всех сцен главы для места `at` среди видимых через линзу:
/// перед той же видимой карточкой, а в конце — сразу после последней видимой.
fn full_index(full: &[Column], shown: &Column, at: usize) -> usize {
    let Some(all) = full.iter().find(|c| c.chapter == shown.chapter) else {
        return at;
    };
    let pos = |id: &String| all.scenes.iter().position(|s| s == id);
    match shown.scenes.get(at) {
        Some(id) => pos(id).unwrap_or(at),
        None => shown
            .scenes
            .last()
            .and_then(pos)
            .map_or(all.scenes.len(), |p| p + 1),
    }
}

/// Что сделали с карточкой.
enum CardAct {
    Open(String),
    Edited(String),
    /// «Сыграть отсюда» (Сю.32): с начала этой сцены, раньше стоящие сыграны.
    Play(String),
    /// Открыть главу одним текстом (Сю.33).
    Text(String),
    /// Открыть раскадровку главы (Нв.9).
    Storyboard(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_under_a_lens_lands_next_to_the_visible_cards() {
        let col = |v: &[&str]| Column {
            chapter: "Г".into(),
            scenes: v.iter().map(|s| s.to_string()).collect(),
        };
        let full = vec![col(&["a", "b", "c", "d"])];
        let shown = col(&["b", "d"]);
        assert_eq!(full_index(&full, &shown, 0), 1, "перед b");
        assert_eq!(full_index(&full, &shown, 1), 3, "перед d");
        assert_eq!(full_index(&full, &shown, 2), 4, "после d");
        assert_eq!(
            full_index(&full, &col(&[]), 0),
            4,
            "пустой столбец — в конец"
        );
    }

    #[test]
    fn board_orders_chapters_and_moves_scenes() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-board-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let story = tmp.join("story");
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        // Без папок — одна колонка «Без главы» со всеми диалогами.
        let cols = columns(&ui.story, &[], &ui.board);
        assert_eq!(cols.len(), 1);
        assert_eq!(cols[0].chapter, "");
        assert_eq!(cols[0].scenes.len(), ui.story.dialogs.len());

        // Две главы; сцену тащат во вторую главу, потом наверх первой.
        for ch in ["Глава 2", "Глава 1"] {
            ui.apply_folder(&super::super::folders::FolderAsk {
                f: Folder::Dialogs,
                parent: String::new(),
                from: None,
                name: ch.into(),
                error: String::new(),
            })
            .unwrap();
        }
        ui.board_move("kuznec.ruda", "Глава 2", 0);
        ui.board_move("kuznec.privet", "Глава 1", 0);
        ui.board_move("kuznec.uchenik", "Глава 1", 0);
        assert!(story.join("dialogs/Глава 1/kuznec.privet.rdlg").exists());
        let folders = ui.subdirs["dialogs"].clone();
        let cols = columns(&ui.story, &folders, &ui.board);
        let names: Vec<&str> = cols.iter().map(|c| c.chapter.as_str()).collect();
        assert_eq!(names, ["", "Глава 1", "Глава 2"]);
        assert_eq!(cols[1].scenes, ["kuznec.uchenik", "kuznec.privet"]);
        // Внутри главы вниз: «uchenik» на место после «privet».
        ui.board_move("kuznec.uchenik", "Глава 1", 2);
        let cols = columns(&ui.story, &folders, &ui.board);
        assert_eq!(cols[1].scenes, ["kuznec.privet", "kuznec.uchenik"]);
        // Порядок пережил перечитывание.
        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        let cols = columns(&again.story, &again.subdirs["dialogs"], &again.board);
        assert_eq!(cols[1].scenes, ["kuznec.privet", "kuznec.uchenik"]);
        assert_eq!(cols[2].scenes, ["kuznec.ruda"]);

        // Строка и место сцены сохраняются в диалог; доска рисуется.
        again.story.dialogs.get_mut("kuznec.ruda").unwrap().about = "Герой приносит руду".into();
        again.story.dialogs.get_mut("kuznec.ruda").unwrap().place = "kuznya".into();
        again.edited(&Item::Dialog("kuznec.ruda".into()), 0.0);
        again.save_dirty();
        let text = std::fs::read_to_string(story.join("dialogs/Глава 2/kuznec.ruda.rdlg")).unwrap();
        assert!(
            text.contains("Герой приносит руду") && text.contains("kuznya"),
            "{text}"
        );
        again.wide = Wide::Board;
        again.board_sel = Some("kuznec.ruda".into());
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
            again.draw(u);
        });
        out.textures_delta.clear();
        // Щелчок по заметке в дереве (или ссылке) показывает заметку, а не доску дальше
        // (Роман, 2026-12-06: доска и карта оставались на месте выбранного файла).
        for wide in [Wide::Board, Wide::Map, Wide::Places, Wide::Web] {
            again.wide = wide;
            again.open(Item::Dialog("kuznec.privet".into()), false);
            assert_eq!(again.wide, Wide::Off);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn lead_is_first_speaker_who_is_not_the_hero() {
        let (s, _) = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE);
        assert_eq!(lead(&s.dialogs["kuznec.privet"]).as_deref(), Some("kuznec"));
    }
}
