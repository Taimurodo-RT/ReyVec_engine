//! Общий холст узлов редактора: схема диалогов «Сюжета», узлы «Логики» и всё, где
//! карточки соединяются проводами. Сам холст (сдвиг, приближение, перенос карточек,
//! провода, выделение рамкой) — готовая библиотека `egui-snarl`; здесь только наш вид:
//! цвета групп, шапка со значком Lucide, точки по типу значения, поля-«фишки» и
//! реплика с говорящим. Образец вида — `docs/guide/08-redaktor.md`, раздел «Холст узлов».
//!
//! Как пользоваться: свой тип узла и свой `SnarlViewer`, в котором
//! - `node_frame` → [`node_frame`] (подсветка выбранного извне узла — `Some(цвет)`);
//! - `header_frame` → [`header_frame`] цветом группы, `show_header` → [`header`];
//! - `show_input` / `show_output` → [`pin_label`] и [`pin`] нужного [`PinKind`];
//! - поля карточки → [`chip`], реплика → [`quote`];
//! - `current_transform` → [`View::apply`]: холст помнит сдвиг и приближение и умеет
//!   подъехать к узлу ([`View::focus`]), например по ссылке из списка проблем;
//! - контекстное меню узла — обычный `show_node_menu`, пункты — [`menu_item`].
//!
//! Выделение внутри `egui-snarl` закрыто от нас, поэтому «выбрать узел извне» — это
//! подсветка рамки плюс [`View::focus`].

// Первый пользователь — схема диалогов «Сюжета». Точки значений (`Bool`, `Number`…), `chip`,
// `quote`, `View::to_screen`/`pan` ждут узлов «Логики»; убрать `allow`, когда они появятся.
#![allow(dead_code)]

use egui::emath::TSTransform;
use egui::{
    Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Shadow, Stroke, StrokeKind,
    Ui, Vec2, vec2,
};
use egui_snarl::ui::{
    BackgroundPattern, Grid, NodeLayout, NodeLayoutKind, PinInfo, PinPlacement, PinShape,
    PinWireInfo, SnarlPin, SnarlStyle, WireStyle,
};

use super::icons;
use super::theme::*;

/// Цвета групп карточек (как в схеме диалогов «Сюжета»): красные — то, что видит игрок,
/// зелёные — ход разговора или действия, синие — значения и переменные, фиолетовые —
/// события, оранжевые — действия с миром, серые — служебные.
pub(crate) const RED: Color32 = Color32::from_rgb(201, 74, 74);
pub(crate) const GREEN: Color32 = Color32::from_rgb(63, 166, 107);
pub(crate) const BLUE: Color32 = Color32::from_rgb(76, 123, 217);
pub(crate) const PURPLE: Color32 = Color32::from_rgb(155, 89, 208);
pub(crate) const ORANGE: Color32 = ACCENT;
pub(crate) const GRAY: Color32 = Color32::from_rgb(90, 97, 112);

/// Цвета групп библиотеки узлов, по номеру группы в `logic_library::GROUPS`: события,
/// ход, проверки и числа, память, предметы, уровни и земля, звук и эффекты, ввод, сюжет,
/// экраны, списки и циклы, свои узлы, общее. Один цвет у строки библиотеки, у шапки
/// узла и у плитки, когда холст отдалён: группа узнаётся издалека.
const GROUP_COLORS: [Color32; 13] = [
    Color32::from_rgb(155, 89, 208),  // события — фиолетовый
    Color32::from_rgb(214, 178, 62),  // ход — жёлтый
    Color32::from_rgb(63, 166, 107),  // проверки и числа — зелёный
    Color32::from_rgb(52, 160, 170),  // память — бирюзовый
    Color32::from_rgb(76, 123, 217),  // предметы уровня — синий
    Color32::from_rgb(150, 120, 80),  // уровни и земля — коричневый
    Color32::from_rgb(214, 96, 160),  // звук и эффекты — розовый
    Color32::from_rgb(120, 140, 200), // ввод — сиреневый
    Color32::from_rgb(201, 74, 74),   // сюжет и задания — красный
    ACCENT,                           // экраны — оранжевый
    Color32::from_rgb(110, 170, 70),  // списки и циклы — травяной
    Color32::from_rgb(170, 110, 220), // свои узлы — светло-фиолетовый
    Color32::from_rgb(90, 97, 112),   // общее — серый
];

/// Цвет группы библиотеки номер `group` (за краем — серый «общее»).
pub(crate) fn group_color(group: usize) -> Color32 {
    GROUP_COLORS[group.min(GROUP_COLORS.len() - 1)]
}

/// Масштаб холста, меньше которого карточки рисуются плитками: мелкие поля и подписи
/// уже не читаются, а цвет группы и название крупно — читаются.
pub(crate) const FAR: f32 = 0.6;
/// Самый мелкий и самый крупный масштаб холста.
const ZOOM_MIN: f32 = 0.25;
const ZOOM_MAX: f32 = 1.6;

/// Плитка поверх карточки `node` на отдалённом холсте: залита цветом группы, название
/// посередине того размера на экране, что читается, при любом масштабе `scale`.
pub(crate) fn far_tile(
    painter: &egui::Painter,
    node: Rect,
    color: Color32,
    title: &str,
    scale: f32,
) {
    painter.rect_filled(
        node,
        CornerRadius::same(ROUND),
        CARD.lerp_to_gamma(color, 0.85),
    );
    let size = (15.0 / scale.max(0.05)).min(node.height() * 0.45);
    let mut job = egui::text::LayoutJob::simple(
        title.to_owned(),
        FontId::proportional(size),
        Color32::WHITE,
        node.width() * 0.92,
    );
    job.halign = egui::Align::Center;
    let galley = painter.layout_job(job);
    // При выравнивании по середине строки отсчитываются от середины.
    let at = egui::pos2(node.center().x, node.center().y - galley.size().y * 0.5);
    painter.galley(at, galley, Color32::WHITE);
}

/// Скругление карточки.
const ROUND: u8 = 10;
/// Сторона квадратика со значком в шапке.
const BADGE: f32 = 22.0;
/// Шаг сетки фона.
const GRID: f32 = 24.0;
/// Наименьшая высота строки с точкой.
const PIN_ROW: f32 = 22.0;

/// Что течёт по проводу: от этого зависят форма и цвет точки и цвет провода. По форме
/// видно, что куда можно подключить.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PinKind {
    /// «Что дальше»: порядок шагов. Белый треугольник.
    Flow,
    /// Да или нет. Красный кружок.
    Bool,
    /// Число. Зелёный кружок.
    Number,
    /// Предмет мира. Синий квадрат.
    Thing,
    /// Текст. Розовый кружок.
    Text,
    /// Что угодно (да/нет, число или текст). Серый кружок.
    Any,
}

impl PinKind {
    pub(crate) fn color(self) -> Color32 {
        match self {
            PinKind::Flow => Color32::from_rgb(220, 224, 232),
            PinKind::Bool => BAD,
            PinKind::Number => GOOD,
            PinKind::Thing => SELECT,
            PinKind::Text => FILE_IMAGE,
            PinKind::Any => MUTED,
        }
    }

    fn shape(self) -> PinShape {
        match self {
            PinKind::Flow => PinShape::Triangle,
            PinKind::Thing => PinShape::Square,
            PinKind::Bool | PinKind::Number | PinKind::Text | PinKind::Any => PinShape::Circle,
        }
    }
}

