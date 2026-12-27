//! Готовые детали логики карточками (Л.2): кнопка, дверь, таймер, платформа по пути,
//! контрольная точка, точка появления, счётчик-замок, зона.
//!
//! Каждая деталь — одно поле предмета в файле сцены (`button`, `door`…). Карточка
//! показывает его числа; правка пишет поле целиком (`Change::Field`), «×» убирает.

use egui::{RichText, Ui, vec2};
use reyvec_scene::{
    ButtonDesc, ButtonMode, CheckpointDesc, CounterDesc, DoorDesc, ExitDesc, NodeDesc, PathDesc,
    TimerDesc, ZoneDesc,
};

use crate::editor::doc::{Change, Edit};
use crate::editor::ron_edit::{num, pair, string};
use crate::editor::theme::*;
use crate::editor::ui::{Action, FieldEdit, card, num_field, prop};

/// Вид детали.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Piece {
    Button,
    Door,
    Timer,
    Path,
    Checkpoint,
    Start,
    Counter,
    Zone,
    Talk,
    Exit,
}

impl Piece {
    pub(crate) const ALL: [Piece; 10] = [
        Piece::Button,
        Piece::Door,
        Piece::Timer,
        Piece::Path,
        Piece::Checkpoint,
        Piece::Start,
        Piece::Counter,
        Piece::Zone,
        Piece::Talk,
        Piece::Exit,
    ];

    /// Поле в файле сцены.
    pub(crate) fn field(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Door => "door",
            Self::Timer => "timer",
            Self::Path => "path",
            Self::Checkpoint => "checkpoint",
            Self::Start => "start",
            Self::Counter => "counter",
            Self::Zone => "zone",
            Self::Talk => "talk",
            Self::Exit => "exit",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Button => "Кнопка",
            Self::Door => "Дверь",
            Self::Timer => "Таймер",
            Self::Path => "Платформа по пути",
            Self::Checkpoint => "Контрольная точка",
            Self::Start => "Точка появления",
            Self::Counter => "Счётчик-замок",
            Self::Zone => "Зона",
            Self::Talk => "Разговор",
            Self::Exit => "Выход на уровень",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Button => {
                "Плита нажата, пока на ней герой или тело; переключатель щёлкает от удара. Сигналы: нажата, отпущена"
            }
            Self::Door => {
                "Открытая сдвигается на «сдвиг» за «время». Провода: открыть, закрыть, переключить"
            }
            Self::Timer => "Сигнал «таймер» каждые N секунд",
            Self::Path => {
                "Едет по точкам (сдвиги от своего места). Провода: поехать, встать. Сигнал: доехала"
            }
            Self::Checkpoint => "Герой коснулся — после гибели появится здесь. Сигнал: достигнута",
            Self::Start => "Герой начинает сцену здесь, стоя на месте предмета. Одна на сцену",
            Self::Counter => {
                "Провода «плюс один» и «минус один»; набралось сколько нужно — сигнал «открыт»"
            }
            Self::Zone => {
                "Невидимый прямоугольник: сигналы «вошёл» и «вышел», ветер, другая тяжесть, магнит"
            }
            Self::Talk => {
                "Герой рядом нажал E — начинается диалог из «Сюжета». Провод «заговорить» начинает его сам: вошёл в зону — NPC заговорил"
            }
            Self::Exit => {
                "Герой вошёл в прямоугольник — игра открывает другой уровень, герой появляется у предмета «точка». Провод «перейти» отправляет туда без касания"
            }
        }
    }

    /// Есть ли деталь у предмета.
    pub(crate) fn on(self, n: &NodeDesc) -> bool {
        match self {
            Self::Button => n.button.is_some(),
            Self::Door => n.door.is_some(),
            Self::Timer => n.timer.is_some(),
            Self::Path => n.path.is_some(),
            Self::Checkpoint => n.checkpoint.is_some(),
            Self::Start => n.start,
            Self::Counter => n.counter.is_some(),
            Self::Zone => n.zone.is_some(),
            Self::Talk => n.talk.is_some(),
            Self::Exit => n.exit.is_some(),
        }
    }

    /// Почему деталь нельзя добавить этому предмету (те же правила, что проверяет движок).
    pub(crate) fn blocked(self, n: &NodeDesc) -> Option<&'static str> {
        let moves = n.body.is_some()
            || n.spin != 0.0
            || n.swing.is_some()
            || n.bob.is_some()
            || n.player.is_some()
            || n.dummy.is_some();
        match self {
            Self::Button | Self::Door if moves || n.path.is_some() => {
                Some("Только у неподвижного предмета: без тела, движения, пути, героя и манекена")
            }
            Self::Button if n.door.is_some() => Some("Кнопка и дверь — у разных предметов"),
            Self::Door if n.button.is_some() => Some("Кнопка и дверь — у разных предметов"),
            Self::Path if moves => Some("Только у предмета без тела, движения, героя и манекена"),
            Self::Path if n.button.is_some() || n.door.is_some() => {
                Some("У кнопки и двери пути не бывает: они стоят на месте")
            }
            _ => None,
        }
    }

    /// Текст новой детали для файла.
    pub(crate) fn fresh(self) -> String {
        match self {
            Self::Button => button_text(&ButtonDesc::default()),
            Self::Door => door_text(&DoorDesc::default()),
            Self::Timer => timer_text(&TimerDesc { every: 1.0 }),
            Self::Path => path_text(&PathDesc {
                points: vec![(0.0, 0.0), (2.0, 0.0)],
                speed: 1.0,
                wait: 0.5,
                looped: false,
                run: true,
                stops: vec![],
            }),
            Self::Checkpoint => checkpoint_text(&CheckpointDesc::default()),
            Self::Start => "true".into(),
            Self::Counter => counter_text(&CounterDesc { need: 2, count: 0 }),
            Self::Zone => zone_text(&ZoneDesc::default()),
            // Имя диалога подставляет «+ Деталь» (первый диалог сюжета).
            Self::Talk => string(""),
            // Уровень подставляет «+ Деталь» (первый другой уровень проекта); пустой
            // уровень игра не примет.
            Self::Exit => exit_text(&ExitDesc {
                to: "scenes/next.rscene".into(),
                ..ExitDesc::default()
            }),
        }
    }
}

