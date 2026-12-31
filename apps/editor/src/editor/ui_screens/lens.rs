//! Лупа холста (круг 6, Роман 2026-12-06): увеличение и сдвиг экрана в окне просмотра.
//!
//! Экран раскладывается под окно просмотра, как раньше, а лупа только показывает его
//! крупнее или мельче и сдвинутым: прямоугольники списка рисования для видеокарты
//! умножаются на масштаб и сдвигаются ([`Lens::apply`]), скругления, рамки и тени — тоже
//! в пикселях, поэтому края остаются чёткими. Всё, что редактор считает по мыши (выбор
//! щелчком, ручки рамки, бросок блока), получает «окно, каким оно было бы при таком
//! масштабе» ([`Lens::virtual_view`]): прежний код работает без изменений. Рисует
//! видеокарта только внутри окна просмотра, поэтому увеличенный экран обрезается рамкой
//! окна сам.

use egui::{Pos2, Rect, Vec2};
use reyvec_ui::{QuadKind, UiDraw};

/// Меньше и больше лупа не бывает.
pub(super) const MIN_SCALE: f32 = 0.1;
pub(super) const MAX_SCALE: f32 = 16.0;
/// Шаг Ctrl + «+» / «−».
const STEP: f32 = 1.25;
/// Какую долю окна занимает блок после «Фокуса».
const FOCUS_SHARE: f32 = 0.6;
/// «Фокус» не увеличивает сильнее (маленький значок не во всё окно).
const FOCUS_MAX: f32 = 4.0;

/// Второй щелчок по тому же блоку быстрее этого — двойной.
const DOUBLE: f64 = 0.4;

/// Щелчок по блоку `path` (в дереве или на экране): `true`, если это второй щелчок по
/// нему подряд. Считаем сами: когда кадр пересобирается (новая таблица свойств после
/// выбора), egui теряет признак двойного щелчка.
pub(super) fn double_click(ctx: &egui::Context, path: &[usize]) -> bool {
    let id = egui::Id::unique("ui-screens-last-click");
    let now = ctx.input(|i| i.time);
    let last: Option<(Vec<usize>, f64)> = ctx.data(|d| d.get_temp(id));
    let double = last.is_some_and(|(p, t)| p == path && now > t && now - t < DOUBLE);
    // После двойного третий щелчок — снова первый.
    ctx.data_mut(|d| {
        if double {
            d.remove::<(Vec<usize>, f64)>(id);
        } else {
            d.insert_temp(id, (path.to_vec(), now));
        }
    });
    double
}

/// Масштаб и сдвиг экрана в окне просмотра.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Lens {
    /// Во сколько раз крупнее, чем разложен.
    pub(super) scale: f32,
    /// Сдвиг левого верхнего угла экрана от угла окна, в точках egui.
    pub(super) pan: Vec2,
}

