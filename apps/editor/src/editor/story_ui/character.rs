//! Лист персонажа в «Сюжете»: окно персонажа, как в играх.
//!
//! Наверху — плашка с портретом-медальоном в цвете персонажа, именем, первой фразой
//! характера и короткими сведениями (где он в начале игры, с кем знаком, в скольких
//! диалогах говорит). Ниже две колонки карточек: слева «Характер» и «Как говорит», справа
//! «Отношения» шкалами, «Распорядок дня» полосой суток, «Разговоры» и «Память». Пояснения
//! спрятаны в «?» у заголовка карточки, чтобы лист не был стеной текста. Под ними —
//! блоки персонажа (Бл.1): «Характеристики», «Торговля» и любые свои виды из `data/bloki`,
//! «+ блок» добавляет блок, поля — по столбцам вида блока.

use std::collections::BTreeMap;

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{
    Align2, Color32, FontId, Frame, Id, Margin, Pos2, Rect, RichText, Sense, Shape, Stroke,
    TextEdit, Ui, vec2,
};
use reyvec_story::Node;
use reyvec_story::life::{Chat, Routine, START_HOUR, routine_at};
use reyvec_story::rename::Kind;

use super::super::theme::*;
use super::parts::{self, Part, Preset, Section};
use super::{
    FONT_H2, FONT_NOTE, Glyph, StoryUi, glyph_button, inline_title, line_settings, parse_hex,
    portrait, rename_button,
};

/// Ширина листа: шире обычной заметки, чтобы встали две колонки.
pub(super) const SHEET: f32 = 1040.0;
/// Уже этой ширины колонки встают одна под другой.
const TWO_COLUMNS: f32 = 820.0;
/// Поперечник портрета-медальона.
const PORTRAIT: f32 = 96.0;
/// Шкала отношений рисуется от −10 до 10 (число может быть и больше).
const RELATION_SPAN: i64 = 10;
/// Высота полосы суток.
const DAY_STRIP: f32 = 28.0;
/// Цвета мест на полосе суток: место всегда получает один и тот же цвет.
const PLACE_COLORS: [Color32; 8] = [
    Color32::from_rgb(245, 165, 74),
    Color32::from_rgb(91, 140, 255),
    Color32::from_rgb(79, 199, 168),
    Color32::from_rgb(192, 132, 252),
    Color32::from_rgb(244, 114, 182),
    Color32::from_rgb(250, 204, 21),
    Color32::from_rgb(110, 190, 240),
    Color32::from_rgb(160, 200, 110),
];

/// Другой персонаж: имя в коде, имя, цвет.
pub(super) struct Other {
    pub id: String,
    pub name: String,
    pub color: Color32,
}