pub(crate) fn button_text(b: &ButtonDesc) -> String {
    let mode = b.mode.name();
    format!("(size: {}, mode: {mode})", pair([b.size.0, b.size.1]))
}

pub(crate) fn door_text(d: &DoorDesc) -> String {
    // Запертая дверь (Дм.4): замок сохраняется при правке хода двери.
    let lock = if d.needs_key { ", needs_key: true" } else { "" };
    format!(
        "(by: {}, time: {}, open: {}{lock})",
        pair([d.by.0, d.by.1]),
        num(d.time),
        d.open
    )
}

pub(crate) fn timer_text(t: &TimerDesc) -> String {
    format!("(every: {})", num(t.every))
}

pub(crate) fn path_text(p: &PathDesc) -> String {
    let pts: Vec<String> = p.points.iter().map(|q| pair([q.0, q.1])).collect();
    // Паузы — только для оставшихся точек и без нулей в хвосте (точки могли убрать).
    let mut stops: Vec<f64> = p.stops.iter().take(p.points.len()).copied().collect();
    while stops.last() == Some(&0.0) {
        stops.pop();
    }
    let stops = if stops.is_empty() {
        String::new()
    } else {
        let s: Vec<String> = stops.iter().map(|v| num(*v)).collect();
        format!(", stops: [{}]", s.join(", "))
    };
    format!(
        "(points: [{}], speed: {}, wait: {}, looped: {}, run: {}{stops})",
        pts.join(", "),
        num(p.speed),
        num(p.wait),
        p.looped,
        p.run
    )
}

pub(crate) fn checkpoint_text(c: &CheckpointDesc) -> String {
    format!("(size: {})", pair([c.size.0, c.size.1]))
}

pub(crate) fn exit_text(x: &ExitDesc) -> String {
    format!(
        "(to: {}, point: {}, size: {}{})",
        string(&x.to),
        string(&x.point),
        pair([x.size.0, x.size.1]),
        if x.finish { ", finish: true" } else { "" }
    )
}

