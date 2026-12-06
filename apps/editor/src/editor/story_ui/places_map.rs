//! Живая карта мест (Сю.29): где кто в этот час.
//!
//! Места (Сю.16) — кружки на простой карте, их двигают мышью. Внизу — ползунок часа: в
//! каждом кружке портреты тех, кто по распорядку дня (Сю.12) сейчас там, и чем заняты.
//! Если двое, у которых есть разговор друг с другом, оказались в одном месте, под кружком
//! написано, что они могут заговорить. Кнопка «▶» крутит часы сама: час в секунду.
//! Щелчок по портрету открывает лист персонажа, двойной щелчок по кружку — место.
//! Где стоят кружки и какой час выбран, хранится в `story/karta-mest.ron` — его читает
//! только редактор.

use std::collections::BTreeMap;
use std::path::Path;

use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, vec2};
use reyvec_story::Story;
use reyvec_story::life::routine_at;
use serde::{Deserialize, Serialize};

use super::super::theme::*;
use super::character::mix;
use super::{Item, StoryUi, muted, parse_hex, portrait, title_or_id};

/// Файл карты в папке сюжета.
pub(super) const FILE: &str = "karta-mest.ron";
/// Радиус кружка места.
const RADIUS: f32 = 74.0;
/// Портрет в кружке.
const FACE: f32 = 34.0;
/// Больше портретов в кружке не помещается: остальные — «+N».
const MAX_FACES: usize = 6;
/// Высота строки с ползунком.
const SLIDER_ROW: f32 = 44.0;

/// Расстановка кружков и выбранный час.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct PlacesFile {
    /// Центр кружка места: доли от середины карты до края, −1…1 (окно любого размера).
    pub at: BTreeMap<String, [f32; 2]>,
    /// Час на ползунке, 0–24.
    pub hour: f64,
}

impl Default for PlacesFile {
    fn default() -> Self {
        Self {
            at: BTreeMap::new(),
            hour: reyvec_story::life::START_HOUR,
        }
    }
}

