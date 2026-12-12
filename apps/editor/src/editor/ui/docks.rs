//! Панели вокруг сцены на `egui_dock` (решение Романа 2026-12-06): вкладки можно таскать,
//! складывать в одну область или ставить рядом, края областей тянутся мышью. Вид — как
//! прежние панели: строка вкладок с оранжевой чертой под открытой, тёмный фон панелей,
//! тонкие разделители.
//!
//! Раскладка у каждого рабочего пространства своя и начинается с таблицы `layout.rs`:
//! слева, справа и снизу от сцены. Сцена — тоже вкладка, но без строки вкладок.

use egui::{Color32, CornerRadius, Id, Margin, Stroke, Ui};
use egui_dock::{DockState, Node, NodeIndex, Style, TabStyle, TabViewer, Tree};

use super::super::layout::{Side, Tab, Workspace};
use super::super::theme::*;

/// Что лежит во вкладке области: окно сцены или панель.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pane {
    Scene,
    Tab(Tab),
}

/// Доли областей при первом открытии: под окно 1600×900 они дают прежние размеры
/// (слева 280, справа 320, снизу 220 точек).
const LEFT: f32 = LEFT_WIDTH / 1600.0;
const RIGHT: f32 = RIGHT_WIDTH / (1600.0 - LEFT_WIDTH);
const BOTTOM: f32 = BOTTOM_HEIGHT / 830.0;

/// Раскладка пространства по таблице `layout.rs`. `folded` — нижняя область свёрнута до
/// строки вкладок, `no_right` — без правой области.
pub(crate) fn initial(ws: &Workspace, folded: bool, no_right: bool) -> DockState<Pane> {
    let mut dock = DockState::new(vec![Pane::Scene]);
    let tree = dock.main_surface_mut();
    let tabs = |side: Side| {
        ws.tabs(side)
            .iter()
            .map(|t| Pane::Tab(*t))
            .collect::<Vec<_>>()
    };
    let mut scene = NodeIndex::root();
    if !ws.left.is_empty() {
        scene = tree.split_left(scene, LEFT, tabs(Side::Left))[0];
    }
    if !ws.right.is_empty() && !no_right {
        scene = tree.split_right(scene, 1.0 - RIGHT, tabs(Side::Right))[0];
    }
    if !ws.bottom.is_empty() {
        let [scene, bottom] = tree.split_below(scene, 1.0 - BOTTOM, tabs(Side::Bottom));
        if folded {
            fold(tree, bottom, true);
        }
        hide_scene_bar(tree, scene);
    } else {
        hide_scene_bar(tree, scene);
    }
    dock
}

fn hide_scene_bar(tree: &mut Tree<Pane>, scene: NodeIndex) {
    if let Ok(leaf) = tree.leaf_mut(scene) {
        leaf.tab_bar_hidden = true;
    }
}

/// Свернуть или развернуть область до строки вкладок (как кнопка-стрелка в её строке).
/// `egui_dock` пересчитывает счётчики свёрнутых областей сам только из своей кнопки,
/// поэтому родителей правим здесь так же.
pub(crate) fn fold(tree: &mut Tree<Pane>, node: NodeIndex, folded: bool) {
    if tree.leaf(node).is_err() {
        return;
    }
    tree[node].set_collapsed(folded);
    let mut parent = node.parent();
    while let Some(p) = parent {
        let (l, r) = (&tree[p.left()], &tree[p.right()]);
        let (lc, rc) = (l.collapsed_leaf_count(), r.collapsed_leaf_count());
        let both = l.is_collapsed() && r.is_collapsed();
        let count = if tree[p].is_horizontal() {
            lc.max(rc)
        } else {
            lc + rc
        };
        tree[p].set_collapsed(both);
        tree[p].set_collapsed_leaf_count(count);
        parent = p.parent();
    }
}

/// Открыть вкладку `tab`: сделать её видимой в её области и развернуть область.
/// `false` — такой вкладки в раскладке нет.
pub(crate) fn show(dock: &mut DockState<Pane>, tab: Tab) -> bool {
    let Some(path) = dock.find_tab(&Pane::Tab(tab)) else {
        return false;
    };
    let _ = dock.set_active_tab(path);
    if let Some(tree) = dock
        .get_surface_mut(path.surface)
        .and_then(|s| s.node_tree_mut())
    {
        fold(tree, path.node, false);
    }
    true
}