impl StoryUi {
    /// Лист персонажа. `true` — что-то поменяли.
    pub(super) fn character_view(&mut self, ui: &mut Ui, id: &str) -> bool {
        let mut changed = false;
        let mut rename = false;
        let others: Vec<Other> = self
            .story
            .characters
            .values()
            .filter(|o| o.id != id)
            .map(|o| Other {
                id: o.id.clone(),
                name: o.name.clone(),
                color: parse_hex(&o.color).unwrap_or(TEXT_DIM),
            })
            .collect();
        let dialogs: Vec<String> = self.story.dialogs.keys().cloned().collect();
        let places = Places::of(&self.story);
        // Кто сам заговаривает с этим персонажем (его разговоры с нами).
        let incoming: Vec<(String, Color32, String)> = self
            .story
            .characters
            .values()
            .filter(|o| o.id != id)
            .flat_map(|o| {
                o.chats.iter().filter(|ch| ch.with == id).map(|ch| {
                    (
                        o.name.clone(),
                        parse_hex(&o.color).unwrap_or(TEXT_DIM),
                        ch.dialog.clone(),
                    )
                })
            })
            .collect();
        let speaks_in = self
            .story
            .dialogs
            .values()
            .filter(|d| {
                d.nodes.iter().any(|n| {
                    matches!(n, Node::Line { who, .. } | Node::Generate { who, .. } if who == id)
                })
            })
            .count();
        let names = super::super::data_ui::StoryNames::of(&self.story);
        self.refresh_data(ui.input(|i| i.time));
        // Портреты (Сю.17): перетащенные на лист картинки ложатся в папку персонажа.
        let dropped: Vec<std::path::PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let (false, Some(dir)) = (dropped.is_empty(), self.dir.clone()) {
            match portrait::take_dropped(&dir, id, &dropped) {
                Ok(0) => {}
                Ok(n) => {
                    self.portraits.dirty();
                    self.portraits
                        .refresh(&dir, self.story.characters.keys(), self.now);
                    self.out.push(super::StoryOut::FilesChanged);
                    tracing::info!("Портретов добавлено: {n}");
                }
                Err(e) => self.out.push(super::StoryOut::Log(
                    BAD,
                    format!("Портрет не скопировался: {e}"),
                )),
            }
        }
        let moods = self.portraits.moods(id).to_vec();
        let faces: Vec<_> = moods
            .iter()
            .map(|m| self.portraits.texture(ui.ctx(), &m.file))
            .collect();
        let mut faces_out = portrait::CardOut::default();
        // Чего листу не хватает по сюжету (Сю.34в).
        let wants = match self.story.characters.get(id) {
            Some(c) => parts::wanted(&self.story, id, &parts::order(c, !moods.is_empty())),
            None => Vec::new(),
        };
        let Some(c) = self.story.characters.get_mut(id) else {
            return false;
        };
        let face = reyvec_story::portraits::pick(&moods, c.lines.mood.as_deref())
            .and_then(|p| moods.iter().position(|m| m == p))
            .and_then(|i| faces[i]);
        let color = parse_hex(&c.color).unwrap_or(TEXT_DIM);
        let has_faces = !moods.is_empty();
        let list = parts::order(c, has_faces);
        let shows = |s: Section| list.contains(&Part::Story(s));

        // Плашка: портрет, имя, первая фраза характера, сведения.
        let bg = ui.painter().add(Shape::Noop);
        let banner = Frame::NONE
            .stroke(Stroke::new(LINE, mix(BORDER, color, 0.45)))
            .corner_radius(RADIUS_L)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(PORTRAIT, PORTRAIT), Sense::hover());
                    ui.painter().circle_filled(
                        rect.center() + vec2(0.0, 3.0),
                        PORTRAIT / 2.0,
                        Color32::from_black_alpha(90),
                    );
                    portrait::medallion(ui, rect, face, &c.name, color);
                    ui.add_space(GAP_XXL + GAP_S);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = GAP_S;
                        changed |= inline_title(ui, &mut c.name, "Имя персонажа");
                        let tagline = first_sentence(&c.about);
                        if !tagline.is_empty() {
                            ui.label(
                                RichText::new(tagline)
                                    .italics()
                                    .color(TEXT_DIM)
                                    .size(FONT_NOTE),
                            );
                        }
                        ui.add_space(GAP_XS);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&c.id).monospace().color(MUTED));
                            rename |= rename_button(ui);
                            ui.add_space(GAP_L);
                            let mut rgb = color;
                            if ui
                                .color_edit_button_srgba(&mut rgb)
                                .on_hover_text("Цвет имени в окне диалога и на листе")
                                .changed()
                            {
                                c.color = format!("#{:02X}{:02X}{:02X}", rgb.r(), rgb.g(), rgb.b());
                                changed = true;
                            }
                            ui.label(RichText::new(&c.color).monospace().color(MUTED));
                        });
                        ui.add_space(GAP_XS);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP_M;
                            if shows(Section::Day) {
                                match routine_at(&c.day, START_HOUR) {
                                    Some(r) => chip(
                                        ui,
                                        &format!("в 8:00 — {}", place_doing(r, &places)),
                                        place_color(&c.day, &r.place, &places),
                                    ),
                                    None => chip(ui, "без распорядка", MUTED),
                                }
                            }
                            if shows(Section::Relations) {
                                chip(
                                    ui,
                                    &format!("отношений: {}", c.relations.len()),
                                    if c.relations.values().sum::<i64>() >= 0 {
                                        GOOD
                                    } else {
                                        BAD
                                    },
                                );
                            }
                            if shows(Section::Chats) {
                                chip(ui, &format!("разговоров: {}", c.chats.len()), SELECT);
                            }
                            chip(ui, &format!("говорит в диалогах: {speaks_in}"), ACCENT);
                        });
                    });
                });
            });
        ui.painter()
            .set(bg, banner_background(banner.response.rect, color));
        ui.add_space(GAP_XL);

        // Блоки листа (Сю.34): по порядку из `parts`, в две колонки (узко — одна под
        // другой); «+ Блок» — последней карточкой.
        let width = ui.available_width();
        let c_name = c.name.clone();
        let mut change: Option<parts::Change> = None;
        for (sec, why) in &wants {
            ui.horizontal(|ui| {
                super::mark(ui, "lightbulb", ACCENT);
                ui.label(
                    RichText::new(format!("Не хватает блока «{}»: {why}.", sec.title()))
                        .color(TEXT_DIM),
                );
                if ui
                    .button(RichText::new(format!("+ {}", sec.title())).color(ACCENT))
                    .clicked()
                {
                    change = Some(parts::Change::Add(Part::Story(*sec)));
                }
            });
        }
        if !wants.is_empty() {
            ui.add_space(GAP_L);
        }
        let kinds = block_kinds(&self.data);
        let data = &self.data;
        let reyvec_story::Character {
            id: cid,
            about,
            lines,
            relations,
            day,
            chats,
            blocks,
            ..
        } = &mut *c;
        let cid = cid.clone();
        let n = list.len();
        let mut card = |ui: &mut Ui, i: usize, change: &mut Option<parts::Change>| -> bool {
            let part = &list[i];
            let (icon, accent, title, help, sub): (&str, Color32, String, &str, String) = match part
            {
                Part::Story(s) => (
                    s.icon(),
                    s.accent(color),
                    s.title().to_string(),
                    help_of(*s),
                    s.about().to_string(),
                ),
                Part::Block(b) => {
                    let kind = kinds.iter().find(|(k, _)| k == b).map(|(_, t)| *t);
                    let (icon, c) = block_look(b);
                    (
                        icon,
                        if kind.is_some() { c } else { MUTED },
                        title_of(&kinds, b),
                        "",
                        kind.map(|t| t.note.trim().to_string())
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| "игровой блок из «Данных»".into()),
                    )
                }
            };
            let removing = match part {
                Part::Story(Section::Portraits) if has_faces => {
                    "Убрать с листа (картинки останутся в папке персонажа)"
                }
                _ => "Убрать блок (Ctrl+Z вернёт)",
            };
            let (changed, act) = part_card(
                ui,
                (&cid, i, n, part),
                icon,
                accent,
                (&title, &sub),
                help,
                removing,
                |ui| match part {
                    Part::Story(Section::About) => ui
                        .add(
                            TextEdit::multiline(about)
                                .frame(Frame::NONE)
                                .font(FontId::proportional(FONT_NOTE))
                                .desired_width(f32::INFINITY)
                                .desired_rows(7)
                                .hint_text("Ворчливый, но добрый кузнец деревни…"),
                        )
                        .changed(),
                    Part::Story(Section::Lines) => {
                        ui.spacing_mut().item_spacing.y = GAP_XS;
                        line_settings(ui, lines, "char")
                    }
                    Part::Story(Section::Portraits) => portrait::card(
                        ui,
                        &moods,
                        &faces,
                        &mut lines.mood,
                        &c_name,
                        color,
                        &mut faces_out,
                    ),
                    Part::Story(Section::Relations) => relations_edit(ui, relations, &others),
                    Part::Story(Section::Day) => day_edit(ui, day, &places),
                    Part::Story(Section::Chats) => {
                        chats_edit(ui, chats, &others, &dialogs, &incoming)
                    }
                    Part::Story(Section::Memory) => {
                        memory_body(ui, &cid);
                        false
                    }
                    Part::Block(b) => {
                        let kind = kinds.iter().find(|(k, _)| k == b).map(|(_, t)| *t);
                        let values = blocks.entry(b.clone()).or_default();
                        block_body(ui, &cid, b, values, kind, data, &names)
                    }
                },
            );
            if act.is_some() {
                *change = act;
            }
            changed
        };
        let present: Vec<Part> = list.clone();
        if n == 0 {
            ui.label(
                RichText::new(
                    "Пустая страница: у персонажа пока только имя и цвет. «+ Блок» добавит \
                     характер, портреты, отношения или игровые блоки — что нужно этой игре, \
                     «Набор…» — сразу всё под жанр (визуальная новелла, РПГ).",
                )
                .color(MUTED)
                .size(FONT_BODY),
            );
            ui.add_space(GAP_L);
        }
        if width >= TWO_COLUMNS {
            // Широкие блоки (отношения, распорядок, разговоры) — во всю ширину, узкие
            // идут парами; порядок листа сохраняется.
            let wide = |i: usize| {
                matches!(
                    list.get(i),
                    Some(Part::Story(
                        Section::Relations | Section::Day | Section::Chats
                    ))
                )
            };
            let mut i = 0;
            while i < n {
                if !wide(i) && i + 1 < n && !wide(i + 1) {
                    ui.spacing_mut().item_spacing.x = GAP_XXL;
                    ui.columns(2, |cols| {
                        changed |= card(&mut cols[0], i, &mut change);
                        changed |= card(&mut cols[1], i + 1, &mut change);
                    });
                    i += 2;
                } else {
                    changed |= card(ui, i, &mut change);
                    i += 1;
                }
                ui.add_space(GAP_XL);
            }
        } else {
            for i in 0..n {
                changed |= card(ui, i, &mut change);
                ui.add_space(GAP_XL);
            }
        }
        let mut project = self.preset;
        if add_card(ui, &cid, &present, &kinds, &mut change, &mut project) {
            self.preset = project;
            if let Some(dir) = &self.dir
                && let Err(e) = project.save(dir)
            {
                self.out.push(super::StoryOut::Log(
                    BAD,
                    format!("Набор проекта не записался: {e}"),
                ));
            }
        }
        if let Some(ch) = change
            && !ui.ctx().will_discard()
        {
            parts::apply(c, has_faces, ch);
            changed = true;
        }
        if faces_out.open_folder
            && let Some(dir) = &self.dir
        {
            let folder = reyvec_story::portraits::folder(dir, id);
            match std::fs::create_dir_all(&folder) {
                Ok(()) => self.out.push(super::StoryOut::OpenFile(folder)),
                Err(e) => self.out.push(super::StoryOut::Log(
                    BAD,
                    format!("Папка портретов не создалась: {e}"),
                )),
            }
        }
        if let Some(f) = faces_out.reveal {
            self.out.push(super::StoryOut::Reveal(f));
        }
        if rename {
            self.ask_rename(Kind::Character, id);
        }
        changed
    }
}