impl Default for Lens {
    fn default() -> Self {
        Self {
            scale: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

impl Lens {
    /// Во сколько раз подробнее рисовать картинки SVG и значки под эту лупу: увеличение,
    /// округлённое вверх до степени двойки (картинка пересобирается только на шаге), от 1
    /// до 8.
    pub(super) fn detail(&self) -> f32 {
        let z = self.scale.max(1.0);
        z.log2().ceil().exp2().clamp(1.0, 8.0)
    }

    /// Экран как есть: во всё окно.
    pub(super) fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// Окно просмотра, каким оно было бы при этой лупе, и пикселей экрана на точку egui:
    /// точка `p` на окне — пиксель экрана `(p - rect.min) * ppp`, как без лупы.
    pub(super) fn virtual_view(&self, view: Rect, ppp: f32) -> (Rect, f32) {
        let rect = Rect::from_min_size(view.min + self.pan, view.size() * self.scale);
        (rect, ppp / self.scale)
    }

    /// Увеличить в `factor` раз так, чтобы точка окна `at` осталась на месте.
    pub(super) fn zoom_at(&mut self, view: Rect, at: Pos2, factor: f32) {
        let scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        let from = at - view.min;
        // Точка экрана под мышью (в точках при масштабе 1) остаётся под мышью.
        let under = (from - self.pan) / self.scale;
        self.pan = from - under * scale;
        self.scale = scale;
    }

    /// Ctrl + «+»: крупнее вокруг середины окна.
    pub(super) fn zoom_in(&mut self, view: Rect) {
        self.zoom_at(view, view.center(), STEP);
    }

    /// Ctrl + «−»: мельче вокруг середины окна.
    pub(super) fn zoom_out(&mut self, view: Rect) {
        self.zoom_at(view, view.center(), 1.0 / STEP);
    }

    /// «Фокус»: блок `block` (пиксели экрана без лупы) — посередине окна и крупно.
    pub(super) fn focus(view: Rect, ppp: f32, block: [f32; 4]) -> Self {
        let w = ((block[2] - block[0]) / ppp).max(1.0);
        let h = ((block[3] - block[1]) / ppp).max(1.0);
        let scale = (FOCUS_SHARE * view.width() / w)
            .min(FOCUS_SHARE * view.height() / h)
            .clamp(MIN_SCALE, FOCUS_MAX);
        let center = Vec2::new(block[0] + block[2], block[1] + block[3]) * 0.5 / ppp;
        Self {
            scale,
            pan: view.size() * 0.5 - center * scale,
        }
    }

    /// Та же лупа, сдвинутая так, что блок `block` (пиксели экрана без лупы) — посередине
    /// окна `view`; масштаб не меняется (смена режима, Роман 2026-12-28).
    pub(super) fn center_on(&self, view: Rect, ppp: f32, block: [f32; 4]) -> Self {
        let center = Vec2::new(block[0] + block[2], block[1] + block[3]) * 0.5 / ppp;
        Self {
            scale: self.scale,
            pan: view.size() * 0.5 - center * self.scale,
        }
    }

    /// Шаг плавного перехода к `to` (за несколько кадров). `true` — дошли.
    pub(super) fn ease_to(&mut self, to: Self) -> bool {
        let near =
            (self.scale / to.scale - 1.0).abs() < 0.002 && (self.pan - to.pan).length() < 0.5;
        if near {
            *self = to;
            return true;
        }
        // Масштаб — по логарифму: увеличение выглядит ровным.
        let k = 0.3;
        self.scale = (self.scale.ln() + (to.scale.ln() - self.scale.ln()) * k).exp();
        self.pan += (to.pan - self.pan) * k;
        false
    }

    /// Список рисования для видеокарты с этой лупой: `ppp` — пикселей на точку egui.
    pub(super) fn apply(&self, draw: &UiDraw, ppp: f32, out: &mut UiDraw) {
        let z = self.scale;
        let o = [self.pan.x * ppp, self.pan.y * ppp];
        let r4 = |r: [f32; 4]| {
            [
                r[0] * z + o[0],
                r[1] * z + o[1],
                r[2] * z + o[0],
                r[3] * z + o[1],
            ]
        };
        out.clone_from(draw);
        for q in &mut out.quads {
            q.rect = r4(q.rect);
            q.clip = r4(q.clip);
            // Поворот: экран `s = R·p + t` становится `z·s + o`, а точка блока — `z·p + o`,
            // поэтому сдвиг поворота — `z·t + o − R·o`.
            let t = q.turn;
            q.turn = [
                t[0],
                t[1],
                z * t[2] + o[0] - (t[0] * o[0] - t[1] * o[1]),
                z * t[3] + o[1] - (t[1] * o[0] + t[0] * o[1]),
            ];
            match &mut q.kind {
                QuadKind::Block { radius, border, .. } => {
                    *radius *= z;
                    *border *= z;
                }
                QuadKind::Shadow { radius, blur } => {
                    *radius *= z;
                    *blur *= z;
                }
                QuadKind::Effect { radius, .. } | QuadKind::Image { radius, .. } => *radius *= z,
                // Наклон `{i}` считается от строки в пикселях окна: строка едет вместе
                // с лупой, иначе наклонные буквы «ездят» при сдвиге и зуме (А.4).
                QuadKind::Glyph { skew, .. } => skew[1] = skew[1] * z + o[1],
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn view() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(800.0, 450.0))
    }

    /// Картинки под лупой подробнее по степеням двойки, от 1 до 8.
    #[test]
    fn detail_follows_the_zoom_in_steps() {
        let at = |scale| {
            Lens {
                scale,
                ..Lens::default()
            }
            .detail()
        };
        assert_eq!(at(0.5), 1.0);
        assert_eq!(at(1.0), 1.0);
        assert_eq!(at(1.3), 2.0);
        assert_eq!(at(3.0), 4.0);
        assert_eq!(at(40.0), 8.0);
    }

    /// А.4: наклонные буквы под лупой не «ездят»: строка, от которой считается наклон,
    /// сдвигается и растёт вместе с буквами.
    #[test]
    fn italic_letters_follow_the_lens() {
        let mut ui = reyvec_ui::UiScreen::parse(r#"screen S { Text("{i}Наклон{/i}") }"#).unwrap();
        let draw = ui.draw([1920.0, 1080.0]).clone();
        let lens = Lens {
            scale: 2.5,
            pan: egui::vec2(-130.0, 70.0),
        };
        let mut out = UiDraw::default();
        lens.apply(&draw, 1.5, &mut out);
        let mut seen = 0;
        for (a, b) in draw.quads.iter().zip(&out.quads) {
            if let (QuadKind::Glyph { skew: s0, .. }, QuadKind::Glyph { skew: s1, .. }) =
                (&a.kind, &b.kind)
            {
                assert!(s0[0] > 0.1, "буква наклонная");
                let before = a.rect[3] - s0[1];
                let after = b.rect[3] - s1[1];
                assert!((after - before * 2.5).abs() < 1e-3, "{before} → {after}");
                seen += 1;
            }
        }
        assert!(seen > 0);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_mouse() {
        let mut lens = Lens::default();
        let at = pos2(300.0, 200.0);
        let (r, ppp) = lens.virtual_view(view(), 2.0);
        let px = (at - r.min) * ppp;
        lens.zoom_at(view(), at, 3.0);
        let (r, ppp) = lens.virtual_view(view(), 2.0);
        let again = (at - r.min) * ppp;
        assert!((px - again).length() < 1e-3, "{px:?} → {again:?}");
        assert_eq!(lens.scale, 3.0);
        // Мельче наименьшего не бывает.
        lens.zoom_at(view(), at, 1e-6);
        assert_eq!(lens.scale, MIN_SCALE);
    }

    #[test]
    fn focus_puts_the_block_in_the_middle() {
        let block = [200.0, 100.0, 400.0, 200.0];
        let lens = Lens::focus(view(), 2.0, block);
        let (r, ppp) = lens.virtual_view(view(), 2.0);
        let mid = pos2(
            r.min.x + (block[0] + block[2]) * 0.5 / ppp,
            r.min.y + (block[1] + block[3]) * 0.5 / ppp,
        );
        assert!((mid - view().center()).length() < 1e-3);
        // Блок 100×50 точек на окне 800×450: 0.6 высоты окна — 5.4 раза, но не больше 4.
        assert_eq!(lens.scale, FOCUS_MAX);
        let mut now = Lens::default();
        let mut steps = 0;
        while !now.ease_to(lens) {
            steps += 1;
            assert!(steps < 100);
        }
        assert_eq!(now, lens);
    }

    /// Рисунок для видеокарты: прямоугольник крупнее и сдвинут, как его видит мышь;
    /// поворот вокруг того же места.
    #[test]
    fn draw_follows_the_lens() {
        let lens = Lens {
            scale: 2.0,
            pan: egui::vec2(10.0, -5.0),
        };
        let ppp = 1.5;
        let turn = [0.0, 1.0, 300.0, -100.0];
        let mut draw = UiDraw::default();
        draw.quads.push(reyvec_ui::UiQuad {
            rect: [100.0, 200.0, 140.0, 220.0],
            color: [1.0; 4],
            kind: QuadKind::Block {
                radius: 4.0,
                border: 1.0,
                border_color: [1.0; 4],
                gradient: None,
            },
            clip: [0.0, 0.0, 1000.0, 1000.0],
            turn,
        });
        let mut out = UiDraw::default();
        lens.apply(&draw, ppp, &mut out);
        let q = &out.quads[0];
        let o = [10.0 * ppp, -5.0 * ppp];
        assert_eq!(
            q.rect,
            [200.0 + o[0], 400.0 + o[1], 280.0 + o[0], 440.0 + o[1]]
        );
        let QuadKind::Block { radius, border, .. } = q.kind else {
            unreachable!()
        };
        assert_eq!((radius, border), (8.0, 2.0));
        // Угол блока на экране с лупой — тот же угол без лупы, увеличенный и сдвинутый.
        let corner = [100.0, 200.0];
        let before = reyvec_ui::turn_point(turn, corner);
        let after = reyvec_ui::turn_point(q.turn, [corner[0] * 2.0 + o[0], corner[1] * 2.0 + o[1]]);
        assert!((after[0] - (before[0] * 2.0 + o[0])).abs() < 1e-3);
        assert!((after[1] - (before[1] * 2.0 + o[1])).abs() < 1e-3);
    }
}