/// Плашка значения у входа (Ил.3б): правый край — у точки `right`, свежее значение —
/// цвета сигнала, старое тускнеет до серого, но остаётся видно.
pub(crate) fn value_plate(p: &egui::Painter, right: egui::Pos2, value: &str, fresh: f32) {
    let color = TEXT_DIM.lerp_to_gamma(Color32::from_rgb(40, 30, 0), fresh);
    let galley = p.layout_no_wrap(value.to_owned(), FontId::proportional(11.0), color);
    let size = galley.size() + vec2(10.0, 4.0);
    let rect = Rect::from_min_size(egui::pos2(right.x - size.x, right.y), size);
    let fill = CARD.lerp_to_gamma(SIGNAL, 0.25 + 0.75 * fresh);
    p.rect_filled(rect, 5.0, fill);
    p.galley(rect.min + vec2(5.0, 2.0), galley, color);
}

/// Бирка слова в поле узла (Ил.2б): слово и «×»; щелчок по бирке убирает её.
pub(crate) fn tag(ui: &mut Ui, word: &str) -> egui::Response {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(word.to_owned(), font.clone(), TEXT);
    let cross = ui.painter().layout_no_wrap("×".to_owned(), font, TEXT_DIM);
    let size = vec2(galley.size().x + cross.size().x + 14.0, 18.0);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    let r = r.on_hover_text(format!("Убрать «{word}»"));
    let p = ui.painter();
    let fill = if r.hovered() {
        CARD.lerp_to_gamma(BAD, 0.35)
    } else {
        CARD.lerp_to_gamma(TEXT_DIM, 0.25)
    };
    p.rect_filled(rect, 9.0, fill);
    let y = rect.center().y - galley.size().y / 2.0;
    let cx = rect.left() + 6.0 + galley.size().x + 3.0;
    p.galley(egui::pos2(rect.left() + 6.0, y), galley, TEXT);
    p.galley(
        egui::pos2(cx, rect.center().y - cross.size().y / 2.0),
        cross,
        TEXT_DIM,
    );
    r
}

/// Переключатель «да/нет» поля узла (Ил.2б): пилюля с кружком и словом рядом. `set ==
/// false` — значения ещё нет: пилюля бледная, слово «—».
pub(crate) fn switch(ui: &mut Ui, on: bool, set: bool, label: &str) -> egui::Response {
    let word = match (set, on) {
        (false, _) => "—",
        (true, true) => "да",
        (true, false) => "нет",
    };
    let galley = ui
        .painter()
        .layout_no_wrap(word.to_owned(), FontId::proportional(13.0), TEXT);
    let pill = vec2(28.0, 16.0);
    let size = vec2(pill.x + 6.0 + galley.size().x, pill.y.max(galley.size().y));
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, label));
    let p = ui.painter();
    let body = Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - pill.y / 2.0),
        pill,
    );
    let fill = match (set, on) {
        (true, true) => GOOD,
        (true, false) => CARD.lerp_to_gamma(TEXT_DIM, 0.35),
        (false, _) => CARD.lerp_to_gamma(TEXT_DIM, 0.15),
    };
    let fill = if r.hovered() {
        fill.lerp_to_gamma(Color32::WHITE, 0.12)
    } else {
        fill
    };
    p.rect_filled(body, pill.y / 2.0, fill);
    let knob_x = if on {
        body.right() - pill.y / 2.0
    } else {
        body.left() + pill.y / 2.0
    };
    p.circle_filled(
        egui::pos2(knob_x, body.center().y),
        pill.y / 2.0 - 2.5,
        Color32::WHITE,
    );
    p.galley(
        egui::pos2(body.right() + 6.0, rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT,
    );
    r
}

/// Цвет бегущего сигнала (Ил.3): сработавший узел и провод, по которому прошёл сигнал.
pub(crate) const SIGNAL: Color32 = Color32::from_rgb(255, 210, 80);
/// Сколько секунд светится сработавший узел.
pub(crate) const LIT_SECS: f64 = 1.2;
/// Сдвиг вспышки соседних по порядку узлов: сигнал «бежит», а не вспыхивает весь сразу.
pub(crate) const LIT_STEP: f64 = 0.12;
/// Самый большой сдвиг вспышки: длинная цепочка не ждёт секундами.
const LIT_STEPS_MAX: usize = 12;

/// Когда вспыхнуть узлу `k`-му по порядку срабатывания, если сработали в `now`.
pub(crate) fn lit_at(now: f64, k: usize) -> f64 {
    now + LIT_STEP * k.min(LIT_STEPS_MAX) as f64
}

/// Где бегущая точка (Ил.3в) на проводе из узла, вспыхнувшего в `from`, в узел,
/// вспыхнувший в `to`: доля пути 0..1, или `None`, если сигнал по нему сейчас не идёт.
pub(crate) fn dot_along(from: f64, to: f64, now: f64) -> Option<f32> {
    if to <= from || now < from || now > to {
        return None;
    }
    Some(((now - from) / (to - from)) as f32)
}

/// Точки кривой провода от выхода `from` ко входу `to` (координаты холста). Как
/// `wire_bezier_5` в `egui-snarl` 0.13, `src/ui/wire.rs` (MIT OR Apache-2.0), с размером
/// рамки по нашему стилю: точка 11 × 3, рамка ужимается по длине провода.
pub(crate) fn wire_curve(from: Pos2, to: Pos2) -> [Pos2; 6] {
    let frame = (11.0_f32 * 3.0).min((from - to).length() / 6.0);
    let from_2 = egui::pos2(from.x + frame, from.y);
    let to_2 = egui::pos2(to.x - frame, to.y);
    let between = (from_2 - to_2).length();
    let mid = |m1: Pos2, m2: Pos2| [from, from_2, m1, m2, to_2, to];
    if from_2.x <= to_2.x && between >= frame * 2.0 {
        return mid(
            from_2 + (to_2 - from_2).normalized() * frame,
            to_2 + (from_2 - to_2).normalized() * frame,
        );
    }
    if from_2.x <= to_2.x {
        let dy = (to_2.y - from_2.y).abs();
        let t = (between - dy) / frame.mul_add(2.0, -dy);
        let m1 = from_2 + (to_2 - from_2).normalized() * frame;
        let m2 = to_2 + (from_2 - to_2).normalized() * frame;
        let (a, b) = if from_2.y >= to_2.y + frame {
            let u = (from_2.y - to_2.y - frame) / frame;
            (
                egui::pos2(
                    (1.0 - u).mul_add(frame, from_2.x),
                    frame.mul_add(-u, from_2.y),
                ),
                egui::pos2(to_2.x, to_2.y + frame),
            )
        } else if from_2.y >= to_2.y {
            let u = (from_2.y - to_2.y) / frame;
            (
                egui::pos2(u.mul_add(frame, from_2.x), frame.mul_add(1.0 - u, from_2.y)),
                egui::pos2(to_2.x, to_2.y + frame),
            )
        } else if to_2.y >= from_2.y + frame {
            let u = (to_2.y - from_2.y - frame) / frame;
            (
                egui::pos2(from_2.x, from_2.y + frame),
                egui::pos2((1.0 - u).mul_add(-frame, to_2.x), frame.mul_add(-u, to_2.y)),
            )
        } else {
            let u = (to_2.y - from_2.y) / frame;
            (
                egui::pos2(from_2.x, from_2.y + frame),
                egui::pos2(u.mul_add(-frame, to_2.x), frame.mul_add(1.0 - u, to_2.y)),
            )
        };
        return mid(a.lerp(m1, t), b.lerp(m2, t));
    }
    if from_2.y >= frame.mul_add(2.0, to_2.y) {
        mid(
            egui::pos2(from_2.x, from_2.y - frame),
            egui::pos2(to_2.x, to_2.y + frame),
        )
    } else if from_2.y >= to_2.y + frame {
        let t = (from_2.y - to_2.y - frame) / frame;
        mid(
            egui::pos2(
                (1.0 - t).mul_add(frame, from_2.x),
                frame.mul_add(-t, from_2.y),
            ),
            egui::pos2(to_2.x, to_2.y + frame),
        )
    } else if from_2.y >= to_2.y {
        let t = (from_2.y - to_2.y) / frame;
        mid(
            egui::pos2(t.mul_add(frame, from_2.x), frame.mul_add(1.0 - t, from_2.y)),
            egui::pos2(to_2.x, to_2.y + frame),
        )
    } else if to_2.y >= frame.mul_add(2.0, from_2.y) {
        mid(
            egui::pos2(from_2.x, from_2.y + frame),
            egui::pos2(to_2.x, to_2.y - frame),
        )
    } else if to_2.y >= from_2.y + frame {
        let t = (to_2.y - from_2.y - frame) / frame;
        mid(
            egui::pos2(from_2.x, from_2.y + frame),
            egui::pos2((1.0 - t).mul_add(-frame, to_2.x), frame.mul_add(-t, to_2.y)),
        )
    } else {
        let t = (to_2.y - from_2.y) / frame;
        mid(
            egui::pos2(from_2.x, from_2.y + frame),
            egui::pos2(t.mul_add(-frame, to_2.x), frame.mul_add(1.0 - t, to_2.y)),
        )
    }
}

