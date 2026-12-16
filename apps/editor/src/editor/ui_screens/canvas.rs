//! Удобство холста (И.13и): несколько выбранных блоков (Shift+щелчок), выравнивание,
//! копирование и вставка между экранами и файлами (Ctrl+C, Ctrl+X, Ctrl+V), расстояния до
//! соседей с Alt и окно «Все размеры окна».

use reyvec_ui::model::Edge;

use super::*;

/// Оформление блока для «Копировать оформление» (раунд 10, Ctrl+Alt+C): свои
/// модификаторы и состояния, без текста, данных, имени и места.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LookClip {
    /// С какого вида блока скопировано.
    pub(super) kind: String,
    pub(super) mods: Vec<(String, String)>,
    /// Состояния `.hover { … }`: имя и модификаторы внутри.
    pub(super) states: Vec<(String, Vec<(String, String)>)>,
}

/// Не оформление: имя, место, перевод, связь с данными, видимость по данным.
const NOT_LOOK: &[&str] = &["id", "free", "tr", "bind", "visible"];

/// Оформление блока на строке `line`, столбце `column`.
pub(super) fn look_of(src: &str, line: u32, column: u32) -> Option<LookClip> {
    let b = reyvec_ui::edit::block_at(src, line, column)?;
    let mut clip = LookClip {
        kind: b.kind.clone(),
        ..LookClip::default()
    };
    for m in &b.mods {
        if NOT_LOOK.contains(&m.name.as_str()) {
            continue;
        }
        match (&m.args, m.inner) {
            (Some(r), false) => {
                // Последний одноимённый побеждает: прежний заменяется.
                clip.mods.retain(|(n, _)| *n != m.name);
                clip.mods.push((m.name.clone(), src[r.clone()].to_owned()));
            }
            (None, true) => {
                let inside = reyvec_ui::edit::state_modifiers(src, line, column, &m.name);
                clip.states.retain(|(n, _)| *n != m.name);
                clip.states.push((m.name.clone(), inside));
            }
            // `.when(…) { … }` — условие по данным, не переносится.
            _ => {}
        }
    }
    Some(clip)
}

/// Поставить оформление `clip` блоку: его модификаторы с теми же именами заменяются,
/// остальные остаются.
pub(super) fn put_look(
    src: &str,
    line: u32,
    column: u32,
    clip: &LookClip,
) -> Result<String, String> {
    let mut out = src.to_owned();
    for (name, args) in &clip.mods {
        out = reyvec_ui::edit::set_modifier(&out, line, column, name, args)?;
    }
    for (state, inside) in &clip.states {
        for (name, args) in inside {
            out = reyvec_ui::edit::set_state_modifier(&out, line, column, state, name, args)?;
        }
    }
    Ok(out)
}

/// Все выбранные по порядку: главный, потом остальные (для общего выбора, раунд 10).
pub(super) fn chosen_list(selected: &Option<Vec<usize>>, also: &[Vec<usize>]) -> Vec<Vec<usize>> {
    selected
        .iter()
        .cloned()
        .chain(also.iter().cloned())
        .collect()
}

/// Обратно: первый — главный, остальные — `also`.
pub(super) fn set_chosen(
    selected: &mut Option<Vec<usize>>,
    also: &mut Vec<Vec<usize>>,
    mut list: Vec<Vec<usize>>,
) {
    if list.is_empty() {
        *selected = None;
        also.clear();
        return;
    }
    *selected = Some(list.remove(0));
    *also = list;
}

