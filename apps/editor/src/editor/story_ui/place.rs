//! Места сюжета (Сю.16): `story/places/<id>.ron` — название, цвет, описание. Распорядок
//! дня персонажей выбирает место из списка, а у места видно, кто и когда тут бывает:
//! полоса суток на каждого персонажа и часы словами.

use egui::{Color32, FontId, Pos2, Rect, RichText, Sense, TextEdit, Ui, vec2};
use reyvec_story::life::Routine;
use reyvec_story::rename::Kind;

use super::character::clock;
use super::{
    FONT_NOTE, Item, StoryUi, h2, inline_title, muted, parse_hex, prop, properties, rename_button,
};
use crate::editor::theme::*;

/// Высота полосы суток у места.
const STRIP: f32 = 14.0;

/// Когда персонаж в месте `place`: отрезки суток (с, до) по его распорядку. День идёт по
/// кругу: до первой строки действует последняя.
/// Кто бывает в месте: id, имя, цвет, часы.
type Visitor = (String, String, Color32, Vec<(f64, f64, String)>);

pub(super) fn hours_at(day: &[Routine], place: &str) -> Vec<(f64, f64, String)> {
    let mut sorted: Vec<&Routine> = day.iter().collect();
    sorted.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut out = Vec::new();
    for (i, r) in sorted.iter().enumerate() {
        if r.place != place {
            continue;
        }
        let to = sorted.get(i + 1).map_or(24.0, |n| n.from);
        out.push((r.from, to, r.doing.clone()));
    }
    // С полуночи до первой строки — последняя строка.
    if let (Some(first), Some(last)) = (sorted.first(), sorted.last())
        && first.from > 0.0
        && last.place == place
    {
        out.insert(0, (0.0, first.from, last.doing.clone()));
    }
    out
}

impl StoryUi {
    /// Лист места. `true` — что-то поменяли.
    pub(super) fn location_view(&mut self, ui: &mut Ui, id: &str) -> bool {
        // Кто здесь бывает: имя, цвет, отрезки.
        let visitors: Vec<Visitor> = self
            .story
            .characters
            .values()
            .map(|c| {
                (
                    c.id.clone(),
                    c.name.clone(),
                    parse_hex(&c.color).unwrap_or(TEXT_DIM),
                    hours_at(&c.day, id),
                )
            })
            .filter(|(.., h)| !h.is_empty())
            .collect();
        let Some(l) = self.story.locations.get_mut(id) else {
            return false;
        };
        let mut changed = inline_title(ui, &mut l.name, "Название места");
        let mut rename = false;
        let color = parse_hex(&l.color);
        properties(ui, |ui| {
            prop(ui, "Имя в коде", |ui| {
                ui.label(RichText::new(&l.id).monospace().color(TEXT_DIM));
                rename = rename_button(ui);
            });
            prop(ui, "Цвет", |ui| {
                let mut rgb = color.unwrap_or(KIND_PLAIN);
                if ui.color_edit_button_srgba(&mut rgb).changed() {
                    l.color = format!("#{:02X}{:02X}{:02X}", rgb.r(), rgb.g(), rgb.b());
                    changed = true;
                }
                if color.is_none() {
                    muted(ui, "свой цвет не задан");
                }
            });
        });
        changed |= ui
            .add(
                TextEdit::multiline(&mut l.about)
                    .hint_text("Что это за место: как выглядит, что здесь происходит")
                    .font(FontId::proportional(FONT_NOTE))
                    .desired_width(f32::INFINITY)
                    .desired_rows(3),
            )
            .changed();
        let place_color = color.unwrap_or(ACCENT);
        h2(ui, "Кто здесь бывает");
        if visitors.is_empty() {
            muted(
                ui,
                "Никто: в распорядке дня персонажей этого места нет. Его выбирают на листе \
                 персонажа, в «Распорядке дня».",
            );
        }
        let mut open = None;
        for (cid, name, ccolor, hours) in &visitors {
            ui.horizontal(|ui| {
                let r = ui.add(
                    egui::Button::new(RichText::new(name).color(*ccolor).strong()).frame(false),
                );
                if r.clicked() {
                    open = Some(Item::Character(cid.clone()));
                }
                let words: Vec<String> = hours
                    .iter()
                    .map(|(a, b, doing)| {
                        let doing = if doing.is_empty() {
                            String::new()
                        } else {
                            format!(" ({doing})")
                        };
                        format!("{}–{}{doing}", clock(*a), clock(*b))
                    })
                    .collect();
                muted(ui, &words.join(", "));
            });
            strip(ui, hours, place_color);
        }
        if let Some(item) = open {
            self.open(item, false);
        }
        if rename {
            self.ask_rename(Kind::Location, id);
        }
        changed
    }
}