/// Точка на кривой Безье с опорами `points` при доле `t` (алгоритм де Кастельжо).
pub(crate) fn curve_at(points: &[Pos2; 6], t: f32) -> Pos2 {
    let mut p = *points;
    for n in (1..p.len()).rev() {
        for i in 0..n {
            p[i] = p[i].lerp(p[i + 1], t);
        }
    }
    p[0]
}

/// Бегущая точка сигнала с коротким хвостом (Ил.3в): `at(доля)` — место на экране.
pub(crate) fn signal_dot(painter: &egui::Painter, at: impl Fn(f32) -> Pos2, t: f32, scale: f32) {
    let r = (6.0 * scale).clamp(3.0, 8.0);
    for k in (1..=4).rev() {
        let back = t - 0.06 * k as f32;
        if back >= 0.0 {
            let fade = 1.0 - k as f32 / 5.0;
            painter.circle_filled(
                at(back),
                r * (0.4 + 0.5 * fade),
                SIGNAL.gamma_multiply(0.5 * fade),
            );
        }
    }
    painter.circle_filled(at(t), r * 1.8, SIGNAL.gamma_multiply(0.25));
    painter.circle_filled(at(t), r, SIGNAL);
}

/// Насколько светится узел, вспыхнувший в `at`, сейчас (`now`): 1 — только что, 0 — давно
/// или ещё не вспыхнул.
pub(crate) fn lit_amount(at: Option<f64>, now: f64) -> f32 {
    let Some(at) = at else { return 0.0 };
    let age = now - at;
    if !(0.0..LIT_SECS).contains(&age) {
        return 0.0;
    }
    (1.0 - age / LIT_SECS) as f32
}

/// Свечение сработавшего узла: рамка цвета сигнала, гаснет с `amount`.
pub(crate) fn lit_glow(painter: &egui::Painter, rect: Rect, amount: f32) {
    if amount <= 0.0 {
        return;
    }
    let c = SIGNAL.gamma_multiply(amount);
    painter.rect_stroke(
        rect.expand(2.0),
        10.0,
        Stroke::new(3.0, c),
        StrokeKind::Outside,
    );
    painter.rect_stroke(
        rect.expand(6.0),
        13.0,
        Stroke::new(4.0, c.gamma_multiply(0.35)),
        StrokeKind::Outside,
    );
}

/// Точка подключения нужного вида; провод от неё того же цвета.
pub(crate) fn pin(kind: PinKind) -> Pin {
    let c = kind.color();
    Pin {
        info: PinInfo::default()
            .with_shape(kind.shape())
            .with_fill(c)
            .with_stroke(Stroke::new(1.5, BG))
            .with_wire_color(c)
            .with_wire_style(WireStyle::Bezier5),
        flow: kind == PinKind::Flow,
    }
}

/// Точка узла. Как `PinInfo` из `egui-snarl`, только треугольник «дальше» смотрит
/// вправо, по ходу провода (у библиотеки он смотрит вверх).
pub(crate) struct Pin {
    pub(crate) info: PinInfo,
    flow: bool,
}

impl Pin {
    /// Другой цвет точки.
    pub(crate) fn with_fill(mut self, fill: Color32) -> Self {
        self.info = self.info.with_fill(fill);
        self
    }

    /// Другой цвет провода.
    pub(crate) fn with_wire_color(mut self, color: Color32) -> Self {
        self.info = self.info.with_wire_color(color);
        self
    }

    /// Точка сработавшего узла (Ил.3): провод тянется к цвету сигнала. Провод смешивает
    /// цвета обоих концов, так что ярким он становится, когда сработали оба узла.
    pub(crate) fn lit(self, amount: f32) -> Self {
        if amount <= 0.0 {
            return self;
        }
        let base = self.info.wire_color.unwrap_or(TEXT);
        self.with_wire_color(base.lerp_to_gamma(SIGNAL, amount))
    }
}

impl SnarlPin for Pin {
    fn draw(
        self,
        snarl_style: &SnarlStyle,
        style: &egui::Style,
        rect: Rect,
        painter: &egui::Painter,
    ) -> PinWireInfo {
        if !self.flow {
            return self.info.draw(snarl_style, style, rect, painter);
        }
        let fill = self.info.fill.unwrap_or(TEXT);
        let stroke = self.info.stroke.unwrap_or(Stroke::NONE);
        painter.add(egui::Shape::convex_polygon(arrow(rect), fill, stroke));
        PinWireInfo {
            color: self.info.wire_color.unwrap_or(fill),
            style: self.info.wire_style.unwrap_or(WireStyle::Bezier5),
        }
    }
}

/// Треугольник вправо, вписанный в `rect`: острие справа посередине.
fn arrow(rect: Rect) -> Vec<Pos2> {
    let c = rect.center();
    let h = rect.width().min(rect.height()) * 0.55;
    vec![
        egui::pos2(c.x - h * 0.8, c.y - h),
        egui::pos2(c.x + h, c.y),
        egui::pos2(c.x - h * 0.8, c.y + h),
    ]
}

/// Подпись точки (входа или выхода).
pub(crate) fn pin_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(13.0).color(TEXT_DIM));
}