/// Блоки в порядке строк дерева (свёрнутые ветки — без детей): для Shift-выбора подряд.
pub(super) fn tree_order(screen: &UiScreen, closed: &HashSet<Vec<usize>>) -> Vec<Vec<usize>> {
    fn walk(
        el: &reyvec_ui::model::Element,
        path: &mut Vec<usize>,
        closed: &HashSet<Vec<usize>>,
        out: &mut Vec<Vec<usize>>,
    ) {
        for (i, c) in el.children.iter().enumerate() {
            path.push(i);
            out.push(path.clone());
            if !closed.contains(path.as_slice()) && c.type_name != "Button" {
                walk(c, path, closed, out);
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    if let Some(root) = screen.element(&[]) {
        walk(root, &mut Vec::new(), closed, &mut out);
    }
    out
}

/// Блоки целиком внутри рамки `rect` (пиксели экрана 1920×1080): спрятанные,
/// закреплённые и надписи кнопок пропускаются, вложенные в уже попавший — тоже.
pub(super) fn blocks_inside(
    screen: &UiScreen,
    rect: [f32; 4],
    hidden: &HashSet<Vec<usize>>,
    locked: &HashSet<Vec<usize>>,
) -> Vec<Vec<usize>> {
    fn walk(
        screen: &UiScreen,
        el: &reyvec_ui::model::Element,
        path: &mut Vec<usize>,
        rect: [f32; 4],
        skip: &dyn Fn(&[usize]) -> bool,
        out: &mut Vec<Vec<usize>>,
    ) {
        for (i, c) in el.children.iter().enumerate() {
            path.push(i);
            if !skip(path) {
                let inside = screen.block_rect(path).is_some_and(|b| {
                    b[0] >= rect[0] && b[1] >= rect[1] && b[2] <= rect[2] && b[3] <= rect[3]
                });
                if inside {
                    out.push(path.clone());
                } else if c.type_name != "Button" {
                    walk(screen, c, path, rect, skip, out);
                }
            }
            path.pop();
        }
    }
    let skip = |p: &[usize]| hidden.contains(p) || locked.contains(p);
    let mut out = Vec::new();
    if let Some(root) = screen.element(&[]) {
        walk(screen, root, &mut Vec::new(), rect, &skip, &mut out);
    }
    out
}

/// Выбранные блоки, которые можно править здесь: блоки этого файла, не корень, не
/// надпись кнопки, не закреплённые и не лежащие внутри другого выбранного. По порядку в
/// файле, с местом (строка, столбец).
pub(super) fn chosen(
    s: &UiScreen,
    selected: Option<&[usize]>,
    also: &[Vec<usize>],
    locked: &HashSet<Vec<usize>>,
) -> Vec<(Vec<usize>, (u32, u32))> {
    let all: Vec<&[usize]> = selected
        .into_iter()
        .chain(also.iter().map(Vec::as_slice))
        .collect();
    let mut out: Vec<(Vec<usize>, (u32, u32))> = Vec::new();
    for p in &all {
        let inside_other = all.iter().any(|q| q.len() < p.len() && p.starts_with(q));
        let pinned = (1..=p.len()).any(|n| locked.contains(&p[..n]));
        if p.is_empty() || inside_other || pinned || inside_button(s, p) {
            continue;
        }
        let Some(el) = s.element(p).filter(|e| e.pos.file == 0) else {
            continue;
        };
        if out.iter().all(|(q, _)| q.as_slice() != *p) {
            out.push((p.to_vec(), (el.pos.line, el.pos.column)));
        }
    }
    out.sort_by_key(|(_, at)| *at);
    out
}

/// Слово `.align(…)` для места по горизонтали `h` и по вертикали `v`.
pub(super) fn align_word(h: Edge, v: Edge) -> &'static str {
    let side = |e: Edge| match e {
        Edge::Start => 0,
        Edge::End => 2,
        Edge::Center | Edge::Stretch => 1,
    };
    match (side(h), side(v)) {
        (0, 0) => "top_left",
        (1, 0) => "top",
        (2, 0) => "top_right",
        (0, 1) => "left",
        (2, 1) => "right",
        (0, _) => "bottom_left",
        (1, 2) => "bottom",
        (2, _) => "bottom_right",
        _ => "center",
    }
}

/// Кнопки выравнивания: подпись, по горизонтали ли, к какому краю.
pub(super) const ALIGN_BUTTONS: [(&str, bool, Edge); 6] = [
    ("Выровнять влево", true, Edge::Start),
    ("Выровнять по центру", true, Edge::Center),
    ("Выровнять вправо", true, Edge::End),
    ("Выровнять вверх", false, Edge::Start),
    ("Выровнять по середине", false, Edge::Center),
    ("Выровнять вниз", false, Edge::End),
];

/// Значок выравнивания из Lucide (И.14в): черта края и полоски, прижатые к ней.
pub(super) fn paint_align(p: &egui::Painter, c: egui::Pos2, h: bool, edge: Edge, col: Color32) {
    let name = match (h, edge) {
        (true, Edge::Start) => "align-start-vertical",
        (true, Edge::End) => "align-end-vertical",
        (true, _) => "align-center-vertical",
        (false, Edge::Start) => "align-start-horizontal",
        (false, Edge::End) => "align-end-horizontal",
        (false, _) => "align-center-horizontal",
    };
    crate::editor::icons::paint(p, c, name, col);
}

/// Отрезки расстояний от блока `a` до блока `b` (прямоугольники в пикселях окна): если
/// `b` вокруг `a` — от середин сторон `a` до краёв `b`, иначе — промежутки между ними по
/// горизонтали и по вертикали. Каждый отрезок — начало и конец.
pub(super) fn gaps(a: [f32; 4], b: [f32; 4]) -> Vec<([f32; 2], [f32; 2])> {
    let mid = [(a[0] + a[2]) * 0.5, (a[1] + a[3]) * 0.5];
    let mut out = Vec::new();
    let inside = b[0] <= a[0] && b[1] <= a[1] && b[2] >= a[2] && b[3] >= a[3];
    if inside {
        for (from, to) in [
            ([a[0], mid[1]], [b[0], mid[1]]),
            ([a[2], mid[1]], [b[2], mid[1]]),
            ([mid[0], a[1]], [mid[0], b[1]]),
            ([mid[0], a[3]], [mid[0], b[3]]),
        ] {
            if (from[0] - to[0]).abs() + (from[1] - to[1]).abs() > 0.5 {
                out.push((from, to));
            }
        }
        return out;
    }
    // Рядом по горизонтали: черта на высоте общей части (или середины `a`).
    let y = {
        let (t, bt) = (a[1].max(b[1]), a[3].min(b[3]));
        if t < bt { (t + bt) * 0.5 } else { mid[1] }
    };
    if b[0] >= a[2] {
        out.push(([a[2], y], [b[0], y]));
    } else if b[2] <= a[0] {
        out.push(([a[0], y], [b[2], y]));
    }
    let x = {
        let (l, r) = (a[0].max(b[0]), a[2].min(b[2]));
        if l < r { (l + r) * 0.5 } else { mid[0] }
    };
    if b[1] >= a[3] {
        out.push(([x, a[3]], [x, b[1]]));
    } else if b[3] <= a[1] {
        out.push(([x, a[1]], [x, b[3]]));
    }
    out
}

/// Цвет черт расстояний (как в Figma — красный).
const GAP_COLOR: Color32 = Color32::from_rgb(242, 72, 72);

/// Снимок экрана в одном размере окна: номер размера, картинка и сколько надписей не влезло.
pub(super) struct SizeShot {
    pub(super) frame: usize,
    pub(super) quads: Vec<([f32; 4], Color32, f32)>,
    pub(super) overflow: usize,
}

impl UiScreens {
    /// Выбранные блоки открытого экрана, которые можно править (см. [`chosen`]).
    pub(super) fn chosen_now(&self) -> Vec<(Vec<usize>, (u32, u32))> {
        let Some(open) = self.open.as_ref() else {
            return Vec::new();
        };
        let Some(screen) = open.screen.as_ref() else {
            return Vec::new();
        };
        chosen(screen, open.selected.as_deref(), &open.also, &open.locked)
    }

    /// Одна правка сразу нескольких блоков одним шагом отмены: `f` получает текст файла,
    /// место блока и его слово; блоки правятся с конца файла, чтобы места прежних не
    /// сдвигались. `keep` — выбор остаётся (строение экрана не меняется).
    pub(super) fn batch(
        &mut self,
        label: &str,
        items: Vec<((u32, u32), String)>,
        keep: bool,
        f: impl Fn(&str, u32, u32, &str) -> Result<String, String>,
    ) {
        if items.is_empty() {
            return;
        }
        let first = items.iter().map(|(at, _)| *at).min();
        let mut items = items;
        items.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        let done = self.with_src(|src| {
            items
                .iter()
                .try_fold(src.to_owned(), |t, ((l, c), w)| f(&t, *l, *c, w))
        });
        let result = done.and_then(|text| self.write(label, text));
        let Some(open) = self.open.as_mut() else {
            return;
        };
        match result {
            Ok(()) => {
                open.note = None;
                if !keep {
                    open.also.clear();
                    let screen = open.screen.as_ref();
                    open.selected = first.and_then(|(l, c)| screen.and_then(|s| find_at(s, l, c)));
                }
            }
            Err(e) => open.note = Some(e),
        }
    }

    /// Убрать выбранные блоки (`remove`) или поставить копию каждого сразу после него.
    pub(super) fn remove_or_copy_chosen(&mut self, remove: bool) {
        let items: Vec<_> = self
            .chosen_now()
            .into_iter()
            .map(|(_, at)| (at, String::new()))
            .collect();
        if remove {
            self.batch(
                "удаление блоков",
                items,
                false,
                |s, l, c, _| reyvec_ui::edit::remove_block(s, l, c),
            );
            if let Some(open) = self.open.as_mut() {
                open.selected = None;
            }
        } else {
            self.batch("копия блоков", items, false, |s, l, c, _| {
                reyvec_ui::edit::duplicate_block(s, l, c).map(|p| p.text)
            });
        }
    }

    /// Выровнять выбранные блоки у родителя: по горизонтали (`h`) или по вертикали к
    /// краю `edge`; место по другой оси у каждого блока остаётся своим.
    pub(super) fn align_chosen(&mut self, h: bool, edge: Edge) {
        let Some(screen) = self.open.as_ref().and_then(|o| o.screen.as_ref()) else {
            return;
        };
        let items: Vec<_> = self
            .chosen_now()
            .into_iter()
            .filter_map(|(p, at)| {
                let (oh, ov) = screen.element(&p)?.placement.align;
                let (nh, nv) = if h {
                    (edge, ov.unwrap_or(Edge::Center))
                } else {
                    (oh.unwrap_or(Edge::Center), edge)
                };
                Some((at, align_word(nh, nv).to_owned()))
            })
            .collect();
        self.batch("выравнивание", items, true, |s, l, c, w| {
            reyvec_ui::edit::set_modifier(s, l, c, "align", w)
        });
    }

    /// Ctrl+C: тексты выбранных блоков — в буфер редактора и в буфер Windows. `cut` —
    /// и убрать их (Ctrl+X).
    pub(super) fn copy_chosen(&mut self, ctx: &egui::Context, cut: bool) {
        let at: Vec<_> = self.chosen_now().into_iter().map(|(_, at)| at).collect();
        if at.is_empty() {
            return;
        }
        let Ok(texts) = self.with_src(|src| {
            at.iter()
                .map(|(l, c)| reyvec_ui::edit::block_text(src, *l, *c))
                .collect::<Result<Vec<_>, _>>()
        }) else {
            return;
        };
        ctx.copy_text(texts.join("\n"));
        self.clip = texts;
        if cut {
            self.remove_or_copy_chosen(true);
        }
    }

    /// Ctrl+V: блоки из буфера — внутрь выбранного столбца или после выбранного блока
    /// (как кнопки «Добавить»), в этот экран, даже если скопированы из другого файла.
    /// Текст, который не читается как блоки экрана, не вставляется.
    pub(super) fn paste(&mut self, text: &str) {
        let ours = self.clip.join("\n");
        let text = if text.trim().is_empty() || text.trim() == ours.trim() {
            ours
        } else {
            text.trim().to_owned()
        };
        if text.trim().is_empty() {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let Some(screen) = open.screen.as_ref() else {
            return;
        };
        let Some(place) = default_place(screen, open.selected.as_deref()) else {
            return;
        };
        let (dir, file) = (open.dir.clone(), open.file.clone());
        let placed = self.with_src(|src| reyvec_ui::edit::insert_block(src, place, &text));
        let placed = placed.and_then(|p| match load_src(&dir, &file, Some(&p.text)) {
            Ok(_) => Ok(p),
            Err(_) => Err("В буфере не блоки экрана: вставить нечего".to_owned()),
        });
        let result = placed.and_then(|p| {
            let at = (p.line, p.column);
            self.write("вставка", p.text).map(|()| at)
        });
        let Some(open) = self.open.as_mut() else {
            return;
        };
        match result {
            Ok((l, c)) => {
                open.note = None;
                open.also.clear();
                let screen = open.screen.as_ref();
                open.selected = screen.and_then(|s| find_at(s, l, c));
            }
            Err(e) => open.note = Some(e),
        }
    }

    /// Ctrl+C, Ctrl+X, Ctrl+V над экраном (пока никто не набирает текст). С Alt
    /// (раунд 10) — оформление: Ctrl+Alt+C копирует его у главного выбранного,
    /// Ctrl+Alt+V ставит всем выбранным.
    pub(super) fn clipboard_keys(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || self.live.is_some() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        let alt = ctx.input(|i| i.modifiers.alt);
        let (mut look_copy, mut look_paste) = (false, false);
        for e in events {
            match e {
                egui::Event::Copy if alt => look_copy = true,
                egui::Event::Paste(_) if alt => look_paste = true,
                egui::Event::Cut if alt => {}
                // Ctrl+Alt на Windows бывает AltGr: тогда приходит клавиша, а не команда.
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.command && modifiers.alt => match key {
                    egui::Key::C => look_copy = true,
                    egui::Key::V => look_paste = true,
                    _ => {}
                },
                egui::Event::Copy => self.copy_chosen(ctx, false),
                egui::Event::Cut => self.copy_chosen(ctx, true),
                egui::Event::Paste(t) => self.paste(&t),
                _ => {}
            }
        }
        if look_copy {
            self.copy_look();
        }
        if look_paste {
            self.paste_look();
        }
    }

    /// Ctrl+Alt+C: оформление главного выбранного блока — в буфер оформления.
    pub(super) fn copy_look(&mut self) {
        let Some(at) = self
            .open
            .as_ref()
            .and_then(|o| o.screen.as_ref()?.element(o.selected.as_ref()?))
            .filter(|e| e.pos.file == 0)
            .map(|e| (e.pos.line, e.pos.column))
        else {
            return;
        };
        let clip = self
            .with_src(|src| Ok(look_of(src, at.0, at.1)))
            .ok()
            .flatten();
        if let (Some(c), Some(o)) = (&clip, self.open.as_mut()) {
            o.note = Some(format!(
                "Оформление {} скопировано: Ctrl+Alt+V — поставить выбранным",
                c.kind
            ));
        }
        if clip.is_some() {
            self.look_clip = clip;
        }
    }

    /// Ctrl+Alt+V: оформление из буфера — всем выбранным блокам, одним шагом отмены.
    pub(super) fn paste_look(&mut self) {
        let Some(clip) = self.look_clip.clone() else {
            return;
        };
        let items: Vec<_> = self
            .chosen_now()
            .into_iter()
            .map(|(_, at)| (at, String::new()))
            .collect();
        self.batch("оформление", items, true, |s, l, c, _| {
            put_look(s, l, c, &clip)
        });
    }

    /// Расстояния с Alt (как в Figma): от выбранного блока до блока под мышью, а если
    /// мышь на нём самом или мимо — до краёв его родителя. Числа — в пикселях экрана
    /// 1920×1080.
    pub(super) fn paint_gaps(&self, ui: &Ui, painter: &egui::Painter, rect: Rect, ppp: f32) {
        if !ui.input(|i| i.modifiers.alt) {
            return;
        }
        let Some(open) = self.open.as_ref() else {
            return;
        };
        let (Some(screen), Some(sel)) = (open.screen.as_ref(), open.selected.as_ref()) else {
            return;
        };
        let Some(a) = screen.block_rect(sel) else {
            return;
        };
        let other = open
            .hovered
            .as_ref()
            .filter(|h| *h != sel && !sel.starts_with(h))
            .and_then(|h| screen.block_rect(h))
            .or_else(|| screen.block_rect(&sel[..sel.len().saturating_sub(1)]));
        let Some(b) = other else {
            return;
        };
        let k = points_per_px(screen);
        let to_ui = |p: [f32; 2]| pos2(rect.left() + p[0] / ppp, rect.top() + p[1] / ppp);
        let stroke = Stroke::new(1.0, GAP_COLOR);
        let corners = [[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(to_ui);
        painter.add(egui::Shape::dashed_line(
            &[corners[0], corners[1], corners[2], corners[3], corners[0]],
            stroke,
            4.0,
            3.0,
        ));
        for (from, to) in gaps(a, b) {
            let (f, t) = (to_ui(from), to_ui(to));
            painter.line_segment([f, t], stroke);
            let len = ((to[0] - from[0]).abs() + (to[1] - from[1]).abs()) * k;
            let label = format!("{}", len.round() as i64);
            let at = f + (t - f) * 0.5;
            let galley = painter.layout_no_wrap(
                label,
                egui::FontId::proportional(FONT_SMALL),
                Color32::WHITE,
            );
            let back = Rect::from_center_size(at, galley.size() + vec2(8.0, 2.0));
            painter.rect_filled(back, 3, GAP_COLOR);
            painter.galley(back.center() - galley.size() * 0.5, galley, Color32::WHITE);
        }
    }

    /// Снимки открытого экрана во всех размерах окна из списка (кроме «по окну»).
    pub(super) fn size_shots(&mut self) -> Vec<SizeShot> {
        let Some(open) = self.open.as_ref() else {
            return Vec::new();
        };
        let current = open
            .screen
            .as_ref()
            .map(|s| s.current().to_owned())
            .unwrap_or_default();
        let key = (open.key, open.src.len() as u64);
        if let Some((k, shots)) = &self.sizes
            && *k == key
        {
            return shots.iter().map(SizeShot::copy).collect();
        }
        let Ok((mut screen, ..)) = load_like(
            &open.dir,
            &open.file,
            Some(&open.src),
            open.screen.as_ref(),
            None,
        ) else {
            return Vec::new();
        };
        screen.show(&current);
        if let Some(found) = self.found().cloned() {
            self.sample.apply(&found, &mut screen, true);
        }
        let shots: Vec<SizeShot> = FRAMES
            .iter()
            .enumerate()
            .filter_map(|(i, (_, size))| {
                let size = (*size)?;
                let quads = picture(&mut screen, size);
                Some(SizeShot {
                    frame: i,
                    quads,
                    overflow: screen.overflowing().len(),
                })
            })
            .collect();
        let out = shots.iter().map(SizeShot::copy).collect();
        self.sizes = Some((key, shots));
        out
    }

    /// Окно «Все размеры окна»: экран сразу в каждом размере; щелчок — смотреть в нём.
    pub(super) fn sizes_window(&mut self, ctx: &egui::Context) {
        if !self.sizes_open {
            return;
        }
        let shots = self.size_shots();
        let mut open = true;
        let mut pick = None;
        let frame = self.frame;
        egui::Window::new("Все размеры окна")
            .open(&mut open)
            .default_width(760.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "Тот же экран в разных окнах игры. Красная надпись — где текст не \
                         влез. Щелчок — смотреть экран в этом размере.",
                    )
                    .color(MUTED),
                );
                ui.add_space(GAP_M);
                if shots.is_empty() {
                    ui.label(RichText::new("Экран не открыт или с ошибкой").color(MUTED));
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for s in &shots {
                            if size_tile(ui, s, s.frame == frame).clicked() {
                                pick = Some(s.frame);
                            }
                        }
                    });
                });
            });
        if let Some(i) = pick {
            self.frame = i;
        }
        if !open {
            self.sizes_open = false;
        }
    }
}

