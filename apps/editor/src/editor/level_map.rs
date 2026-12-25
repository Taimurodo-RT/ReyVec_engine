//! Карта уровней проекта (Жн.8): граф «уровень → выход → уровень» в «Проверить
//! проект». Уровни — карточки по столбцам (сколько переходов от начала), выходы —
//! стрелки, выход назад — дуга над карточками, выход к финишу — зелёная точка. Проход, который ждёт преграды, — жёлтая стрелка с условием; который ничто
//! в игре не открывает — красная. До уровня не дойти — карточка бледная, справа.
//! Данные — `reyvec_scene::passage::map`, та же модель, что у проверок «Прохождение».

use std::collections::VecDeque;

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use reyvec_scene::passage::LevelMap;

use super::theme::{ACCENT, BAD, BG, BORDER_STRONG, CARD, GOOD, MUTED, TEXT, TEXT_DIM, WARN};

const CARD_SIZE: Vec2 = Vec2::new(170.0, 40.0);
const STEP_X: f32 = 230.0;
const STEP_Y: f32 = 58.0;
/// Место над карточками для дуг назад.
const TOP: f32 = 30.0;

/// Столбец и строка каждого уровня: столбец — переходов от начала (до чего не дойти
/// по проверке «Прохождение» — в столбце после всех), строка — порядок в столбце.
pub(crate) fn layout(map: &LevelMap) -> Vec<(usize, usize)> {
    let n = map.levels.len();
    let mut depth = vec![usize::MAX; n];
    let mut queue = VecDeque::new();
    for (i, l) in map.levels.iter().enumerate() {
        if l.start {
            depth[i] = 0;
            queue.push_back(i);
        }
    }
    while let Some(i) = queue.pop_front() {
        for link in map.links.iter().filter(|l| l.from == i) {
            if let Some(t) = link.to
                && depth[t] == usize::MAX
                && map.levels[t].reached
            {
                depth[t] = depth[i] + 1;
                queue.push_back(t);
            }
        }
    }
    let last = depth
        .iter()
        .filter(|d| **d != usize::MAX)
        .max()
        .map_or(0, |d| d + 1);
    let col: Vec<usize> = depth
        .iter()
        .map(|d| if *d == usize::MAX { last } else { *d })
        .collect();
    // Строки: столбец за столбцом, каждый уровень — на строке того, кто в него ведёт
    // из столбцов левее (цепочка уровней идёт ровной строкой), или ниже, если занято.
    let mut row = vec![usize::MAX; n];
    for c in 0..=last {
        let mut here: Vec<(usize, usize)> = (0..n)
            .filter(|i| col[*i] == c)
            .map(|i| {
                let want = map
                    .links
                    .iter()
                    .filter(|l| l.to == Some(i) && col[l.from] < c && row[l.from] != usize::MAX)
                    .map(|l| row[l.from])
                    .min()
                    .unwrap_or(0);
                (want, i)
            })
            .collect();
        here.sort();
        let mut free = 0;
        for (want, i) in here {
            row[i] = want.max(free);
            free = row[i] + 1;
        }
    }
    col.into_iter().zip(row).collect()
}

/// Подпись, которая влезает в карточку: длинная обрезается многоточием.
fn fit(title: &str) -> String {
    const MAX: usize = 21;
    if title.chars().count() <= MAX {
        title.to_owned()
    } else {
        let cut: String = title.chars().take(MAX - 1).collect();
        format!("{cut}…")
    }
}