/// Вкладка `tab` видна: открыта в своей области и область не свёрнута.
#[cfg(test)]
pub(crate) fn shown(dock: &DockState<Pane>, tab: Tab) -> bool {
    let Some(path) = dock.find_tab(&Pane::Tab(tab)) else {
        return false;
    };
    dock.iter_leaves()
        .any(|(at, leaf)| at == path.node_path() && !leaf.collapsed && leaf.active == path.tab)
}

/// Область с вкладкой `tab` свёрнута до строки вкладок.
pub(crate) fn folded(dock: &DockState<Pane>, tab: Tab) -> bool {
    let Some(path) = dock.find_tab(&Pane::Tab(tab)) else {
        return false;
    };
    dock.iter_leaves()
        .any(|(at, leaf)| at == path.node_path() && leaf.collapsed)
}

/// Щёлкнули по вкладке `tab` (`was_active` — она уже была открыта). У нижней области
/// (нижняя половина деления по высоте), как раньше: щелчок по открытой вкладке сворачивает
/// область, по любой — разворачивает.
pub(crate) fn clicked(dock: &mut DockState<Pane>, tab: Pane, was_active: bool) {
    let Some(path) = dock.find_tab(&tab) else {
        return;
    };
    let Some(tree) = dock
        .get_surface_mut(path.surface)
        .and_then(|s| s.node_tree_mut())
    else {
        return;
    };
    let node = path.node;
    let lower = node.is_right() && node.parent().is_some_and(|p| tree[p].is_vertical());
    if lower {
        let now = tree[node].is_collapsed();
        fold(tree, node, was_active && !now);
    }
}

/// Вкладки, открытые сейчас в своих областях (у них черта под названием).
pub(crate) fn active(dock: &DockState<Pane>) -> Vec<Pane> {
    dock.iter_leaves()
        .filter_map(|(_, leaf)| leaf.tabs.get(leaf.active.0).copied())
        .collect()
}

/// Правой области нет (у «Интерфейса» в текстовом режиме): её вкладок нет в раскладке.
pub(crate) fn right_gone(dock: &DockState<Pane>, ws: &Workspace) -> bool {
    !dock
        .iter_all_tabs()
        .any(|(_, p)| matches!(p, Pane::Tab(t) if ws.right.contains(t)))
}

/// Сцена — вкладка без строки вкладок, пока к ней не положили другие.
pub(crate) fn tidy(dock: &mut DockState<Pane>) {
    for (_, leaf) in dock.iter_leaves_mut() {
        if leaf.tabs.contains(&Pane::Scene) {
            leaf.tab_bar_hidden = leaf.tabs.len() == 1;
        }
    }
}

/// В поддереве `node` есть окно сцены.
fn has_scene(tree: &Tree<Pane>, node: NodeIndex) -> bool {
    if node.0 >= tree.len() {
        return false;
    }
    match &tree[node] {
        Node::Leaf(leaf) => leaf.tabs.contains(&Pane::Scene),
        Node::Horizontal(_) | Node::Vertical(_) => {
            has_scene(tree, node.left()) || has_scene(tree, node.right())
        }
        Node::Empty => false,
    }
}

/// Вкладку отпустили у края сцены — `egui_dock` делит место пополам, и боковая панель
/// выходит в полэкрана. Новое деление (доля ровно 0.5, у старых своя) между сценой и
/// панелью получает прежний размер панели: слева 280, справа 320, сверху и снизу 220
/// точек. Деления внутри области панелей не трогаем. `true` — что-то поправили.
pub(crate) fn fit_new(dock: &mut DockState<Pane>) -> bool {
    let tree = dock.main_surface_mut();
    let mut changed = false;
    for i in 0..tree.len() {
        let node = NodeIndex(i);
        let (split, horizontal) = match &tree[node] {
            Node::Horizontal(s) => (s, true),
            Node::Vertical(s) => (s, false),
            _ => continue,
        };
        let rect = split.rect;
        if split.fraction != 0.5 || !rect.is_finite() || rect.area() <= 0.0 {
            continue;
        }
        let (first, second) = (has_scene(tree, node.left()), has_scene(tree, node.right()));
        if first == second {
            continue;
        }
        let (whole, panel) = if horizontal {
            let panel = if second { LEFT_WIDTH } else { RIGHT_WIDTH };
            (rect.width(), panel)
        } else {
            (rect.height(), BOTTOM_HEIGHT)
        };
        let part = (panel / whole).clamp(0.1, 0.5);
        let fraction = if second { part } else { 1.0 - part };
        if let Node::Horizontal(s) | Node::Vertical(s) = &mut tree[node] {
            s.fraction = fraction;
            changed = true;
        }
    }
    changed
}