/// Стиль холста: сетка, провода, точки на краю карточки.
pub(crate) fn style() -> SnarlStyle {
    let mut s = SnarlStyle::new();
    s.pin_size = Some(11.0);
    s.pin_placement = Some(PinPlacement::Edge);
    s.wire_width = Some(2.5);
    s.wire_style = Some(WireStyle::Bezier5);
    s.bg_pattern = Some(BackgroundPattern::Grid(Grid {
        spacing: vec2(GRID, GRID),
        angle: 0.0,
    }));
    s.bg_pattern_stroke = Some(Stroke::new(1.0, Color32::from_rgb(26, 29, 36)));
    s.bg_frame = Some(Frame::new().fill(BG));
    s.collapsible = Some(false);
    // Без пустого места слева в шапке (библиотека оставляет его «чтобы тянуть»): тянется
    // вся карточка, а значок и название встают от края.
    s.header_drag_space = Some(Vec2::ZERO);
    // Приближение как у прежней схемы диалогов; без «чётких букв при увеличении»: тогда
    // масштаб 1 холста — это ровно точки экрана, и `View` считает сдвиг без поправок.
    s.min_scale = Some(ZOOM_MIN);
    s.max_scale = Some(ZOOM_MAX);
    s.crisp_magnified_text = Some(false);
    s.node_layout = Some(NodeLayout {
        kind: NodeLayoutKind::Coil,
        min_pin_row_height: PIN_ROW,
        equal_pin_row_heights: true,
    });
    s.select_stoke = Some(Stroke::new(1.5, SELECT));
    s.select_fill = Some(SELECT.gamma_multiply(0.12));
    s
}

/// Раскладка «реплика»: шапка, входы, тело во всю ширину, выходы (ответы) ниже. Для
/// карточек, где главное — текст.
pub(crate) fn sandwich(default: NodeLayout) -> NodeLayout {
    NodeLayout {
        kind: NodeLayoutKind::Sandwich,
        ..default
    }
}

/// Рамка карточки обычным стилем. `mark` — подсветка (узел выбран извне или в нём ошибка).
pub(crate) fn node_frame(default: Frame, mark: Option<Color32>) -> Frame {
    Look::default().node_frame(default, Base::Action, mark)
}

/// Шапка карточки цветом группы обычным стилем: заливает верх карточки до краёв.
pub(crate) fn header_frame(default: Frame, color: Color32) -> Frame {
    Look::default().header_frame(default, Base::Action, color)
}

/// Основа узла (доска «Виды узлов» на листе дизайна): какие части у карточки есть.
/// Конкретный узел («Открыть дверь», «Реплика») берёт одну основу и цвет своей группы,
/// а стиль ([`Look`]) задаётся для основы — одна правка меняет все узлы этого вида.
/// Группа-рамка и точка перегиба — не карточки, у них своей основы нет.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Base {
    /// Начало цепочки: только выходы.
    Event,
    /// Делает что-то в мире: вход и выход порядка, настройки.
    Action,
    /// Выбирает путь: один вход, несколько выходов.
    Branch,
    /// Значение без шапки и без порядка: переменная или вычисление, «пилюля».
    Value,
    /// Реплика: текст во всю ширину (раскладка [`sandwich`]).
    Line,
    /// Выбор игрока: у каждого варианта свой выход.
    Choice,
    /// Свёрнутая группа узлов или свой узел из скрипта.
    Subgraph,
}

impl Base {
    /// Есть ли у карточки цветная шапка со значком.
    pub(crate) fn has_header(self) -> bool {
        self != Base::Value
    }

    /// Раскладка карточки этой основы.
    pub(crate) fn layout(self, default: NodeLayout) -> NodeLayout {
        if self == Base::Line {
            sandwich(default)
        } else {
            default
        }
    }
}

/// Как цвет группы показан в шапке.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum HeaderLook {
    /// Шапка залита цветом группы (приглушённым).
    #[default]
    Fill,
    /// Шапка цвета карточки, сверху полоса цвета группы ([`Look::paint_over`]).
    Strip,
    /// Цвет только у квадратика со значком.
    Badge,
}

/// Стиль карточек: скругление, вид шапки, сила заливки. Пока один на весь холст;
/// дальше — из файла темы, по основам ([`Base`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// Скругление углов карточки.
    pub(crate) radius: u8,
    /// Как цвет группы показан в шапке.
    pub(crate) header: HeaderLook,
    /// Сила заливки шапки при [`HeaderLook::Fill`], 0…1.
    pub(crate) tint: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            radius: ROUND,
            header: HeaderLook::Fill,
            tint: 0.30,
        }
    }
}

/// Скругление карточки-значения.
const VALUE_ROUND: u8 = 16;

/// Толщина полосы сверху при [`HeaderLook::Strip`].
const STRIP: f32 = 3.0;

impl Look {
    /// Рамка карточки основы `base`. `mark` — подсветка (узел выбран извне или в нём
    /// ошибка). У значения углы круглее ([`VALUE_ROUND`]).
    pub(crate) fn node_frame(&self, default: Frame, base: Base, mark: Option<Color32>) -> Frame {
        // Круглее остальных, но не до половины высоты: у высокой карточки поля вылезали
        // за круглый край.
        let radius = if base == Base::Value {
            VALUE_ROUND
        } else {
            self.radius
        };
        default
            .fill(CARD)
            .stroke(mark.map_or(Stroke::new(1.0, BORDER_STRONG), |c| Stroke::new(2.0, c)))
            .corner_radius(CornerRadius::same(radius))
            .inner_margin(Margin::symmetric(10, 8))
            .shadow(Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: Color32::from_black_alpha(110),
            })
    }

    /// Шапка карточки цветом группы `color`; выходит на отступы карточки, чтобы лечь до
    /// краёв. У основы без шапки — прозрачная полоска с названием.
    pub(crate) fn header_frame(&self, default: Frame, base: Base, color: Color32) -> Frame {
        let fill = match (base.has_header(), self.header) {
            // Непрозрачная смесь с цветом карточки: полупрозрачная шапка просвечивала
            // рамку карточки пунктиром по краям.
            (true, HeaderLook::Fill) => CARD.lerp_to_gamma(color, self.tint),
            _ => Color32::TRANSPARENT,
        };
        default
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius {
                nw: self.radius,
                ne: self.radius,
                sw: 0,
                se: 0,
            })
            .inner_margin(Margin::symmetric(10, 7))
            // Карточка с отступом 10×8: шапка выходит на него, чтобы лечь до краёв.
            .outer_margin(Margin {
                left: -10,
                right: -10,
                top: -8,
                bottom: 2,
            })
            .shadow(Shadow::NONE)
    }

    /// Дорисовать поверх готовой карточки то, что рамкой egui не нарисовать: полосу
    /// цвета группы сверху при [`HeaderLook::Strip`]. Вызывать из
    /// `SnarlViewer::final_node_rect` с прямоугольником карточки.
    pub(crate) fn paint_over(
        &self,
        painter: &egui::Painter,
        base: Base,
        node: Rect,
        color: Color32,
    ) {
        if self.header != HeaderLook::Strip || !base.has_header() {
            return;
        }
        let strip = Rect::from_min_max(node.min, egui::pos2(node.max.x, node.min.y + STRIP));
        painter.rect_filled(
            strip,
            CornerRadius {
                nw: self.radius,
                ne: self.radius,
                sw: 0,
                se: 0,
            },
            color,
        );
    }
}