impl PlacesFile {
    pub(super) fn load(story: &Path) -> Self {
        std::fs::read_to_string(story.join(FILE))
            .ok()
            .and_then(|t| ron::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn save(&self, story: &Path) -> std::io::Result<()> {
        let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
            .map_err(std::io::Error::other)?;
        crate::editor::disk::write(
            story.join(FILE),
            format!("// Карта мест «Сюжета»: где стоят кружки. Читает только редактор.\n{text}\n"),
        )
    }

    /// Где кружок места, в долях: из файла, а новое место — на круге по порядку.
    fn pos(&self, id: &str, index: usize, count: usize) -> Vec2 {
        if let Some([x, y]) = self.at.get(id) {
            return vec2(*x, *y);
        }
        if count <= 1 {
            return Vec2::ZERO;
        }
        let t = std::f32::consts::TAU * index as f32 / count as f32 - std::f32::consts::FRAC_PI_2;
        vec2(t.cos(), t.sin()) * 0.8
    }
}

/// Кто где в час `h`: место → (персонаж, чем занят). Без распорядка — в `""`.
pub(super) fn who_where(s: &Story, h: f64) -> BTreeMap<String, Vec<(String, String)>> {
    let mut out: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for c in s.characters.values() {
        let (place, doing) = routine_at(&c.day, h).map_or((String::new(), String::new()), |r| {
            (r.place.clone(), r.doing.clone())
        });
        out.entry(place).or_default().push((c.id.clone(), doing));
    }
    out
}

/// Кто в этом месте может заговорить друг с другом (у кого есть разговор).
pub(super) fn chats_here(s: &Story, here: &[(String, String)]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (a, _) in here {
        let Some(c) = s.characters.get(a) else {
            continue;
        };
        for chat in &c.chats {
            if here.iter().any(|(b, _)| *b == chat.with) {
                out.push((a.clone(), chat.with.clone()));
            }
        }
    }
    out
}

/// Подпись часа: «08:30 · утро».
fn hour_label(h: f64) -> String {
    let m = (h * 60.0).round() as i64 % (24 * 60);
    let part = match m / 60 {
        5..=10 => "утро",
        11..=16 => "день",
        17..=21 => "вечер",
        _ => "ночь",
    };
    format!("{:02}:{:02} · {part}", m / 60, m % 60)
}

impl StoryUi {
    /// Имя персонажа для подписи.
    fn person_name(&self, id: &str) -> String {
        self.story
            .characters
            .get(id)
            .map_or_else(|| id.to_string(), |c| title_or_id(&c.name, &c.id))
    }

    /// Карта мест на всё место посередине.
    pub(super) fn places_view(&mut self, ui: &mut Ui) {
        let dt = ui.input(|i| i.stable_dt as f64);
        if self.places_play {
            self.places.hour = (self.places.hour + dt).rem_euclid(24.0);
            ui.ctx().request_repaint();
        }
        let h = self.places.hour;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Карта мест").size(super::FONT_H2).color(TEXT));
            ui.add_space(GAP_L);
            muted(
                ui,
                "Кто где по распорядку дня. Кружки двигаются мышью; щелчок по портрету — \
                 лист персонажа, двойной по кружку — место.",
            );
        });
        ui.add_space(GAP_M);
        let area = ui.available_rect_before_wrap();
        let map = Rect::from_min_max(area.min, Pos2::new(area.max.x, area.max.y - SLIDER_ROW));
        let center = map.center();
        // Доля −1…1 → точки: кружок с подписями целиком внутри карты.
        let half = vec2(
            (map.width() / 2.0 - RADIUS - GAP_L).max(1.0),
            (map.height() / 2.0 - RADIUS - 36.0).max(1.0),
        );
        let painter = ui.painter_at(map);
        // Ночью карта темнее.
        let night = ((h - 13.0).abs() / 11.0).clamp(0.0, 1.0) as f32;
        painter.rect_filled(map, RADIUS_M, mix(CARD, BG, 0.4 + 0.5 * night));

        let where_ = who_where(&self.story, h);
        let places: Vec<(String, String, Color32)> = self
            .story
            .locations
            .values()
            .filter(|l| self.in_lens(&Item::Location(l.id.clone())))
            .map(|l| {
                (
                    l.id.clone(),
                    title_or_id(&l.name, &l.id),
                    parse_hex(&l.color).unwrap_or(TEXT_DIM),
                )
            })
            .collect();
        let count = places.len();
        let mut open = None;
        let mut moved = false;
        for (index, (id, name, color)) in places.iter().enumerate() {
            let c = center + self.places.pos(id, index, count) * half - vec2(0.0, 12.0);
            let rect = Rect::from_center_size(c, Vec2::splat(RADIUS * 2.0));
            let r = ui.interact(
                rect,
                egui::Id::unique(("story-place-map", id.as_str())),
                Sense::click_and_drag(),
            );
            if r.dragged() {
                let d = r.drag_delta() / half;
                let p = (self.places.pos(id, index, count) + d)
                    .clamp(Vec2::splat(-1.0), Vec2::splat(1.0));
                self.places.at.insert(id.clone(), [p.x, p.y]);
            }
            if r.drag_stopped() {
                moved = true;
            }
            if r.double_clicked() {
                open = Some(Item::Location(id.clone()));
            }
            let here: Vec<(String, String)> = where_
                .get(id)
                .map(|v| {
                    v.iter()
                        .filter(|(w, _)| self.in_lens(&Item::Character(w.clone())))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let busy = !here.is_empty();
            painter.circle_filled(c, RADIUS, mix(BG, *color, if busy { 0.22 } else { 0.10 }));
            painter.circle_stroke(
                c,
                RADIUS,
                Stroke::new(if r.hovered() { 2.5 } else { 1.5 }, *color),
            );
            painter.text(
                c - vec2(0.0, RADIUS - 16.0),
                Align2::CENTER_CENTER,
                name,
                FontId::proportional(FONT_BODY),
                TEXT,
            );
            // Портреты сеткой по три.
            let shown = here.len().min(MAX_FACES);
            let cols = shown.clamp(1, 3);
            let rows = shown.div_ceil(3).max(1);
            let step = FACE + 6.0;
            let top = c + vec2(
                -(cols as f32 - 1.0) * step / 2.0,
                8.0 - (rows as f32 - 1.0) * step / 2.0,
            );
            for (i, (who, doing)) in here.iter().take(MAX_FACES).enumerate() {
                let fc = top + vec2((i % 3) as f32 * step, (i / 3) as f32 * step);
                let fr = Rect::from_center_size(fc, Vec2::splat(FACE));
                let person = self.story.characters.get(who);
                let pc = person.and_then(|p| parse_hex(&p.color)).unwrap_or(TEXT_DIM);
                let face = self.portraits.face(ui.ctx(), who, None);
                let name = self.person_name(who);
                portrait::medallion(ui, fr, face, &name, pc);
                let fr_resp = ui.interact(
                    fr,
                    egui::Id::unique(("story-place-face", id.as_str(), who.as_str())),
                    Sense::click(),
                );
                let fr_resp = if doing.is_empty() {
                    fr_resp.on_hover_text(name)
                } else {
                    fr_resp.on_hover_text(format!("{name} — {doing}"))
                };
                if fr_resp.clicked() {
                    open = Some(Item::Character(who.clone()));
                }
            }
            if here.len() > MAX_FACES {
                painter.text(
                    c + vec2(0.0, RADIUS - 14.0),
                    Align2::CENTER_CENTER,
                    format!("+{}", here.len() - MAX_FACES),
                    FontId::proportional(FONT_SMALL),
                    MUTED,
                );
            }
            // Под кружком: кто может заговорить и сколько сцен здесь идёт.
            let mut y = c.y + RADIUS + 12.0;
            for (a, b) in chats_here(&self.story, &here) {
                painter.text(
                    Pos2::new(c.x, y),
                    Align2::CENTER_CENTER,
                    format!(
                        "могут заговорить: {} и {}",
                        self.person_name(&a),
                        self.person_name(&b)
                    ),
                    FontId::proportional(FONT_SMALL),
                    ACCENT,
                );
                y += 16.0;
            }
            let scenes = self
                .story
                .dialogs
                .values()
                .filter(|d| d.place == *id)
                .count();
            if scenes > 0 {
                painter.text(
                    Pos2::new(c.x, y),
                    Align2::CENTER_CENTER,
                    format!("сцен: {scenes}"),
                    FontId::proportional(FONT_SMALL),
                    MUTED,
                );
            }
        }
        // Кто не в известном месте: без распорядка или место не заведено.
        let lost: Vec<String> = where_
            .iter()
            .filter(|(p, _)| !places.iter().any(|(id, _, _)| id == *p))
            .flat_map(|(_, v)| v.iter().map(|(w, _)| w.clone()))
            .filter(|w| self.in_lens(&Item::Character(w.clone())))
            .map(|w| self.person_name(&w))
            .collect();
        if !lost.is_empty() {
            painter.text(
                map.min + vec2(GAP_L, GAP_L),
                Align2::LEFT_TOP,
                format!(
                    "Не на карте (нет распорядка или места): {}",
                    lost.join(", ")
                ),
                FontId::proportional(FONT_SMALL),
                MUTED,
            );
        }
        if count == 0 {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                "Мест пока нет: заведите их в разделе «Места» слева",
                FontId::proportional(FONT_BODY),
                MUTED,
            );
        }
        // Ползунок часа.
        let row = Rect::from_min_max(Pos2::new(area.min.x, map.max.y), area.max);
        let mut r = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row.shrink2(vec2(0.0, GAP_M)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let play = if self.places_play { "⏸" } else { "▶" };
        if r.button(play)
            .on_hover_text("Часы идут сами: час в секунду")
            .clicked()
        {
            self.places_play = !self.places_play;
            if !self.places_play {
                moved = true;
            }
        }
        r.label(
            RichText::new(hour_label(self.places.hour))
                .color(TEXT)
                .monospace(),
        );
        r.spacing_mut().slider_width = (row.width() - 220.0).max(120.0);
        let sr = r.add(
            egui::Slider::new(&mut self.places.hour, 0.0..=24.0)
                .step_by(0.25)
                .show_value(false),
        );
        if sr.drag_stopped() || (sr.changed() && !sr.dragged()) {
            moved = true;
        }
        if moved
            && let Some(dir) = &self.dir
            && let Err(e) = self.places.save(dir)
        {
            self.out.push(super::StoryOut::Log(
                BAD,
                format!("Сюжет: карта мест не записалась: {e}"),
            ));
        }
        if let Some(item) = open {
            self.open(item, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_where_follows_the_daily_routine() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        let at = |h: f64, place: &str| -> Vec<String> {
            who_where(&s, h)
                .get(place)
                .map(|v| v.iter().map(|(w, _)| w.clone()).collect())
                .unwrap_or_default()
        };
        // В 9 оба в кузне и могут заговорить; в 12:30 кузнец на площади, ученик в кузне.
        assert!(at(9.0, "kuznya").contains(&"kuznec".to_string()));
        assert!(at(9.0, "kuznya").contains(&"uchenik".to_string()));
        let here = who_where(&s, 9.0).remove("kuznya").unwrap();
        assert!(chats_here(&s, &here).contains(&("kuznec".into(), "uchenik".into())));
        assert!(at(12.5, "ploshad").contains(&"kuznec".to_string()));
        assert!(at(12.5, "kuznya").contains(&"uchenik".to_string()));
        // Ночью (3 часа) — дома: распорядок идёт по кругу.
        assert!(at(3.0, "dom").contains(&"kuznec".to_string()));
        // Герой без распорядка — не на карте.
        assert!(at(9.0, "").contains(&"hero".to_string()));
        assert_eq!(hour_label(8.5), "08:30 · утро");
        assert_eq!(hour_label(23.0), "23:00 · ночь");
    }

    #[test]
    fn new_places_stand_on_a_circle_and_moved_ones_stay() {
        let mut f = PlacesFile::default();
        let a = f.pos("a", 0, 3);
        let b = f.pos("b", 1, 3);
        assert!((a - b).length() > 1.0, "кружки не налезают: {a:?} {b:?}");
        f.at.insert("a".into(), [5.0, 6.0]);
        assert_eq!(f.pos("a", 0, 3), vec2(5.0, 6.0));
    }
}