/// Виды игровых блоков (Бл.1): таблицы из `data/bloki`.
type Kinds<'a> = Vec<(String, &'a reyvec_data::Table)>;

fn block_kinds(data: &reyvec_data::Data) -> Kinds<'_> {
    data.tables
        .iter()
        .filter(|(id, _)| data.file(id).starts_with("bloki/"))
        .map(|(id, t)| (id.clone(), t))
        .collect()
}

/// Имена видов игровых блоков (для наборов, Сю.34б).
pub(super) fn kind_ids(data: &reyvec_data::Data) -> Vec<String> {
    block_kinds(data).into_iter().map(|(k, _)| k).collect()
}

/// Название вида блока: заголовок таблицы без «Блок:», иначе имя.
fn title_of(kinds: &Kinds<'_>, id: &str) -> String {
    kinds
        .iter()
        .find(|(k, _)| k == id)
        .map(|(_, t)| {
            let t = t.title.trim();
            t.strip_prefix("Блок:").unwrap_or(t).trim().to_string()
        })
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| id.to_string())
}

/// Пояснение к разделу сюжета (кружок «?» на карточке).
fn help_of(s: Section) -> &'static str {
    match s {
        Section::About => {
            "Кто он, как говорит, чего хочет, что знает. Это читает автор, а позже и \
             модель для живых реплик (Сю.10). Первая фраза видна на плашке наверху."
        }
        Section::Lines => {
            "Настройки реплик этого персонажа по умолчанию: вид окна, настроение \
             портрета, голос, камера и пауза. Диалог и сама реплика могут их поменять."
        }
        Section::Portraits => {
            "Картинки персонажа по настроениям: папка characters/<имя в коде>/ рядом с \
             файлом персонажа, имя картинки — настроение. Реплика выбирает настроение \
             списком на карточке, без него — обычное (выделено). Нет картинок — портрет \
             рисуется буквами."
        }
        Section::Relations => {
            "Как персонаж относится к другим в начале игры: 0 — никак, больше — лучше, \
             меньше — хуже. Щёлкни или тяни по шкале, точное число — справа. В игре \
             меняются событием «relation.add», условия читают relation.кто.к_кому."
        }
        Section::Day => {
            "С какого часа где персонаж и чем занят. День идёт по кругу: до первой \
             строки действует последняя. Игра начинается в 8 утра, час игры — минута. \
             Скрипты читают место так: npc.place(\"кто\")."
        }
        Section::Chats => {
            "Когда оба в одном месте по распорядку, диалог идёт сам, без игрока. Его \
             события меняют мир и память; если кто-то из двоих рядом с героем — \
             реплики слышно."
        }
        Section::Memory => {
            "Неважное забывается: важность 1 — через 10 минут игры, 10 — никогда. \
             Не больше 64 фактов, вытесняется самый слабый."
        }
    }
}

/// Раздел «Память»: в файле ничего не хранит, объясняет, как она работает.
fn memory_body(ui: &mut Ui, cid: &str) {
    ui.label(
        RichText::new(
            "В игре персонаж запоминает факты: событие «memory.add» в диалоге (кто, имя \
             факта, текст, важность 1–10) или npc.remember в скрипте.",
        )
        .color(TEXT_DIM)
        .size(FONT_BODY),
    );
    ui.add_space(GAP_S);
    ui.label(RichText::new("Условия читают:").color(MUTED));
    code_chip(ui, &format!("memory.{cid}.ruda_prinesena"));
    code_chip(ui, &format!("relation.{cid}.hero >= 2"));
}

