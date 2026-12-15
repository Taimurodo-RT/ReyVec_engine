//! Слои экрана мышью (СЛ.3): «+ Слой» у холста, имя и «Мышь насквозь» у слоя,
//! «В слой ▸» в меню блока. Порядок и удаление — общими кнопками блока.

use super::args_card::{Typing, quoted, typed};
use super::style_card::Card;
use super::*;

/// Слои экрана: номер среди детей холста, имя, где начинается в файле.
pub(super) fn layers_of(screen: &UiScreen) -> Vec<(usize, String, (u32, u32))> {
    screen
        .root()
        .map(|r| {
            r.children
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let name = c.layer_name.clone()?;
                    (c.pos.file == 0).then_some((i, name, (c.pos.line, c.pos.column)))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Текст нового слоя: имя, которого ещё нет у экрана.
pub(super) fn new_layer(screen: &UiScreen) -> String {
    let have = layers_of(screen);
    let name = (1..)
        .map(|n| format!("Слой {n}"))
        .find(|n| !have.iter().any(|(_, h, _)| h == n))
        .unwrap_or_default();
    format!("Layer({}) {{ }}", quoted(&name))
}

impl UiScreens {
    /// Новый слой в конец экрана своего файла: «+ Слой» на панели и пункт меню холста.
    pub(super) fn add_layer(&mut self) {
        let Some((place, text)) =
            self.open
                .as_ref()
                .and_then(|o| o.screen.as_ref())
                .and_then(|s| {
                    let root = s.root().filter(|r| r.pos.file == 0)?;
                    Some((
                        reyvec_ui::edit::Place::Inside(root.pos.line, root.pos.column),
                        new_layer(s),
                    ))
                })
        else {
            return;
        };
        self.run(vec![Op::Insert(place, text)]);
    }
}

impl Card<'_> {
    /// Раздел «Слой» у выбранного слоя: имя и «Мышь насквозь».
    pub(super) fn layer_section(
        &mut self,
        ui: &mut Ui,
        typing: &mut Typing,
        path: &[usize],
        name: &str,
        passthrough: bool,
        modal: bool,
    ) {
        Card::section(ui, "Слой", |ui| {
            ui.horizontal(|ui| {
                Card::label(ui, "Имя");
                if let Some(t) = typed(
                    ui,
                    typing,
                    path,
                    "layer_name",
                    name,
                    "Окно",
                    "Имя слоя",
                    150.0,
                ) && !t.trim().is_empty()
                {
                    self.edits.push((Edit::First(quoted(t.trim())), true));
                }
            });
            let mut on = passthrough;
            if ui
                .checkbox(&mut on, "Мышь насквозь")
                .on_hover_text(
                    "Плашки слоя не ловят мышь: нажатие уходит к слоям ниже и в игру. \
                     Кнопки слоя нажимаются как обычно",
                )
                .changed()
            {
                self.edits.push((
                    if on {
                        Edit::Set("passthrough", String::new())
                    } else {
                        Edit::Remove("passthrough")
                    },
                    true,
                ));
            }
            let mut on = modal;
            if ui
                .checkbox(&mut on, "Окно")
                .on_hover_text(
                    "Пока слой виден, мышь и клавиши — только его: слои ниже и игра не \
                     отвечают. Спрятать до нужного — «Показ» по данным, скрипт пишет screen.…",
                )
                .changed()
            {
                self.edits.push((
                    if on {
                        Edit::Set("modal", String::new())
                    } else {
                        Edit::Remove("modal")
                    },
                    true,
                ));
            }
            ui.label(
                RichText::new(
                    "Слой — холст на всё окно: блоки в нём ставятся по «Месту». \
                     Слой ниже в дереве рисуется поверх; непрозрачное в нём закрывает кнопки слоёв под ним.",
                )
                .small()
                .color(MUTED),
            );
        });
    }
}