pub(crate) fn counter_text(c: &CounterDesc) -> String {
    format!("(need: {}, count: {})", c.need, c.count)
}

pub(crate) fn zone_text(z: &ZoneDesc) -> String {
    // Акустика зоны (Зф.2) пишется, только если она есть: правка ветра её не теряет.
    let sound = z
        .acoustics
        .as_ref()
        .map(|a| format!(", acoustics: {}", a.text()))
        .unwrap_or_default();
    format!(
        "(size: {}, wind: {}, gravity: {}, magnet: {}{sound})",
        pair([z.size.0, z.size.1]),
        pair([z.wind.0, z.wind.1]),
        num(z.gravity),
        num(z.magnet)
    )
}

/// Уровни проекта (пути от папки проекта, как их пишет `exit: (to: …)`) и имена
/// предметов уровня, куда ведёт выход выбранного предмета.
#[derive(Clone, Debug, Default)]
pub(crate) struct Levels {
    pub(crate) list: Vec<String>,
    pub(crate) points: Vec<String>,
}

/// Строит правки полей одной детали.
struct Form<'a> {
    editing: bool,
    /// Диалоги сюжета проекта (для «Разговора»).
    dialogs: &'a [String],
    /// Уровни проекта и предметы уровня, куда ведёт выход (для «Выхода»).
    levels: &'a Levels,
    actions: &'a mut Vec<Action>,
    /// Путь предмета в сцене (для «Записать мышью»).
    node_path: Option<Vec<usize>>,
    /// Новый текст поля и готова ли правка.
    out: Option<(String, bool)>,
}

impl Form<'_> {
    /// Число: новое значение (уже в пределах) и готово ли оно.
    fn number(
        &mut self,
        ui: &mut Ui,
        v: f64,
        speed: f64,
        min: f64,
        suffix: &str,
    ) -> Option<(f64, bool)> {
        match num_field(ui, v, speed, None, suffix, self.editing) {
            Some(FieldEdit::Value(x, commit)) => Some((x.max(min), commit)),
            Some(FieldEdit::End) => {
                self.actions.push(Action::EndEdit);
                None
            }
            None => None,
        }
    }

    /// Пара чисел в одной строке сетки.
    fn pair(&mut self, ui: &mut Ui, v: (f64, f64), min: f64) -> Option<((f64, f64), bool)> {
        let mut out = None;
        ui.horizontal(|ui| {
            if let Some((x, c)) = self.number(ui, v.0, 0.01, min, "") {
                out = Some(((x, v.1), c));
            }
            if let Some((y, c)) = self.number(ui, v.1, 0.01, min, "") {
                out = Some(((v.0, y), c));
            }
        });
        out
    }

    fn flag(&mut self, ui: &mut Ui, v: bool, text: &str, hint: &str) -> Option<bool> {
        let mut x = v;
        ui.add_enabled(self.editing, egui::Checkbox::new(&mut x, text))
            .on_hover_text(hint)
            .changed()
            .then_some(x)
    }

    fn set(&mut self, text: String, commit: bool) {
        self.out = Some((text, commit));
    }
}

const NO_MIN: f64 = f64::NEG_INFINITY;