/// Поля игрового блока по столбцам его вида из `data/bloki`. `true` — что-то поменяли.
fn block_body(
    ui: &mut Ui,
    cid: &str,
    bid: &str,
    values: &mut BTreeMap<String, reyvec_data::Value>,
    kind: Option<&reyvec_data::Table>,
    data: &reyvec_data::Data,
    names: &super::super::data_ui::StoryNames,
) -> bool {
    use super::super::data_ui::cells::{list_editor, value_cell};
    let mut changed = false;
    match kind {
        Some(t) => {
            egui::Grid::new(Id::unique(("char-block", cid, bid)))
                .num_columns(2)
                .spacing(vec2(GAP_XL, GAP_M))
                .show(ui, |ui| {
                    for col in &t.columns {
                        if matches!(col.kind, reyvec_data::Kind::List(_)) {
                            continue;
                        }
                        let title = if col.title.is_empty() {
                            &col.id
                        } else {
                            &col.title
                        };
                        ui.label(RichText::new(title).color(TEXT_DIM))
                            .on_hover_text(format!("{} · {}", col.id, col.kind.name()));
                        changed |= value_cell(
                            ui,
                            data,
                            names,
                            col,
                            values,
                            Id::unique(("char-block-f", cid, bid, col.id.as_str())),
                            200.0,
                        );
                        ui.end_row();
                    }
                });
            for col in &t.columns {
                if let reyvec_data::Kind::List(inner) = &col.kind {
                    ui.add_space(GAP_M);
                    ui.label(
                        RichText::new(if col.title.is_empty() {
                            &col.id
                        } else {
                            &col.title
                        })
                        .color(TEXT_DIM),
                    );
                    changed |= list_editor(
                        ui,
                        data,
                        names,
                        inner,
                        values,
                        &col.id,
                        Id::unique(("char-block-l", cid, bid, col.id.as_str())),
                    );
                }
            }
        }
        None => {
            ui.label(
                RichText::new(format!(
                    "Вида блока «{bid}» нет в data/bloki — игра этот блок не загружает."
                ))
                .color(MUTED),
            );
            for (k, v) in values.iter() {
                ui.label(
                    RichText::new(format!("{k}: {v:?}"))
                        .monospace()
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            }
        }
    }
    ui.add_space(GAP_S);
    code_chip(ui, &format!("npc.block(\"{cid}\", \"{bid}\")"));
    changed
}

/// Карточка блока листа (Сю.34): ручка для перетаскивания, значок, название, «?» и «⋯»
/// (выше, ниже, убрать). Карточку можно бросить на другую — встанет перед ней.
/// `at` — (персонаж, место, сколько всего, сам блок).
#[allow(clippy::too_many_arguments)]
fn part_card<R>(
    ui: &mut Ui,
    at: (&str, usize, usize, &Part),
    icon: &str,
    accent: Color32,
    (title, sub): (&str, &str),
    help: &str,
    removing: &str,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, Option<parts::Change>) {
    let (cid, i, n, part) = at;
    let mut act = None;
    let frame = Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(LINE, mix(BORDER, accent, 0.25)))
        .corner_radius(RADIUS_L)
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Шапка на лёгкой подложке цвета блока (рисуется под текстом, после фона).
            let band = ui.painter().add(Shape::Noop);
            let head = ui.horizontal(|ui| {
                ui.dnd_drag_source(Id::unique(("part-drag", cid, i)), i, |ui| {
                    super::mark(ui, "grip-vertical", MUTED);
                })
                .response
                .on_hover_text("Перетащи на другую карточку — встанет перед ней")
                .on_hover_cursor(egui::CursorIcon::Grab);
                badge(ui, icon, accent, 30.0);
                ui.add_space(GAP_XS);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(title)
                                .size(FONT_H2 - 2.0)
                                .strong()
                                .color(TEXT),
                        );
                        if !help.is_empty() {
                            help_dot(ui, help);
                        }
                    });
                    if !sub.is_empty() {
                        ui.label(RichText::new(sub).size(FONT_SMALL).color(MUTED));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.menu_button(RichText::new("⋯").color(MUTED), |ui| {
                        if ui.add_enabled(i > 0, egui::Button::new("Выше")).clicked() {
                            act = Some(parts::Change::Move { from: i, to: i - 1 });
                            ui.close();
                        }
                        if ui
                            .add_enabled(i + 1 < n, egui::Button::new("Ниже"))
                            .clicked()
                        {
                            act = Some(parts::Change::Move { from: i, to: i + 2 });
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(RichText::new(removing).color(BAD)).clicked() {
                            act = Some(parts::Change::Remove(part.clone()));
                            ui.close();
                        }
                    })
                    .response
                    .on_hover_text("Порядок и «убрать»");
                });
            });
            let head = head.response.rect;
            let full = ui.max_rect().expand2(vec2(16.0, 14.0));
            let line_y = head.bottom() + GAP_M;
            let r = (f32::from(RADIUS_L) - LINE) as u8;
            ui.painter().set(
                band,
                Shape::rect_filled(
                    Rect::from_min_max(
                        full.min + vec2(LINE, LINE),
                        Pos2::new(full.max.x - LINE, line_y),
                    ),
                    egui::CornerRadius {
                        nw: r,
                        ne: r,
                        sw: 0,
                        se: 0,
                    },
                    mix(CARD, accent, 0.10),
                ),
            );
            ui.painter().hline(
                full.x_range().shrink(LINE),
                line_y,
                Stroke::new(LINE, mix(BORDER, accent, 0.30)),
            );
            ui.add_space(GAP_M * 2.0);
            add(ui)
        });
    let r = &frame.response;
    if let Some(from) = r.dnd_hover_payload::<usize>()
        && *from != i
    {
        let top = r.rect.shrink2(vec2(GAP_L, 0.0));
        ui.painter().hline(
            top.x_range(),
            r.rect.top() - GAP_S,
            Stroke::new(LINE_FOCUS + 1.0, ACCENT),
        );
    }
    if let Some(from) = r.dnd_release_payload::<usize>() {
        act = Some(parts::Change::Move { from: *from, to: i });
    }
    (frame.inner, act)
}

/// Значок блока на цветной подложке (шапка карточки, плитки «+ Блок»).
fn badge(ui: &mut Ui, icon: &str, color: Color32, side: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    ui.painter().rect(
        rect,
        RADIUS_S,
        mix(CARD, color, 0.22),
        Stroke::new(LINE, mix(BORDER, color, 0.5)),
        egui::StrokeKind::Inside,
    );
    super::super::icons::paint_sized(ui.painter(), rect.center(), side * 0.55, icon, color);
}

/// Значок и цвет игрового блока по его виду: характеристики, торговля, бой… (Сю.34г).
fn block_look(id: &str) -> (&'static str, Color32) {
    let has = |words: &[&str]| words.iter().any(|w| id.contains(w));
    let (icon, i) = if has(&["harakter", "stat", "parametr"]) {
        ("activity", 0)
    } else if has(&["torg", "magaz", "trade", "lavk"]) {
        ("coins", 1)
    } else if has(&["boi", "boy", "atak", "oruzh", "fight"]) {
        ("swords", 2)
    } else if has(&["inventar", "sumk", "vesch", "item"]) {
        ("backpack", 3)
    } else if has(&["magi", "zaklin", "spell"]) {
        ("sparkles", 4)
    } else if has(&["zashch", "bron", "armor"]) {
        ("shield", 5)
    } else {
        let h = id
            .bytes()
            .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
        ("box", 6 + h % 2)
    };
    (icon, PLACE_COLORS[i % PLACE_COLORS.len()])
}

/// Плитка меню «+ Блок»: значок на подложке, название, пояснение. `true` — выбрали.
fn tile(ui: &mut Ui, icon: &str, color: Color32, title: &str, about: &str) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(TILE_W, 76.0), Sense::click());
    let hover = r.hovered();
    ui.painter().rect(
        rect,
        RADIUS_M,
        if hover { mix(CARD, color, 0.16) } else { CARD },
        Stroke::new(LINE, if hover { color } else { BORDER }),
        egui::StrokeKind::Inside,
    );
    let mut c = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink(GAP_M))
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    c.horizontal(|ui| {
        badge(ui, icon, color, 22.0);
        ui.label(RichText::new(title).strong().color(TEXT));
    });
    c.add(egui::Label::new(RichText::new(about).size(FONT_SMALL).color(MUTED)).wrap());
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    r.clicked()
}

/// Ширина плитки меню «+ Блок».
const TILE_W: f32 = 168.0;