impl SizeShot {
    fn copy(&self) -> Self {
        Self {
            frame: self.frame,
            quads: self.quads.clone(),
            overflow: self.overflow,
        }
    }
}

/// Плитка размера: снимок в пропорциях окна, название, сколько надписей не влезло.
fn size_tile(ui: &mut Ui, s: &SizeShot, on: bool) -> egui::Response {
    let (name, size) = FRAMES[s.frame];
    let [w, h] = size.unwrap_or([1920.0, 1080.0]);
    let k = (200.0 / w).min(150.0 / h);
    let pic_size = vec2(w * k, h * k);
    let (rect, r) = ui.allocate_exact_size(vec2(216.0, 150.0 + 48.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let p = ui.painter();
    if on {
        p.rect_filled(rect, RADIUS_S, SELECT_BG);
    } else if r.hovered() {
        p.rect_filled(rect, RADIUS_S, HOVER);
    }
    let pic = Rect::from_center_size(pos2(rect.center().x, rect.top() + 8.0 + 75.0), pic_size);
    p.rect_filled(pic, 3, Color32::from_rgb(14, 16, 21));
    let clip = p.with_clip_rect(pic);
    for (q, color, radius) in &s.quads {
        let qr = Rect::from_min_max(
            pos2(
                pic.left() + q[0] * pic.width(),
                pic.top() + q[1] * pic.height(),
            ),
            pos2(
                pic.left() + q[2] * pic.width(),
                pic.top() + q[3] * pic.height(),
            ),
        );
        clip.rect_filled(qr, radius * pic.width(), *color);
    }
    p.rect_stroke(
        pic,
        3,
        Stroke::new(1.0, if on { ACCENT } else { BORDER }),
        StrokeKind::Outside,
    );
    p.text(
        pos2(rect.center().x, rect.top() + 8.0 + 150.0 + 12.0),
        egui::Align2::CENTER_CENTER,
        name,
        egui::FontId::proportional(FONT_SMALL),
        if on { Color32::WHITE } else { TEXT },
    );
    let (note, color) = if s.overflow > 0 {
        (format!("не влезло надписей: {}", s.overflow), BAD)
    } else {
        ("всё влезает".to_owned(), MUTED)
    };
    p.text(
        pos2(rect.center().x, rect.top() + 8.0 + 150.0 + 28.0),
        egui::Align2::CENTER_CENTER,
        note,
        egui::FontId::proportional(FONT_SMALL),
        color,
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_choice_skips_root_inner_and_button_text() {
        let src = "screen Main {\n    Column {\n        Text(\"А\")\n        Button {\n            Text(\"Б\")\n        }\n    }\n    Text(\"В\")\n}\n";
        let mut s = UiScreen::parse(src).unwrap();
        s.draw([1920.0, 1080.0]);
        let (mut sel, mut also) = (None, Vec::new());
        // Ctrl/Shift+щелчок по холсту — общий выбор редактора (раунд 10).
        let toggle = |sel: &mut Option<Vec<usize>>, also: &mut Vec<Vec<usize>>, p: Vec<usize>| {
            let mut list = chosen_list(sel, also);
            crate::editor::select::toggle(&mut list, p);
            set_chosen(sel, also, list);
        };
        toggle(&mut sel, &mut also, vec![1]);
        toggle(&mut sel, &mut also, vec![0, 0]);
        toggle(&mut sel, &mut also, vec![0, 1, 0]);
        assert_eq!(sel, Some(vec![1]));
        assert_eq!(also, [vec![0, 0], vec![0, 1, 0]]);
        let none = HashSet::new();
        let got: Vec<_> = chosen(&s, sel.as_deref(), &also, &none)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        // По порядку в файле; надпись кнопки не правится отдельно.
        assert_eq!(got, [vec![0, 0], vec![1]]);
        // Внутри выбранного столбца блок отдельно не считается.
        also.push(vec![0]);
        let got: Vec<_> = chosen(&s, sel.as_deref(), &also, &none)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(got, [vec![0], vec![1]]);
        let locked: HashSet<Vec<usize>> = [vec![0]].into_iter().collect();
        assert_eq!(chosen(&s, sel.as_deref(), &also, &locked).len(), 1);
        // Повторный щелчок убирает; главный уходит — его место занимает следующий.
        toggle(&mut sel, &mut also, vec![0, 0]);
        toggle(&mut sel, &mut also, vec![1]);
        assert_eq!(sel, Some(vec![0, 1, 0]));
        assert_eq!(also, [vec![0]]);
    }

    #[test]
    fn align_words_and_distances() {
        assert_eq!(align_word(Edge::Start, Edge::Center), "left");
        assert_eq!(align_word(Edge::End, Edge::End), "bottom_right");
        assert_eq!(align_word(Edge::Center, Edge::Start), "top");
        assert_eq!(align_word(Edge::Stretch, Edge::Center), "center");
        // `.align(right)` в столбце прижимает блок к правому краю столбца.
        let src = "screen Main {\n    Column {\n        Text(\"А\").align(right)\n        Text(\"Б\")\n    }\n    .width(600)\n}\n";
        let mut s = UiScreen::parse(src).unwrap();
        s.draw([1920.0, 1080.0]);
        let col = s.block_rect(&[0]).unwrap();
        let (a, b) = (
            s.block_rect(&[0, 0]).unwrap(),
            s.block_rect(&[0, 1]).unwrap(),
        );
        assert!((a[2] - col[2]).abs() < 1.0, "{a:?} {col:?}");
        assert!(b[2] < col[2] - 10.0, "{b:?} {col:?}");
        // Внутри родителя — четыре отрезка до его краёв.
        let inside = gaps([10.0, 20.0, 30.0, 40.0], [0.0, 0.0, 100.0, 100.0]);
        assert_eq!(inside.len(), 4);
        assert_eq!(inside[0], ([10.0, 30.0], [0.0, 30.0]));
        assert_eq!(inside[3], ([20.0, 40.0], [20.0, 100.0]));
        // Рядом справа — один отрезок по горизонтали на высоте общей части.
        let side = gaps([0.0, 0.0, 10.0, 10.0], [25.0, 4.0, 40.0, 20.0]);
        assert_eq!(side, [([10.0, 7.0], [25.0, 7.0])]);
        // Наискосок — и по горизонтали, и по вертикали.
        assert_eq!(
            gaps([0.0, 0.0, 10.0, 10.0], [20.0, 30.0, 40.0, 50.0]).len(),
            2
        );
    }

    #[test]
    fn look_is_copied_without_text_and_name() {
        let src = "screen Main {\n    Text(\"А\").id(first).color(#FF0000).font(30).color(#00FF00)\n        .hover { .opacity(0.5) }\n    Text(\"Б\").padding(4)\n}\n";
        let clip = look_of(src, 2, 5).unwrap();
        assert_eq!(clip.kind, "Text");
        assert_eq!(
            clip.mods,
            [
                ("font".to_owned(), "30".to_owned()),
                ("color".to_owned(), "#00FF00".to_owned())
            ]
        );
        assert_eq!(
            clip.states,
            [(
                "hover".to_owned(),
                vec![("opacity".to_owned(), "0.5".to_owned())]
            )]
        );
        let out = put_look(src, 4, 5, &clip).unwrap();
        let b_line = out
            .lines()
            .find(|l| l.contains("\"Б\""))
            .unwrap()
            .to_owned();
        assert!(b_line.contains(".padding(4)"), "{out}");
        assert!(out.matches(".font(30)").count() == 2, "{out}");
        assert!(out.matches(".opacity(0.5)").count() == 2, "{out}");
        assert_eq!(out.matches(".id(first)").count(), 1, "{out}");
        reyvec_ui::UiScreen::parse(&out).expect("файл читается");
    }

    /// Раунд 10: Ctrl+Alt+C у одного блока, Ctrl+Alt+V у другого — оформление
    /// переехало, текст и имя остались свои.
    #[test]
    fn look_moves_with_ctrl_alt_keys() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-look-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Text(\"Один\").id(one).color(#FF0000).font(30)\n    Text(\"Два\")\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text #one «Один»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        let file = dir.join("ui/a.rui");
        let read = || std::fs::read_to_string(&file).unwrap();
        let ctrl_alt = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
        let press = |bot: &mut Bot, e: egui::Event| {
            bot.frame(vec![egui::Event::ModifiersChanged(ctrl_alt), e]);
            bot.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
            bot.settle();
        };
        bot.select_ui("Text #one «Один»");
        press(&mut bot, egui::Event::Copy);
        bot.select_ui("Text «Два»");
        press(&mut bot, egui::Event::Paste(String::new()));
        let t = read();
        let two = t.lines().find(|l| l.contains("Два")).unwrap();
        assert!(
            // Файл открылся со старым `.font(30)` — редактор переписал его (Ст.6).
            two.contains(".color(#FF0000)") && two.contains(".text_size(30)"),
            "{t}"
        );
        assert!(!two.contains(".id("), "{t}");
        // Обычный Ctrl+V блоки не вставил.
        assert_eq!(t.matches("Text(").count(), 2, "{t}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Раунд 10: рамка мышью по пустому месту холста выбирает блоки внутри; с Ctrl —
    /// добавляет к выбранным.
    #[test]
    fn marquee_selects_blocks_inside() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-marquee-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Text(\"Один\").free(100, 100)\n    Text(\"Два\").free(300, 100)\n    Text(\"Три\").free(1500, 900)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Один»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        bot.settle();
        let rect_of = |bot: &Bot, p: &[usize]| {
            let open = bot.ui.ui_screens().open.as_ref().unwrap();
            let s = open.screen.as_ref().unwrap();
            let view = bot.ui.viewport().unwrap();
            let (r, ppp) = open.lens.virtual_view(view, open.ppp);
            let b = s.block_rect(p).unwrap();
            egui::Rect::from_min_max(
                pos2(r.min.x + b[0] / ppp, r.min.y + b[1] / ppp),
                pos2(r.min.x + b[2] / ppp, r.min.y + b[3] / ppp),
            )
        };
        let (one, two, three) = (
            rect_of(&bot, &[0]),
            rect_of(&bot, &[1]),
            rect_of(&bot, &[2]),
        );
        // От пустого места левее и выше «Один» до правого нижнего угла «Два».
        let from = one.min - vec2(8.0, 8.0);
        let to = two.max + vec2(8.0, 8.0);
        bot.drag(from, to);
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(chosen_list(&open.selected, &open.also), [vec![0], vec![1]]);
        // С Ctrl рамка вокруг «Три» добавляет его.
        bot.drag_with(
            three.min - vec2(8.0, 8.0),
            three.max + vec2(8.0, 8.0),
            egui::Modifiers::COMMAND,
        );
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(
            chosen_list(&open.selected, &open.also),
            [vec![0], vec![1], vec![2]]
        );
        // Без Ctrl — заново: только «Три».
        bot.drag(three.min - vec2(8.0, 8.0), three.max + vec2(8.0, 8.0));
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(chosen_list(&open.selected, &open.also), [vec![2]]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn shift_click(bot: &mut crate::editor::mouse_build::Bot, title: &str) {
        mod_click(bot, title, egui::Modifiers::SHIFT);
    }

    fn ctrl_click(bot: &mut crate::editor::mouse_build::Bot, title: &str) {
        mod_click(bot, title, egui::Modifiers::COMMAND);
    }

    fn mod_click(bot: &mut crate::editor::mouse_build::Bot, title: &str, mods: egui::Modifiers) {
        let at = bot
            .widgets
            .iter()
            .find(|w| w.label == title)
            .unwrap_or_else(|| panic!("в дереве нет «{title}»"))
            .rect
            .center();
        let shift = egui::Event::ModifiersChanged(mods);
        bot.frame(vec![shift.clone(), egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            bot.frame(vec![
                shift.clone(),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: mods,
                },
            ]);
        }
        bot.frame(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        bot.settle();
    }

    fn key(bot: &mut crate::editor::mouse_build::Bot, key: egui::Key, modifiers: egui::Modifiers) {
        bot.frame(vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        bot.settle();
    }

    /// КМ.5: правый щелчок по блоку на холсте выбирает его и открывает меню; «Удалить»
    /// убирает блок из файла.
    #[test]
    fn canvas_block_menu_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-canvas-menu-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let a = dir.join("ui/a.rui");
        std::fs::write(
            &a,
            "screen Main {\n    Column {\n        Text(\"Один\")\n        Text(\"Два\")\n    }\n    .size(600, 300)\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Два»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        let at = {
            let open = bot.ui.ui_screens().open.as_ref().unwrap();
            let s = open.screen.as_ref().unwrap();
            let view = bot.ui.viewport().unwrap();
            let (r, ppp) = open.lens.virtual_view(view, open.ppp);
            let b = s.block_rect(&[0, 1]).unwrap();
            pos2(
                r.min.x + (b[0] + b[2]) / 2.0 / ppp,
                r.min.y + (b[1] + b[3]) / 2.0 / ppp,
            )
        };
        bot.right_click_at(at);
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(open.selected.as_deref(), Some(&[0, 1][..]), "выбран «Два»");
        assert!(!bot.all_starting("Копия рядом").is_empty());
        bot.click("Удалить");
        bot.settle();
        let t = std::fs::read_to_string(&a).unwrap();
        assert!(!t.contains("Два") && t.contains("Один"), "{t}");
        // «Новый слой» (проверка Г.3): прямо из меню холста, как «+ Слой» на панели.
        bot.right_click_at(at);
        bot.click("Новый слой");
        bot.settle();
        let t = std::fs::read_to_string(&a).unwrap();
        assert!(t.contains("Layer(\"Слой 1\")"), "{t}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Свободные блоки мышью (круг 6, Роман 2026-12-06): «Положение → Свободно» оставляет
    /// блок на месте; тащится он куда угодно; с Ctrl ложится в контейнер под мышью и
    /// остаётся на том же месте экрана; «По раскладке» — обратно в столбец.
    #[test]
    fn free_blocks_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-free-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let a = dir.join("ui/a.rui");
        std::fs::write(
            &a,
            "screen Main {\n    Row {\n        Column {\n            Text(\"Один\")\n            Text(\"Метка\")\n        }\n        .size(600, 300)\n        Column {\n            Text(\"Два\")\n        }\n        .size(600, 300)\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Метка»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        let read = || std::fs::read_to_string(&a).unwrap();
        let free_of = |t: &str| -> [f32; 2] {
            let i = t.find(".free(").expect("есть .free");
            let rest = &t[i + 6..];
            let inner = &rest[..rest.find(')').unwrap()];
            let v: Vec<f32> = inner
                .split(',')
                .map(|x| x.trim().parse().unwrap())
                .collect();
            [v[0], v[1]]
        };
        bot.select_ui("Text «Метка»");
        let rect_of = |bot: &Bot, p: &[usize]| {
            let open = bot.ui.ui_screens().open.as_ref().unwrap();
            let s = open.screen.as_ref().unwrap();
            let view = bot.ui.viewport().unwrap();
            let (r, ppp) = open.lens.virtual_view(view, open.ppp);
            let b = s.block_rect(p).unwrap();
            egui::Rect::from_min_max(
                pos2(r.min.x + b[0] / ppp, r.min.y + b[1] / ppp),
                pos2(r.min.x + b[2] / ppp, r.min.y + b[3] / ppp),
            )
        };
        let before = rect_of(&bot, &[0, 0, 1]);
        bot.choose("По раскладке", "Свободно");
        let t = read();
        assert!(t.contains(".free("), "{t}");
        // Блок остался, где стоял.
        let now = rect_of(&bot, &[0, 0, 1]);
        assert!(
            (now.min - before.min).length() < 1.0,
            "{before:?} → {now:?}"
        );
        // Тащим вправо и вниз — блок едет, раскладка столбца не меняется.
        let start = free_of(&t);
        let k = {
            let open = bot.ui.ui_screens().open.as_ref().unwrap();
            points_per_px(open.screen.as_ref().unwrap()) * open.ppp
        };
        bot.drag(now.center(), now.center() + vec2(50.0, 30.0));
        let t = read();
        let moved = free_of(&t);
        assert!(
            (moved[0] - start[0] - 50.0 * k).abs() <= 1.0,
            "{start:?} → {moved:?} k {k}"
        );
        assert!(
            (moved[1] - start[1] - 30.0 * k).abs() <= 1.0,
            "{start:?} → {moved:?}"
        );
        // С Ctrl — во второй столбец, на том же месте экрана.
        let before = rect_of(&bot, &[0, 0, 1]);
        let into = rect_of(&bot, &[0, 1]).center();
        bot.drag_with(before.center(), into, egui::Modifiers::COMMAND);
        let t = read();
        let second = t.find("Text(\"Два\")").unwrap();
        let label = t.find("Text(\"Метка\")").unwrap();
        assert!(label > second, "Метка во втором столбце: {t}");
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        let s = open.screen.as_ref().unwrap();
        let path = (0..2)
            .flat_map(|i| (0..3).map(move |j| vec![0, i, j]))
            .find(|p| s.element(p).is_some_and(|e| e.placement.free.is_some()))
            .expect("свободный блок");
        assert_eq!(path[1], 1);
        let after = rect_of(&bot, &path);
        let want = before.min + (into - before.center());
        assert!((after.min - want).length() < 2.0, "{want:?} → {after:?}");
        // «По раскладке» — без .free.
        bot.select_ui("Text «Метка»");
        bot.choose("Свободно", "По раскладке");
        assert!(!read().contains(".free("), "{}", read());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// И.13и мышкой: Shift-выбор в дереве, выравнивание обоих, копия в другой файл
    /// (Ctrl+C, Ctrl+V), удаление обоих одним шагом и отмена.
    #[test]
    fn many_blocks_align_copy_and_paste_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-canvas-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let a = dir.join("ui/a.rui");
        let b = dir.join("ui/b.rui");
        std::fs::write(
            &a,
            "screen Main {\n    Column {\n        Text(\"Один\")\n        Text(\"Два\")\n        Text(\"Три\")\n    }\n    .width(600)\n}\n",
        )
        .unwrap();
        std::fs::write(
            &b,
            "screen Other {\n    Column {\n        Text(\"Чужой\")\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Text «Один»").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        bot.select_ui("Text «Один»");
        // Раунд 10: Shift в дереве — подряд (как в проводнике), щёлкнутый — главный.
        shift_click(&mut bot, "Text «Три»");
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(open.selected, Some(vec![0, 2]));
        assert_eq!(open.also, [vec![0, 0], vec![0, 1]]);
        // Ctrl — по одному.
        bot.select_ui("Text «Один»");
        ctrl_click(&mut bot, "Text «Три»");
        let open = bot.ui.ui_screens().open.as_ref().unwrap();
        assert_eq!(open.selected, Some(vec![0, 0]));
        assert_eq!(open.also, [vec![0, 2]]);
        bot.click("Выровнять вправо");
        let after = read(&a);
        assert_eq!(after.matches(".align(right)").count(), 2, "{after}");
        assert!(!after.contains("Text(\"Два\")\n        .align"), "{after}");
        // Ctrl+C — в буфере оба блока.
        bot.frame(vec![egui::Event::Copy]);
        bot.settle();
        assert_eq!(bot.ui.ui_screens().clip.len(), 2);
        // Другой файл: вставка в его столбец.
        bot.click("Открыть");
        bot.click("b.rui");
        bot.settle();
        bot.select_ui("Column");
        let clip = bot.ui.ui_screens().clip.join("\n");
        bot.frame(vec![egui::Event::Paste(clip)]);
        bot.settle();
        let pasted = read(&b);
        assert!(pasted.contains("Text(\"Один\")"), "{pasted}");
        assert!(pasted.contains("Text(\"Три\")"), "{pasted}");
        assert!(pasted.contains("Text(\"Чужой\")"), "{pasted}");
        // Не блоки — не вставляются, файл цел.
        bot.frame(vec![egui::Event::Paste("просто слова {".into())]);
        bot.settle();
        assert_eq!(read(&b), pasted);
        // Обратно в первый файл: Delete убирает оба выбранных одним шагом.
        bot.click("Открыть");
        bot.click("a.rui · открыт");
        bot.settle();
        bot.select_ui("Text «Один»");
        ctrl_click(&mut bot, "Text «Три»");
        key(&mut bot, egui::Key::Delete, egui::Modifiers::NONE);
        let gone = read(&a);
        assert!(!gone.contains("Один") && !gone.contains("Три"), "{gone}");
        assert!(gone.contains("Два"), "{gone}");
        key(&mut bot, egui::Key::Z, egui::Modifiers::COMMAND);
        assert_eq!(read(&a), after);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// «Все размеры окна»: снимок в каждом размере, щелчок по плитке — смотреть в нём.
    #[test]
    fn all_window_sizes_with_the_mouse() {
        use crate::editor::mouse_build::Bot;
        let dir = std::env::temp_dir().join(format!("reyvec-sizes-bot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("ui")).unwrap();
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::write(
            dir.join("ui/a.rui"),
            "screen Main {\n    Row {\n        Text(\"Надпись\")\n        Rect().size(300, 60).background(#3A3F4A)\n    }\n}\n",
        )
        .unwrap();
        let scene = dir.join("scenes/empty.ron");
        let text = "(format: \"reyvec-scene\", version: 1, nodes: [])".to_owned();
        std::fs::write(&scene, &text).unwrap();
        let mut bot = Bot::new(&dir, scene, text);
        bot.click("Интерфейс");
        if bot.all("Row").is_empty() {
            bot.click("Открыть");
            bot.click("a.rui");
        }
        bot.click("Настройки просмотра");
        bot.click("Все размеры…");
        bot.settle();
        bot.find("Все размеры окна");
        let (_, shots) = bot.ui.ui_screens().sizes.as_ref().expect("снимки");
        assert_eq!(shots.len(), FRAMES.len() - 1);
        assert!(shots.iter().all(|s| !s.quads.is_empty()));
        bot.click("Телефон стоя — 1080×2340");
        assert_eq!(bot.ui.ui_screens().frame, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
