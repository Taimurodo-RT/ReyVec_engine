//! Раскадровка главы (Нв.9): все кадры новеллы главы лентой.
//!
//! Кнопка «раскадровка» у главы на доске открывает вместо доски сетку кадров: каждая
//! карточка «Сцена» сцен главы (по порядку доски, внутри сцены — по стрелкам от первой
//! карточки) — картинкой 16:9 с фоном и портретами на своих местах, под ней первая реплика
//! после кадра. Карточка «Игра» (Нв.8) — тёмным кадром с именем сцены вставки. Щелчок по
//! кадру открывает его сцену в редакторе.

use std::collections::{HashSet, VecDeque};

use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use reyvec_story::{Node, Shot, Story};

use super::super::theme::*;
use super::board::NO_CHAPTER;
use super::portrait::initials;
use super::{Item, StoryUi, Wide, callout, muted};

/// Ширина кадра на ленте, точек; высота — 16:9.
const FRAME_W: f32 = 288.0;

/// Кадр ленты.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Frame {
    /// Сцена (диалог) и карточка кадра.
    pub dialog: String,
    pub node: String,
    pub look: Look,
    /// Первая реплика после кадра: имя на экране и текст. Пусто — реплики нет.
    pub line: Option<(String, String)>,
}

/// Что на кадре.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Look {
    /// Кадр новеллы (карточка «Сцена»).
    Shot(Box<Shot>),
    /// Игровая вставка (карточка «Игра»): путь сцены.
    Play(String),
}

/// Кадры сцен `scenes` по порядку: в каждой — по стрелкам от первой карточки, в ширину
/// (ветки выбора идут по очереди). Карточки, до которых стрелки не доходят, — в конце
/// сцены, по порядку файла.
pub(super) fn frames(story: &Story, scenes: &[String]) -> Vec<Frame> {
    let mut out = Vec::new();
    for id in scenes {
        let Some(d) = story.dialogs.get(id) else {
            continue;
        };
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut queue: VecDeque<&str> = d.start_node().into_iter().collect();
        while let Some(n) = queue.pop_front() {
            if !seen.insert(n.to_string()) {
                continue;
            }
            let Some(node) = d.node(n) else { continue };
            order.push(node);
            queue.extend(node.targets());
        }
        for n in &d.nodes {
            if !seen.contains(n.id()) {
                order.push(n);
            }
        }
        for n in order {
            let look = match n {
                Node::Scene { shot, .. } => Look::Shot(Box::new(shot.clone())),
                Node::Play { scene, .. } => Look::Play(scene.clone()),
                _ => continue,
            };
            out.push(Frame {
                dialog: id.clone(),
                node: n.id().to_string(),
                look,
                line: first_line(story, d, n),
            });
        }
    }
    out
}

/// Первая реплика по стрелкам после карточки `from` (не дальше 32 тихих карточек).
fn first_line(story: &Story, d: &reyvec_story::Dialog, from: &Node) -> Option<(String, String)> {
    let mut at = from.targets().first().map(|s| s.to_string());
    for _ in 0..32 {
        let node = d.node(at.as_deref()?)?;
        if let Node::Line { who, text, .. } = node {
            let name = story
                .characters
                .get(who)
                .map(|c| c.name.clone())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| who.clone());
            return Some((name, text.clone()));
        }
        if matches!(node, Node::Scene { .. } | Node::Play { .. }) {
            return None;
        }
        at = node.targets().first().map(|s| s.to_string());
    }
    None
}

impl StoryUi {
    /// Открыть раскадровку главы.
    pub(super) fn open_storyboard(&mut self, chapter: &str) {
        self.storyboard = Some(chapter.to_string());
    }

