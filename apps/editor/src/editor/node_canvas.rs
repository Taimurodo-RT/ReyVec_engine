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
    Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Shadow, Stroke, Ui, Vec2,
    vec2,
};
use egui_snarl::ui::{
    BackgroundPattern, Grid, NodeLayout, NodeLayoutKind, PinInfo, PinPlacement, PinShape,
    SnarlStyle, WireStyle,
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
}

impl PinKind {
    pub(crate) fn color(self) -> Color32 {
        match self {
            PinKind::Flow => Color32::from_rgb(220, 224, 232),
            PinKind::Bool => BAD,
            PinKind::Number => GOOD,
            PinKind::Thing => SELECT,
            PinKind::Text => FILE_IMAGE,
        }
    }

    fn shape(self) -> PinShape {
        match self {
            PinKind::Flow => PinShape::Triangle,
            PinKind::Thing => PinShape::Square,
            PinKind::Bool | PinKind::Number | PinKind::Text => PinShape::Circle,
        }
    }
}

/// Точка подключения нужного вида; провод от неё того же цвета.
pub(crate) fn pin(kind: PinKind) -> PinInfo {
    let c = kind.color();
    PinInfo::default()
        .with_shape(kind.shape())
        .with_fill(c)
        .with_stroke(Stroke::new(1.5, BG))
        .with_wire_color(c)
        .with_wire_style(WireStyle::Bezier5)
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
    // Приближение как у прежней схемы диалогов; без «чётких букв при увеличении»: тогда
    // масштаб 1 холста — это ровно точки экрана, и `View` считает сдвиг без поправок.
    s.min_scale = Some(0.25);
    s.max_scale = Some(1.6);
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

/// Рамка карточки. `mark` — подсветка (узел выбран извне или в нём ошибка).
pub(crate) fn node_frame(default: Frame, mark: Option<Color32>) -> Frame {
    default
        .fill(CARD)
        .stroke(mark.map_or(Stroke::new(1.0, BORDER_STRONG), |c| Stroke::new(2.0, c)))
        .corner_radius(CornerRadius::same(ROUND))
        .inner_margin(Margin::symmetric(10, 8))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(110),
        })
}

/// Шапка карточки цветом группы: заливает верх карточки до краёв.
pub(crate) fn header_frame(default: Frame, color: Color32) -> Frame {
    default
        .fill(color.gamma_multiply(0.30))
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius {
            nw: ROUND,
            ne: ROUND,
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

/// Содержимое шапки: значок Lucide `icon` на квадратике цвета группы и название.
pub(crate) fn header(ui: &mut Ui, icon: &str, title: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (r, _) = ui.allocate_exact_size(vec2(BADGE, BADGE), egui::Sense::hover());
        ui.painter().rect_filled(r, CornerRadius::same(6), color);
        icons::paint_sized(ui.painter(), r.center(), BADGE - 8.0, icon, Color32::WHITE);
        ui.label(RichText::new(title).font(heading(ui, 14.0)).color(TEXT));
        ui.add_space(8.0);
    });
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
    let resp = ui.add(egui::Button::new(format!("      {text}")).frame(false));
    let c = egui::pos2(resp.rect.left() + 10.0, resp.rect.center().y);
    icons::paint(ui.painter(), c, icon, TEXT_DIM);
    resp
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
    /// Номер кадра прошлого показа.
    pass: Option<u64>,
}

impl View {
    /// Подъехать к точке холста `at` (например к левому верху узла): она встанет в
    /// середину видимой части при следующем показе.
    pub(crate) fn focus(&mut self, at: Pos2) {
        self.focus = Some(at);
    }

    /// Вызывать из `SnarlViewer::current_transform`; `viewport` — прямоугольник холста
    /// на экране (`ui.max_rect()` перед показом), `pass` — `ctx.cumulative_pass_nr()`.
    ///
    /// Первый показ — масштаб 1 без сдвига. Дальше — то, что сделал человек мышью, но
    /// если холст не показывался в прошлом кадре (вкладку закрывали, редактор открыли
    /// заново), то прежний вид из `View`, а не тот, который холст придумал сам.
    pub(crate) fn apply(&mut self, t: &mut TSTransform, viewport: Rect, pass: u64) {
        let fresh = self.pass.is_none_or(|p| p + 1 != pass);
        let mut now = match (self.transform, fresh) {
            (None, _) => TSTransform::from_translation(viewport.min.to_vec2()),
            (Some(was), true) => was,
            (Some(_), false) => *t,
        };
        if let Some(at) = self.focus.take() {
            // Масштаб тот же; точка `at` — в середину видимой части.
            now.translation = viewport.center().to_vec2() - at.to_vec2() * now.scaling;
        }
        *t = now;
        self.transform = Some(now);
        self.pass = Some(pass);
    }

    /// Где точка холста `at` сейчас на экране.
    pub(crate) fn to_screen(self, at: Pos2) -> Option<Pos2> {
        self.transform.map(|t| t * at)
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
            assert!(r.width() > 120.0, "{title} узкая: {r:?}");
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
            let p = pin(k);
            assert_eq!(p.fill, Some(k.color()));
            assert_eq!(p.wire_color, p.fill);
        }
        assert_ne!(pin(PinKind::Flow).shape, pin(PinKind::Bool).shape);
        assert_ne!(pin(PinKind::Thing).shape, pin(PinKind::Bool).shape);
    }
}