/// Полоса суток: когда персонаж здесь.
fn strip(ui: &mut Ui, hours: &[(f64, f64, String)], color: Color32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, STRIP), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, RADIUS_S, RAISED);
    let x_of = |h: f64| rect.left() + (h / 24.0) as f32 * rect.width();
    for (a, b, _) in hours {
        let seg = Rect::from_min_max(
            Pos2::new(x_of(*a), rect.top()),
            Pos2::new(x_of(*b), rect.bottom()),
        );
        p.rect_filled(seg, RADIUS_S, color.gamma_multiply(0.8));
    }
    for h in [6.0, 12.0, 18.0] {
        let x = x_of(h);
        p.vline(x, rect.y_range(), egui::Stroke::new(1.0, BORDER));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(from: f64, place: &str) -> Routine {
        Routine {
            from,
            place: place.into(),
            doing: String::new(),
        }
    }

    #[test]
    fn hours_at_a_place_go_round_the_clock() {
        let day = vec![
            r(6.0, "kuznya"),
            r(12.0, "ploshad"),
            r(13.0, "kuznya"),
            r(22.0, "dom"),
        ];
        let k: Vec<_> = hours_at(&day, "kuznya")
            .into_iter()
            .map(|(a, b, _)| (a, b))
            .collect();
        assert_eq!(k, [(6.0, 12.0), (13.0, 22.0)]);
        let d: Vec<_> = hours_at(&day, "dom")
            .into_iter()
            .map(|(a, b, _)| (a, b))
            .collect();
        assert_eq!(d, [(0.0, 6.0), (22.0, 24.0)], "ночь — с прошлого вечера");
        assert!(hours_at(&day, "les").is_empty());
    }

    /// Место рисуется (и лист персонажа с выбором места), создаётся, переименовывается
    /// с правкой распорядка на диске; у места «Ссылки сюда» — кто здесь бывает.
    #[test]
    fn places_are_drawn_created_and_renamed() {
        let tmp = std::env::temp_dir().join(format!("reyvec-story-places-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (rel, text) in reyvec_story::EXAMPLE {
            let p = tmp.join("story").join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, text).unwrap();
        }
        let mut ui = StoryUi::default();
        ui.sync(Some(&tmp));
        assert!(!ui.problems.iter().any(|p| !p.warning), "{:?}", ui.problems);
        let ctx = egui::Context::default();
        let frame = |ui: &mut StoryUi| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |u| {
                ui.draw(u);
            });
            out.textures_delta.clear();
        };
        for item in [
            Item::Location("kuznya".into()),
            Item::Character("uchenik".into()),
        ] {
            ui.open(item, false);
            frame(&mut ui);
        }
        let links = super::super::backlinks(&ui.story, &Item::Location("kuznya".into()));
        assert!(
            links
                .iter()
                .any(|(i, why)| *i == Item::Character("uchenik".into()) && why.contains("07:00")),
            "{links:?}"
        );
        ui.create(super::super::Folder::Locations);
        assert_eq!(ui.current(), Some(Item::Location("novoe_mesto".into())));
        assert!(tmp.join("story/places/novoe_mesto.rplace").exists());
        ui.rename(Kind::Location, "kuznya", "kuznica");
        assert!(tmp.join("story/places/kuznica.rplace").exists());
        assert!(!tmp.join("story/places/kuznya.rplace").exists());
        let boy = std::fs::read_to_string(tmp.join("story/characters/uchenik.rchar")).unwrap();
        assert!(boy.contains("\"kuznica\""), "{boy}");
        let mut again = StoryUi::default();
        again.sync(Some(&tmp));
        assert!(
            !again.problems.iter().any(|p| !p.warning),
            "{:?}",
            again.problems
        );
        assert!(again.story.locations.contains_key("kuznica"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
