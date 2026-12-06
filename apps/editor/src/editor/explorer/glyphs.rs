//! Значки проводника: имена Lucide через `icons.rs` (их берут и другие вкладки).

use super::*;
use crate::editor::icons;

/// Папка значком Lucide «folder»; `s` — во сколько раз больше обычного значка.
pub(super) fn paint_folder(p: &egui::Painter, c: Pos2, s: f32, color: Color32) {
    icons::paint_sized(p, c, icons::SIZE * s, "folder", color);
}

/// Стрелка раскрытия в дереве.
pub(crate) fn chevron(p: &egui::Painter, c: Pos2, open: bool) {
    let name = if open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    icons::paint_sized(p, c, 12.0, name, MUTED);
}

/// Значки проводника — имена из Lucide (`reyvec-icons`), а не рисунки кодом.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Glyph {
    Back,
    Forward,
    Up,
    Refresh,
    Search,
    Cut,
    Copy,
    Paste,
    Rename,
    Trash,
    Undo,
    Redo,
    Folder,
    Tiles,
    List,
    /// Новый файл.
    NewFile,
    /// Перенести сюда.
    Import,
    Close,
}

impl Glyph {
    /// Имя значка в Lucide.
    pub(crate) fn lucide(self) -> &'static str {
        match self {
            Glyph::Back => "arrow-left",
            Glyph::Forward => "arrow-right",
            Glyph::Up => "arrow-up",
            Glyph::Refresh => "refresh-cw",
            Glyph::Search => "search",
            Glyph::Cut => "scissors",
            Glyph::Copy => "copy",
            Glyph::Paste => "clipboard-paste",
            Glyph::Rename => "pencil",
            Glyph::Trash => "trash",
            Glyph::Undo => "undo-2",
            Glyph::Redo => "redo-2",
            Glyph::Folder => "folder",
            Glyph::Tiles => "layout-grid",
            Glyph::List => "list",
            Glyph::NewFile => "file-plus",
            Glyph::Import => "import",
            Glyph::Close => "x",
        }
    }
}

pub(crate) fn paint_glyph(p: &egui::Painter, c: Pos2, g: Glyph, color: Color32) {
    icons::paint(p, c, g.lucide(), color);
}

/// Кнопка-значок с подсказкой.
pub(super) fn icon(ui: &mut Ui, g: Glyph, hint: &str, enabled: bool) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    r.on_hover_text(hint)
}

/// Кнопка-значок `size` точек с названием `name` (его видят подсказка и читалка экрана)
/// и пояснением `hint` под ним.
pub(crate) fn named_icon(
    ui: &mut Ui,
    g: Glyph,
    size: f32,
    name: &str,
    hint: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, r) = ui.allocate_exact_size(vec2(size, size), sense);
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled && r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    let color = if !enabled {
        MUTED.gamma_multiply(0.5)
    } else if r.hovered() {
        Color32::WHITE
    } else {
        TEXT_DIM
    };
    paint_glyph(ui.painter(), rect.center(), g, color);
    if hint.is_empty() {
        r.on_hover_text(name)
    } else {
        r.on_hover_text(format!("{name}\n{hint}"))
    }
}

/// Кнопка-значок, которая бывает включена (вид плиток или списка).
pub(super) fn toggle(ui: &mut Ui, g: Glyph, hint: &str, on: bool) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    if on {
        ui.painter().rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        ui.painter().rect_filled(rect, RADIUS_S, HOVER);
    }
    paint_glyph(
        ui.painter(),
        rect.center(),
        g,
        if on { Color32::WHITE } else { TEXT_DIM },
    );
    r.on_hover_text(hint)
}