/// Содержимое шапки: значок Lucide `icon` на квадратике цвета группы и название.
pub(crate) fn header(ui: &mut Ui, icon: &str, title: &str, color: Color32) {
    header_parts(ui, icon, title, color, false);
}

/// Шапка с крестиком справа: «удалить узел одним щелчком». Возвращает `true`, когда
/// крестик нажат; что удалять, решает вызывающий.
pub(crate) fn header_closable(ui: &mut Ui, icon: &str, title: &str, color: Color32) -> bool {
    header_parts(ui, icon, title, color, true)
}

/// Подпись под названием в шапке: главная настройка узла. Отступ — под название, мимо
/// квадратика со значком.
pub(crate) fn header_subtitle(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(BADGE + 7.0);
        ui.label(RichText::new(text).size(12.0).color(TEXT_DIM));
    });
}

/// Сторона крестика в шапке.
const CLOSE: f32 = 18.0;

fn header_parts(ui: &mut Ui, icon: &str, title: &str, color: Color32, close: bool) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (r, _) = ui.allocate_exact_size(vec2(BADGE, BADGE), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(6), color);
        icons::paint_sized(ui.painter(), r.center(), BADGE - 8.0, icon, Color32::WHITE);
        ui.label(RichText::new(title).font(heading(ui, 14.0)).color(TEXT));
        ui.add_space(8.0);
        if !close {
            return false;
        }
        // Крестик прижат к правому краю шапки: место до него — пустое.
        let rest = ui.available_width() - CLOSE - ui.spacing().item_spacing.x;
        if rest > 0.0 {
            ui.add_space(rest);
        }
        let (r, resp) = ui.allocate_exact_size(vec2(CLOSE, BADGE), egui::Sense::click());
        let resp = resp.on_hover_text("Удалить узел");
        let c = if resp.hovered() { BAD } else { TEXT_DIM };
        if resp.hovered() {
            ui.painter()
                .rect_filled(r.shrink2(vec2(0.0, 2.0)), CornerRadius::same(5), HOVER);
        }
        icons::paint_sized(ui.painter(), r.center(), 14.0, "x", c);
        resp.clicked()
    })
    .inner
}

/// Поле карточки: подпись и значение в рамке («фишка»).
pub(crate) fn chip(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        if !label.is_empty() {
            ui.label(RichText::new(label).size(12.0).color(MUTED));
        }
        Frame::new()
            .fill(RAISED)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(RichText::new(value).size(13.0).monospace().color(TEXT));
            });
    });
}

/// Реплика: кто говорит (значок человека и имя) и текст в рамке.
pub(crate) fn quote(ui: &mut Ui, who: &str, text: &str, width: f32) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
            icons::paint_sized(ui.painter(), r.center(), 14.0, "user-round", MUTED);
            ui.label(RichText::new(who).size(12.0).color(MUTED));
        });
        Frame::new()
            .fill(RAISED)
            .corner_radius(6)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_max_width(width);
                ui.label(RichText::new(text).size(13.0).color(TEXT));
            });
    });
}

/// Пункт контекстного меню узла со значком Lucide.
pub(crate) fn menu_item(ui: &mut Ui, icon: &str, text: &str) -> egui::Response {
    // Вид как у всех меню редактора (КМ.4, `menu.rs`).
    super::menu::raw_item(ui, icon, text)
}

/// Сколько настроек узла помещается прямо в карточку; больше — свёрнутая панель внизу.
pub(crate) const INLINE_SETTINGS: usize = 2;

/// Что показали в настройках узла.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SettingsShown {
    /// Поля настроек нарисованы (в карточке или в раскрытой панели).
    pub(crate) open: bool,
    /// Полоса «Настройки · N», если настроек много.
    pub(crate) bar: Option<Rect>,
}

/// Настройки узла внизу карточки (вызывать из `SnarlViewer::show_footer`). Одна-две
/// настройки (`count` ≤ [`INLINE_SETTINGS`]) — поля прямо в карточке. Больше — полоса
/// «Настройки · N», по умолчанию свёрнутая; в свёрнутой видны фишки `changed` (что
/// изменено), щелчок раскрывает. `error` — в настройке ошибка: панель раскрыта сама.
/// `body` рисует поля, обычно строками [`setting_row`]. `id` — свой у каждого узла.
pub(crate) fn settings(
    ui: &mut Ui,
    id: egui::Id,
    count: usize,
    changed: &[&str],
    error: bool,
    body: impl FnOnce(&mut Ui),
) -> SettingsShown {
    if count == 0 {
        return SettingsShown::default();
    }
    if count <= INLINE_SETTINGS {
        body(ui);
        return SettingsShown {
            open: true,
            bar: None,
        };
    }
    let stored = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let open = stored || error;
    let bar = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), egui::Sense::hover());
            let icon = if open {
                "chevron-down"
            } else {
                "chevron-right"
            };
            icons::paint_sized(ui.painter(), r.center(), 14.0, icon, MUTED);
            ui.label(
                RichText::new(format!("Настройки · {count}"))
                    .size(12.5)
                    .color(TEXT_DIM),
            );
            if !open {
                const SHOWN: usize = 2;
                for c in changed.iter().take(SHOWN) {
                    small_chip(ui, c);
                }
                if changed.len() > SHOWN {
                    small_chip(ui, &format!("+{}", changed.len() - SHOWN));
                }
            }
        })
        .response
        .rect;
    let click = ui.interact(bar, id.with("полоса"), egui::Sense::click());
    if click.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if click.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !stored));
    }
    if open {
        ui.add_space(4.0);
        body(ui);
    }
    SettingsShown {
        open,
        bar: Some(bar),
    }
}

/// Маленькая фишка значения на свёрнутой полосе настроек.
fn small_chip(ui: &mut Ui, text: &str) {
    Frame::new()
        .fill(HOVER)
        .corner_radius(5)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(TEXT));
        });
}

/// Строка настройки: подпись и поле. `changed` — значение отличается от обычного:
/// поле обведено цветом акцента, как на листе дизайна.
pub(crate) fn setting_row(
    ui: &mut Ui,
    label: &str,
    changed: bool,
    field: impl FnOnce(&mut Ui) -> egui::Response,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(MUTED));
        ui.add_space(6.0);
        let r = field(ui);
        if changed {
            ui.painter().rect_stroke(
                r.rect.expand(1.0),
                CornerRadius::same(6),
                Stroke::new(1.0, ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        r
    })
    .inner
}

/// Шрифт заголовков редактора (`TextStyle::Heading`) нужного размера.
fn heading(ui: &Ui, size: f32) -> FontId {
    let mut f = egui::TextStyle::Heading.resolve(ui.style());
    f.size = size;
    f
}

/// Сдвиг и приближение холста, которые помнит редактор (а не только сам холст): чтобы
/// подъехать к узлу по ссылке и открыть схему в том же месте.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct View {
    /// Как холст переводится на экран. `None` — ещё не показан.
    pub(crate) transform: Option<TSTransform>,
    /// Подъехать к этой точке холста при следующем показе.
    focus: Option<Pos2>,
    /// Показать этот прямоугольник холста целиком при следующем показе.
    fit: Option<Rect>,
    /// Номер кадра прошлого показа.
    pass: Option<u64>,
    /// Сдвиг экрана, который холст ещё не взял (`nudge`).
    nudge: Vec2,
    /// Держать вид как есть, даже если холст сам сдвинулся: левая кнопка тянет рамку
    /// выделения, а не холст.
    pub(crate) hold: bool,
    /// Во сколько раз приблизить при следующем показе (клавиши «-» и «=»), к середине.
    zoom: Option<f32>,
}

