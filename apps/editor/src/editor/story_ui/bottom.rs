//! Нижняя панель «Сюжета», как терминал в редакторе кода (пожелание Романа): по умолчанию
//! свёрнута в полоску с вкладками «Тест» и «Проверка». «Тест» проигрывает открытую вкладку
//! диалога (кнопка «▶ Тест» справа в строке вкладок или Ctrl+J), «Проверка» — ошибки и
//! предупреждения сюжета. Высота меняется перетаскиванием верхнего края.

use egui::{Align, CursorIcon, Id, Layout, Rect, RichText, Sense, Stroke, Ui, UiBuilder, vec2};
use reyvec_story::Problem;

use super::{Glyph, Item, StoryUi, glyph_button, item_of_file};
use crate::editor::theme::*;

/// Высота свёрнутой панели: только строка вкладок.
pub(super) const STRIP: f32 = 30.0;
/// Высота развёрнутой панели по умолчанию.
pub(super) const OPEN_H: f32 = 300.0;
/// Скорость печати по буквам в «Как в игре», букв в секунду.
const GAME_LETTERS_PER_S: f32 = 40.0;
/// Ширина колонки «Мир» во вкладке «Тест».
const WORLD_W: f32 = 340.0;

/// Вкладка нижней панели.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Bottom {
    Test,
    Problems,
}

impl StoryUi {
    /// Высота нижней панели с учётом места: над ней должно остаться хотя бы 160 точек.
    pub(super) fn bottom_height(&self, total: f32) -> f32 {
        if self.bottom_open {
            self.bottom_h.clamp(120.0, (total - 160.0).max(120.0))
        } else {
            STRIP
        }
    }

    /// Открыть «Тест» и проиграть диалог `id` с начала.
    pub(super) fn test_dialog(&mut self, id: &str) {
        self.bottom = Bottom::Test;
        self.bottom_open = true;
        self.player.start(&mut self.story, id);
    }

    /// «Сыграть отсюда» (Сю.32): сначала без игрока проигрываются сцены, которые на доске
    /// глав стоят раньше (ответы — первые видимые), потом диалог проходится до карточки
    /// `node` (нет — с начала), и с неё разговор идёт как обычно.
    pub(super) fn play_from(&mut self, id: &str, node: Option<&str>) {
        let folders = self.subdirs.get("dialogs").cloned().unwrap_or_default();
        let order: Vec<String> = super::board::columns(&self.story, &folders, &self.board)
            .into_iter()
            .flat_map(|c| c.scenes)
            .collect();
        let before: Vec<String> = order.iter().take_while(|d| *d != id).cloned().collect();
        self.bottom = Bottom::Test;
        self.bottom_open = true;
        self.player.start_at(&mut self.story, id, &before, node);
    }