/// Стиль `egui_dock` из цветов `theme.rs`: как прежние панели.
pub(crate) fn style(egui_style: &egui::Style) -> Style {
    let mut s = Style::from_egui(egui_style);
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.main_surface_border_rounding = CornerRadius::ZERO;
    s.separator.width = 1.0;
    s.separator.extra_interact_width = 4.0;
    s.separator.color_idle = BORDER;
    s.separator.color_hovered = SELECT;
    s.separator.color_dragged = SELECT;
    s.tab_bar.bg_fill = PANEL;
    s.tab_bar.height = TAB_HEIGHT;
    s.tab_bar.hline_color = BORDER;
    s.tab_bar.corner_radius = CornerRadius::ZERO;
    s.tab_bar.inner_margin = Margin::symmetric(6, 0);
    s.tab.spacing = 2.0;
    s.tab.hline_below_active_tab_name = true;
    s.tab.minimum_width = None;
    for (st, fg) in [
        (&mut s.tab.active, Color32::WHITE),
        (&mut s.tab.focused, Color32::WHITE),
        (&mut s.tab.active_with_kb_focus, Color32::WHITE),
        (&mut s.tab.focused_with_kb_focus, Color32::WHITE),
        (&mut s.tab.inactive, MUTED),
        (&mut s.tab.inactive_with_kb_focus, MUTED),
        (&mut s.tab.hovered, TEXT),
    ] {
        st.bg_fill = Color32::TRANSPARENT;
        st.text_color = fg;
        st.outline_color = Color32::TRANSPARENT;
        st.corner_radius = CornerRadius::ZERO;
    }
    s.tab.hovered.bg_fill = HOVER;
    s.tab.hovered.corner_radius = CornerRadius::same(6);
    s.tab.tab_body.bg_fill = PANEL;
    s.tab.tab_body.stroke = Stroke::NONE;
    s.tab.tab_body.inner_margin = PAD_PANEL;
    s.tab.tab_body.corner_radius = CornerRadius::ZERO;
    s.buttons.collapse_tabs_color = TEXT_DIM;
    s.buttons.collapse_tabs_active_color = Color32::WHITE;
    s.buttons.collapse_tabs_bg_fill = HOVER;
    s.buttons.collapse_tabs_border_color = Color32::TRANSPARENT;
    // Сцена без строки вкладок: ни треугольника «показать строку», ни полосы, за которую
    // её тащат.
    s.buttons.show_tab_bar_size = 0.0;
    s.buttons.show_tab_bar_hover_expand = 0.0;
    s.buttons.show_tab_bar_color = Color32::TRANSPARENT;
    s.buttons.show_tab_bar_active_color = Color32::TRANSPARENT;
    s.overlay.selection_color = SELECT.gamma_multiply(0.35);
    s.overlay.button_color = PANEL;
    s.overlay.button_border_stroke = Stroke::new(1.0, BORDER);
    s
}

/// Стиль вкладки сцены: без полей и без фона (сцену рисует движок под интерфейсом).
pub(crate) fn scene_style(global: &TabStyle) -> TabStyle {
    let mut t = global.clone();
    t.tab_body.inner_margin = Margin::ZERO;
    t.tab_body.bg_fill = Color32::TRANSPARENT;
    t.tab_body.hidden_tab_bar_drag_height = Some(0.0);
    t
}

/// Что рисует вкладки: ссылка на редактор и сведения кадра.
pub(crate) struct Panes<'a, 'i> {
    pub ed: &'a mut super::EditorUi,
    pub ws: &'static Workspace,
    pub info: &'a super::Info<'i>,
    /// Открытые сейчас вкладки: под их названием оранжевая черта.
    pub active: Vec<Pane>,
    /// По какой вкладке щёлкнули в этом кадре и была ли она открыта.
    pub clicked: Option<(Pane, bool)>,
    /// Вкладки свёрнутых областей (для пункта «Развернуть область»).
    pub folded: Vec<Pane>,
    /// Что выбрали в меню вкладки (КМ.5).
    pub menu: Option<(Pane, PaneCmd)>,
}

/// Пункт меню правой кнопки по вкладке панели (КМ.5; своё меню `egui_dock` выключено —
/// в нём были английские «Hide tab bar» и «Eject»).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaneCmd {
    /// Свернуть (`true`) или развернуть нижнюю область.
    Fold(bool),
    /// Раскладка панелей как при первом запуске.
    Reset,
}