impl View {
    /// Подъехать к точке холста `at` (например к левому верху узла): она встанет в
    /// середину видимой части при следующем показе.
    pub(crate) fn focus(&mut self, at: Pos2) {
        self.focus = Some(at);
    }

    /// Приблизить в `k` раз (меньше 1 — отдалить) при следующем показе.
    pub(crate) fn zoom(&mut self, k: f32) {
        self.zoom = Some(self.zoom.unwrap_or(1.0) * k);
    }

    /// Показать `all` целиком; не влезает и мелко — начало, в масштабе, который читается.
    pub(crate) fn fit(&mut self, all: Rect) {
        self.fit = Some(all);
    }

    /// Вызывать из `SnarlViewer::current_transform`; `viewport` — прямоугольник холста
    /// на экране (`ui.max_rect()` перед показом), `pass` — `ctx.cumulative_pass_nr()`.
    ///
    /// Первый показ — масштаб 1 без сдвига. Дальше — то, что сделал человек мышью, но
    /// если холст не показывался в прошлом кадре (вкладку закрывали, редактор открыли
    /// заново), то прежний вид из `View`, а не тот, который холст придумал сам.
    pub(crate) fn apply(&mut self, t: &mut TSTransform, viewport: Rect, pass: u64) {
        let fresh = self.pass.is_none_or(|p| p + 1 != pass) || self.hold;
        let mut now = match (self.transform, fresh) {
            (None, _) => TSTransform::from_translation(viewport.min.to_vec2()),
            (Some(was), true) => was,
            (Some(_), false) => *t,
        };
        let nudge = std::mem::take(&mut self.nudge);
        // Холст сам не сдвинулся в этом кадре — сдвигаем мы (иначе сдвиг вышел бы двойным).
        let still = self
            .transform
            .is_none_or(|was| (was.translation - now.translation).length() < 0.01);
        if still {
            now.translation += nudge;
        }
        if let Some(k) = self.zoom.take() {
            // Середина видимой части остаётся на месте.
            let mid = viewport.center().to_vec2();
            let scale = (now.scaling * k).clamp(ZOOM_MIN, ZOOM_MAX);
            let k = scale / now.scaling;
            now.translation = mid + (now.translation - mid) * k;
            now.scaling = scale;
        }
        if let Some(at) = self.focus.take() {
            // Масштаб тот же; точка `at` — в середину видимой части.
            now.translation = viewport.center().to_vec2() - at.to_vec2() * now.scaling;
        }
        if let Some(all) = self.fit.take() {
            // Не мельче границы плиток: «показать всё» оставляет обычные карточки.
            const SMALLEST: f32 = FAR;
            let room = viewport.shrink(30.0);
            let scale = (room.width() / all.width())
                .min(room.height() / all.height())
                .clamp(SMALLEST, 1.0);
            let size = all.size() * scale;
            // По стороне, которая влезла, — в середину, иначе от начала.
            let left = room.left() + ((room.width() - size.x) * 0.5).max(0.0);
            let top = room.top() + ((room.height() - size.y) * 0.5).max(0.0);
            now = TSTransform::new(egui::vec2(left, top) - all.min.to_vec2() * scale, scale);
        }
        *t = now;
        self.transform = Some(now);
        self.pass = Some(pass);
    }

    /// Где точка холста `at` сейчас на экране.
    pub(crate) fn to_screen(self, at: Pos2) -> Option<Pos2> {
        self.transform.map(|t| t * at)
    }

    /// Сдвинуть холст на `by` точек экрана при следующем показе (средняя кнопка мыши
    /// тянет холст сама, мимо холста snarl).
    pub(crate) fn nudge(&mut self, by: Vec2) {
        self.nudge += by;
    }

    /// Какая точка холста сейчас под точкой экрана `at` (куда бросили узел).
    pub(crate) fn to_canvas(self, at: Pos2) -> Option<Pos2> {
        self.transform.map(|t| t.inverse() * at)
    }

    /// Середина видимой части холста `viewport` в точках холста.
    pub(crate) fn middle(self, viewport: Rect) -> Pos2 {
        self.to_canvas(viewport.center())
            .unwrap_or(viewport.center())
    }