/// Карточки деталей предмета и «+ Деталь».
pub(crate) fn pieces_cards(
    ui: &mut Ui,
    path: &[usize],
    node: &NodeDesc,
    editing: bool,
    dialogs: &[String],
    levels: &Levels,
    actions: &mut Vec<Action>,
) {
    let field = |field: &'static str, value: Option<String>, commit: bool| Action::Edit {
        edit: Edit {
            path: path.to_vec(),
            change: Change::Field { field, value },
        },
        commit,
    };
    let top = path.len() == 1;
    for piece in Piece::ALL.into_iter().filter(|p| p.on(node)) {
        let mut f = Form {
            editing,
            dialogs,
            levels,
            actions: &mut *actions,
            node_path: Some(path.to_vec()),
            out: None,
        };
        let mut remove = false;
        card(ui, piece.title(), |ui| {
            ui.label(RichText::new(piece.hint()).small().color(MUTED));
            ui.add_space(GAP_S);
            egui::Grid::new(("logic-piece", piece.field()))
                .num_columns(2)
                .spacing(vec2(6.0, 6.0))
                .show(ui, |ui| piece_fields(ui, piece, node, &mut f));
            ui.add_space(GAP_S);
            if ui
                .add_enabled(editing, crate::editor::widgets::mini("Убрать деталь"))
                .clicked()
            {
                remove = true;
            }
        });
        let out = f.out.take();
        if ui.ctx().will_discard() {
            continue;
        }
        if remove {
            actions.push(field(piece.field(), None, true));
        } else if let Some((text, commit)) = out {
            actions.push(field(piece.field(), Some(text), commit));
        }
    }
    let free: Vec<Piece> = Piece::ALL
        .into_iter()
        .filter(|p| !p.on(node))
        .filter(|p| top || !matches!(p, Piece::Start))
        .collect();
    if free.is_empty() {
        return;
    }
    let mut add = None;
    ui.add_enabled_ui(editing, |ui| {
        ui.menu_button("+ Деталь", |ui| {
            for p in &free {
                let why = p
                    .blocked(node)
                    .or_else(|| {
                        (*p == Piece::Talk && dialogs.is_empty()).then_some(
                            "В проекте нет диалогов: их пишут во вкладке «Сюжет» (папка story/)",
                        )
                    })
                    .or_else(|| {
                        (*p == Piece::Exit && levels.list.is_empty())
                            .then_some("В проекте нет других уровней (файлов .rscene)")
                    });
                let r = ui.add_enabled(why.is_none(), egui::Button::new(p.title()));
                let r = match why {
                    Some(w) => r.on_disabled_hover_text(w),
                    None => r.on_hover_text(p.hint()),
                };
                if r.clicked() {
                    add = Some(*p);
                }
            }
        });
    });
    if let Some(p) = add
        && !ui.ctx().will_discard()
    {
        let text = match (p, dialogs.first(), levels.list.first()) {
            (Piece::Talk, Some(d), _) => string(d),
            (Piece::Exit, _, Some(l)) => exit_text(&ExitDesc {
                to: l.clone(),
                ..ExitDesc::default()
            }),
            _ => p.fresh(),
        };
        actions.push(field(p.field(), Some(text), true));
    }
}