/// Выполнить пункт меню вкладки `tab`.
pub(crate) fn apply(
    dock: &mut DockState<Pane>,
    ws: &Workspace,
    no_right: bool,
    tab: Pane,
    cmd: PaneCmd,
) {
    match cmd {
        PaneCmd::Fold(f) => {
            if let Some(path) = dock.find_tab(&tab)
                && let Some(tree) = dock
                    .get_surface_mut(path.surface)
                    .and_then(|s| s.node_tree_mut())
            {
                fold(tree, path.node, f);
            }
        }
        PaneCmd::Reset => *dock = initial(ws, false, no_right),
    }
}

/// Вкладки свёрнутых областей.
pub(crate) fn folded_tabs(dock: &DockState<Pane>) -> Vec<Pane> {
    dock.iter_leaves()
        .filter(|(_, leaf)| leaf.collapsed)
        .flat_map(|(_, leaf)| leaf.tabs.iter().copied())
        .collect()
}

impl TabViewer for Panes<'_, '_> {
    type Tab = Pane;

    fn id(&mut self, tab: &mut Pane) -> Id {
        match tab {
            Pane::Scene => Id::unique(("pane", self.ws.name, "scene")),
            Pane::Tab(t) => Id::unique(("pane", self.ws.name, t.label())),
        }
    }

    fn title(&mut self, tab: &mut Pane) -> egui::WidgetText {
        match tab {
            Pane::Scene => "Сцена".into(),
            Pane::Tab(t) => {
                let badge = self.ed.tool(self.ws.name).and_then(|tool| tool.badge(*t));
                match badge {
                    Some(n) if n > 0 => egui::RichText::new(format!("{} · {n}", t.label()))
                        .color(WARN)
                        .into(),
                    _ => t.label().into(),
                }
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Pane) {
        match *tab {
            Pane::Scene => self.ed.scene_view(ui, self.info),
            Pane::Tab(t) => self.ed.tab_body(ui, self.ws, t, self.info),
        }
    }

    fn on_tab_button(&mut self, tab: &mut Pane, response: &egui::Response) {
        if response.clicked() {
            self.clicked = Some((*tab, self.active.contains(tab)));
        }
        let pane = *tab;
        let lower = matches!(pane, Pane::Tab(t) if self.ws.bottom.contains(&t));
        let folded = self.folded.contains(&pane);
        let mut pick = None;
        super::super::menu::show(response, |m| {
            if lower {
                let (icon, text) = if folded {
                    ("chevron-up", "Развернуть область")
                } else {
                    ("chevron-down", "Свернуть область")
                };
                if m.item(icon, text)
                    .hint("Или щелчок по открытой вкладке внизу")
                    .clicked()
                {
                    pick = Some(PaneCmd::Fold(!folded));
                }
            }
            if m.item("layout-panel-left", "Вернуть раскладку")
                .hint("Панели этого пространства — как при первом запуске")
                .clicked()
            {
                pick = Some(PaneCmd::Reset);
            }
        });
        if let Some(cmd) = pick {
            self.menu = Some((pane, cmd));
        }
        if let Pane::Tab(t) = tab {
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tab, true, t.label()));
        }
        // Под открытой вкладкой — оранжевая черта, как раньше.
        if self.active.contains(tab) {
            let r = response.rect;
            let line = egui::Rect::from_min_max(
                egui::pos2(r.left() + 8.0, r.bottom() - 2.0),
                egui::pos2(r.right() - 8.0, r.bottom()),
            );
            response
                .ctx
                .layer_painter(response.layer_id)
                .rect_filled(line, 1, ACCENT);
        }
    }

    fn is_closeable(&self, _tab: &Pane) -> bool {
        false
    }

    fn closeable(&mut self, _tab: &mut Pane) -> bool {
        false
    }

    fn allowed_in_windows(&self, _tab: &mut Pane) -> bool {
        false
    }

    fn clear_background(&self, tab: &Pane) -> bool {
        *tab != Pane::Scene
    }

    fn scroll_bars(&self, _tab: &Pane) -> [bool; 2] {
        // Панели прокручивают себя сами (иерархия, инспектор, консоль).
        [false, false]
    }

    fn tab_style_override(&self, tab: &Pane, global: &TabStyle) -> Option<TabStyle> {
        (*tab == Pane::Scene).then(|| scene_style(global))
    }
}