    pub(super) fn bottom_panel(&mut self, ui: &mut Ui, rect: Rect) {
        super::fill_around(ui.painter(), rect, self.game_hole, PANEL);
        ui.painter()
            .hline(rect.x_range(), rect.min.y + 0.5, Stroke::new(LINE, BORDER));
        // Верхний край тянется мышью, как у терминала.
        if self.bottom_open {
            let edge =
                Rect::from_min_max(rect.min - vec2(0.0, 3.0), rect.right_top() + vec2(0.0, 3.0));
            let r = ui.interact(edge, Id::unique("story-bottom-edge"), Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if r.dragged() {
                self.bottom_h = rect.height() - r.drag_delta().y;
            }
        }
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), STRIP));
        let dialog = match self.current() {
            Some(Item::Dialog(id)) => Some(id),
            _ => None,
        };
        let mut h = ui.new_child(
            UiBuilder::new()
                .max_rect(head.shrink2(vec2(GAP_L, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.bottom_head(&mut h, dialog.as_deref());
        if !self.bottom_open {
            return;
        }
        let body = Rect::from_min_max(rect.min + vec2(0.0, STRIP), rect.max);
        ui.painter()
            .hline(body.x_range(), body.min.y + 0.5, Stroke::new(LINE, BORDER));
        match self.bottom {
            Bottom::Test => {
                let world = Rect::from_min_max(
                    body.right_top() - vec2(WORLD_W.min(body.width() * 0.45), 0.0),
                    body.max,
                );
                let mut talk = Rect::from_min_max(body.min, world.left_bottom());
                ui.painter()
                    .vline(world.min.x, world.y_range(), Stroke::new(LINE, BORDER));
                // «Как в игре» (МС.5): слева от ленты — настоящий экран игры, 16:9.
                if self.as_game {
                    // Печать по буквам, как в игре (МС.6): 40 букв в секунду, если экран
                    // показывает напечатанное (`story.say.shown`). Файл смотрится раз в секунду.
                    let now = ui.input(|i| i.time);
                    if now - self.game_types.1 > 1.0 {
                        let types = self.game.as_ref().is_some_and(|g| g.types_letters());
                        self.game_types = (types, now);
                    }
                    let speed = if self.game_types.0 {
                        GAME_LETTERS_PER_S
                    } else {
                        0.0
                    };
                    let stage = self.player.stage_mut();
                    stage.set_speed(speed);
                    stage.tick(ui.input(|i| i.stable_dt).min(0.1));
                    if stage.typing() {
                        ui.ctx().request_repaint();
                    }
                    let inner = talk.shrink2(vec2(GAP_XXL, GAP_L));
                    let w = (inner.height() * 16.0 / 9.0).min(inner.width() * 0.5);
                    let game = Rect::from_min_size(inner.min, vec2(w, w * 9.0 / 16.0));
                    talk.min.x = game.max.x - GAP_L;
                    self.game_frame(ui, game);
                } else if self.player.has_shot() {
                    // Кадр сцены (Сю.24) — слева от ленты, не уезжает с прокруткой.
                    let inner = talk.shrink2(vec2(GAP_XXL, GAP_L));
                    let w = (inner.height() * 16.0 / 9.0).min(inner.width() * 0.5);
                    let shot = Rect::from_min_size(inner.min, vec2(w, inner.height()));
                    let mut f = ui.new_child(
                        UiBuilder::new()
                            .max_rect(shot)
                            .layout(Layout::top_down(Align::Min)),
                    );
                    let portraits = std::cell::RefCell::new(&mut self.portraits);
                    self.player.shot_view(
                        &mut f,
                        &self.story,
                        &mut |ctx, who, mood| portraits.borrow_mut().face(ctx, who, mood),
                        &mut |ctx, path| portraits.borrow_mut().picture(ctx, path),
                    );
                    talk.min.x = shot.max.x - GAP_L;
                }
                let mut t = ui.new_child(
                    UiBuilder::new()
                        .max_rect(talk.shrink2(vec2(GAP_XXL, GAP_L)))
                        .layout(Layout::top_down(Align::Min)),
                );
                egui::ScrollArea::vertical()
                    .id_salt("story-test-talk")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(&mut t, |ui| {
                        let portraits = &mut self.portraits;
                        self.player.talk(
                            ui,
                            &mut self.story,
                            dialog.as_deref(),
                            &mut |ctx, who, mood| portraits.face(ctx, who, mood),
                        );
                    });
                let mut w = ui.new_child(
                    UiBuilder::new()
                        .max_rect(world.shrink2(vec2(GAP_XL, GAP_L)))
                        .layout(Layout::top_down(Align::Min)),
                );
                egui::ScrollArea::vertical()
                    .id_salt("story-test-world")
                    .auto_shrink([false, false])
                    .show(&mut w, |ui| {
                        self.player.world(ui, &self.story, self.dir.as_deref())
                    });
            }
            Bottom::Problems => {
                let mut p = ui.new_child(
                    UiBuilder::new()
                        .max_rect(body.shrink2(vec2(GAP_XXL, GAP_L)))
                        .layout(Layout::top_down(Align::Min)),
                );
                egui::ScrollArea::vertical()
                    .id_salt("story-problems")
                    .auto_shrink([false, false])
                    .show(&mut p, |ui| self.problems_list(ui));
            }
        }
    }

    /// Строка вкладок панели; справа — кнопки проигрывателя и «свернуть».
    fn bottom_head(&mut self, ui: &mut Ui, dialog: Option<&str>) {
        let shown = self.lens_problems();
        let errors = shown.iter().filter(|p| !p.warning).count();
        let count = shown.len();
        for (tab, name) in [
            (Bottom::Test, "ТЕСТ".to_string()),
            (
                Bottom::Problems,
                if count == 0 {
                    "ПРОВЕРКА".to_string()
                } else {
                    format!("ПРОВЕРКА  {count}")
                },
            ),
        ] {
            let on = self.bottom_open && self.bottom == tab;
            let color = if on {
                TEXT
            } else if tab == Bottom::Problems && errors > 0 {
                BAD
            } else {
                MUTED
            };
            let (r, resp) = ui.allocate_exact_size(
                vec2(
                    ui.painter()
                        .layout_no_wrap(name.clone(), egui::FontId::proportional(FONT_SMALL), color)
                        .size()
                        .x
                        + 2.0 * GAP_L,
                    STRIP,
                ),
                Sense::click(),
            );
            if resp.hovered() && !on {
                ui.painter()
                    .rect_filled(r.shrink2(vec2(0.0, 4.0)), RADIUS_S, HOVER);
            }
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                &name,
                egui::FontId::proportional(FONT_SMALL),
                color,
            );
            if on {
                ui.painter().hline(
                    r.shrink2(vec2(GAP_S, 0.0)).x_range(),
                    r.max.y - 1.0,
                    Stroke::new(LINE_FOCUS, ACCENT),
                );
            }
            if resp.clicked() {
                if on {
                    self.bottom_open = false;
                } else {
                    self.bottom = tab;
                    self.bottom_open = true;
                }
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let hint = if self.bottom_open {
                "Свернуть панель (Ctrl+J)"
            } else {
                "Развернуть панель (Ctrl+J)"
            };
            if glyph_button(ui, Glyph::Chevron(!self.bottom_open), hint, false).clicked() {
                self.bottom_open = !self.bottom_open;
            }
            if self.bottom_open && self.bottom == Bottom::Test {
                ui.add_space(GAP_L);
                // Справа налево: «Начать» с краю, язык левее.
                self.player.controls(ui, &mut self.story, dialog);
                ui.add_space(GAP_L);
                let color = if self.as_game { ACCENT } else { TEXT };
                if super::icon_text(ui, "monitor", "Как в игре", color, true)
                    .on_hover_text(
                        "Показывать реплику настоящим экраном игры: экран с ролью реплики из \
                         ui/story.rui проекта, а нет его — с полки движка",
                    )
                    .clicked()
                {
                    self.as_game = !self.as_game;
                    if !self.as_game {
                        // Лента печатает сразу: недопечатанная реплика показывается вся.
                        self.player.stage_mut().set_speed(0.0);
                    }
                }
            }
        });
    }

    /// Место экрана «Как в игре»: экран рисует движок под egui, здесь только рамка, а если
    /// экрана нет — почему.
    fn game_frame(&mut self, ui: &mut Ui, rect: Rect) {
        if self.game.is_none() {
            let Some(project) = self.dir.as_ref().and_then(|d| d.parent()) else {
                return;
            };
            self.game = Some(crate::editor::ui_screens::preview::Preview::new(
                project.join("ui"),
            ));
        }
        // Место отдаётся движку и при ошибке: так экран перечитывается, и правка файла
        // видна сразу. Нечего рисовать — поверх ровный фон и текст ошибки.
        self.game_rect = Some(rect);
        if let Some(p) = self.game.as_ref().and_then(|g| g.problem()) {
            ui.painter().rect_filled(rect, RADIUS_S, BG);
            let mut c = ui.new_child(
                UiBuilder::new()
                    .max_rect(rect.shrink(GAP_L))
                    .layout(Layout::top_down(Align::Min)),
            );
            c.label(RichText::new(format!("Экран игры не показать: {p}")).color(BAD));
        }
        ui.painter().rect_stroke(
            rect,
            RADIUS_S,
            Stroke::new(LINE, BORDER),
            egui::StrokeKind::Outside,
        );
    }

    /// Подсказки конструктора персонажа (Сю.34в): какому персонажу по сюжету не хватает
    /// блока; «+ …» добавляет его на лист.
    fn block_hints(&mut self, ui: &mut Ui) {
        use super::parts;
        let mut hints = Vec::new();
        for (id, c) in &self.story.characters {
            let have = parts::order(c, !self.portraits.moods(id).is_empty());
            for (sec, why) in parts::wanted(&self.story, id, &have) {
                hints.push((id.clone(), c.name.clone(), sec, why));
            }
        }
        if hints.is_empty() {
            return;
        }
        let mut add = None;
        ui.spacing_mut().item_spacing.y = GAP_XS;
        for (id, name, sec, why) in &hints {
            ui.horizontal(|ui| {
                super::mark(ui, "lightbulb", ACCENT);
                ui.label(
                    RichText::new(format!(
                        "{name}: не хватает блока «{}» — {why}",
                        sec.title()
                    ))
                    .color(TEXT),
                );
                if ui
                    .add(crate::editor::widgets::mini(
                        RichText::new(format!("+ {}", sec.title())).color(ACCENT),
                    ))
                    .on_hover_text("Добавить блок на лист персонажа")
                    .clicked()
                {
                    add = Some((id.clone(), *sec));
                }
            });
        }
        ui.add_space(GAP_M);
        if let Some((id, sec)) = add {
            let portraits = !self.portraits.moods(&id).is_empty();
            if let Some(c) = self.story.characters.get_mut(&id) {
                parts::apply(c, portraits, parts::Change::Add(parts::Part::Story(sec)));
                let now = self.now;
                self.edited(&Item::Character(id), now);
            }
        }
    }

    /// Ошибки и предупреждения: сначала открытой заметки. Щелчок — открыть место.
    fn problems_list(&mut self, ui: &mut Ui) {
        self.block_hints(ui);
        let mut sorted: Vec<&Problem> = self.lens_problems();
        if sorted.is_empty() {
            let text = if self.lens.is_some() && !self.problems.is_empty() {
                "Под линзой без ошибок"
            } else {
                "Сюжет без ошибок"
            };
            ui.horizontal(|ui| {
                super::mark(ui, "check", GOOD);
                ui.label(RichText::new(text).color(GOOD));
            });
            return;
        }
        let mine = self.current().map(|i| super::file_of(&self.story, &i));
        sorted.sort_by_key(|p| (Some(&p.file) != mine.as_ref(), p.warning));
        let mut open = None;
        ui.spacing_mut().item_spacing.y = GAP_XS;
        for p in sorted {
            let place = if p.place.is_empty() {
                p.file.clone()
            } else {
                format!("{} #{}", p.file, p.place)
            };
            let (icon, color) = if p.warning {
                ("triangle-exclamation-point", ACCENT)
            } else {
                ("circle-exclamation-point", BAD)
            };
            let r = ui
                .horizontal(|ui| {
                    super::mark(ui, icon, color);
                    ui.label(RichText::new(&p.text).color(TEXT));
                    ui.label(RichText::new(place).color(MUTED).size(FONT_SMALL));
                })
                .response
                .interact(Sense::click());
            if r.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if r.clicked() {
                open = item_of_file(&self.story, &p.file).map(|i| (i, p.place.clone()));
            }
        }
        if let Some((it, place)) = open {
            self.open(it, false);
            if !place.is_empty() {
                self.scroll_to = Some(place);
            }
        }
    }
}
