//! Выбор нескольких, один на весь редактор (раунд 10): правила как в проводнике Windows
//! и рамка мышью. Вкладка хранит выбранное у себя, а что значит щелчок, решает модуль:
//!
//! ```ignore
//! if row.clicked() {
//!     select::click(&mut chosen, &mut anchor, item, select::how(ui), &order);
//! }
//! // На холсте: рамка по пустому месту.
//! if let Some(done) = marquee.update(ui, &response, empty_under_press, &painter) {
//!     let hit = items_inside(done);
//!     select::add_all(&mut chosen, hit, select::how(ui));
//! }
//! ```
//!
//! Правила:
//! - щелчок — выбран только этот;
//! - Ctrl+щелчок — добавить к выбранным или убрать из них;
//! - Shift+щелчок в списке — всё подряд от последнего выбранного щелчком до этого;
//!   где порядка нет (холст), Shift — как Ctrl;
//! - рамка мышью по пустому месту — выбрать всё внутри; с Ctrl или Shift — добавить.

use egui::{Pos2, Rect, Response, Stroke, Ui};

use super::theme::ACCENT;

/// Что делает щелчок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// Выбрать только этот.
    Only,
    /// Добавить или убрать (Ctrl).
    Toggle,
    /// Подряд от якоря (Shift).
    Range,
}

/// Как понимать щелчок по нажатым сейчас клавишам.
pub(crate) fn how(ui: &Ui) -> How {
    ui.input(|i| {
        if i.modifiers.command {
            How::Toggle
        } else if i.modifiers.shift {
            How::Range
        } else {
            How::Only
        }
    })
}

/// Щелчок по `item`: меняет `chosen` по правилам выше. `anchor` — с чего начинается
/// Shift-выбор (последний щелчок без Shift). `order` — порядок в списке; пустой — порядка
/// нет, Shift работает как Ctrl.
pub(crate) fn click<T: Clone + PartialEq>(
    chosen: &mut Vec<T>,
    anchor: &mut Option<T>,
    item: T,
    how: How,
    order: &[T],
) {
    match how {
        How::Only => {
            chosen.clear();
            chosen.push(item.clone());
            *anchor = Some(item);
        }
        How::Toggle => {
            toggle(chosen, item.clone());
            *anchor = Some(item);
        }
        How::Range => {
            let from = anchor
                .as_ref()
                .and_then(|a| order.iter().position(|o| o == a));
            let to = order.iter().position(|o| *o == item);
            match (from, to) {
                (Some(a), Some(b)) => {
                    chosen.clear();
                    let (lo, hi) = (a.min(b), a.max(b));
                    chosen.extend(order[lo..=hi].iter().cloned());
                    // Главный (его свойства видны) — тот, по которому щёлкнули.
                    if let Some(i) = chosen.iter().position(|c| *c == item) {
                        let it = chosen.remove(i);
                        chosen.insert(0, it);
                    }
                }
                _ => {
                    toggle(chosen, item.clone());
                    if anchor.is_none() {
                        *anchor = Some(item);
                    }
                }
            }
        }
    }
}

/// Добавить или убрать.
pub(crate) fn toggle<T: PartialEq>(chosen: &mut Vec<T>, item: T) {
    match chosen.iter().position(|c| *c == item) {
        Some(i) => {
            chosen.remove(i);
        }
        None => chosen.push(item),
    }
}

/// Итог рамки: что попало внутрь — выбрать заново или (Ctrl, Shift) добавить.
pub(crate) fn add_all<T: PartialEq>(chosen: &mut Vec<T>, hit: Vec<T>, how: How) {
    if how == How::Only {
        chosen.clear();
    }
    for h in hit {
        if !chosen.contains(&h) {
            chosen.push(h);
        }
    }
}

/// Рамка выбора мышью: начало, пока её тянут.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Marquee {
    from: Option<Pos2>,
}

/// Меньше этого (точек окна) — щелчок, а не рамка.
const MIN_DRAG: f32 = 4.0;

impl Marquee {
    /// Звать каждый кадр с ответом области. `start` — можно ли начать рамку там, где
    /// нажали (пусто, не блок). Пока тянут, рамка рисуется на `painter`; когда отпустили —
    /// `Some(рамка)`.
    pub(crate) fn update(
        &mut self,
        response: &Response,
        start: impl FnOnce(Pos2) -> bool,
        painter: &egui::Painter,
    ) -> Option<Rect> {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = response.ctx.input(|i| i.pointer.press_origin())
            && start(p)
        {
            self.from = Some(p);
        }
        let from = self.from?;
        let now = response.ctx.pointer_latest_pos().unwrap_or(from);
        let rect = Rect::from_two_pos(from, now);
        if response.drag_stopped() || !response.ctx.input(|i| i.pointer.primary_down()) {
            self.from = None;
            return (rect.width().max(rect.height()) >= MIN_DRAG).then_some(rect);
        }
        painter.rect_filled(rect, 0.0, ACCENT.gamma_multiply(0.12));
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
        None
    }

    /// Рамку сейчас тянут.
    pub(crate) fn active(&self) -> bool {
        self.from.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_follow_windows_rules() {
        let order = vec![1, 2, 3, 4, 5];
        let mut chosen = Vec::new();
        let mut anchor = None;
        click(&mut chosen, &mut anchor, 2, How::Only, &order);
        assert_eq!(chosen, [2]);
        click(&mut chosen, &mut anchor, 4, How::Toggle, &order);
        assert_eq!(chosen, [2, 4]);
        click(&mut chosen, &mut anchor, 4, How::Toggle, &order);
        assert_eq!(chosen, [2]);
        // Якорь — последний щелчок без Shift (4): подряд от 4 до 1, щёлкнутый — первым.
        click(&mut chosen, &mut anchor, 1, How::Range, &order);
        assert_eq!(chosen, [1, 2, 3, 4]);
        click(&mut chosen, &mut anchor, 5, How::Range, &order);
        assert_eq!(chosen, [5, 4]);
        // Без порядка Shift — как Ctrl.
        click(&mut chosen, &mut anchor, 9, How::Range, &[]);
        assert_eq!(chosen, [5, 4, 9]);
        click(&mut chosen, &mut anchor, 3, How::Only, &order);
        assert_eq!(chosen, [3]);
    }

    #[test]
    fn marquee_result_replaces_or_adds() {
        let mut chosen = vec![1];
        add_all(&mut chosen, vec![2, 3], How::Toggle);
        assert_eq!(chosen, [1, 2, 3]);
        add_all(&mut chosen, vec![3, 4], How::Only);
        assert_eq!(chosen, [3, 4]);
    }
}