/// Последняя карточка листа «+ Блок»: меню с поиском — разделы сюжета и игровые блоки
/// из `data/bloki`, которых на листе ещё нет. На неё можно бросить карточку — в конец.
fn add_card(
    ui: &mut Ui,
    cid: &str,
    present: &[Part],
    kinds: &Kinds<'_>,
    change: &mut Option<parts::Change>,
    project: &mut Preset,
) -> bool {
    let mut project_changed = false;
    let ids: Vec<String> = kinds.iter().map(|(k, _)| k.clone()).collect();
    let resp = Frame::NONE
        .stroke(Stroke::new(LINE, BORDER))
        .corner_radius(RADIUS_L)
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let menu =
                    ui.menu_button(RichText::new("+ Блок").color(ACCENT).strong(), |ui| {
                        ui.set_min_width(3.0 * TILE_W + 2.0 * GAP_M);
                        ui.set_max_width(3.0 * TILE_W + 2.0 * GAP_M);
                        let id = Id::unique(("part-find", cid));
                        let mut find: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
                        ui.add(
                            crate::editor::widgets::line(&mut find)
                                .hint_text("Найти блок…")
                                .desired_width(f32::INFINITY),
                        )
                        .request_focus();
                        ui.data_mut(|d| d.insert_temp(id, find.clone()));
                        let q = find.trim().to_lowercase();
                        let fits = |t: &str, a: &str| {
                            q.is_empty()
                                || t.to_lowercase().contains(&q)
                                || a.to_lowercase().contains(&q)
                        };
                        ui.add_space(GAP_S);
                        ui.label(RichText::new("СЮЖЕТ").size(FONT_SMALL).color(MUTED));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP_M, GAP_M);
                            for s in Section::ALL {
                                if present.contains(&Part::Story(s)) || !fits(s.title(), s.about())
                                {
                                    continue;
                                }
                                if tile(ui, s.icon(), s.accent(ACCENT), s.title(), s.about()) {
                                    *change = Some(parts::Change::Add(Part::Story(s)));
                                    ui.close();
                                }
                            }
                        });
                        ui.add_space(GAP_S);
                        ui.label(
                            RichText::new("ИГРОВЫЕ БЛОКИ (ДАННЫЕ)")
                                .size(FONT_SMALL)
                                .color(MUTED),
                        );
                        if kinds.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Видов пока нет: таблица в папке data/bloki во вкладке \
                                 «Данные» станет блоком, её столбцы — его полями.",
                                )
                                .size(FONT_SMALL)
                                .color(MUTED),
                            );
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(GAP_M, GAP_M);
                            for (k, _) in kinds {
                                let title = title_of(kinds, k);
                                if present.contains(&Part::Block(k.clone())) || !fits(&title, k) {
                                    continue;
                                }
                                let (icon, color) = block_look(k);
                                if tile(ui, icon, color, &title, k) {
                                    *change = Some(parts::Change::Add(Part::Block(k.clone())));
                                    ui.close();
                                }
                            }
                        });
                    });
                menu.response
                    .on_hover_text("Добавить на лист раздел сюжета или игровой блок");
                ui.menu_button(RichText::new("Набор…").color(TEXT_DIM), |ui| {
                    ui.set_min_width(340.0);
                    ui.label(
                        RichText::new("ДОБАВИТЬ ЭТОМУ ПЕРСОНАЖУ")
                            .size(FONT_SMALL)
                            .color(MUTED),
                    );
                    for p in Preset::ALL {
                        if p == Preset::Empty {
                            continue;
                        }
                        let missing: Vec<Part> = p
                            .parts(&ids)
                            .into_iter()
                            .filter(|x| !present.contains(x))
                            .collect();
                        let about = if missing.is_empty() {
                            "всё уже на листе".to_string()
                        } else {
                            p.about(&ids)
                        };
                        if menu_row(ui, p.icon(), ACCENT, p.title(), &about) && !missing.is_empty()
                        {
                            *change = Some(parts::Change::AddMany(missing));
                            ui.close();
                        }
                    }
                    ui.separator();
                    ui.label(
                        RichText::new("НОВЫЕ ПЕРСОНАЖИ ПРОЕКТА НАЧИНАЮТСЯ С")
                            .size(FONT_SMALL)
                            .color(MUTED),
                    );
                    for p in Preset::ALL {
                        let on = *project == p;
                        let r = ui.radio(on, p.title()).on_hover_text(p.about(&ids));
                        if r.clicked() && !on {
                            *project = p;
                            project_changed = true;
                        }
                    }
                })
                .response
                .on_hover_text("Наборы блоков под жанр игры");
                ui.label(
                    RichText::new("характер, портреты, отношения, характеристики…")
                        .color(MUTED)
                        .size(FONT_SMALL),
                );
            });
        });
    let r = &resp.response;
    if r.dnd_hover_payload::<usize>().is_some() {
        ui.painter().hline(
            r.rect.shrink2(vec2(GAP_L, 0.0)).x_range(),
            r.rect.top() - GAP_S,
            Stroke::new(LINE_FOCUS + 1.0, ACCENT),
        );
    }
    if let Some(from) = r.dnd_release_payload::<usize>() {
        *change = Some(parts::Change::Move {
            from: *from,
            to: present.len(),
        });
    }
    project_changed
}

/// Строка меню «+ Блок»: значок, название, пояснение серым. `true` — выбрали.
fn menu_row(ui: &mut Ui, icon: &str, color: Color32, title: &str, about: &str) -> bool {
    let r = ui
        .horizontal(|ui| {
            super::mark(ui, icon, color);
            ui.label(RichText::new(title).color(TEXT));
            ui.label(RichText::new(about).size(FONT_SMALL).color(MUTED));
        })
        .response;
    let r = ui.interact(r.rect, Id::unique(("part-row", title)), Sense::click());
    if r.hovered() {
        ui.painter()
            .rect_filled(r.rect.expand(2.0), RADIUS_S, HOVER.gamma_multiply(0.6));
    }
    r.clicked()
}

/// Первая фраза текста (до точки, «!» или «?»), не длиннее 120 знаков.
fn first_sentence(text: &str) -> String {
    let t = text.trim();
    let end = t
        .char_indices()
        .find(|(_, ch)| matches!(ch, '.' | '!' | '?' | '\n'))
        .map_or(t.len(), |(i, ch)| i + ch.len_utf8());
    let s = t[..end].trim().trim_end_matches('\n');
    if s.chars().count() > 120 {
        let cut: String = s.chars().take(118).collect();
        format!("{cut}…")
    } else {
        s.to_string()
    }
}