    /// Лента кадров вместо доски.
    pub(super) fn storyboard_view(&mut self, ui: &mut Ui) {
        let Some(chapter) = self.storyboard.clone() else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            if super::icon_text(ui, "arrow-left", "Доска", TEXT, true).clicked() {
                close = true;
            }
            let name = if chapter.is_empty() {
                NO_CHAPTER
            } else {
                chapter.as_str()
            };
            ui.label(
                RichText::new(format!("Раскадровка: {name}"))
                    .size(super::FONT_H2)
                    .color(TEXT),
            );
        });
        ui.add_space(GAP_S);
        let frames = frames(&self.story, &self.chapter_scenes(&chapter));
        if frames.is_empty() {
            callout(
                ui,
                "В сценах этой главы нет карточек «Сцена»: кадров новеллы нет. Добавьте карточку \
                 «Сцена» в диалог — кадр появится здесь.",
            );
        }
        let mut open = None;
        egui::ScrollArea::vertical()
            .id_salt("story-storyboard")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP_L, GAP_L);
                    for (i, f) in frames.iter().enumerate() {
                        if self.frame_card(ui, i + 1, f) {
                            open = Some(f.dialog.clone());
                        }
                    }
                });
            });
        if close {
            self.storyboard = None;
        }
        if let Some(id) = open {
            self.storyboard = None;
            self.wide = Wide::Off;
            self.open(Item::Dialog(id), false);
        }
    }

    /// Один кадр с подписью; `true` — по нему щёлкнули.
    fn frame_card(&mut self, ui: &mut Ui, number: usize, f: &Frame) -> bool {
        let size = vec2(FRAME_W, FRAME_W * 9.0 / 16.0);
        ui.vertical(|ui| {
            ui.set_width(FRAME_W);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 4.0, BG);
            match &f.look {
                Look::Shot(shot) => self.draw_shot(ui, rect, shot),
                Look::Play(scene) => {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        format!("игра\n{scene}"),
                        FontId::proportional(FONT_SMALL + 2.0),
                        TEXT,
                    );
                }
            }
            painter.text(
                rect.left_top() + vec2(6.0, 4.0),
                Align2::LEFT_TOP,
                number.to_string(),
                FontId::proportional(FONT_SMALL),
                TEXT,
            );
            let stroke = if resp.hovered() {
                Stroke::new(2.0, ACCENT)
            } else {
                Stroke::new(1.0, BORDER_STRONG)
            };
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
            let title = self
                .story
                .dialogs
                .get(&f.dialog)
                .map(|d| d.title.clone())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| f.dialog.clone());
            muted(ui, &format!("{title} · {}", f.node));
            match &f.line {
                Some((who, text)) => {
                    ui.label(RichText::new(format!("{who}: {text}")).color(TEXT));
                }
                None => muted(ui, "реплики после кадра нет"),
            }
            resp.on_hover_text("Открыть сцену").clicked()
        })
        .inner
    }

    /// Фон и портреты кадра в `rect` (как стандартный экран: фон на всё, персонажи стоят
    /// на нижнем краю, середина портрета — на месте).
    fn draw_shot(&mut self, ui: &Ui, rect: Rect, shot: &Shot) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter_at(rect);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if let Some(live) = shot.live() {
            painter.rect_filled(rect, 4.0, RAISED);
            painter.text(
                rect.center_top() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                format!("живая сцена {live}"),
                FontId::proportional(FONT_SMALL),
                TEXT_DIM,
            );
        } else if let Some(tex) = self.portraits.picture(&ctx, &shot.background) {
            painter.image(tex, rect, cover_uv(&ctx, tex, rect), Color32::WHITE);
        } else if !shot.background.is_empty() {
            painter.text(
                rect.center_top() + vec2(0.0, 18.0),
                Align2::CENTER_CENTER,
                format!("нет картинки {}", shot.background),
                FontId::proportional(FONT_SMALL),
                BAD,
            );
        }
        for (spot, a) in shot.actors() {
            let x =
                a.at.unwrap_or_else(|| reyvec_story::staging::spot_center(spot));
            let mood = (!a.mood.is_empty()).then_some(a.mood.as_str());
            let h = rect.height() * 0.85;
            match self.portraits.face(&ctx, &a.who, mood) {
                Some(tex) => {
                    let [tw, th] = ctx
                        .tex_manager()
                        .read()
                        .meta(tex)
                        .map_or([1, 1], |m| m.size);
                    let w = h * tw.max(1) as f32 / th.max(1) as f32;
                    let cx = rect.left() + rect.width() * x;
                    let r = Rect::from_min_max(
                        pos2(cx - w / 2.0, rect.bottom() - h),
                        pos2(cx + w / 2.0, rect.bottom()),
                    );
                    painter.image(tex, r, uv, Color32::WHITE);
                }
                None => {
                    let c = pos2(rect.left() + rect.width() * x, rect.bottom() - h * 0.5);
                    painter.circle_filled(c, 18.0, HOVER);
                    painter.text(
                        c,
                        Align2::CENTER_CENTER,
                        initials(&a.who),
                        FontId::proportional(FONT_SMALL),
                        TEXT,
                    );
                }
            }
        }
    }
}