/// Поля одной детали строками сетки.
fn piece_fields(ui: &mut Ui, piece: Piece, node: &NodeDesc, f: &mut Form) {
    match piece {
        Piece::Button => {
            let Some(b) = node.button else { return };
            prop(ui, "Вид");
            ui.horizontal(|ui| {
                for (mode, name) in [
                    (ButtonMode::Plate, "плита"),
                    (ButtonMode::Switch, "переключатель"),
                    (ButtonMode::Push, "нажатие"),
                ] {
                    if ui
                        .add_enabled(f.editing, egui::RadioButton::new(b.mode == mode, name))
                        .clicked()
                        && b.mode != mode
                    {
                        f.set(button_text(&ButtonDesc { mode, ..b }), true);
                    }
                }
            });
            ui.end_row();
            prop(ui, "Размер");
            if let Some((size, c)) = f.pair(ui, b.size, 0.01) {
                f.set(button_text(&ButtonDesc { size, ..b }), c);
            }
            ui.end_row();
        }
        Piece::Door => {
            let Some(d) = node.door else { return };
            prop(ui, "Сдвиг");
            if let Some((by, c)) = f.pair(ui, d.by, NO_MIN) {
                f.set(door_text(&DoorDesc { by, ..d }), c);
            }
            ui.end_row();
            prop(ui, "Время");
            if let Some((time, c)) = f.number(ui, d.time, 0.01, 0.01, " с") {
                f.set(door_text(&DoorDesc { time, ..d }), c);
            }
            ui.end_row();
            prop(ui, "");
            if let Some(open) = f.flag(
                ui,
                d.open,
                "открыта с начала",
                "В начале игры дверь уже сдвинута",
            ) {
                f.set(door_text(&DoorDesc { open, ..d }), true);
            }
            ui.end_row();
        }
        Piece::Timer => {
            let Some(t) = node.timer else { return };
            prop(ui, "Каждые");
            if let Some((every, c)) = f.number(ui, t.every, 0.01, 0.05, " с") {
                f.set(timer_text(&TimerDesc { every }), c);
            }
            ui.end_row();
        }
        Piece::Path => {
            let Some(p) = &node.path else { return };
            for (i, q) in p.points.iter().enumerate() {
                prop(ui, &format!("Точка {}", i + 1));
                ui.horizontal(|ui| {
                    if let Some((v, c)) = f.pair(ui, *q, NO_MIN) {
                        let mut n = p.clone();
                        n.points[i] = v;
                        f.set(path_text(&n), c);
                    }
                    if p.points.len() > 2
                        && crate::editor::widgets::cross(ui, f.editing, "Убрать точку").clicked()
                    {
                        let mut n = p.clone();
                        n.points.remove(i);
                        f.set(path_text(&n), true);
                    }
                });
                ui.end_row();
            }
            prop(ui, "");
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(f.editing, crate::editor::widgets::mini("+ точка"))
                    .on_hover_text("Ещё точка на метр правее последней")
                    .clicked()
                {
                    let mut n = p.clone();
                    let last = n.points.last().copied().unwrap_or_default();
                    n.points.push((last.0 + 1.0, last.1));
                    f.set(path_text(&n), true);
                }
                if ui
                    .add_enabled(f.editing, crate::editor::widgets::mini("Записать мышью"))
                    .on_hover_text(
                        "Провести предмет мышью в сцене: точки и скорость возьмутся из записи",
                    )
                    .clicked()
                    && let Some(at) = f.node_path.clone()
                {
                    f.actions.push(Action::RecordPath(at));
                }
            });
            ui.end_row();
            prop(ui, "Скорость");
            if let Some((speed, c)) = f.number(ui, p.speed, 0.01, 0.01, " м/с") {
                f.set(path_text(&PathDesc { speed, ..p.clone() }), c);
            }
            ui.end_row();
            prop(ui, "Стоит");
            if let Some((wait, c)) = f.number(ui, p.wait, 0.01, 0.0, " с") {
                f.set(path_text(&PathDesc { wait, ..p.clone() }), c);
            }
            ui.end_row();
            let paused: Vec<String> = p
                .stops
                .iter()
                .enumerate()
                .filter(|(_, s)| **s > 0.0)
                .map(|(i, s)| format!("на точке {} — {} с", i + 1, num(*s)))
                .collect();
            if !paused.is_empty() {
                prop(ui, "Паузы");
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(paused.join(", ")).color(TEXT_DIM));
                    if ui
                        .add_enabled(f.editing, crate::editor::widgets::mini("Убрать"))
                        .on_hover_text("Не стоять на отдельных точках, только «Стоит» на каждой")
                        .clicked()
                    {
                        f.set(
                            path_text(&PathDesc {
                                stops: vec![],
                                ..p.clone()
                            }),
                            true,
                        );
                    }
                });
                ui.end_row();
            }
            prop(ui, "");
            ui.horizontal(|ui| {
                if let Some(looped) = f.flag(
                    ui,
                    p.looped,
                    "по кругу",
                    "После последней точки едет к первой, иначе обратно",
                ) {
                    f.set(
                        path_text(&PathDesc {
                            looped,
                            ..p.clone()
                        }),
                        true,
                    );
                }
                if let Some(run) = f.flag(
                    ui,
                    p.run,
                    "едет с начала",
                    "Выключено — ждёт провода «поехать»",
                ) {
                    f.set(path_text(&PathDesc { run, ..p.clone() }), true);
                }
            });
            ui.end_row();
        }
        Piece::Checkpoint => {
            let Some(cp) = node.checkpoint else { return };
            prop(ui, "Размер");
            if let Some((size, c)) = f.pair(ui, cp.size, 0.01) {
                f.set(checkpoint_text(&CheckpointDesc { size }), c);
            }
            ui.end_row();
        }
        Piece::Start => {
            prop(ui, "");
            ui.label(RichText::new("Герой появится ногами на месте предмета").color(TEXT_DIM));
            ui.end_row();
        }
        Piece::Counter => {
            let Some(cn) = node.counter else { return };
            prop(ui, "Нужно");
            if let Some((need, c)) = f.number(ui, f64::from(cn.need), 0.05, 1.0, "") {
                let need = need.round() as u32;
                f.set(counter_text(&CounterDesc { need, ..cn }), c);
            }
            ui.end_row();
            prop(ui, "С начала");
            if let Some((count, c)) = f.number(ui, f64::from(cn.count), 0.05, 0.0, "") {
                let count = count.round() as u32;
                f.set(counter_text(&CounterDesc { count, ..cn }), c);
            }
            ui.end_row();
        }
        Piece::Talk => {
            let Some(t) = &node.talk else { return };
            prop(ui, "Диалог");
            ui.add_enabled_ui(f.editing, |ui| {
                crate::editor::widgets::combo("logic-talk")
                    .selected_text(t.as_str())
                    .width(170.0)
                    .show_ui(ui, |ui| {
                        for d in f.dialogs {
                            if ui.selectable_label(d == t, d).clicked() && d != t {
                                f.set(string(d), true);
                            }
                        }
                    });
            });
            ui.end_row();
            if !f.dialogs.contains(t) {
                prop(ui, "");
                ui.label(
                    RichText::new(format!("Диалога «{t}» нет в сюжете: игра не примет сцену"))
                        .small()
                        .color(BAD),
                );
                ui.end_row();
            }
        }
        Piece::Exit => {
            let Some(x) = &node.exit else { return };
            prop(ui, "Уровень");
            ui.add_enabled_ui(f.editing, |ui| {
                crate::editor::widgets::combo("logic-exit-to")
                    .selected_text(x.to.as_str())
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for l in &f.levels.list {
                            if ui.selectable_label(*l == x.to, l).clicked() && *l != x.to {
                                f.set(
                                    exit_text(&ExitDesc {
                                        to: l.clone(),
                                        ..x.clone()
                                    }),
                                    true,
                                );
                            }
                        }
                    });
            });
            ui.end_row();
            if !f.levels.list.contains(&x.to) {
                prop(ui, "");
                ui.label(
                    RichText::new(format!("Уровня {} нет в проекте", x.to))
                        .small()
                        .color(BAD),
                );
                ui.end_row();
            }
            prop(ui, "Точка");
            ui.add_enabled_ui(f.editing, |ui| {
                let shown = if x.point.is_empty() {
                    "начало уровня"
                } else {
                    x.point.as_str()
                };
                crate::editor::widgets::combo("logic-exit-point")
                    .selected_text(shown)
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(x.point.is_empty(), "начало уровня")
                            .clicked()
                            && !x.point.is_empty()
                        {
                            f.set(
                                exit_text(&ExitDesc {
                                    point: String::new(),
                                    ..x.clone()
                                }),
                                true,
                            );
                        }
                        for n in &f.levels.points {
                            if ui.selectable_label(*n == x.point, n).clicked() && *n != x.point {
                                f.set(
                                    exit_text(&ExitDesc {
                                        point: n.clone(),
                                        ..x.clone()
                                    }),
                                    true,
                                );
                            }
                        }
                    });
            })
            .response
            .on_hover_text("У какого предмета того уровня появится герой");
            ui.end_row();
            if !x.point.is_empty() && !f.levels.points.contains(&x.point) {
                prop(ui, "");
                ui.label(
                    RichText::new(format!("На том уровне нет предмета «{}»", x.point))
                        .small()
                        .color(WARN),
                );
                ui.end_row();
            }
            prop(ui, "Размер");
            if let Some((size, c)) = f.pair(ui, x.size, 0.01) {
                f.set(exit_text(&ExitDesc { size, ..x.clone() }), c);
            }
            ui.end_row();
        }
        Piece::Zone => {
            let Some(z) = node.zone.clone() else { return };
            prop(ui, "Размер");
            if let Some((size, c)) = f.pair(ui, z.size, 0.01) {
                f.set(zone_text(&ZoneDesc { size, ..z.clone() }), c);
            }
            ui.end_row();
            prop(ui, "Ветер");
            if let Some((wind, c)) = f.pair(ui, z.wind, NO_MIN) {
                f.set(zone_text(&ZoneDesc { wind, ..z.clone() }), c);
            }
            ui.end_row();
            prop(ui, "Тяжесть");
            if let Some((gravity, c)) = f.number(ui, z.gravity, 0.01, NO_MIN, " ×") {
                f.set(
                    zone_text(&ZoneDesc {
                        gravity,
                        ..z.clone()
                    }),
                    c,
                );
            }
            ui.end_row();
            prop(ui, "Магнит");
            if let Some((magnet, c)) = f.number(ui, z.magnet, 0.01, 0.0, "") {
                f.set(
                    zone_text(&ZoneDesc {
                        magnet,
                        ..z.clone()
                    }),
                    c,
                );
            }
            ui.end_row();
            // Зф.4: пока голова героя в зоне, звуки звучат так.
            prop(ui, "Акустика");
            use crate::editor::acoustics_ui::{Picked, field};
            match field(
                ui,
                "зона",
                z.acoustics.as_ref(),
                Some("как у уровня"),
                f.editing,
            ) {
                Some(Picked::Set(a, c)) => f.set(
                    zone_text(&ZoneDesc {
                        acoustics: Some(a),
                        ..z.clone()
                    }),
                    c,
                ),
                Some(Picked::Clear) => f.set(
                    zone_text(&ZoneDesc {
                        acoustics: None,
                        ..z.clone()
                    }),
                    true,
                ),
                None => {}
            }
            ui.end_row();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_scene::SceneFile;

    /// Каждая новая деталь записывается так, что файл сцены её читает.
    #[test]
    fn fresh_pieces_parse_in_scene_file() {
        let fields: Vec<String> = Piece::ALL
            .iter()
            .map(|p| format!("{}: {}", p.field(), p.fresh()))
            .collect();
        for (p, f) in Piece::ALL.iter().zip(&fields) {
            let text =
                format!("(format: \"reyvec-scene\", version: 1, nodes: [(name: \"деталь\", {f})])");
            let file =
                SceneFile::parse(&text).unwrap_or_else(|e| panic!("{}: {e:?}\n{text}", p.title()));
            assert!(p.on(&file.nodes[0]), "{}", p.title());
        }
        let node = |f: &str| {
            let text =
                format!("(format: \"reyvec-scene\", version: 1, nodes: [(name: \"д\", {f})])");
            SceneFile::parse(&text).expect("читается").nodes.remove(0)
        };
        let d = DoorDesc {
            by: (1.5, -0.25),
            time: 2.0,
            open: true,
            needs_key: false,
        };
        assert_eq!(node(&format!("door: {}", door_text(&d))).door, Some(d));
        let locked = DoorDesc {
            needs_key: true,
            ..d
        };
        assert_eq!(
            node(&format!("door: {}", door_text(&locked))).door,
            Some(locked)
        );
        let z = ZoneDesc {
            size: (3.0, 2.0),
            wind: (4.0, 0.5),
            gravity: 0.2,
            magnet: 1.0,
            acoustics: None,
        };
        assert_eq!(
            node(&format!("zone: {}", zone_text(&z))).zone,
            Some(z.clone())
        );
        // Акустика зоны (Зф.2) переживает запись.
        let cave = ZoneDesc {
            acoustics: Some(reyvec_scene::AcousticsDesc::Preset("cave".into())),
            ..z
        };
        assert_eq!(
            node(&format!("zone: {}", zone_text(&cave))).zone,
            Some(cave)
        );
        let b = ButtonDesc {
            size: (0.4, 0.1),
            mode: ButtonMode::Switch,
        };
        assert_eq!(
            node(&format!("button: {}", button_text(&b))).button,
            Some(b)
        );
    }
}