/// Фон плашки: слева цвет персонажа, к правому краю он тает.
fn banner_background(rect: Rect, color: Color32) -> Shape {
    let r = rect.shrink(LINE);
    let left = mix(CARD, color, 0.22);
    let right = CARD;
    let radius = f32::from(RADIUS_L) - LINE;
    let color_at = |x: f32| {
        mix(
            left,
            right,
            ((x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0),
        )
    };
    let mut mesh = Mesh::default();
    let mut quad = |q: Rect| {
        let i = mesh.vertices.len() as u32;
        for pos in [
            q.left_top(),
            q.right_top(),
            q.right_bottom(),
            q.left_bottom(),
        ] {
            mesh.vertices.push(Vertex {
                pos,
                uv: WHITE_UV,
                color: color_at(pos.x),
            });
        }
        mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    };
    // Середина во всю ширину и полосы сверху и снизу между скруглениями.
    quad(Rect::from_min_max(
        Pos2::new(r.left(), r.top() + radius),
        Pos2::new(r.right(), r.bottom() - radius),
    ));
    quad(Rect::from_min_max(
        Pos2::new(r.left() + radius, r.top()),
        Pos2::new(r.right() - radius, r.top() + radius),
    ));
    quad(Rect::from_min_max(
        Pos2::new(r.left() + radius, r.bottom() - radius),
        Pos2::new(r.right() - radius, r.bottom()),
    ));
    // Скругления: слева в цвете персонажа, справа — в цвете карточки.
    let corner = vec2(radius * 2.0, radius * 2.0);
    let corners = [
        (r.left_top(), left),
        (Pos2::new(r.left(), r.bottom() - corner.y), left),
        (Pos2::new(r.right() - corner.x, r.top()), right),
        (r.right_bottom() - corner, right),
    ];
    let mut shapes: Vec<Shape> = corners
        .into_iter()
        .map(|(at, c)| Shape::circle_filled(at + corner / 2.0, radius, c))
        .collect();
    shapes.push(Shape::mesh(mesh));
    Shape::Vec(shapes)
}

/// Кружок «?»: наведи — пояснение.
fn help_dot(ui: &mut Ui, help: &str) {
    let (rect, r) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
    let color = if r.hovered() { TEXT } else { MUTED };
    crate::editor::icons::paint_sized(
        ui.painter(),
        rect.center(),
        15.0,
        "circle-question-mark",
        color,
    );
    r.on_hover_text(help);
}

/// Значок-сведение на плашке: цветная точка и текст.
fn chip(ui: &mut Ui, text: &str, dot: Color32) {
    // Рамка не переносится в строке с переносом сама (её размер известен только после
    // рисования): узкий лист (правая половина, Сю.19) переносит её заранее.
    let font = egui::FontId::proportional(FONT_SMALL + 0.5);
    let w = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, TEXT_DIM)
        .size()
        .x
        + 18.0
        + 7.0
        + GAP_M
        + 2.0;
    if ui.layout().main_wrap && w > ui.available_size_before_wrap().x {
        ui.end_row();
    }
    Frame::NONE
        .fill(Color32::from_black_alpha(70))
        .stroke(Stroke::new(LINE, BORDER_STRONG))
        .corner_radius(RADIUS_L)
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP_M;
                let (r, _) = ui.allocate_exact_size(vec2(7.0, 7.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 3.5, dot);
                ui.label(RichText::new(text).size(FONT_SMALL + 0.5).color(TEXT_DIM));
            });
        });
}

/// Кусочек кода, как в заметках.
fn code_chip(ui: &mut Ui, text: &str) {
    Frame::NONE
        .fill(RAISED)
        .corner_radius(RADIUS_S)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .monospace()
                        .size(FONT_SMALL + 0.5)
                        .color(TEXT_DIM),
                )
                .extend(),
            );
        });
}

/// Отношения шкалами: −10 … 10, щелчок и перетаскивание по шкале.
fn relations_edit(ui: &mut Ui, rel: &mut BTreeMap<String, i64>, others: &[Other]) -> bool {
    let mut changed = false;
    let mut remove = None;
    if rel.is_empty() {
        ui.label(RichText::new("Ни к кому особого отношения.").color(MUTED));
    }
    for (whom, n) in rel.iter_mut() {
        let other = others.iter().find(|o| o.id == *whom);
        let (name, color) = other.map_or((whom.as_str(), BAD), |o| (o.name.as_str(), o.color));
        ui.horizontal(|ui| {
            ui.set_min_height(ROW_HEIGHT);
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, color);
            let (label, _) = ui.allocate_exact_size(vec2(92.0, ROW_HEIGHT), Sense::hover());
            ui.painter().text(
                Pos2::new(label.left(), label.center().y),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(FONT_BODY),
                TEXT,
            );
            changed |= relation_meter(ui, n);
            changed |= ui
                .add(egui::DragValue::new(n).range(-100..=100))
                .on_hover_text("Точное число (может выходить за шкалу)")
                .changed();
            ui.label(
                RichText::new(relation_word(*n))
                    .size(FONT_SMALL + 0.5)
                    .color(if *n < 0 {
                        BAD
                    } else if *n > 0 {
                        GOOD
                    } else {
                        MUTED
                    }),
            );
            if glyph_button(ui, Glyph::Close, "Убрать", false).clicked() {
                remove = Some(whom.clone());
            }
        });
    }
    if let Some(w) = remove {
        rel.remove(&w);
        changed = true;
    }
    let free: Vec<&Other> = others.iter().filter(|o| !rel.contains_key(&o.id)).collect();
    if !free.is_empty() {
        let mut add = None;
        crate::editor::widgets::combo("story-relation-add")
            .selected_text(RichText::new("+ отношение к…").color(GOOD))
            .show_ui(ui, |ui| {
                for o in free {
                    if ui.selectable_label(false, o.name.as_str()).clicked() {
                        add = Some(o.id.clone());
                    }
                }
            });
        if let Some(id) = add {
            rel.insert(id, 0);
            changed = true;
        }
    }
    changed
}

/// Шкала отношения: середина — 0, влево красная, вправо зелёная.
fn relation_meter(ui: &mut Ui, n: &mut i64) -> bool {
    let w = (ui.available_width() - 150.0).clamp(80.0, 200.0);
    let (rect, r) = ui.allocate_exact_size(vec2(w, 12.0), Sense::click_and_drag());
    let p = ui.painter();
    p.rect_filled(rect, 6.0, RAISED);
    let mid = rect.center().x;
    let half = rect.width() / 2.0;
    let v = (*n).clamp(-RELATION_SPAN, RELATION_SPAN) as f32 / RELATION_SPAN as f32;
    if v != 0.0 {
        let to = mid + v * half;
        let bar = Rect::from_min_max(
            Pos2::new(mid.min(to), rect.top()),
            Pos2::new(mid.max(to), rect.bottom()),
        );
        let c = if v < 0.0 { BAD } else { GOOD };
        p.rect_filled(bar, 6.0, c.gamma_multiply(0.85));
    }
    // Деления: каждые 5 и середина.
    for k in [-1.0, -0.5, 0.5, 1.0] {
        let x = mid + k * half;
        p.vline(x, rect.y_range(), Stroke::new(LINE, BORDER_STRONG));
    }
    p.vline(mid, rect.expand(3.0).y_range(), Stroke::new(1.5, TEXT_DIM));
    if r.hovered() {
        p.rect_stroke(
            rect,
            6.0,
            Stroke::new(LINE, BORDER_STRONG),
            egui::StrokeKind::Outside,
        );
    }
    if (r.clicked() || r.dragged())
        && let Some(at) = r.interact_pointer_pos()
    {
        let k = ((at.x - mid) / half).clamp(-1.0, 1.0);
        let new = (k * RELATION_SPAN as f32).round() as i64;
        if new != *n {
            *n = new;
            return true;
        }
    }
    false
}

/// Отношение словами.
fn relation_word(n: i64) -> &'static str {
    match n {
        i64::MIN..=-6 => "враг",
        -5..=-1 => "недолюбливает",
        0 => "никак",
        1..=5 => "симпатизирует",
        _ => "близкий",
    }
}