    /// Сдвинуть холст на `by` точек экрана (стрелками или колёсиком без приближения).
    pub(crate) fn pan(&mut self, by: Vec2) {
        if let Some(t) = &mut self.transform {
            t.translation += by;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Точка бежит по проводу, пока следующий узел не вспыхнул, и лежит на кривой.
    #[test]
    fn the_signal_dot_runs_along_the_wire() {
        assert_eq!(dot_along(1.0, 1.2, 0.9), None);
        assert_eq!(dot_along(1.0, 1.2, 1.3), None);
        assert_eq!(dot_along(1.0, 1.0, 1.0), None);
        assert!((dot_along(1.0, 1.2, 1.1).unwrap() - 0.5).abs() < 1e-4);
        for (a, b) in [
            (egui::pos2(0.0, 0.0), egui::pos2(300.0, 40.0)),
            (egui::pos2(0.0, 0.0), egui::pos2(-200.0, 120.0)),
            (egui::pos2(0.0, 100.0), egui::pos2(-50.0, 0.0)),
            (egui::pos2(0.0, 0.0), egui::pos2(20.0, 10.0)),
        ] {
            let c = wire_curve(a, b);
            assert!(curve_at(&c, 0.0).distance(a) < 1e-3);
            assert!(curve_at(&c, 1.0).distance(b) < 1e-3);
            // Соседние доли — соседние места: точка не прыгает.
            for i in 0..100 {
                let (p, q) = (
                    curve_at(&c, i as f32 / 100.0),
                    curve_at(&c, (i + 1) as f32 / 100.0),
                );
                assert!(p.distance(q) < 40.0, "{a:?} → {b:?}: {p:?} {q:?}");
                assert!(p.x.is_finite() && p.y.is_finite());
            }
        }
    }
    use egui_snarl::ui::{SnarlPin, SnarlViewer, SnarlWidget};
    use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};

    /// Карточка пробы: название, значок, цвет группы, входы и выходы, поле.
    struct Card {
        title: &'static str,
        icon: &'static str,
        color: Color32,
        ins: Vec<(&'static str, PinKind)>,
        outs: Vec<(&'static str, PinKind)>,
        field: Option<(&'static str, &'static str)>,
        line: Option<(&'static str, &'static str)>,
    }

    struct Viewer {
        view: View,
        viewport: Rect,
        mark: Option<usize>,
        pass: u64,
        shown: Vec<(String, Rect)>,
    }

    impl SnarlViewer<Card> for Viewer {
        fn title(&mut self, n: &Card) -> String {
            n.title.into()
        }
        fn current_transform(&mut self, t: &mut TSTransform, _: &mut Snarl<Card>) {
            self.view.apply(t, self.viewport, self.pass);
        }
        fn node_frame(
            &mut self,
            d: Frame,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            _: &Snarl<Card>,
        ) -> Frame {
            node_frame(d, (self.mark == Some(node.0)).then_some(SELECT))
        }
        fn header_frame(
            &mut self,
            d: Frame,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            s: &Snarl<Card>,
        ) -> Frame {
            header_frame(d, s[node].color)
        }
        fn node_layout(
            &mut self,
            d: NodeLayout,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            s: &Snarl<Card>,
        ) -> NodeLayout {
            if s[node].line.is_some() {
                sandwich(d)
            } else {
                d
            }
        }
        fn show_header(
            &mut self,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            ui: &mut Ui,
            s: &mut Snarl<Card>,
        ) {
            let n = &s[node];
            header(ui, n.icon, n.title, n.color);
        }
        fn inputs(&mut self, n: &Card) -> usize {
            n.ins.len()
        }
        fn outputs(&mut self, n: &Card) -> usize {
            n.outs.len()
        }
        fn show_input(
            &mut self,
            p: &InPin,
            ui: &mut Ui,
            s: &mut Snarl<Card>,
        ) -> impl SnarlPin + 'static {
            let (name, k) = s[p.id.node].ins[p.id.input];
            pin_label(ui, name);
            pin(k)
        }
        fn show_output(
            &mut self,
            p: &OutPin,
            ui: &mut Ui,
            s: &mut Snarl<Card>,
        ) -> impl SnarlPin + 'static {
            let (name, k) = s[p.id.node].outs[p.id.output];
            pin_label(ui, name);
            pin(k)
        }
        fn has_body(&mut self, n: &Card) -> bool {
            n.line.is_some()
        }
        fn show_body(
            &mut self,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            ui: &mut Ui,
            s: &mut Snarl<Card>,
        ) {
            if let Some((who, text)) = s[node].line {
                quote(ui, who, text, 210.0);
            }
        }
        fn has_footer(&mut self, n: &Card) -> bool {
            n.field.is_some()
        }
        fn show_footer(
            &mut self,
            node: NodeId,
            _: &[InPin],
            _: &[OutPin],
            ui: &mut Ui,
            s: &mut Snarl<Card>,
        ) {
            if let Some((k, v)) = s[node].field {
                chip(ui, k, v);
            }
        }
        fn final_node_rect(&mut self, node: NodeId, rect: Rect, ui: &mut Ui, s: &mut Snarl<Card>) {
            let on_screen = ui
                .ctx()
                .layer_transform_to_global(ui.layer_id())
                .unwrap_or_default()
                * rect;
            self.shown.push((s[node].title.to_owned(), on_screen));
        }
    }

    impl Default for Viewer {
        fn default() -> Self {
            Self {
                view: View::default(),
                viewport: Rect::NOTHING,
                mark: None,
                pass: 0,
                shown: Vec::new(),
            }
        }
    }

    fn card(
        title: &'static str,
        icon: &'static str,
        color: Color32,
        ins: Vec<(&'static str, PinKind)>,
        outs: Vec<(&'static str, PinKind)>,
    ) -> Card {
        Card {
            title,
            icon,
            color,
            ins,
            outs,
            field: None,
            line: None,
        }
    }

    /// Проба «Логики»: кнопка → если заперто → сказать / открыть дверь.
    fn sample() -> Snarl<Card> {
        use PinKind::*;
        let mut s = Snarl::new();
        let mut press = card(
            "Нажата кнопка",
            "mouse-pointer-click",
            PURPLE,
            vec![],
            vec![("потом", Flow), ("кто нажал", Thing)],
        );
        press.field = Some(("кнопка", "рычаг_1"));
        let press = s.insert_node(egui::pos2(30.0, 60.0), press);
        let iff = s.insert_node(
            egui::pos2(360.0, 80.0),
            card(
                "Если",
                "git-branch",
                GREEN,
                vec![("потом", Flow), ("условие", Bool)],
                vec![("да", Flow), ("нет", Flow)],
            ),
        );
        let mut say = card(
            "Сказать",
            "message-square",
            RED,
            vec![("потом", Flow)],
            vec![("потом", Flow)],
        );
        say.line = Some(("герой", "Заперто. Нужен ключ от склада."));
        let say = s.insert_node(egui::pos2(620.0, 20.0), say);
        let open = s.insert_node(
            egui::pos2(620.0, 260.0),
            card(
                "Открыть дверь",
                "door-open",
                ORANGE,
                vec![("потом", Flow), ("дверь", Thing)],
                vec![("потом", Flow)],
            ),
        );
        s.connect(
            OutPinId {
                node: press,
                output: 0,
            },
            InPinId {
                node: iff,
                input: 0,
            },
        );
        s.connect(
            OutPinId {
                node: iff,
                output: 0,
            },
            InPinId {
                node: say,
                input: 0,
            },
        );
        s.connect(
            OutPinId {
                node: iff,
                output: 1,
            },
            InPinId {
                node: open,
                input: 0,
            },
        );
        s
    }

    fn frames(s: &mut Snarl<Card>, v: &mut Viewer, n: usize) {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        for _ in 0..n {
            v.shown.clear();
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                v.viewport = ui.max_rect();
                v.pass = ui.ctx().cumulative_pass_nr();
                SnarlWidget::new()
                    .id(egui::Id::unique("проба"))
                    .style(style())
                    .show(s, v, ui);
            });
            out.textures_delta.clear();
        }
    }

    /// Все карточки видны на экране на своих местах, у реплики есть текст, у кнопки —
    /// поле; заголовки не обрезаны.
    #[test]
    fn cards_are_drawn_where_they_stand() {
        let mut s = sample();
        let mut v = Viewer::default();
        frames(&mut s, &mut v, 3);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        assert_eq!(v.shown.len(), 4, "{:?}", v.shown);
        for (title, r) in &v.shown {
            assert!(screen.contains_rect(*r), "{title} вне экрана: {r:?}");
            assert!(r.width() > 100.0, "{title} узкая: {r:?}");
        }
        let at = |t: &str| v.shown.iter().find(|(n, _)| n == t).unwrap().1;
        // Масштаб 1 без сдвига: карточка стоит там, куда её поставили.
        let r = at("Нажата кнопка");
        assert!((r.min - egui::pos2(30.0, 60.0)).length() < 16.0, "{r:?}");
        // У реплики есть строка текста под шапкой: карточка выше простой.
        assert!(at("Сказать").height() > at("Открыть дверь").height());
    }

    /// Подъехать к узлу: он оказывается посередине холста, масштаб не меняется.
    #[test]
    fn focus_brings_a_node_to_the_middle() {
        let mut s = sample();
        let mut v = Viewer::default();
        frames(&mut s, &mut v, 2);
        v.view.focus(egui::pos2(620.0, 260.0));
        frames(&mut s, &mut v, 2);
        let t = v.view.transform.unwrap();
        assert!((t.scaling - 1.0).abs() < 1e-6, "{t:?}");
        let mid = v.view.to_screen(egui::pos2(620.0, 260.0)).unwrap();
        assert!((mid - egui::pos2(500.0, 300.0)).length() < 1.0, "{mid:?}");
        v.view.pan(vec2(-40.0, 0.0));
        let moved = v.view.to_screen(egui::pos2(620.0, 260.0)).unwrap();
        assert!((moved.x - 460.0).abs() < 1.0);
    }

    /// «-» и «=»: масштаб меняется, середина видимой части стоит на месте, края не
    /// перешагнуть.
    #[test]
    fn zoom_keeps_the_middle() {
        let mut s = sample();
        let mut v = Viewer::default();
        frames(&mut s, &mut v, 2);
        let mid = v.view.to_canvas(egui::pos2(500.0, 300.0)).unwrap();
        v.view.zoom(0.8);
        v.view.zoom(0.8);
        v.view.zoom(0.8);
        frames(&mut s, &mut v, 2);
        let t = v.view.transform.unwrap();
        assert!((t.scaling - 0.512).abs() < 1e-4, "{t:?}");
        assert!(t.scaling < FAR);
        let back = v.view.to_screen(mid).unwrap();
        assert!((back - egui::pos2(500.0, 300.0)).length() < 1.0, "{back:?}");
        for _ in 0..20 {
            v.view.zoom(0.5);
        }
        frames(&mut s, &mut v, 2);
        assert!((v.view.transform.unwrap().scaling - ZOOM_MIN).abs() < 1e-6);
    }

    /// У каждой группы библиотеки свой цвет, и цвета не повторяются.
    #[test]
    fn every_group_has_its_own_colour() {
        assert_eq!(
            GROUP_COLORS.len(),
            crate::editor::logic_library::GROUPS.len()
        );
        for (i, a) in GROUP_COLORS.iter().enumerate() {
            for b in &GROUP_COLORS[i + 1..] {
                assert_ne!(a, b);
            }
        }
        assert_eq!(group_color(99), GROUP_COLORS[12]);
    }

    /// Точки по типу: формы различаются, провод того же цвета, что точка.
    #[test]
    fn pins_differ_by_kind() {
        let kinds = [
            PinKind::Flow,
            PinKind::Bool,
            PinKind::Number,
            PinKind::Thing,
            PinKind::Text,
        ];
        for k in kinds {
            let p = pin(k).info;
            assert_eq!(p.fill, Some(k.color()));
            assert_eq!(p.wire_color, p.fill);
        }
        assert_ne!(pin(PinKind::Flow).info.shape, pin(PinKind::Bool).info.shape);
        assert_ne!(
            pin(PinKind::Thing).info.shape,
            pin(PinKind::Bool).info.shape
        );
        // «Дальше» смотрит вправо: острие правее остальных вершин, посередине по высоте.
        let r = Rect::from_center_size(Pos2::ZERO, vec2(12.0, 12.0));
        let a = arrow(r);
        let tip = a
            .iter()
            .copied()
            .fold(a[0], |m, p| if p.x > m.x { p } else { m });
        assert!(tip.y.abs() < 1e-4 && a.iter().filter(|p| p.x < 0.0).count() == 2);
    }

    /// Один проход настроек узла с событиями мыши; `ran` — нарисованы ли поля.
    fn settings_pass(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        count: usize,
        error: bool,
        ran: &mut bool,
    ) -> SettingsShown {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0))),
            events,
            ..Default::default()
        };
        let mut shown = SettingsShown::default();
        *ran = false;
        let mut out = ctx.run_ui(input, |ui| {
            let id = egui::Id::unique("узел проба");
            shown = settings(
                ui,
                id,
                count,
                &["2 с", "скрип", "плавно"],
                error,
                |ui| {
                    *ran = true;
                    setting_row(ui, "за", true, |ui| ui.label("2 с"));
                },
            );
        });
        out.textures_delta.clear();
        shown
    }

    /// Мало настроек — поля прямо в карточке; много — свёрнутая полоса, щелчок
    /// раскрывает и снова сворачивает; ошибка раскрывает сама.
    #[test]
    fn settings_fold_when_many() {
        let ctx = egui::Context::default();
        ctx.set_fonts(reyvec_app::for_editor::fonts());
        let mut ran = false;

        let few = settings_pass(&ctx, vec![], INLINE_SETTINGS, false, &mut ran);
        assert!(ran && few.open && few.bar.is_none());

        let many = settings_pass(&ctx, vec![], 6, false, &mut ran);
        assert!(!ran && !many.open, "много настроек — свёрнуто");
        let bar = many.bar.expect("полоса «Настройки»");

        // Щелчок по середине полосы, какой она нарисована сейчас (у свёрнутой есть фишки,
        // у раскрытой нет — ширина разная).
        let click = |ctx: &egui::Context, bar: Rect, ran: &mut bool| {
            let at = bar.center();
            let press = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            settings_pass(
                ctx,
                vec![egui::Event::PointerMoved(at), press(true)],
                6,
                false,
                ran,
            );
            settings_pass(ctx, vec![press(false)], 6, false, ran);
            settings_pass(ctx, vec![], 6, false, ran)
        };
        let opened = click(&ctx, bar, &mut ran);
        assert!(ran && opened.open, "щелчок раскрывает");
        let closed = click(&ctx, opened.bar.unwrap(), &mut ran);
        assert!(!ran && !closed.open, "второй щелчок сворачивает");

        let broken = settings_pass(&ctx, vec![], 6, true, &mut ran);
        assert!(ran && broken.open, "ошибка раскрывает сама");
        assert!(
            settings_pass(&ctx, vec![], 0, false, &mut ran)
                .bar
                .is_none()
                && !ran
        );
    }

    /// Стиль: у значения углы круглее и шапка не залита, у полосы и значка шапка не залита.
    #[test]
    fn look_follows_the_base() {
        let look = Look::default();
        let pill = look.node_frame(Frame::new(), Base::Value, None);
        assert_eq!(pill.corner_radius, CornerRadius::same(VALUE_ROUND));
        let red = Color32::from_rgb(200, 60, 60);
        assert_ne!(
            look.header_frame(Frame::new(), Base::Action, red).fill,
            Color32::TRANSPARENT
        );
        assert_eq!(
            look.header_frame(Frame::new(), Base::Value, red).fill,
            Color32::TRANSPARENT
        );
        for header in [HeaderLook::Strip, HeaderLook::Badge] {
            let l = Look { header, ..look };
            assert_eq!(
                l.header_frame(Frame::new(), Base::Action, red).fill,
                Color32::TRANSPARENT
            );
        }
        assert_eq!(
            Base::Line.layout(style().node_layout.unwrap()).kind,
            NodeLayoutKind::Sandwich
        );
        assert!(!Base::Value.has_header() && Base::Event.has_header());
        // Шапка непрозрачная, а значок встаёт от левого края (без места «чтобы тянуть»).
        assert_eq!(
            look.header_frame(Frame::new(), Base::Action, red).fill.a(),
            255
        );
        assert_eq!(style().header_drag_space, Some(Vec2::ZERO));
    }

    #[test]
    fn a_lit_node_fades_and_waits_its_turn() {
        assert_eq!(lit_amount(None, 5.0), 0.0);
        assert_eq!(lit_amount(Some(5.0), 5.0), 1.0);
        assert!(lit_amount(Some(5.0), 5.6) < 0.6);
        assert_eq!(lit_amount(Some(5.0), 5.0 + LIT_SECS), 0.0);
        // Третий по порядку ещё не вспыхнул, пока до него не «дошёл» сигнал.
        let third = lit_at(5.0, 2);
        assert_eq!(lit_amount(Some(third), 5.1), 0.0);
        assert!(lit_amount(Some(third), 5.3) > 0.9);
        assert!(lit_at(0.0, 1000) <= LIT_STEP * 12.0 + 1e-9);
    }
}