/// Часть картинки, которая закрывает `rect` целиком без искажения (как `fit: cover`).
fn cover_uv(ctx: &egui::Context, tex: egui::TextureId, rect: Rect) -> Rect {
    let [tw, th] = ctx
        .tex_manager()
        .read()
        .meta(tex)
        .map_or([1, 1], |m| m.size);
    let pic = tw.max(1) as f32 / th.max(1) as f32;
    let want = rect.width() / rect.height().max(1.0);
    if pic > want {
        let k = want / pic;
        Rect::from_min_max(pos2((1.0 - k) / 2.0, 0.0), pos2((1.0 + k) / 2.0, 1.0))
    } else {
        let k = pic / want;
        Rect::from_min_max(pos2(0.0, (1.0 - k) / 2.0), pos2(1.0, (1.0 + k) / 2.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_follow_the_arrows_and_take_the_first_line_after_each_shot() {
        let (mut story, problems) = Story::from_texts(reyvec_story::EXAMPLE);
        assert!(problems.is_empty(), "{problems:?}");
        let old = story.dialogs["kuznec.privet"].clone();
        // Карточки в файле не по порядку: лента идёт по стрелкам.
        let text = "== vtoroy
сцена фон=assets/pictures/b.png центр=kuznec
-> dva

== perviy
сцена фон=assets/pictures/a.png слева=kuznec:zloy
-> raz

== raz
kuznec: Первая.
-> igra

== igra
игра scenes/les-1.rscene
-> vtoroy

== dva
kuznec: Вторая.
-> z

== z
конец
";
        let mut d = reyvec_story::text::from_text(text, &old).unwrap();
        d.id = "glava".into();
        d.start = "perviy".into();
        story.dialogs.insert("glava".into(), d);
        let f = frames(&story, &["glava".into(), "netu".into()]);
        let nodes: Vec<&str> = f.iter().map(|f| f.node.as_str()).collect();
        assert_eq!(nodes, ["perviy", "igra", "vtoroy"]);
        let name = story.characters["kuznec"].name.clone();
        assert_eq!(f[0].line, Some((name.clone(), "Первая.".into())));
        assert_eq!(f[1].look, Look::Play("scenes/les-1.rscene".into()));
        assert_eq!(f[2].line, Some((name, "Вторая.".into())));
        match &f[0].look {
            Look::Shot(s) => assert_eq!(s.left.as_ref().unwrap().mood, "zloy"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn cover_keeps_the_middle_of_a_wide_picture() {
        let ctx = egui::Context::default();
        let tex = ctx.load_texture(
            "t",
            egui::ColorImage::new([400, 100], vec![Color32::WHITE; 400 * 100]),
            egui::TextureOptions::LINEAR,
        );
        let uv = cover_uv(
            &ctx,
            tex.id(),
            Rect::from_min_size(pos2(0.0, 0.0), vec2(160.0, 90.0)),
        );
        assert!((uv.min.x - (1.0 - 0.444) / 2.0).abs() < 0.01, "{uv:?}");
        assert_eq!(uv.min.y, 0.0);
        assert_eq!(uv.max.y, 1.0);
    }
}