/// Места сюжета (Сю.16) для распорядка дня: имя в коде, название, свой цвет.
pub(super) struct Places(Vec<(String, String, Option<Color32>)>);

impl Places {
    pub(super) fn of(s: &reyvec_story::Story) -> Self {
        Self(
            s.locations
                .values()
                .map(|l| (l.id.clone(), l.name.clone(), parse_hex(&l.color)))
                .collect(),
        )
    }

    /// Название места (неизвестное — как написано).
    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.0
            .iter()
            .find(|(i, ..)| i == id)
            .map_or(id, |(_, n, _)| if n.is_empty() { id } else { n })
    }
}

/// Цвет места на полосе суток: свой цвет места, если он задан; иначе места персонажа по
/// порядку первого появления получают разные цвета (девятое и дальше повторяют),
/// неизвестное место — серое.
fn place_color(day: &[Routine], place: &str, places: &Places) -> Color32 {
    if place.is_empty() {
        return KIND_PLAIN;
    }
    if let Some((_, _, Some(c))) = places.0.iter().find(|(i, ..)| i == place) {
        return *c;
    }
    let mut seen: Vec<&str> = Vec::new();
    for r in day {
        if !r.place.is_empty() && !seen.contains(&r.place.as_str()) {
            seen.push(&r.place);
        }
    }
    seen.iter()
        .position(|p| *p == place)
        .map_or(KIND_PLAIN, |i| PLACE_COLORS[i % PLACE_COLORS.len()])
}

fn place_doing(r: &Routine, places: &Places) -> String {
    let place = places.name(&r.place);
    match (r.place.is_empty(), r.doing.is_empty()) {
        (true, _) => "где-то".into(),
        (false, true) => place.to_string(),
        (false, false) => format!("{place}, {}", r.doing),
    }
}

pub(super) fn clock(h: f64) -> String {
    let h = h.rem_euclid(24.0);
    format!(
        "{:02}:{:02}",
        h.floor() as u32,
        ((h.fract() * 60.0).round() as u32).min(59)
    )
}

/// Распорядок дня (Сю.12): полоса суток и строки «с какого часа где и чем занят».
fn day_edit(ui: &mut Ui, day: &mut Vec<Routine>, places: &Places) -> bool {
    let mut changed = false;
    day_strip(ui, day, places);
    ui.add_space(GAP_L);
    let mut remove = None;
    let colors: Vec<Color32> = day
        .iter()
        .map(|r| place_color(day, &r.place, places))
        .collect();
    for (i, r) in day.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let (sw, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
            ui.painter().rect_filled(sw, 3.0, colors[i]);
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.from)
                        .range(0.0..=23.99)
                        .speed(0.25)
                        .custom_formatter(|h, _| clock(h)),
                )
                .on_hover_text("С какого часа (тяни мышью)")
                .changed();
            let w = ((ui.available_width() - 50.0) / 2.0).clamp(70.0, 160.0);
            // Места есть — выбор из списка (опечатку не сделать), нет — имя словом.
            let fields: Vec<(&mut String, &str)> = if places.0.is_empty() {
                vec![
                    (&mut r.place, "место: kuznya"),
                    (&mut r.doing, "занят: rabotaet"),
                ]
            } else {
                changed |= place_combo(ui, &mut r.place, places, w, i);
                vec![(&mut r.doing, "занят: rabotaet")]
            };
            for (text, hint) in fields {
                changed |= ui
                    .add(
                        crate::editor::widgets::line(text)
                            .hint_text(hint)
                            .font(FontId::monospace(FONT_MONO))
                            .desired_width(w)
                            .margin(PAD_FIELD),
                    )
                    .changed();
            }
            if glyph_button(ui, Glyph::Close, "Убрать", false).clicked() {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        day.remove(i);
        changed = true;
    }
    if ui
        .add(egui::Button::new(RichText::new("+ час распорядка").color(GOOD)).frame(false))
        .clicked()
    {
        let from = day.iter().map(|r| r.from).fold(6.0f64, f64::max);
        day.push(Routine {
            from: if day.is_empty() {
                7.0
            } else {
                (from + 2.0).min(23.0)
            },
            place: String::new(),
            doing: String::new(),
        });
        changed = true;
    }
    if changed {
        day.sort_by(|a, b| a.from.total_cmp(&b.from));
    }
    changed
}

/// Выбор места строки распорядка из мест сюжета; место, которого нет, — красным.
fn place_combo(ui: &mut Ui, place: &mut String, places: &Places, w: f32, row: usize) -> bool {
    let known = places.0.iter().any(|(i, ..)| i == place);
    let shown = if place.is_empty() {
        RichText::new("место…").color(MUTED)
    } else if known {
        RichText::new(places.name(place)).color(TEXT)
    } else {
        RichText::new(format!("{place} — нет такого")).color(BAD)
    };
    let mut changed = false;
    crate::editor::widgets::combo(("day-place", row))
        .selected_text(shown)
        .width(w)
        .show_ui(ui, |ui| {
            for (id, name, color) in &places.0 {
                let label = RichText::new(if name.is_empty() { id } else { name })
                    .color(color.unwrap_or(TEXT));
                if ui.selectable_label(place == id, label).clicked() && place != id {
                    *place = id.clone();
                    changed = true;
                }
            }
        });
    changed
}