/// Рисует карту; щелчок по карточке — номер уровня.
pub(crate) fn show(ui: &mut Ui, map: &LevelMap) -> Option<usize> {
    if map.levels.is_empty() {
        ui.label(egui::RichText::new("Уровней 2D в scenes/ нет.").color(TEXT_DIM));
        return None;
    }
    ui.label(
        egui::RichText::new(
            "Слева уровни, с которых начинается игра (рамка цветом), правее — куда ведут \
             их выходы. Зелёная точка — выход к финишу. Жёлтая стрелка — проход ждёт \
             условия, красная — его ничто в игре не открывает. Бледные — до них не дойти. \
             Щелчок по уровню открывает его.",
        )
        .size(11.0)
        .color(TEXT_DIM),
    );
    let places = layout(map);
    let cols = places.iter().map(|p| p.0).max().unwrap_or(0) + 1;
    let rows = places.iter().map(|p| p.1).max().unwrap_or(0) + 1;
    let size = Vec2::new(
        cols as f32 * STEP_X - (STEP_X - CARD_SIZE.x) + 2.0,
        rows as f32 * STEP_Y - (STEP_Y - CARD_SIZE.y) + TOP + 8.0,
    );
    let mut clicked = None;
    egui::ScrollArea::horizontal()
        .id_salt("level-map")
        .show(ui, |ui| {
            let (area, _) = ui.allocate_exact_size(size, Sense::hover());
            let card = |i: usize| {
                let (c, r) = places[i];
                Rect::from_min_size(
                    area.min + Vec2::new(c as f32 * STEP_X + 1.0, r as f32 * STEP_Y + TOP),
                    CARD_SIZE,
                )
            };
            let painter = ui.painter_at(area.expand2(Vec2::new(0.0, 4.0)));
            let font = FontId::proportional(12.0);
            let mut labels = Vec::new();
            // Стрелки под карточками; выход к финишу — зелёная точка у края карточки.
            for link in &map.links {
                let from = card(link.from);
                let color = if !link.open {
                    BAD
                } else if !link.wait.is_empty() {
                    WARN
                } else {
                    MUTED
                };
                let Some(t) = link.to else {
                    continue;
                };
                if t == link.from {
                    continue;
                }
                let to = card(t);
                let (a, b) = (from.right_center(), to.left_center());
                if to.center().x > from.center().x {
                    arrow(&painter, a, b, Stroke::new(1.5, color));
                } else {
                    // Назад (в столбец левее или тот же): дуга над карточками.
                    let (a, b) = (from.center_top(), to.center_top());
                    let lift = Vec2::new(0.0, -(STEP_Y * 0.45 + (a.x - b.x).abs() * 0.08));
                    let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                        [a, a + lift, b + lift, b],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(1.0, color.gamma_multiply(0.6)),
                    );
                    painter.add(curve);
                }
                if !link.wait.is_empty() {
                    labels.push((a + Vec2::new(6.0, -4.0), link.wait.join(", "), color));
                }
            }
            for (i, l) in map.levels.iter().enumerate() {
                let r = card(i);
                let resp = ui
                    .interact(r, ui.scope_id().with(("level-map", i)), Sense::click())
                    .on_hover_text(format!("{}\n{}", l.title, l.path));
                let border = if l.start {
                    ACCENT
                } else if resp.hovered() {
                    TEXT_DIM
                } else {
                    BORDER_STRONG
                };
                let fill = if l.reached {
                    CARD
                } else {
                    CARD.gamma_multiply(0.5)
                };
                painter.rect(
                    r,
                    6.0,
                    fill,
                    Stroke::new(1.0, border),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    fit(&l.title),
                    font.clone(),
                    if l.reached { TEXT } else { MUTED },
                );
                if map.links.iter().any(|k| k.from == i && k.to.is_none()) {
                    painter.circle_filled(r.right_center() - Vec2::new(9.0, 0.0), 4.0, GOOD);
                }
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
            // Условия проходов — поверх карточек, чтобы их было видно целиком.
            for (at, wait, color) in labels {
                let text = painter.layout_no_wrap(wait, FontId::proportional(10.0), color);
                let r = Rect::from_min_size(at - Vec2::new(0.0, text.size().y), text.size())
                    .expand(2.0);
                painter.rect_filled(r, 3.0, BG);
                painter.galley(r.min + Vec2::splat(2.0), text, color);
            }
        });
    clicked
}

fn arrow(painter: &egui::Painter, a: Pos2, b: Pos2, stroke: Stroke) {
    painter.line_segment([a, b], stroke);
    let d = (b - a).normalized();
    let side = Vec2::new(-d.y, d.x);
    let head = 7.0;
    let tip: [Pos2; 3] = [
        b,
        b - d * head + side * head * 0.5,
        b - d * head - side * head * 0.5,
    ];
    painter.add(egui::Shape::convex_polygon(
        tip.to_vec(),
        stroke.color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Жн.8: уровни демо по столбцам от начала — начало в первом, «Кладовая 2» правее
    /// «Кладовой 1», недостижимая кладовая ходов в последнем; две карточки не на одном
    /// месте.
    #[test]
    fn demo_map_lays_levels_out_by_depth() {
        let demo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo");
        let map = reyvec_scene::passage::map(&demo);
        let places = layout(&map);
        let at = |p: &str| {
            let i = map.levels.iter().position(|l| l.path.ends_with(p)).unwrap();
            places[i]
        };
        for (i, l) in map.levels.iter().enumerate() {
            if l.start {
                assert_eq!(places[i].0, 0, "{}", l.path);
            }
        }
        assert!(at("kladovaya-2.rscene").0 > at("kladovaya-1.rscene").0);
        let last = places.iter().map(|p| p.0).max().unwrap();
        assert_eq!(at("hody-4.rscene").0, last);
        let mut seen = places.clone();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), places.len());
    }
}