/// Полоса суток 0–24 ч: отрезки мест своими цветами, деления и метка начала игры.
fn day_strip(ui: &mut Ui, day: &[Routine], places: &Places) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(width, DAY_STRIP + 16.0), Sense::hover());
    let strip = Rect::from_min_size(rect.min, vec2(width, DAY_STRIP));
    let p = ui.painter().clone();
    p.rect_filled(strip, RADIUS_S, RAISED);
    let x_of = |h: f64| strip.left() + (h / 24.0) as f32 * strip.width();
    let mut sorted: Vec<&Routine> = day.iter().collect();
    sorted.sort_by(|a, b| a.from.total_cmp(&b.from));
    // Отрезки: от строки до следующей; последняя — до полуночи и с полуночи до первой.
    let mut spans: Vec<(f64, f64, &Routine)> = Vec::new();
    for (i, r) in sorted.iter().enumerate() {
        let to = sorted.get(i + 1).map_or(24.0, |n| n.from);
        spans.push((r.from.clamp(0.0, 24.0), to.clamp(0.0, 24.0), r));
    }
    if let (Some(first), Some(last)) = (sorted.first(), sorted.last())
        && first.from > 0.0
    {
        spans.push((0.0, first.from, last));
    }
    for (from, to, r) in &spans {
        if to <= from {
            continue;
        }
        let seg = Rect::from_min_max(
            Pos2::new(x_of(*from), strip.top()),
            Pos2::new(x_of(*to), strip.bottom()),
        )
        .shrink2(vec2(0.5, 0.0));
        let c = place_color(day, &r.place, places);
        p.rect_filled(seg, RADIUS_S, c.gamma_multiply(0.75));
        let label = if r.place.is_empty() {
            "—"
        } else {
            places.name(&r.place)
        };
        let galley = p.layout_no_wrap(
            label.to_string(),
            FontId::proportional(FONT_SMALL),
            ON_ACCENT,
        );
        if galley.size().x + 8.0 < seg.width() {
            p.galley(seg.center() - galley.size() / 2.0, galley, ON_ACCENT);
        }
        let hover = ui.interact(
            seg,
            ui.scope_id().with(("day-seg", from.to_bits())),
            Sense::hover(),
        );
        hover.on_hover_text(format!(
            "{}–{}: {}",
            clock(*from),
            clock(*to),
            place_doing(r, places)
        ));
    }
    if spans.is_empty() {
        p.text(
            strip.center(),
            Align2::CENTER_CENTER,
            "распорядка нет — персонаж весь день на своём месте в сцене",
            FontId::proportional(FONT_SMALL),
            MUTED,
        );
    }
    // Деления по 6 часов и подписи.
    for h in [0.0, 6.0, 12.0, 18.0, 24.0] {
        let x = x_of(h);
        p.vline(
            x,
            (strip.bottom())..=(strip.bottom() + 4.0),
            Stroke::new(LINE, MUTED),
        );
        let align = if h == 0.0 {
            Align2::LEFT_TOP
        } else if h == 24.0 {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        p.text(
            Pos2::new(x, strip.bottom() + 4.0),
            align,
            format!("{h:.0}"),
            FontId::proportional(FONT_SMALL - 1.0),
            MUTED,
        );
    }
    // Начало игры — 8 утра.
    let x = x_of(START_HOUR);
    p.vline(
        x,
        strip.expand(2.0).y_range(),
        Stroke::new(2.0, Color32::WHITE),
    );
    let tip = ui.interact(
        Rect::from_center_size(Pos2::new(x, strip.center().y), vec2(8.0, DAY_STRIP)),
        ui.scope_id().with("day-start"),
        Sense::hover(),
    );
    tip.on_hover_text("8:00 — начало игры");
}

/// Разговоры с другими персонажами (Сю.12).
fn chats_edit(
    ui: &mut Ui,
    chats: &mut Vec<Chat>,
    others: &[Other],
    dialogs: &[String],
    incoming: &[(String, Color32, String)],
) -> bool {
    let mut changed = false;
    let mut remove = None;
    if chats.is_empty() {
        ui.label(RichText::new("Сам ни с кем не заговаривает.").color(MUTED));
    }
    // Чужие разговоры с ним правятся на листе того, кто заговаривает.
    for (name, color, dialog) in incoming {
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 5.0, *color);
            ui.label(RichText::new(name.as_str()).color(*color));
            ui.label(RichText::new("заговаривает с ним:").color(MUTED));
            ui.label(RichText::new(dialog.as_str()).monospace().color(TEXT_DIM));
        })
        .response
        .on_hover_text("Этот разговор правится на листе того, кто заговаривает");
    }
    for (i, ch) in chats.iter_mut().enumerate() {
        Frame::NONE
            .fill(RAISED)
            .corner_radius(RADIUS_M)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    let other = others.iter().find(|o| o.id == ch.with);
                    let (name, color) =
                        other.map_or((ch.with.clone(), BAD), |o| (o.name.clone(), o.color));
                    let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                    ui.label(RichText::new("с").color(MUTED));
                    crate::editor::widgets::combo(("chat-with", i))
                        .selected_text(RichText::new(name).color(color))
                        .show_ui(ui, |ui| {
                            for o in others {
                                if ui
                                    .selectable_label(ch.with == o.id, o.name.as_str())
                                    .clicked()
                                {
                                    ch.with = o.id.clone();
                                    changed = true;
                                }
                            }
                        });
                    ui.label(RichText::new("диалог").color(MUTED));
                    crate::editor::widgets::combo(("chat-dialog", i))
                        .selected_text(if ch.dialog.is_empty() {
                            "выберите"
                        } else {
                            ch.dialog.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for d in dialogs {
                                if ui.selectable_label(ch.dialog == *d, d.as_str()).clicked() {
                                    ch.dialog = d.clone();
                                    changed = true;
                                }
                            }
                        });
                    ui.label(RichText::new("не чаще раза в").color(MUTED));
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut ch.every)
                                .range(0.1..=240.0)
                                .speed(0.1)
                                .suffix(" ч"),
                        )
                        .changed();
                    if glyph_button(ui, Glyph::Close, "Убрать", false).clicked() {
                        remove = Some(i);
                    }
                });
                changed |= super::cond_line(ui, &mut ch.when, i);
            });
    }
    if let Some(i) = remove {
        chats.remove(i);
        changed = true;
    }
    if !others.is_empty()
        && ui
            .add(egui::Button::new(RichText::new("+ разговор").color(GOOD)).frame(false))
            .clicked()
    {
        chats.push(Chat {
            with: others[0].id.clone(),
            dialog: String::new(),
            when: String::new(),
            every: 1.0,
        });
        changed = true;
    }
    changed
}

/// Смесь цветов: `t` = 0 — `a`, 1 — `b`.
pub(super) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_and_tagline() {
        assert_eq!(portrait::initials("Кузнец Борис"), "КБ");
        assert_eq!(portrait::initials("петька"), "П");
        assert_eq!(portrait::initials("  "), "?");
        assert_eq!(
            first_sentence("Ворчливый, но добрый. Говорит коротко."),
            "Ворчливый, но добрый."
        );
        assert_eq!(first_sentence(""), "");
    }

    #[test]
    fn relation_words_and_place_colors() {
        assert_eq!(relation_word(-7), "враг");
        assert_eq!(relation_word(0), "никак");
        assert_eq!(relation_word(3), "симпатизирует");
        assert_eq!(relation_word(42), "близкий");
        let day: Vec<Routine> = ["kuznya", "ploshad", "kuznya", "dom"]
            .iter()
            .map(|p| Routine {
                from: 0.0,
                place: (*p).into(),
                doing: String::new(),
            })
            .collect();
        let none = Places(Vec::new());
        assert_eq!(place_color(&day, "kuznya", &none), PLACE_COLORS[0]);
        assert_eq!(place_color(&day, "ploshad", &none), PLACE_COLORS[1]);
        assert_eq!(place_color(&day, "dom", &none), PLACE_COLORS[2]);
        assert_eq!(place_color(&day, "", &none), KIND_PLAIN);
        assert_eq!(place_color(&day, "les", &none), KIND_PLAIN);
        // У места сюжета (Сю.16) свой цвет и название.
        let story = reyvec_story::Story::from_texts(reyvec_story::EXAMPLE).0;
        let places = Places::of(&story);
        assert_eq!(
            place_color(&day, "kuznya", &places),
            Color32::from_rgb(0xD9, 0x82, 0x2B)
        );
        assert_eq!(places.name("kuznya"), "Кузня");
        assert_eq!(places.name("les"), "les");
    }
}
