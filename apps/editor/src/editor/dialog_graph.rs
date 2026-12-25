//! Схема диалога из карточек (Сю.3): холст с приближением и сдвигом, карточки по цветам
//! групп (как на образце Романа: красные — то, что видит игрок, зелёные — ход разговора,
//! синяя — переменные, фиолетовая — события), стрелки между выходами и входами.
//!
//! Холст — общий холст узлов редактора (`node_canvas.rs`, библиотека `egui-snarl`).
//! Мышь: колесо — приближение, перетаскивание пустого места — сдвиг, карточку — перенос,
//! Shift+перетаскивание — выделение рамкой; точка выхода справа — новая стрелка (отпустить на карточке —
//! связать, на пустом месте — меню: новая карточка сюда или убрать стрелку). Правый щелчок
//! по пустому месту — новая карточка, по карточке — её меню. Del — удалить выбранные
//! карточки, Ctrl+Z / Ctrl+Y — отмена и возврат правок схемы. Тексты правятся прямо в
//! карточках.

use std::collections::HashMap;

use egui::emath::TSTransform;
use egui::{
    Color32, FontId, Frame, Id, Key, Margin, Modifiers, Pos2, Rect, RichText, Sense, Stroke,
    TextEdit, Ui, vec2,
};
use egui_snarl::ui::{AnyPins, NodeLayout, SnarlPin, SnarlViewer, SnarlWidget, get_selected_nodes};
use egui_snarl::{InPin, InPinId, NodeId, OutPin, OutPinId, Snarl};
use reyvec_story::format::{Change, Choice, Value};
use reyvec_story::{Dialog, LineSettings, Node, View};

use super::history::Steps;
use super::node_canvas::{self, Base, Look, PinKind, View as CanvasView};
use super::theme::*;

/// Ширина карточки реплики и остальных.
/// События, которые выполняет сам сюжет: имя, аргументы, что делает (меню «▾» у события).
const EVENTS: &[(&str, &str, &str)] = &[
    ("quest.start", "задание", "взять задание"),
    ("quest.add", "задание, цель, сколько", "продвинуть цель"),
    ("quest.stage", "задание, стадия", "перейти на стадию"),
    ("quest.complete", "задание", "задание выполнено"),
    ("quest.fail", "задание", "задание провалено"),
    (
        "memory.add",
        "персонаж, факт, текст, важность",
        "персонаж запомнил",
    ),
    ("memory.forget", "персонаж, факт", "персонаж забыл"),
    (
        "relation.add",
        "персонаж, к кому, сколько",
        "отношение лучше или хуже",
    ),
    (
        "relation.set",
        "персонаж, к кому, число",
        "отношение — ровно",
    ),
    ("item.give", "вещь, сколько", "выдать вещь игроку"),
    ("item.take", "вещь, сколько", "забрать вещь у игрока"),
];

const LINE_W: f32 = 300.0;
const NODE_W: f32 = 230.0;
/// Портрет говорящего на карточке реплики.
const FACE: f32 = 40.0;
/// Маленький портрет рядом с именем говорящего на карточке реплики.
const FACE_SMALL: f32 = 24.0;
/// Размер мини-карты схемы.
const MINI_W: f32 = 220.0;
const MINI_H: f32 = 140.0;
/// Сколько шагов отмены помнить на диалог.
const UNDO_LIMIT: usize = 100;

/// Группы карточек и их цвета — общие с холстом узлов.
use super::node_canvas::{BLUE, GRAY, GREEN, PURPLE, RED};

/// Персонаж для списка «кто говорит».
pub(crate) struct Speaker {
    pub id: String,
    pub name: String,
    pub color: Color32,
    /// Настроения портрета (Сю.17) и их картинки (та же длина).
    pub moods: Vec<reyvec_story::portraits::Mood>,
    pub faces: Vec<Option<egui::TextureId>>,
}

/// Что известно холсту о сюжете вокруг диалога.
pub(crate) struct Around<'a> {
    pub speakers: &'a [Speaker],
    pub dialogs: &'a [String],
    /// Карточка просит открыть сцену проекта (путь от папки проекта, Жн.21): нарисовать
    /// в ней пол, преграды и места.
    pub open: &'a std::cell::Cell<Option<String>>,
}

/// Выход карточки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Port {
    Next,
    Choice(usize),
    Yes,
    No,
    Rand(usize),
}

/// Вид карточки для полосы «добавить».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Line,
    Generate,
    Run,
    Wait,
    Play,
    Check,
    Random,
    Chance,
    Jump,
    Set,
    Event,
    Scene,
    End,
    Ending,
}

pub(crate) const KINDS: [Kind; 14] = [
    Kind::Line,
    Kind::Generate,
    Kind::Run,
    Kind::Wait,
    Kind::Play,
    Kind::Check,
    Kind::Random,
    Kind::Chance,
    Kind::Jump,
    Kind::Set,
    Kind::Event,
    Kind::Scene,
    Kind::End,
    Kind::Ending,
];

impl Kind {
    fn of(n: &Node) -> Kind {
        match n {
            Node::Line { .. } => Kind::Line,
            Node::Generate { .. } => Kind::Generate,
            Node::Run { .. } => Kind::Run,
            Node::Wait { .. } => Kind::Wait,
            Node::Play { .. } => Kind::Play,
            Node::Check { .. } => Kind::Check,
            Node::Random { .. } => Kind::Random,
            Node::Chance { .. } => Kind::Chance,
            Node::Jump { .. } => Kind::Jump,
            Node::Set { .. } => Kind::Set,
            Node::Event { .. } => Kind::Event,
            Node::Scene { .. } => Kind::Scene,
            Node::End { ending, .. } if !ending.is_empty() => Kind::Ending,
            Node::End { .. } => Kind::End,
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Kind::Line => "Реплика",
            Kind::Generate => "Сгенерировать",
            Kind::Run => "Выполнить",
            Kind::Wait => "Пауза",
            Kind::Play => "Игра",
            Kind::Check => "Развилка",
            Kind::Random => "Наугад",
            Kind::Chance => "Процент",
            Kind::Jump => "Перейти",
            Kind::Set => "Переменная",
            Kind::Event => "Событие",
            Kind::Scene => "Сцена",
            Kind::End => "Конец",
            Kind::Ending => "Концовка",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Kind::Line => "Персонаж говорит; у реплики могут быть варианты ответа игрока",
            Kind::Generate => {
                "Реплику пишет модель по задаче и памяти персонажа; без модели — запасной текст"
            }
            Kind::Run => "Позвать функцию скрипта Luau",
            Kind::Wait => "Подождать секунды или нажатия",
            Kind::Play => "Игровая вставка: сцена проекта, сюжет ждёт story.resume() из её скрипта",
            Kind::Check => "Развилка по условию: да или нет",
            Kind::Random => "Пойти по одной из стрелок наугад",
            Kind::Chance => "С заданной вероятностью — «да», иначе «нет»",
            Kind::Jump => "Перейти в другой диалог",
            Kind::Set => "Записать или прибавить переменную мира",
            Kind::Event => "Сказать игре: начать задание, выдать предмет…",
            Kind::Scene => "Кадр новеллы: фон, кто стоит слева, в центре, справа, музыка",
            Kind::End => "Конец разговора",
            Kind::Ending => "Одна из концовок истории: игра запомнит, что игрок до неё дошёл",
        }
    }

    /// Значок Lucide в шапке карточки и в меню «новая карточка».
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Kind::Line => "message-square",
            Kind::Generate => "sparkles",
            Kind::Run => "code",
            Kind::Wait => "hourglass",
            Kind::Play => "gamepad-2",
            Kind::Check => "split",
            Kind::Random => "shuffle",
            Kind::Chance => "percent",
            Kind::Jump => "corner-down-right",
            Kind::Set => "variable",
            Kind::Event => "zap",
            Kind::Scene => "clapperboard",
            Kind::End => "circle-stop",
            Kind::Ending => "trophy",
        }
    }

    pub(crate) fn color(self) -> Color32 {
        match self {
            Kind::Line | Kind::Generate | Kind::Run | Kind::Wait => RED,
            Kind::Check | Kind::Random | Kind::Chance | Kind::Jump => GREEN,
            Kind::Set => BLUE,
            Kind::Event | Kind::Scene | Kind::Play => PURPLE,
            Kind::End | Kind::Ending => GRAY,
        }
    }

    /// Основа карточки на общем холсте узлов: от неё раскладка и стиль (как в «Логике»).
    pub(crate) fn base(self) -> Base {
        match self {
            Kind::Line | Kind::Generate => Base::Line,
            Kind::Check | Kind::Random | Kind::Chance => Base::Branch,
            Kind::Jump => Base::Subgraph,
            Kind::Run
            | Kind::Wait
            | Kind::Play
            | Kind::Set
            | Kind::Event
            | Kind::Scene
            | Kind::End
            | Kind::Ending => Base::Action,
        }
    }

    fn base_id(self) -> &'static str {
        match self {
            Kind::Line => "replika",
            Kind::Generate => "zhivaya",
            Kind::Run => "vypolnit",
            Kind::Wait => "pauza",
            Kind::Play => "igra",
            Kind::Check => "razvilka",
            Kind::Random => "naugad",
            Kind::Chance => "procent",
            Kind::Jump => "perehod",
            Kind::Set => "peremennaya",
            Kind::Event => "sobytie",
            Kind::Scene => "scena",
            Kind::End => "konec",
            Kind::Ending => "koncovka",
        }
    }

    /// Новая карточка этого вида.
    pub(crate) fn make(self, id: String, at: (f32, f32), who: &str) -> Node {
        match self {
            Kind::Line => Node::Line {
                id,
                at,
                who: who.to_string(),
                text: String::new(),
                settings: LineSettings::default(),
                choices: Vec::new(),
                next: String::new(),
                key: String::new(),
            },
            Kind::Generate => Node::Generate {
                id,
                at,
                who: who.to_string(),
                task: String::new(),
                fallback: String::new(),
                words: 30,
                allowed: Vec::new(),
                settings: LineSettings::default(),
                next: String::new(),
                key: String::new(),
            },
            Kind::Run => Node::Run {
                id,
                at,
                func: String::new(),
                args: Vec::new(),
                next: String::new(),
            },
            Kind::Wait => Node::Wait {
                id,
                at,
                seconds: Some(1.0),
                next: String::new(),
            },
            Kind::Scene => Node::Scene {
                id,
                at,
                shot: reyvec_story::Shot::default(),
                next: String::new(),
            },
            Kind::Play => Node::Play {
                id,
                at,
                scene: String::new(),
                next: String::new(),
            },
            Kind::Check => Node::Check {
                id,
                at,
                when: String::new(),
                yes: String::new(),
                no: String::new(),
            },
            Kind::Random => Node::Random {
                id,
                at,
                next: vec![String::new(), String::new()],
            },
            Kind::Chance => Node::Chance {
                id,
                at,
                percent: 50.0,
                yes: String::new(),
                no: String::new(),
            },
            Kind::Jump => Node::Jump {
                id,
                at,
                dialog: String::new(),
                node: String::new(),
            },
            Kind::Set => Node::Set {
                id,
                at,
                changes: vec![Change {
                    var: String::new(),
                    to: Some(Value::Bool(true)),
                    add: None,
                }],
                next: String::new(),
            },
            Kind::Event => Node::Event {
                id,
                at,
                name: String::new(),
                args: Vec::new(),
                next: String::new(),
            },
            Kind::End => Node::End {
                id,
                at,
                ending: String::new(),
            },
            Kind::Ending => Node::End {
                id,
                at,
                ending: "Концовка".into(),
            },
        }
    }
}

/// Состояние холста: вид каждого диалога, места карточек с прошлого кадра, отмена.
/// Сам холст (сдвиг, приближение, перенос карточек, провода, выделение рамкой) — общий
/// холст узлов редактора на `egui-snarl` (`node_canvas.rs`); здесь только то, что
/// знает о диалоге.
#[derive(Default)]
pub(crate) struct DialogGraph {
    /// Сдвиг и приближение схемы каждого диалога.
    views: HashMap<String, CanvasView>,
    /// Где холст был на экране в прошлом кадре: середина — место новой карточки.
    viewport: Option<Rect>,
    /// Прямоугольники карточек (координаты схемы), прошлый кадр.
    rects: HashMap<String, Rect>,
    pub(crate) selected: Option<String>,
    /// Что было выделено на холсте мышью в прошлом кадре.
    picked: Vec<NodeId>,
    /// Карточка, на которой сейчас проигрыватель (обводится оранжевым).
    pub(crate) playing: Option<String>,
    /// Попросили «Сыграть с этой карточки» (Сю.32): какую.
    pub(crate) play_from: Option<String>,
    /// К какой карточке проигрывателя уже сдвигали вид.
    shown_playing: Option<String>,
    /// История каждого диалога: прошлые состояния с подписью («новая карточка»).
    steps: HashMap<String, Steps<Dialog>>,
    /// Снимок до начала переноса карточки.
    moving: Option<Dialog>,
    /// Диалог, каким он был после прошлой правки: шаг отмены для правок полей.
    shadow: Option<Dialog>,
    /// Поле, в котором сейчас печатают: буквы одного поля — один шаг отмены.
    edit_focus: Option<egui::Id>,
    /// В этом кадре шаг отмены уже записан (новая карточка, стрелка, Ctrl+Z…).
    pushed: bool,
}

impl DialogGraph {
    fn remember(&mut self, d: &Dialog, label: impl Into<String>) {
        self.pushed = true;
        self.steps
            .entry(d.id.clone())
            .or_insert_with(|| Steps::new(UNDO_LIMIT))
            .push(label, d.clone());
    }

    /// Вставить карточки из текста буфера обмена ([`cards_text`]). Имена — новые, если
    /// заняты; стрелки внутри группы ведут к копиям, наружу — туда же, куда вели (если
    /// такая карточка есть в этом диалоге), иначе стираются. Копии встают правее и ниже.
    /// Ключи переводов сбрасываются: у копии свои строки. Возвращает имена новых
    /// карточек; не карточки — `None`.
    pub(crate) fn paste(&mut self, d: &mut Dialog, text: &str) -> Option<Vec<String>> {
        let mut nodes = parse_cards(text)?;
        self.remember(d, "вставка карточек");
        let mut names: HashMap<String, String> = HashMap::new();
        let mut taken: Vec<String> = Vec::new();
        for n in &nodes {
            let old = n.id().to_string();
            let base = old.split('_').next().unwrap_or(&old).to_string();
            let new = (1..)
                .map(|i| format!("{base}_{i}"))
                .find(|id| d.node(id).is_none() && !taken.contains(id))
                .unwrap_or_default();
            taken.push(new.clone());
            names.insert(old, new);
        }
        for n in &mut nodes {
            for p in ports(n) {
                let t = target(n, p).to_string();
                let to = match names.get(&t) {
                    Some(new) => new.clone(),
                    None if d.node(&t).is_some() => t,
                    None => String::new(),
                };
                set_target(n, p, to);
            }
            let new = names[n.id()].clone();
            set_id(n, new);
            clear_keys(n);
            let at = at_mut(n);
            at.0 += PASTE_SHIFT;
            at.1 += PASTE_SHIFT;
        }
        let ids: Vec<String> = nodes.iter().map(|n| n.id().to_string()).collect();
        d.nodes.extend(nodes);
        self.selected = ids.last().cloned();
        Some(ids)
    }

    /// Что отменит Ctrl+Z и вернёт Ctrl+Y в диалоге `id`.
    pub(crate) fn labels(&self, id: &str) -> (Option<&str>, Option<&str>) {
        let s = self.steps.get(id);
        (s.and_then(Steps::undo_label), s.and_then(Steps::redo_label))
    }

    /// Ctrl+Z и Ctrl+Y (Ctrl+Shift+Z), если не печатают в поле: в поле буквы отменяет
    /// само поле. Работает и на схеме, и в «Сценарии». `true` — диалог поменялся.
    pub(crate) fn undo_keys(&mut self, ctx: &egui::Context, d: &mut Dialog) -> bool {
        if ctx.memory(|m| m.focused().is_some()) {
            return false;
        }
        // Сначала с Shift: иначе Ctrl+Shift+Z съела бы проверка простого Ctrl+Z.
        let (y, z) = ctx.input_mut(|i| {
            let y = i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
                || i.consume_key(Modifiers::COMMAND, Key::Y);
            (y, i.consume_key(Modifiers::COMMAND, Key::Z))
        });
        (y && self.redo(d)) | (z && self.undo(d))
    }

    /// Запомнить правку полей карточек (текст, условие, кто говорит…) для Ctrl+Z.
    /// Вызывается каждый кадр после того, как диалог нарисован; `changed` — диалог
    /// поменялся в этом кадре. Новые карточки и стрелки записываются сами.
    pub(crate) fn track(&mut self, d: &Dialog, focus: Option<egui::Id>, changed: bool) {
        let pushed = std::mem::take(&mut self.pushed);
        if self.shadow.as_ref().is_none_or(|s| s.id != d.id) {
            self.shadow = Some(d.clone());
            self.edit_focus = None;
            return;
        }
        if changed && !pushed && self.moving.is_none() {
            let same_field = focus.is_some() && focus == self.edit_focus;
            if !same_field && let Some(before) = self.shadow.take() {
                self.remember(&before, edit_label(&before, d));
                self.pushed = false;
                self.edit_focus = focus;
            }
        } else if !changed && focus != self.edit_focus {
            self.edit_focus = None;
        }
        if changed || pushed || self.shadow.is_none() {
            self.shadow = Some(d.clone());
        }
    }

    /// Ctrl+Z: вернуть схему на шаг назад. `true` — что-то вернули.
    pub(crate) fn undo(&mut self, d: &mut Dialog) -> bool {
        let done = self.steps.get_mut(&d.id).and_then(|s| s.undo(d));
        self.pushed |= done.is_some();
        done.is_some()
    }

    /// Ctrl+Y: повторить отменённое.
    pub(crate) fn redo(&mut self, d: &mut Dialog) -> bool {
        let done = self.steps.get_mut(&d.id).and_then(|s| s.redo(d));
        self.pushed |= done.is_some();
        done.is_some()
    }

    /// Середина видимой части схемы диалога `id` (координаты схемы).
    fn visible_center(&self, id: &str) -> Pos2 {
        match (self.views.get(id).and_then(|v| v.transform), self.viewport) {
            (Some(t), Some(vp)) => t.inverse() * vp.center(),
            _ => Pos2::ZERO,
        }
    }

    /// Новая карточка в середине видимой части. Возвращает её имя.
    pub(crate) fn add(&mut self, d: &mut Dialog, kind: Kind, who: &str) -> String {
        let c = self.visible_center(&d.id);
        let n = d.nodes.len() as f32;
        // Чуть сдвигаем каждую новую, чтобы они не ложились одна на другую.
        let at = (
            c.x - 120.0 + (n % 5.0) * 16.0,
            c.y - 60.0 + (n % 5.0) * 16.0,
        );
        self.add_at(d, kind, who, at)
    }

    /// Новая карточка в точке `at` схемы.
    fn add_at(&mut self, d: &mut Dialog, kind: Kind, who: &str, at: (f32, f32)) -> String {
        self.remember(d, "новая карточка");
        let id = free_id(d, kind.base_id());
        d.nodes.push(kind.make(id.clone(), at, who));
        if d.nodes.len() == 1 {
            d.start = id.clone();
        }
        self.selected = Some(id.clone());
        id
    }

    /// «Разложить»: столбцы по шагам от начала, в столбце — сверху вниз. Нужна для диалогов,
    /// где места карточек не заданы (написаны руками или моделью).
    pub(crate) fn arrange(&mut self, d: &mut Dialog) {
        self.remember(d, "раскладка карточек");
        let place = arrange(d, &self.rects);
        for n in &mut d.nodes {
            if let Some(&(x, y)) = place.get(n.id()) {
                *at_mut(n) = (x, y);
            }
        }
        self.views.remove(&d.id);
    }

    /// Выбрать карточку и сдвинуть вид так, чтобы она была посередине.
    pub(crate) fn focus(&mut self, dialog: &str, node: &str) {
        self.selected = Some(node.to_string());
        if let Some(r) = self.rects.get(node) {
            self.views
                .entry(dialog.to_string())
                .or_default()
                .focus(r.center());
        }
    }

    /// Удалить карточку; стрелки, что вели в неё, становятся пустыми.
    pub(crate) fn remove(&mut self, d: &mut Dialog, id: &str) {
        self.remember(d, format!("удаление «{id}»"));
        d.nodes.retain(|n| n.id() != id);
        for n in &mut d.nodes {
            for p in ports(n) {
                if target(n, p) == id {
                    set_target(n, p, String::new());
                }
            }
        }
        if d.start == id {
            d.start.clear();
        }
        for g in &mut d.groups {
            g.nodes.retain(|n| n != id);
        }
        d.groups.retain(|g| !g.nodes.is_empty());
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
    }

    /// Сгруппировать карточки (Сю.21): новая рамка «Группа N»; из прежних рамок они
    /// уходят. Пусто — ничего.
    pub(crate) fn group(&mut self, d: &mut Dialog, ids: &[String]) -> bool {
        let ids: Vec<String> = ids
            .iter()
            .filter(|i| d.node(i).is_some())
            .cloned()
            .collect();
        if ids.is_empty() {
            return false;
        }
        self.remember(d, "группа карточек");
        for g in &mut d.groups {
            g.nodes.retain(|n| !ids.contains(n));
        }
        d.groups.retain(|g| !g.nodes.is_empty());
        let n = (1..)
            .find(|n| !d.groups.iter().any(|g| g.title == format!("Группа {n}")))
            .unwrap_or(1);
        d.groups.push(reyvec_story::format::Group {
            title: format!("Группа {n}"),
            nodes: ids,
        });
        true
    }

    /// Убрать рамку `i` (карточки остаются).
    pub(crate) fn ungroup(&mut self, d: &mut Dialog, i: usize) -> bool {
        if i >= d.groups.len() {
            return false;
        }
        self.remember(d, "убрать группу");
        d.groups.remove(i);
        true
    }

    /// Рамки групп на схеме: подпись и прямоугольник вокруг карточек (места — с
    /// прошлого кадра).
    fn frames(&self, d: &Dialog) -> Vec<(String, Rect)> {
        d.groups
            .iter()
            .filter_map(|g| {
                let r = g
                    .nodes
                    .iter()
                    .filter_map(|n| self.rects.get(n))
                    .copied()
                    .reduce(|a, b| a.union(b))?;
                Some((
                    g.title.clone(),
                    Rect::from_min_max(
                        r.min - vec2(GROUP_PAD, GROUP_PAD + GROUP_TITLE),
                        r.max + vec2(GROUP_PAD, GROUP_PAD),
                    ),
                ))
            })
            .collect()
    }

    /// Рисует холст на всё место `ui`. `true` — диалог поменялся.
    pub(crate) fn draw(&mut self, ui: &mut Ui, d: &mut Dialog, around: &Around) -> bool {
        let mut changed = false;
        let canvas_id = Id::unique(("dialog-canvas", &d.id));
        let typing = ui.ctx().memory(|m| m.focused().is_some());
        if !typing {
            changed |= self.undo_keys(ui.ctx(), d);
            let del = ui
                .ctx()
                .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
            // Ctrl+C / Ctrl+V / Ctrl+D (Сю.21): копировать, вставить, повторить карточки.
            let (copy, paste, dup) = ui.ctx().input_mut(|i| {
                let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
                let paste = i.events.iter().find_map(|e| match e {
                    egui::Event::Paste(t) => Some(t.clone()),
                    _ => None,
                });
                (copy, paste, i.consume_key(Modifiers::COMMAND, Key::D))
            });
            let group = ui
                .ctx()
                .input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::G));
            let mut ids: Vec<String> = get_selected_nodes(canvas_id, ui.ctx())
                .iter()
                .filter_map(|n| d.nodes.get(n.0).map(|n| n.id().to_string()))
                .collect();
            if ids.is_empty() {
                ids.extend(self.selected.clone());
            }
            if (copy || dup) && !ids.is_empty() {
                let text = cards_text(d, &ids);
                if dup {
                    changed |= self.paste(d, &text).is_some();
                } else {
                    ui.ctx().copy_text(text);
                }
            }
            if let Some(text) = paste {
                changed |= self.paste(d, &text).is_some();
            }
            if group {
                changed |= self.group(d, &ids);
            }
            if del {
                // Выделенные рамкой или щелчком; иначе выбранная из списка проблем.
                let mut gone: Vec<String> = get_selected_nodes(canvas_id, ui.ctx())
                    .iter()
                    .filter_map(|n| d.nodes.get(n.0).map(|n| n.id().to_string()))
                    .collect();
                if gone.is_empty() {
                    gone.extend(self.selected.clone());
                }
                for id in gone {
                    self.remove(d, &id);
                    changed = true;
                }
            }
        }
        let outer = ui.available_rect_before_wrap();
        self.viewport = Some(outer);
        let frames = self.frames(d);
        let view = self.views.entry(d.id.clone()).or_default();
        if view.transform.is_none() {
            view.transform = Some(fit(d, outer));
        }
        // Проигрыватель перешёл на другую карточку — показать её, если она за краем.
        // Места карточек берутся с прошлого кадра: пока их нет, ждём.
        if self.playing != self.shown_playing
            && (self.playing.is_none() || self.rects.len() == d.nodes.len())
        {
            self.shown_playing = self.playing.clone();
            if let Some(r) = self.playing.as_ref().and_then(|p| self.rects.get(p))
                && let Some(t) = view.transform
                && !(t.inverse() * outer).contains_rect(*r)
            {
                view.focus(r.center());
            }
        }
        let mut snarl = Snarl::new();
        for (i, n) in d.nodes.iter().enumerate() {
            let (x, y) = node_at(n);
            snarl.insert_node(Pos2::new(x, y), i);
        }
        let index: HashMap<&str, usize> = d
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id(), i))
            .collect();
        for (i, n) in d.nodes.iter().enumerate() {
            for (o, p) in ports(n).into_iter().enumerate() {
                if let Some(&j) = index.get(target(n, p)) {
                    snarl.connect(
                        OutPinId {
                            node: NodeId(i),
                            output: o,
                        },
                        InPinId {
                            node: NodeId(j),
                            input: 0,
                        },
                    );
                }
            }
        }
        let mut canvas = Canvas {
            start: d.start_node().unwrap_or("").to_string(),
            d,
            around,
            view,
            viewport: outer,
            pass: ui.ctx().cumulative_pass_nr(),
            selected: self.selected.clone(),
            playing: self.playing.clone(),
            changed: false,
            undo: None,
            act: None,
            rects: HashMap::new(),
            frames,
        };
        let resp = SnarlWidget::new()
            .id(canvas_id)
            .style(node_canvas::style())
            .min_size(outer.size())
            .max_size(outer.size())
            .show(&mut snarl, &mut canvas, ui);
        let Canvas {
            changed: edited,
            undo,
            act,
            rects,
            ..
        } = canvas;
        changed |= edited;
        if let Some((before, label)) = undo {
            self.remember(&before, label);
            changed = true;
        }
        if !rects.is_empty() {
            self.rects = rects;
        }
        // Перенос карточек мышью: холст двигает свою копию, переносим места в диалог.
        let places: Vec<(usize, (f32, f32))> = snarl
            .nodes_pos()
            .map(|(pos, &i)| (i, (pos.x.round(), pos.y.round())))
            .filter(|&(i, at)| d.nodes.get(i).is_some_and(|n| node_at(n) != at))
            .collect();
        if !places.is_empty() {
            if self.moving.is_none() {
                self.moving = Some(d.clone());
            }
            for (i, at) in places {
                *at_mut(&mut d.nodes[i]) = at;
            }
            changed = true;
        }
        if self.moving.is_some() && !ui.ctx().input(|i| i.pointer.any_down()) {
            if let Some(before) = self.moving.take() {
                self.remember(&before, "перенос карточки");
            }
            changed = true;
        }
        // Выделение мышью на холсте — выбранная карточка (для Del и «Сценария»).
        let picked = get_selected_nodes(canvas_id, ui.ctx());
        if picked != self.picked {
            if let Some(n) = picked.last().and_then(|n| d.nodes.get(n.0)) {
                self.selected = Some(n.id().to_string());
            }
            self.picked = picked;
        }
        if resp.clicked() {
            self.selected = None;
        }
        match act {
            Some(Act::Remove(id)) => {
                self.remove(d, &id);
                changed = true;
            }
            Some(Act::Start(id)) => {
                self.remember(d, format!("начало — «{id}»"));
                d.start = id;
                changed = true;
            }
            Some(Act::Play(id)) => self.play_from = Some(id),
            Some(Act::DropChoice(i, c)) => {
                self.remember(d, "убрать вариант");
                if let Some(Node::Line { choices, .. }) = d.nodes.get_mut(i)
                    && c < choices.len()
                {
                    choices.remove(c);
                }
                changed = true;
            }
            Some(Act::Add { kind, at, from }) => {
                let who = around.speakers.first().map_or("", |s| s.id.as_str());
                let id = self.add_at(d, kind, who, (at.x.round(), at.y.round()));
                if let Some((i, p)) = from
                    && let Some(n) = d.nodes.get_mut(i)
                {
                    set_target(n, p, id);
                }
                changed = true;
            }
            None => {}
        }
        if self.rects.len() != d.nodes.len() {
            // Первый кадр: мест карточек ещё нет — нарисовать ещё раз.
            ui.ctx().request_repaint();
        }
        self.minimap(ui, d, outer);
        changed |= self.group_bar(ui, d, outer);
        changed
    }

    /// Рамка выбранной карточки (Сю.21): подпись правится в полоске слева вверху
    /// холста, «Убрать рамку» — карточки остаются.
    fn group_bar(&mut self, ui: &mut Ui, d: &mut Dialog, outer: Rect) -> bool {
        let Some(sel) = self.selected.clone() else {
            return false;
        };
        let Some(i) = d.groups.iter().position(|g| g.nodes.contains(&sel)) else {
            return false;
        };
        let mut changed = false;
        let mut drop = false;
        egui::Area::new(Id::unique(("dialog-group-bar", &d.id)))
            .order(egui::Order::Middle)
            .fixed_pos(outer.min + vec2(GAP_L, GAP_L))
            .constrain(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(BAR)
                    .stroke(Stroke::new(LINE, BORDER_STRONG))
                    .corner_radius(RADIUS_M)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Рамка:").color(TEXT_DIM));
                            changed |= ui
                                .add(
                                    crate::editor::widgets::line(&mut d.groups[i].title)
                                        .desired_width(160.0),
                                )
                                .changed();
                            drop = ui
                                .button("Убрать рамку")
                                .on_hover_text("Карточки остаются на месте")
                                .clicked();
                        });
                    });
            });
        if drop {
            changed |= self.ungroup(d, i);
        }
        changed
    }

    /// Мини-карта в правом нижнем углу (пожелание Романа): вся схема мелко, рамка — что
    /// видно сейчас. Щелчок или перетаскивание по ней двигает вид.
    fn minimap(&mut self, ui: &mut Ui, d: &Dialog, outer: Rect) {
        let Some(t) = self.views.get(&d.id).and_then(|v| v.transform) else {
            return;
        };
        if self.rects.is_empty() || outer.height() < 260.0 || outer.width() < 420.0 {
            return;
        }
        let view = t.inverse() * outer;
        let world = self
            .rects
            .values()
            .fold(view, |a, r| a.union(*r))
            .expand(40.0);
        let frame = Rect::from_min_max(
            outer.max - vec2(MINI_W + GAP_XL, MINI_H + GAP_XL),
            outer.max - vec2(GAP_XL, GAP_XL),
        );
        let inner = frame.shrink(6.0);
        let scale = (inner.width() / world.width()).min(inner.height() / world.height());
        let to_map = |p: Pos2| inner.center() + (p - world.center()) * scale;
        // Отдельный слой над схемой: схема рисуется в своём слое и закрыла бы карту.
        let area = egui::Area::new(Id::unique(("dialog-minimap", &d.id)))
            .order(egui::Order::Middle)
            .fixed_pos(frame.min)
            .constrain(false)
            .fade_in(false)
            .show(ui.ctx(), |m| {
                let (_, r) = m.allocate_exact_size(frame.size(), Sense::click_and_drag());
                r
            });
        let m = ui.ctx();
        let p = egui::Painter::new(m.clone(), area.response.layer_id, frame);
        p.rect(
            frame,
            RADIUS_M,
            BAR,
            Stroke::new(LINE, BORDER_STRONG),
            egui::StrokeKind::Inside,
        );
        for n in &d.nodes {
            if let Some(r) = self.rects.get(n.id()) {
                let r = Rect::from_min_max(to_map(r.min), to_map(r.max));
                p.rect_filled(r, 2, Kind::of(n).color().gamma_multiply(0.85));
            }
        }
        let v = Rect::from_min_max(to_map(view.min), to_map(view.max)).intersect(inner);
        p.rect(
            v,
            2,
            Color32::from_white_alpha(10),
            Stroke::new(1.5, TEXT_DIM),
            egui::StrokeKind::Inside,
        );
        let r = area
            .inner
            .on_hover_text("Мини-карта: щелчок или перетаскивание — показать это место");
        if (r.clicked() || r.dragged())
            && let Some(at) = r.interact_pointer_pos()
            && let Some(v) = self.views.get_mut(&d.id)
        {
            v.focus(world.center() + (at - inner.center()) / scale);
        }
    }
}

/// Что попросили на холсте; делается после показа, когда холст отпустил диалог.
enum Act {
    Remove(String),
    Start(String),
    Play(String),
    /// Убрать вариант ответа `.1` у реплики `.0`.
    DropChoice(usize, usize),
    /// Новая карточка в точке схемы; `from` — чей выход к ней провести.
    Add {
        kind: Kind,
        at: Pos2,
        from: Option<(usize, Port)>,
    },
}

/// Схема одного диалога для общего холста узлов: узел холста — номер карточки в диалоге.
struct Canvas<'a> {
    d: &'a mut Dialog,
    around: &'a Around<'a>,
    view: &'a mut CanvasView,
    viewport: Rect,
    pass: u64,
    start: String,
    selected: Option<String>,
    playing: Option<String>,
    /// Поля карточек поменялись.
    changed: bool,
    /// Диалог до первой правки стрелок в этом кадре и подпись шага отмены.
    undo: Option<(Dialog, String)>,
    act: Option<Act>,
    rects: HashMap<String, Rect>,
    /// Рамки групп (Сю.21): подпись и место на схеме.
    frames: Vec<(String, Rect)>,
}

impl Canvas<'_> {
    fn before(&mut self, label: &str) {
        if self.undo.is_none() {
            self.undo = Some((self.d.clone(), label.to_string()));
        }
        self.changed = true;
    }

    fn port(&self, pin: OutPinId, snarl: &Snarl<usize>) -> Option<(usize, Port)> {
        let i = *snarl.get_node(pin.node)?;
        let p = *ports(self.d.nodes.get(i)?).get(pin.output)?;
        Some((i, p))
    }

    /// Список видов карточек; выбранный — в `act` новой карточкой в точке `at`.
    fn add_menu(&mut self, ui: &mut Ui, at: Pos2, from: Option<(usize, Port)>) {
        for kind in KINDS {
            if node_canvas::menu_item(ui, kind.icon(), kind.title())
                .on_hover_text(kind.hint())
                .clicked()
            {
                self.act = Some(Act::Add { kind, at, from });
                ui.close();
            }
        }
    }
}

impl SnarlViewer<usize> for Canvas<'_> {
    /// Сетка, а поверх неё, под карточками, — рамки групп с подписью.
    fn draw_background(
        &mut self,
        background: Option<&egui_snarl::ui::BackgroundPattern>,
        viewport: &Rect,
        snarl_style: &egui_snarl::ui::SnarlStyle,
        style: &egui::Style,
        painter: &egui::Painter,
        _snarl: &Snarl<usize>,
    ) {
        if let Some(b) = background {
            b.draw(viewport, snarl_style, style, painter);
        }
        for (title, r) in &self.frames {
            painter.rect(
                *r,
                RADIUS_L,
                GROUP_FILL,
                Stroke::new(LINE, GROUP_STROKE),
                egui::StrokeKind::Inside,
            );
            painter.text(
                r.min + vec2(GROUP_PAD, GROUP_PAD * 0.5),
                egui::Align2::LEFT_TOP,
                title,
                egui::FontId::proportional(FONT_BODY),
                TEXT_DIM,
            );
        }
    }

    fn title(&mut self, i: &usize) -> String {
        self.d
            .nodes
            .get(*i)
            .map_or("", |n| Kind::of(n).title())
            .into()
    }

    fn current_transform(&mut self, t: &mut TSTransform, _: &mut Snarl<usize>) {
        self.view.apply(t, self.viewport, self.pass);
    }

    fn node_frame(
        &mut self,
        f: Frame,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<usize>,
    ) -> Frame {
        let id = self.d.nodes[snarl[node]].id();
        let mark = if self.playing.as_deref() == Some(id) {
            Some(ACCENT)
        } else if self.selected.as_deref() == Some(id) {
            Some(SELECT)
        } else {
            None
        };
        let base = Kind::of(&self.d.nodes[snarl[node]]).base();
        Look::default().node_frame(f, base, mark)
    }

    fn header_frame(
        &mut self,
        f: Frame,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<usize>,
    ) -> Frame {
        let kind = Kind::of(&self.d.nodes[snarl[node]]);
        Look::default().header_frame(f, kind.base(), kind.color())
    }

    fn node_layout(
        &mut self,
        l: NodeLayout,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        snarl: &Snarl<usize>,
    ) -> NodeLayout {
        // Реплика — «бутерброд»: текст во всю ширину, варианты ответа под ним. У
        // остальных основа даёт обычную раскладку; держим «бутерброд» и у них, чтобы
        // поля карточки шли во всю ширину, как раньше.
        match Kind::of(&self.d.nodes[snarl[node]]).base() {
            Base::Line => Base::Line.layout(l),
            _ => node_canvas::sandwich(l),
        }
    }

    fn show_header(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<usize>,
    ) {
        let n = &self.d.nodes[snarl[node]];
        let kind = Kind::of(n);
        let id = n.id().to_string();
        let start = self.start == id;
        // Имя карточки — рядом с видом; у начала диалога пометка. Крестик справа —
        // общий для всех холстов («Удалить узел»).
        let title = if start {
            format!("{} · {id} · начало", kind.title())
        } else {
            format!("{} · {id}", kind.title())
        };
        if node_canvas::header_closable(ui, kind.icon(), &title, kind.color()) {
            self.act = Some(Act::Remove(id));
        }
    }

    fn inputs(&mut self, _: &usize) -> usize {
        1
    }

    fn show_input(
        &mut self,
        _: &InPin,
        _: &mut Ui,
        _: &mut Snarl<usize>,
    ) -> impl SnarlPin + 'static {
        node_canvas::pin(PinKind::Flow).with_fill(TEXT_DIM)
    }

    fn outputs(&mut self, i: &usize) -> usize {
        self.d.nodes.get(*i).map_or(0, |n| ports(n).len())
    }

    fn show_output(
        &mut self,
        pin: &OutPin,
        ui: &mut Ui,
        snarl: &mut Snarl<usize>,
    ) -> impl SnarlPin + 'static {
        let i = snarl[pin.id.node];
        let n = &mut self.d.nodes[i];
        let color = Kind::of(n).color();
        let id = n.id().to_string();
        // «− стрелка» у «Наугад» могла убрать выход в этом же кадре.
        let Some(&p) = ports(n).get(pin.id.output) else {
            return node_canvas::pin(PinKind::Flow).with_fill(color);
        };
        let to = target(n, p).to_string();
        let broken = !to.is_empty() && self.d.node(&to).is_none();
        let n = &mut self.d.nodes[i];
        ui.push_id(("out", &id, pin.id.output), |ui| match (n, p) {
            (Node::Line { choices, .. }, Port::Choice(c)) => {
                ui.horizontal(|ui| {
                    if super::story_ui::icon_only(ui, "x", "Убрать вариант").clicked()
                    {
                        self.act = Some(Act::DropChoice(i, c));
                    }
                    ui.allocate_ui(vec2(LINE_W - 70.0, 0.0), |ui| {
                        ui.set_width(LINE_W - 70.0);
                        self.changed |= choice_fields(ui, &mut choices[c], c);
                    });
                });
            }
            (_, p) => {
                let label = match p {
                    Port::Next | Port::Choice(_) => "дальше".to_string(),
                    Port::Yes => "да".into(),
                    Port::No => "нет".into(),
                    Port::Rand(k) => format!("вариант {}", k + 1),
                };
                node_canvas::pin_label(ui, &label);
            }
        });
        if broken {
            // Стрелка в несуществующую карточку: красная точка и подсказка.
            ui.label(
                RichText::new(format!("нет «{to}»"))
                    .size(FONT_SMALL)
                    .color(BAD),
            );
        }
        let c = if broken { BAD } else { color };
        node_canvas::pin(PinKind::Flow)
            .with_fill(c)
            .with_wire_color(color.gamma_multiply(0.9))
    }

    fn has_body(&mut self, _: &usize) -> bool {
        true
    }

    fn show_body(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<usize>,
    ) {
        let i = snarl[node];
        let n = &mut self.d.nodes[i];
        let w = if matches!(Kind::of(n), Kind::Line | Kind::Generate) {
            LINE_W
        } else {
            NODE_W
        };
        let id = n.id().to_string();
        // Тело холст кладёт в строку: поля карточки — столбиком.
        ui.push_id(("node", &id), |ui| {
            ui.vertical(|ui| {
                ui.set_width(w - 20.0);
                ui.spacing_mut().item_spacing = vec2(GAP_M, GAP_M);
                self.changed |= card_body(ui, n, self.around);
            });
        });
    }

    fn has_footer(&mut self, i: &usize) -> bool {
        self.d
            .nodes
            .get(*i)
            .is_some_and(|n| matches!(n, Node::Line { .. } | Node::Generate { .. }))
    }

    fn show_footer(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<usize>,
    ) {
        let i = snarl[node];
        let n = &mut self.d.nodes[i];
        let w = if matches!(Kind::of(n), Kind::Line | Kind::Generate) {
            LINE_W
        } else {
            NODE_W
        };
        let id = n.id().to_string();
        let around = self.around;
        let mut changed = false;
        // Настройки карточки — внизу, общей панелью холста: одна-две прямо в карточке,
        // больше — свёрнутая полоса «Настройки · N» с фишками того, что изменено.
        ui.push_id(("footer", &id), |ui| {
            ui.vertical(|ui| {
                ui.set_width(w - 20.0);
                let open = ui.make_persistent_id(("settings", &id));
                match n {
                    Node::Line { who, settings, .. } => {
                        let marks = line_marks(settings);
                        let marks: Vec<&str> = marks.iter().map(String::as_str).collect();
                        let bad = mood_unknown(who, settings.mood.as_deref(), around);
                        node_canvas::settings(ui, open, LINE_SETTINGS, &marks, bad, |ui| {
                            changed |= line_card_settings(ui, who, settings, around);
                        });
                    }
                    Node::Generate { words, allowed, .. } => {
                        node_canvas::settings(ui, open, 2, &[], false, |ui| {
                            changed |= generate_settings(ui, words, allowed);
                        });
                    }
                    _ => {}
                }
            });
        });
        self.changed |= changed;
    }

    fn final_node_rect(&mut self, node: NodeId, rect: Rect, ui: &mut Ui, snarl: &mut Snarl<usize>) {
        if let Some(n) = self.d.nodes.get(snarl[node]) {
            self.rects.insert(n.id().to_string(), rect);
            let kind = Kind::of(n);
            Look::default().paint_over(ui.painter(), kind.base(), rect, kind.color());
        }
    }

    fn has_node_menu(&mut self, _: &usize) -> bool {
        true
    }

    fn show_node_menu(
        &mut self,
        node: NodeId,
        _: &[InPin],
        _: &[OutPin],
        ui: &mut Ui,
        snarl: &mut Snarl<usize>,
    ) {
        let id = self.d.nodes[snarl[node]].id().to_string();
        if node_canvas::menu_item(ui, "play", "Сыграть с этой карточки")
            .on_hover_text("Мир выставится так, будто игрок сюда дошёл")
            .clicked()
        {
            self.act = Some(Act::Play(id.clone()));
            ui.close();
        }
        if node_canvas::menu_item(ui, "flag", "Сделать началом диалога").clicked()
        {
            self.act = Some(Act::Start(id.clone()));
            ui.close();
        }
        if node_canvas::menu_item(ui, "x", "Удалить карточку").clicked() {
            self.act = Some(Act::Remove(id));
            ui.close();
        }
    }

    fn has_graph_menu(&mut self, _: Pos2, _: &mut Snarl<usize>) -> bool {
        true
    }

    fn show_graph_menu(&mut self, pos: Pos2, ui: &mut Ui, _: &mut Snarl<usize>) {
        ui.label(RichText::new("Новая карточка").color(MUTED));
        self.add_menu(ui, pos, None);
    }

    fn has_dropped_wire_menu(&mut self, pins: AnyPins, _: &mut Snarl<usize>) -> bool {
        matches!(pins, AnyPins::Out(p) if p.len() == 1)
    }

    fn show_dropped_wire_menu(
        &mut self,
        pos: Pos2,
        ui: &mut Ui,
        pins: AnyPins,
        snarl: &mut Snarl<usize>,
    ) {
        let AnyPins::Out(&[pin]) = pins else {
            return;
        };
        let Some((i, p)) = self.port(pin, snarl) else {
            return;
        };
        if !target(&self.d.nodes[i], p).is_empty()
            && node_canvas::menu_item(ui, "x", "Убрать стрелку").clicked()
        {
            self.before("стрелка");
            set_target(&mut self.d.nodes[i], p, String::new());
            snarl.drop_outputs(pin);
            ui.close();
        }
        ui.label(RichText::new("Новая карточка сюда").color(MUTED));
        self.add_menu(ui, pos, Some((i, p)));
    }

    fn connect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<usize>) {
        let Some((i, p)) = self.port(from.id, snarl) else {
            return;
        };
        let j = snarl[to.id.node];
        if i == j {
            return;
        }
        let to_id = self.d.nodes[j].id().to_string();
        self.before("стрелка");
        set_target(&mut self.d.nodes[i], p, to_id);
        // У выхода одна стрелка: новая заменяет прежнюю.
        snarl.drop_outputs(from.id);
        snarl.connect(from.id, to.id);
    }

    fn disconnect(&mut self, from: &OutPin, to: &InPin, snarl: &mut Snarl<usize>) {
        if let Some((i, p)) = self.port(from.id, snarl) {
            self.before("стрелка");
            set_target(&mut self.d.nodes[i], p, String::new());
            snarl.disconnect(from.id, to.id);
        }
    }

    fn drop_outputs(&mut self, pin: &OutPin, snarl: &mut Snarl<usize>) {
        if let Some((i, p)) = self.port(pin.id, snarl) {
            self.before("стрелка");
            set_target(&mut self.d.nodes[i], p, String::new());
            snarl.drop_outputs(pin.id);
        }
    }

    fn drop_inputs(&mut self, pin: &InPin, snarl: &mut Snarl<usize>) {
        let Some(id) = self
            .d
            .nodes
            .get(snarl[pin.id.node])
            .map(|n| n.id().to_string())
        else {
            return;
        };
        self.before("стрелка");
        for n in &mut self.d.nodes {
            for p in ports(n) {
                if target(n, p) == id {
                    set_target(n, p, String::new());
                }
            }
        }
        snarl.drop_inputs(pin.id);
    }
}

/// Сколько настроек у реплики на карточке: вид, настроение, камера, пауза, голос,
/// свой экран. Больше [`node_canvas::INLINE_SETTINGS`] — свёрнутая полоса внизу.
const LINE_SETTINGS: usize = 6;

/// Портрет говорящего рядом с его именем: какое лицо будет у реплики.
fn face(ui: &mut Ui, who: &str, mood: Option<&str>, around: &Around) {
    let Some(s) = around.speakers.iter().find(|s| s.id == who) else {
        return;
    };
    if s.moods.is_empty() {
        return;
    }
    let picked = reyvec_story::portraits::pick(&s.moods, mood);
    let face = picked
        .and_then(|p| s.moods.iter().position(|m| m == p))
        .and_then(|i| s.faces.get(i).copied().flatten());
    let (rect, _) = ui.allocate_exact_size(vec2(FACE_SMALL, FACE_SMALL), Sense::hover());
    super::story_ui::portrait::medallion(ui, rect, face, &s.name, s.color);
}

/// Настроение указано, а такой картинки у персонажа нет — панель настроек раскрыта.
fn mood_unknown(who: &str, mood: Option<&str>, around: &Around) -> bool {
    let (Some(m), Some(s)) = (mood, around.speakers.iter().find(|s| s.id == who)) else {
        return false;
    };
    !s.moods.is_empty() && !s.moods.iter().any(|x| x.name.eq_ignore_ascii_case(m))
}

fn view_name(v: Option<View>) -> &'static str {
    match v {
        None => "как у диалога",
        Some(View::Window) => "окно",
        Some(View::Bubble) => "над головой",
        Some(View::Voiceover) => "за кадром",
    }
}

/// Фишки на свёрнутой полосе настроек реплики: что у неё задано своё.
fn line_marks(s: &LineSettings) -> Vec<String> {
    let mut out = Vec::new();
    if s.view.is_some() {
        out.push(view_name(s.view).to_string());
    }
    if let Some(m) = &s.mood {
        out.push(m.clone());
    }
    match s.camera {
        Some(true) => out.push("камера".into()),
        Some(false) => out.push("без камеры".into()),
        None => {}
    }
    if let Some(p) = s.pause {
        out.push(format!("пауза {p:.1} с"));
    }
    if s.voice.is_some() {
        out.push("голос".into());
    }
    if let Some(r) = &s.screen {
        out.push(format!("экран {r}"));
    }
    out
}

/// Поля настроек реплики в панели внизу карточки. Пусто — как у диалога или персонажа.
fn line_card_settings(ui: &mut Ui, who: &str, s: &mut LineSettings, around: &Around) -> bool {
    let mut changed = false;
    node_canvas::setting_row(ui, "вид", s.view.is_some(), |ui| {
        crate::editor::widgets::combo("view")
            .width(130.0)
            .selected_text(view_name(s.view))
            .show_ui(ui, |ui| {
                for v in [
                    None,
                    Some(View::Window),
                    Some(View::Bubble),
                    Some(View::Voiceover),
                ] {
                    changed |= ui.selectable_value(&mut s.view, v, view_name(v)).changed();
                }
            })
            .response
    });
    let speaker = around.speakers.iter().find(|x| x.id == who);
    let moods = speaker.map(|x| x.moods.as_slice()).unwrap_or_default();
    let bad = mood_unknown(who, s.mood.as_deref(), around);
    node_canvas::setting_row(ui, "настроение", s.mood.is_some(), |ui| {
        let text = match s.mood.as_deref() {
            None => RichText::new("как у персонажа").color(MUTED),
            Some(m) if bad => RichText::new(format!("{m} (нет картинки)")).color(BAD),
            Some(m) => RichText::new(m).color(TEXT),
        };
        crate::editor::widgets::combo("mood")
            .width(130.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(&mut s.mood, None, "— как у персонажа")
                    .changed();
                for m in moods {
                    changed |= ui
                        .selectable_value(&mut s.mood, Some(m.name.clone()), &m.name)
                        .changed();
                }
            })
            .response
    });
    node_canvas::setting_row(ui, "камера", s.camera.is_some(), |ui| {
        let name = |v: Option<bool>| match v {
            None => "как у диалога",
            Some(true) => "к говорящему",
            Some(false) => "стоит",
        };
        crate::editor::widgets::combo("camera")
            .width(130.0)
            .selected_text(name(s.camera))
            .show_ui(ui, |ui| {
                for v in [None, Some(true), Some(false)] {
                    changed |= ui.selectable_value(&mut s.camera, v, name(v)).changed();
                }
            })
            .response
    });
    node_canvas::setting_row(ui, "пауза после", s.pause.is_some(), |ui| {
        ui.horizontal(|ui| {
            let mut on = s.pause.is_some();
            if ui.checkbox(&mut on, "").changed() {
                s.pause = on.then_some(0.5);
                changed = true;
            }
            if let Some(p) = s.pause.as_mut() {
                changed |= ui
                    .add(
                        egui::DragValue::new(p)
                            .speed(0.05)
                            .range(0.0..=30.0)
                            .suffix(" с"),
                    )
                    .changed();
            }
        })
        .response
    });
    for (label, field, hint) in [
        ("голос", &mut s.voice, "файл звука"),
        // Мост «диалог → интерфейс» (МС.5): роль своего экрана игры, например phone.
        ("свой экран", &mut s.screen, "по виду реплики"),
    ] {
        node_canvas::setting_row(ui, label, field.is_some(), |ui| {
            let mut t = field.clone().unwrap_or_default();
            let r = ui.add(
                crate::editor::widgets::line(&mut t)
                    .id_salt(label)
                    .hint_text(hint)
                    .desired_width(130.0)
                    .margin(PAD_FIELD),
            );
            if r.changed() {
                *field = (!t.trim().is_empty()).then_some(t);
                changed = true;
            }
            r
        });
    }
    changed
}

/// Настройки «Сгенерировать»: длина и какие события модели можно вызывать.
fn generate_settings(ui: &mut Ui, words: &mut u32, allowed: &mut Vec<String>) -> bool {
    let mut changed = false;
    node_canvas::setting_row(ui, "слов не больше", false, |ui| {
        let r = ui.add(egui::DragValue::new(words).range(1..=200).speed(1.0));
        changed |= r.changed();
        r
    });
    ui.label(RichText::new("модель может:").size(12.5).color(MUTED));
    ui.horizontal_wrapped(|ui| {
        for (e, _, about) in EVENTS {
            let mut on = allowed.iter().any(|a| a == e);
            if ui
                .checkbox(&mut on, RichText::new(*e).size(FONT_SMALL))
                .on_hover_text(*about)
                .changed()
            {
                if on {
                    allowed.push((*e).to_string());
                } else {
                    allowed.retain(|a| a != e);
                }
                changed = true;
            }
        }
    });
    changed
}

/// Портрет говорящего и его настроение (Сю.17). Строки нет, если у персонажа нет картинок.
fn mood_row(ui: &mut Ui, who: &str, mood: &mut Option<String>, around: &Around) -> bool {
    let Some(s) = around.speakers.iter().find(|s| s.id == who) else {
        return false;
    };
    if s.moods.is_empty() {
        return false;
    }
    let mut changed = false;
    ui.horizontal(|ui| {
        let picked = reyvec_story::portraits::pick(&s.moods, mood.as_deref());
        let face = picked
            .and_then(|p| s.moods.iter().position(|m| m == p))
            .and_then(|i| s.faces.get(i).copied().flatten());
        let (rect, _) = ui.allocate_exact_size(vec2(FACE, FACE), Sense::hover());
        super::story_ui::portrait::medallion(ui, rect, face, &s.name, s.color);
        let known = mood
            .as_deref()
            .is_none_or(|m| s.moods.iter().any(|x| x.name.eq_ignore_ascii_case(m)));
        let text = match mood.as_deref() {
            None => RichText::new("настроение —").color(MUTED),
            Some(m) if known => RichText::new(m).color(TEXT),
            Some(m) => RichText::new(format!("{m} (нет картинки)")).color(BAD),
        };
        crate::editor::widgets::combo("mood")
            .width(150.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                changed |= ui
                    .selectable_value(mood, None, "— как у персонажа")
                    .changed();
                for m in &s.moods {
                    changed |= ui
                        .selectable_value(mood, Some(m.name.clone()), &m.name)
                        .changed();
                }
            });
    });
    changed
}

/// Тело карточки «Сцена» (Сю.24): фон, три места, музыка, затемнение.
/// «Открыть сцену»: пол, преграды и места рисуются в «Мире» (инструмент «Пол», Y).
fn open_scene_button(ui: &mut Ui, scene: &str, around: &Around) {
    if scene.trim().is_empty() {
        return;
    }
    if ui
        .button("Открыть сцену")
        .on_hover_text("В «Мире»: пол и преграды — инструмент «Пол» (Y), места — модулем")
        .clicked()
    {
        around.open.set(Some(scene.trim().to_owned()));
    }
}

fn scene_body(ui: &mut Ui, shot: &mut reyvec_story::Shot, around: &Around) -> bool {
    let mut changed = false;
    let path_field = |ui: &mut Ui, label: &str, hint: &str, path: &mut String| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(MUTED));
            ui.add(
                crate::editor::widgets::line(path)
                    .hint_text(hint)
                    .font(FontId::monospace(FONT_MONO))
                    .desired_width(f32::INFINITY)
                    .margin(PAD_FIELD),
            )
            .changed()
        })
        .inner
    };
    changed |= path_field(ui, "фон", "assets/pictures/….png", &mut shot.background);
    if reyvec_story::format::is_live(&shot.background) {
        open_scene_button(ui, &shot.background, around);
    }
    for spot in reyvec_story::Spot::ALL {
        ui.push_id(spot.name(), |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    vec2(64.0, 18.0),
                    egui::Label::new(RichText::new(spot.word()).color(MUTED)),
                );
                let slot = shot.actor_mut(spot);
                let shown = match slot {
                    None => (String::from("никого"), MUTED),
                    Some(a) => around
                        .speakers
                        .iter()
                        .find(|s| s.id == a.who)
                        .map_or_else(|| (a.who.clone(), BAD), |s| (s.name.clone(), s.color)),
                };
                crate::editor::widgets::combo("actor")
                    .width(150.0)
                    .selected_text(RichText::new(shown.0).color(shown.1))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(slot.is_none(), "никого").clicked() {
                            *slot = None;
                            changed = true;
                        }
                        for s in around.speakers {
                            let on = slot.as_ref().is_some_and(|a| a.who == s.id);
                            if ui
                                .selectable_label(on, RichText::new(&s.name).color(s.color))
                                .clicked()
                                && !on
                            {
                                *slot = Some(reyvec_story::Actor {
                                    who: s.id.clone(),
                                    ..Default::default()
                                });
                                changed = true;
                            }
                        }
                    });
            });
            if let Some(a) = shot.actor_mut(spot) {
                let mut mood = (!a.mood.is_empty()).then(|| a.mood.clone());
                if mood_row(ui, &a.who.clone(), &mut mood, around) {
                    a.mood = mood.unwrap_or_default();
                    changed = true;
                }
                // Своё место по ширине (Нв.4): 0 — левый край, 1 — правый.
                ui.horizontal(|ui| {
                    ui.add_space(64.0 + GAP_S);
                    let mut own = a.at.is_some();
                    if ui.checkbox(&mut own, "своё место").changed() {
                        a.at = own.then(|| reyvec_story::staging::spot_center(spot));
                        changed = true;
                    }
                    if let Some(at) = &mut a.at {
                        changed |= ui
                            .add(egui::DragValue::new(at).range(0.0..=1.0).speed(0.005))
                            .on_hover_text("0 — у левого края, 1 — у правого")
                            .changed();
                    }
                });
            }
        });
    }
    changed |= path_field(ui, "музыка", "assets/sounds/….ogg", &mut shot.music);
    // Постановка (Нв.4): переходы в секундах и приближение.
    let seconds = |ui: &mut Ui, label: &str, hint: &str, v: &mut f32| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).color(MUTED))
                .on_hover_text(hint);
            ui.add(
                egui::DragValue::new(v)
                    .range(0.0..=10.0)
                    .speed(0.05)
                    .suffix(" с"),
            )
            .changed()
        })
        .inner
    };
    changed |= seconds(
        ui,
        "затемнение",
        "Кадр темнеет и проявляется уже новым; реплика ждёт",
        &mut shot.fade,
    );
    changed |= seconds(
        ui,
        "растворение",
        "Старый фон плавно растворяется в новом",
        &mut shot.dissolve,
    );
    changed |= seconds(ui, "тряска", "Кадр трясётся и затихает", &mut shot.shake);
    changed |= seconds(ui, "вспышка", "Белая вспышка гаснет", &mut shot.flash);
    ui.horizontal(|ui| {
        ui.label(RichText::new("приближение").color(MUTED))
            .on_hover_text("1 — как есть, 1.3 — на 30 % крупнее; меняется плавно");
        let mut zoom = if shot.zoom > 0.0 { shot.zoom } else { 1.0 };
        if ui
            .add(
                egui::DragValue::new(&mut zoom)
                    .range(1.0..=3.0)
                    .speed(0.01)
                    .prefix("×"),
            )
            .changed()
        {
            shot.zoom = if zoom == 1.0 { 0.0 } else { zoom };
            changed = true;
        }
    });
    changed
}

/// Кто говорит: список персонажей диалога.
fn who_combo(ui: &mut Ui, who: &mut String, around: &Around) -> bool {
    let mut changed = false;
    let shown = around
        .speakers
        .iter()
        .find(|s| s.id == *who)
        .map_or_else(|| (who.clone(), BAD), |s| (s.name.clone(), s.color));
    crate::editor::widgets::combo("who")
        .width(150.0)
        .selected_text(RichText::new(shown.0).color(shown.1))
        .show_ui(ui, |ui| {
            for s in around.speakers {
                if ui
                    .selectable_label(*who == s.id, RichText::new(&s.name).color(s.color))
                    .clicked()
                {
                    *who = s.id.clone();
                    changed = true;
                }
            }
        });
    changed
}

/// Тело карточки; выходы (варианты ответа, «да» и «нет»…) — строками холста ниже.
fn card_body(ui: &mut Ui, n: &mut Node, around: &Around) -> bool {
    let mut changed = false;
    match n {
        Node::Line {
            who,
            text,
            settings,
            choices,
            next,
            ..
        } => {
            ui.horizontal(|ui| {
                changed |= who_combo(ui, who, around);
                face(ui, who, settings.mood.as_deref(), around);
            });
            changed |= ui
                .add(
                    TextEdit::multiline(text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Что говорит персонаж")
                        .margin(PAD_FIELD),
                )
                .changed();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("+ вариант ответа").color(GOOD))
                            .frame(false),
                    )
                    .clicked()
                {
                    choices.push(Choice {
                        text: String::new(),
                        when: String::new(),
                        next: String::new(),
                        key: String::new(),
                    });
                    changed = true;
                }
            });
            if !choices.is_empty() && !next.is_empty() {
                // Были варианты и «дальше» сразу: «дальше» не действует, убираем.
                next.clear();
                changed = true;
            }
        }
        Node::Generate {
            who,
            task,
            fallback,
            ..
        } => {
            changed |= who_combo(ui, who, around);
            changed |= ui
                .add(
                    TextEdit::multiline(task)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Задача для модели: о чём сказать")
                        .margin(PAD_FIELD),
                )
                .changed();
            changed |= ui
                .add(
                    TextEdit::multiline(fallback)
                        .desired_rows(1)
                        .desired_width(f32::INFINITY)
                        .hint_text("Запасной текст: звучит, если модели нет")
                        .margin(PAD_FIELD),
                )
                .changed();
        }
        Node::Check { when, .. } => {
            changed |= cond_field(ui, when, "kuznec.znakom and hero.money >= 10");
        }
        Node::Chance { percent, .. } => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("вероятность, %").color(TEXT_DIM));
                changed |= ui
                    .add(egui::DragValue::new(percent).range(0.0..=100.0).speed(1.0))
                    .changed();
            });
        }
        Node::Random { next, .. } => {
            ui.horizontal(|ui| {
                if ui
                    .add(egui::Button::new(RichText::new("+ стрелка").color(GOOD)).frame(false))
                    .clicked()
                {
                    next.push(String::new());
                    changed = true;
                }
                if next.len() > 1
                    && ui
                        .add(
                            egui::Button::new(RichText::new("− стрелка").color(MUTED)).frame(false),
                        )
                        .clicked()
                {
                    next.pop();
                    changed = true;
                }
            });
        }
        Node::Set { changes, .. } => {
            let mut drop = None;
            for (i, c) in changes.iter_mut().enumerate() {
                let (ch, del) = change_row(ui, c, ("var", i), 110.0);
                changed |= ch;
                if del {
                    drop = Some(i);
                }
            }
            if let Some(i) = drop {
                changes.remove(i);
                changed = true;
            }
            if ui
                .add(egui::Button::new(RichText::new("+ переменная").color(GOOD)).frame(false))
                .clicked()
            {
                changes.push(Change {
                    var: String::new(),
                    to: Some(Value::Bool(true)),
                    add: None,
                });
                changed = true;
            }
        }
        Node::Event { name, args, .. } => {
            ui.horizontal(|ui| {
                // Готовые события сюжета: задания (Сю.1), память и отношения (Сю.9).
                let pick =
                    crate::editor::story_ui::icon_only(ui, "chevron-down", "Готовые события");
                egui::Popup::menu(&pick).show(|ui| {
                    ui.set_min_width(300.0);
                    for (e, a, about) in EVENTS {
                        if ui
                            .button(format!("{e}  ({a})"))
                            .on_hover_text(*about)
                            .clicked()
                        {
                            *name = (*e).to_string();
                            changed = true;
                        }
                    }
                });
                changed |= ui
                    .add(
                        crate::editor::widgets::line(name)
                            .hint_text("quest.start")
                            .font(FontId::monospace(FONT_MONO))
                            .desired_width(f32::INFINITY)
                            .margin(PAD_FIELD),
                    )
                    .changed();
            });
            changed |= args_field(ui, args);
        }
        Node::Run { func, args, .. } => {
            changed |= ui
                .add(
                    crate::editor::widgets::line(func)
                        .hint_text("имя функции Luau")
                        .font(FontId::monospace(FONT_MONO))
                        .desired_width(f32::INFINITY)
                        .margin(PAD_FIELD),
                )
                .changed();
            changed |= args_field(ui, args);
        }
        Node::Wait { seconds, .. } => {
            ui.horizontal(|ui| {
                let mut press = seconds.is_none();
                if ui.checkbox(&mut press, "до нажатия").changed() {
                    *seconds = if press { None } else { Some(1.0) };
                    changed = true;
                }
                if let Some(s) = seconds.as_mut() {
                    changed |= ui
                        .add(
                            egui::DragValue::new(s)
                                .range(0.0..=60.0)
                                .speed(0.05)
                                .suffix(" с"),
                        )
                        .changed();
                }
            });
        }
        Node::Scene { shot, .. } => changed |= scene_body(ui, shot, around),
        Node::Play { scene, .. } => {
            ui.horizontal(|ui| {
                ui.label(RichText::new("сцена").color(MUTED));
                changed |= ui
                    .add(
                        crate::editor::widgets::line(scene)
                            .hint_text("scenes/….rscene")
                            .desired_width(f32::INFINITY)
                            .margin(PAD_FIELD),
                    )
                    .changed();
            });
            ui.label(
                RichText::new("Вернуться в сюжет: story.resume() в скрипте сцены").color(MUTED),
            );
            open_scene_button(ui, scene, around);
        }
        Node::Jump { dialog, node, .. } => {
            crate::editor::widgets::combo("jump")
                .width(ui.available_width())
                .selected_text(if dialog.is_empty() {
                    "выберите диалог"
                } else {
                    dialog.as_str()
                })
                .show_ui(ui, |ui| {
                    for d in around.dialogs {
                        if ui.selectable_label(d == dialog, d).clicked() {
                            *dialog = d.clone();
                            node.clear();
                            changed = true;
                        }
                    }
                });
        }
        Node::End { ending, .. } => {
            ui.label(RichText::new("разговор окончен").color(MUTED));
            changed |= ui
                .add(
                    crate::editor::widgets::line(ending)
                        .hint_text("название концовки (пусто — просто конец)")
                        .desired_width(f32::INFINITY)
                        .margin(PAD_FIELD),
                )
                .on_hover_text("С названием это одна из концовок истории (Сю.25)")
                .changed();
        }
    }
    changed
}

fn choice_fields(ui: &mut Ui, c: &mut Choice, i: usize) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        changed |= ui
            .add(
                crate::editor::widgets::line(&mut c.text)
                    .id_salt(("choice", i))
                    .hint_text(format!("Ответ {}", i + 1))
                    .desired_width(f32::INFINITY)
                    .margin(PAD_FIELD),
            )
            .changed();
        // Условие — под текстом ответа, с того же отступа, что и буквы в поле.
        ui.horizontal(|ui| {
            ui.add_space(PAD_FIELD.left as f32);
            let font = FontId::monospace(FONT_SMALL);
            changed |= labeled_code(
                ui,
                "если",
                FONT_SMALL,
                crate::editor::widgets::line(&mut c.when)
                    .id_salt(("when", i))
                    .hint_text("всегда")
                    .font(font.clone())
                    .desired_width(f32::INFINITY)
                    .margin(Margin::ZERO)
                    .frame(Frame::NONE),
                font,
            );
        });
    });
    changed
}

fn cond_field(ui: &mut Ui, when: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        let font = FontId::monospace(FONT_MONO);
        labeled_code(
            ui,
            "если",
            FONT_BODY,
            crate::editor::widgets::line(when)
                .hint_text(hint)
                .font(font.clone())
                .desired_width(f32::INFINITY)
                .margin(PAD_FIELD),
            font,
        )
    })
    .inner
}

/// Поле с кодом и подписью слева («если»). Подпись стоит на одной линии букв с текстом поля:
/// у шрифта интерфейса и моноширинного разная высота, и выравнивание по центру сдвигало её
/// вниз. Возвращает, поменялся ли текст.
pub(crate) fn labeled_code(
    ui: &mut Ui,
    label: &str,
    size: f32,
    edit: TextEdit<'_>,
    font: FontId,
) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), FontId::proportional(size), MUTED);
    let (slot, _) = ui.allocate_exact_size(vec2(galley.size().x, 0.0), Sense::hover());
    let out = edit.show(ui);
    let probe = ui.painter().layout_no_wrap("x".to_string(), font, MUTED);
    let y = out.galley_pos.y + baseline(&probe) - baseline(&galley);
    ui.painter().galley(Pos2::new(slot.min.x, y), galley, MUTED);
    out.response.response.changed()
}

/// Линия букв первой строки, от верха текста.
fn baseline(g: &egui::Galley) -> f32 {
    g.rows
        .first()
        .and_then(|r| r.row.glyphs.first().map(|gl| r.pos.y + gl.pos.y))
        .unwrap_or(g.size().y * 0.8)
}

fn args_field(ui: &mut Ui, args: &mut Vec<Value>) -> bool {
    let mut text = args
        .iter()
        .map(|v| match v {
            Value::Text(t) => t.clone(),
            other => other.show(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let r = ui.add(
        crate::editor::widgets::line(&mut text)
            .hint_text("аргументы через запятую")
            .font(FontId::monospace(FONT_MONO))
            .desired_width(f32::INFINITY)
            .margin(PAD_FIELD),
    );
    if r.changed() {
        *args = text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(parse_value)
            .collect();
        return true;
    }
    false
}

/// Текст поля аргумента → значение: число, да/нет или текст.
pub(crate) fn parse_value(s: &str) -> Value {
    match s {
        "true" | "да" => Value::Bool(true),
        "false" | "нет" => Value::Bool(false),
        _ => s
            .parse::<i64>()
            .map(Value::Int)
            .or_else(|_| s.parse::<f64>().map(Value::Float))
            .unwrap_or_else(|_| Value::Text(s.to_string())),
    }
}

/// Строка «переменная = значение» или «переменная += число» с крестиком. Возвращает
/// (поменялась, убрать). Та же строка — в наградах задания.
pub(crate) fn change_row(
    ui: &mut Ui,
    c: &mut Change,
    salt: impl std::hash::Hash + std::fmt::Debug + Copy,
    width: f32,
) -> (bool, bool) {
    let mut changed = false;
    let mut drop = false;
    // В узкой карточке схемы имя переменной занимает всю строку, а знак и значение идут
    // строкой ниже: в одну строку имя обрезалось, а галочка и крестик слипались.
    let stacked = ui.available_width() < 320.0;
    let var = |ui: &mut Ui, text: &mut String, width: f32| {
        ui.add(
            crate::editor::widgets::line(text)
                .id_salt(("change-var", salt))
                .hint_text("переменная")
                .font(FontId::monospace(FONT_MONO))
                .desired_width(width)
                .margin(PAD_FIELD),
        )
        .changed()
    };
    let cross = |ui: &mut Ui, drop: &mut bool| {
        if crate::editor::story_ui::icon_only(ui, "x", "Убрать").clicked() {
            *drop = true;
        }
    };
    if stacked {
        ui.horizontal(|ui| {
            let w = ui.available_width() - 22.0;
            changed |= var(ui, &mut c.var, w);
            cross(ui, &mut drop);
        });
    }
    ui.horizontal(|ui| {
        if !stacked {
            changed |= var(ui, &mut c.var, width);
        }
        let mut add = c.add.is_some();
        crate::editor::widgets::combo(("change-op", salt))
            .width(40.0)
            .selected_text(if add { "+=" } else { "=" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut add, false, "= записать");
                ui.selectable_value(&mut add, true, "+= прибавить");
            });
        if add != c.add.is_some() {
            if add {
                c.add = Some(1.0);
                c.to = None;
            } else {
                c.add = None;
                c.to = Some(Value::Bool(true));
            }
            changed = true;
        }
        if let Some(a) = c.add.as_mut() {
            changed |= ui.add(egui::DragValue::new(a).speed(0.1)).changed();
        } else if let Some(v) = c.to.as_mut() {
            ui.push_id(("change-val", salt), |ui| {
                changed |= value_field(ui, v, 0);
            });
        }
        if !stacked {
            cross(ui, &mut drop);
        }
    });
    (changed, drop)
}

fn value_field(ui: &mut Ui, v: &mut Value, i: usize) -> bool {
    match v {
        Value::Bool(b) => ui.checkbox(b, if *b { "да" } else { "нет" }).changed(),
        Value::Int(n) => ui.add(egui::DragValue::new(n)).changed(),
        Value::Float(f) => ui.add(egui::DragValue::new(f).speed(0.1)).changed(),
        Value::Text(t) => ui
            .add(
                crate::editor::widgets::line(t)
                    .id_salt(("val", i))
                    .desired_width(70.0)
                    .margin(PAD_FIELD),
            )
            .changed(),
    }
}

/// Первый вид схемы на месте `screen`: всё, если влезает с приближением не мельче 0,9;
/// иначе левый край схемы (начало разговора) при 0,9, чтобы текст на карточках читался.
fn fit(d: &Dialog, screen: Rect) -> TSTransform {
    let mut r = Rect::NOTHING;
    for n in &d.nodes {
        let (x, y) = node_at(n);
        r = r.union(Rect::from_min_size(Pos2::new(x, y), vec2(LINE_W, 220.0)));
    }
    if !r.is_positive() {
        return TSTransform::from_translation(screen.center().to_vec2());
    }
    let r = r.expand(60.0);
    let zoom = (screen.width() / r.width()).min(screen.height() / r.height());
    let zoom = zoom.clamp(0.9, 1.0);
    let translation = if screen.width() / zoom >= r.width() {
        screen.center().to_vec2() - r.center().to_vec2() * zoom
    } else {
        vec2(
            screen.min.x - r.min.x * zoom,
            screen.center().y - r.center().y * zoom,
        )
    };
    TSTransform::new(translation, zoom)
}

/// Поля рамки группы вокруг карточек и место под подпись.
const GROUP_PAD: f32 = 16.0;
const GROUP_TITLE: f32 = 22.0;
const GROUP_FILL: Color32 = Color32::from_rgba_premultiplied(40, 46, 60, 60);
const GROUP_STROKE: Color32 = Color32::from_rgb(70, 78, 96);

/// Насколько копия правее и ниже оригинала.
const PASTE_SHIFT: f32 = 40.0;

/// Метка текста карточек в буфере обмена: чужой текст карточками не считается.
const CARDS_MARK: &str = "// reyvec: карточки диалога\n";

/// Карточки `ids` диалога текстом для буфера обмена (RON со строкой-меткой).
fn cards_text(d: &Dialog, ids: &[String]) -> String {
    let nodes: Vec<&Node> = d
        .nodes
        .iter()
        .filter(|n| ids.iter().any(|i| i == n.id()))
        .collect();
    let body =
        ron::ser::to_string_pretty(&nodes, ron::ser::PrettyConfig::default()).unwrap_or_default();
    format!("{CARDS_MARK}{body}")
}

/// Карточки из буфера обмена; не наш текст — `None`.
fn parse_cards(text: &str) -> Option<Vec<Node>> {
    let body = text.strip_prefix(CARDS_MARK)?;
    let nodes: Vec<Node> = ron::from_str(body).ok()?;
    (!nodes.is_empty()).then_some(nodes)
}

fn set_id(n: &mut Node, new: String) {
    match n {
        Node::Line { id, .. }
        | Node::Generate { id, .. }
        | Node::Check { id, .. }
        | Node::Set { id, .. }
        | Node::Event { id, .. }
        | Node::Run { id, .. }
        | Node::Jump { id, .. }
        | Node::Random { id, .. }
        | Node::Chance { id, .. }
        | Node::Wait { id, .. }
        | Node::Play { id, .. }
        | Node::Scene { id, .. }
        | Node::End { id, .. } => *id = new,
    }
}

/// Свои ключи перевода копии не нужны: её строки переводятся отдельно.
fn clear_keys(n: &mut Node) {
    match n {
        Node::Line { key, choices, .. } => {
            key.clear();
            for c in choices {
                c.key.clear();
            }
        }
        Node::Generate { key, .. } => key.clear(),
        _ => {}
    }
}

fn free_id(d: &Dialog, base: &str) -> String {
    (1..)
        .map(|i| format!("{base}_{i}"))
        .find(|id| d.node(id).is_none())
        .unwrap_or_default()
}

fn node_at(n: &Node) -> (f32, f32) {
    match n {
        Node::Line { at, .. }
        | Node::Generate { at, .. }
        | Node::Check { at, .. }
        | Node::Set { at, .. }
        | Node::Event { at, .. }
        | Node::Run { at, .. }
        | Node::Jump { at, .. }
        | Node::Random { at, .. }
        | Node::Chance { at, .. }
        | Node::Wait { at, .. }
        | Node::Play { at, .. }
        | Node::Scene { at, .. }
        | Node::End { at, .. } => *at,
    }
}

fn at_mut(n: &mut Node) -> &mut (f32, f32) {
    match n {
        Node::Line { at, .. }
        | Node::Generate { at, .. }
        | Node::Check { at, .. }
        | Node::Set { at, .. }
        | Node::Event { at, .. }
        | Node::Run { at, .. }
        | Node::Jump { at, .. }
        | Node::Random { at, .. }
        | Node::Chance { at, .. }
        | Node::Wait { at, .. }
        | Node::Play { at, .. }
        | Node::Scene { at, .. }
        | Node::End { at, .. } => at,
    }
}

/// Выходы карточки по порядку.
fn ports(n: &Node) -> Vec<Port> {
    match n {
        Node::Line { choices, .. } if !choices.is_empty() => {
            (0..choices.len()).map(Port::Choice).collect()
        }
        Node::Line { .. }
        | Node::Generate { .. }
        | Node::Set { .. }
        | Node::Event { .. }
        | Node::Run { .. }
        | Node::Wait { .. }
        | Node::Play { .. }
        | Node::Scene { .. } => vec![Port::Next],
        Node::Check { .. } | Node::Chance { .. } => vec![Port::Yes, Port::No],
        Node::Random { next, .. } => (0..next.len()).map(Port::Rand).collect(),
        Node::Jump { .. } | Node::End { .. } => Vec::new(),
    }
}

fn target(n: &Node, p: Port) -> &str {
    match (n, p) {
        (Node::Line { choices, .. }, Port::Choice(i)) => choices.get(i).map_or("", |c| &c.next),
        (
            Node::Line { next, .. }
            | Node::Generate { next, .. }
            | Node::Set { next, .. }
            | Node::Event { next, .. }
            | Node::Run { next, .. }
            | Node::Wait { next, .. }
            | Node::Play { next, .. }
            | Node::Scene { next, .. },
            Port::Next,
        ) => next,
        (Node::Check { yes, .. } | Node::Chance { yes, .. }, Port::Yes) => yes,
        (Node::Check { no, .. } | Node::Chance { no, .. }, Port::No) => no,
        (Node::Random { next, .. }, Port::Rand(i)) => next.get(i).map_or("", String::as_str),
        _ => "",
    }
}

fn set_target(n: &mut Node, p: Port, to: String) {
    match (n, p) {
        (Node::Line { choices, .. }, Port::Choice(i)) => {
            if let Some(c) = choices.get_mut(i) {
                c.next = to;
            }
        }
        (
            Node::Line { next, .. }
            | Node::Generate { next, .. }
            | Node::Set { next, .. }
            | Node::Event { next, .. }
            | Node::Run { next, .. }
            | Node::Wait { next, .. }
            | Node::Play { next, .. }
            | Node::Scene { next, .. },
            Port::Next,
        ) => *next = to,
        (Node::Check { yes, .. } | Node::Chance { yes, .. }, Port::Yes) => *yes = to,
        (Node::Check { no, .. } | Node::Chance { no, .. }, Port::No) => *no = to,
        (Node::Random { next, .. }, Port::Rand(i)) => {
            if let Some(t) = next.get_mut(i) {
                *t = to;
            }
        }
        _ => {}
    }
}

/// Места карточек для «Разложить»: столбец = число шагов от начала (недостижимые — в
/// последнем столбце), высота — по прошлому кадру или по оценке.
fn arrange(d: &Dialog, rects: &HashMap<String, Rect>) -> HashMap<String, (f32, f32)> {
    const COLUMN: f32 = LINE_W + 90.0;
    const ROW_GAP: f32 = 40.0;
    let index: HashMap<&str, usize> = d
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id(), i))
        .collect();
    // Столбец — самый длинный путь от начала без возвратов назад: конец разговора стоит
    // правее всех реплик перед ним, стрелки идут слева направо. Возвраты (стрелка на
    // карточку, через которую уже прошли) в счёт не идут, иначе столбцы росли бы без конца.
    let next = |i: usize| -> Vec<usize> {
        let n = &d.nodes[i];
        ports(n)
            .into_iter()
            .filter_map(|p| index.get(target(n, p)).copied())
            .collect()
    };
    let mut order = Vec::new();
    let mut state = vec![0u8; d.nodes.len()]; // 0 не был, 1 на пути, 2 пройден
    let mut back = std::collections::HashSet::new();
    if let Some(&s) = d.start_node().and_then(|s| index.get(s)) {
        let mut stack = vec![(s, 0usize)];
        state[s] = 1;
        while let Some(&mut (i, ref mut k)) = stack.last_mut() {
            let outs = next(i);
            if let Some(&j) = outs.get(*k) {
                *k += 1;
                match state[j] {
                    0 => {
                        state[j] = 1;
                        stack.push((j, 0));
                    }
                    1 => {
                        back.insert((i, j));
                    }
                    _ => {}
                }
            } else {
                state[i] = 2;
                order.push(i);
                stack.pop();
            }
        }
    }
    let mut depth: Vec<Option<usize>> = vec![None; d.nodes.len()];
    if let Some(&first) = order.last() {
        depth[first] = Some(0);
    }
    for &i in order.iter().rev() {
        let Some(di) = depth[i] else { continue };
        for j in next(i) {
            if !back.contains(&(i, j)) && depth[j].is_none_or(|dj| dj < di + 1) {
                depth[j] = Some(di + 1);
            }
        }
    }
    let last = depth.iter().flatten().max().map_or(0, |m| m + 1);
    let mut columns: Vec<Vec<usize>> = vec![Vec::new(); last + 1];
    for (i, dep) in depth.iter().enumerate() {
        columns[dep.unwrap_or(last)].push(i);
    }
    let height = |n: &Node| {
        rects
            .get(n.id())
            .map_or_else(|| card_height(n), |r| r.height())
    };
    // По высоте карточка встаёт напротив тех, кто к ней ведёт (середина между ними): цепочка
    // реплик идёт ровной строкой, а длинная стрелка из ветки не режет её карточки.
    let mut into: Vec<Vec<usize>> = vec![Vec::new(); d.nodes.len()];
    for i in 0..d.nodes.len() {
        for j in next(i) {
            if !back.contains(&(i, j)) {
                into[j].push(i);
            }
        }
    }
    let mut middle: Vec<Option<f32>> = vec![None; d.nodes.len()];
    let mut out = HashMap::new();
    for (c, col) in columns.iter().enumerate() {
        let total: f32 = col
            .iter()
            .map(|&i| height(&d.nodes[i]) + ROW_GAP)
            .sum::<f32>()
            - ROW_GAP;
        // Желаемая середина: по ведущим слева, без них — как раньше, столбец по центру.
        let mut stacked = -total / 2.0;
        let mut want: Vec<(f32, usize)> = col
            .iter()
            .map(|&i| {
                let h = height(&d.nodes[i]);
                let own = stacked + h / 2.0;
                stacked += h + ROW_GAP;
                let from: Vec<f32> = into[i].iter().filter_map(|&p| middle[p]).collect();
                let y = if c == 0 || from.is_empty() {
                    own
                } else {
                    from.iter().sum::<f32>() / from.len() as f32
                };
                (y, i)
            })
            .collect();
        want.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut floor = f32::MIN;
        for (y, i) in want {
            let n = &d.nodes[i];
            let h = height(n);
            let top = (y - h / 2.0).max(floor);
            middle[i] = Some(top + h / 2.0);
            floor = top + h + ROW_GAP;
            out.insert(n.id().to_string(), (c as f32 * COLUMN, top.round()));
        }
    }
    out
}

/// Высота карточки, пока её не нарисовали (свёрнутые «Настройки», масштаб 1). Мерено по
/// снимку редактора: реплика 248 и по 83 на вариант ответа, «Переменная» 198, «Развилка» 167.
fn card_height(n: &Node) -> f32 {
    match n {
        Node::Line { choices, .. } => 250.0 + 85.0 * choices.len() as f32,
        Node::Set { changes, .. } => 160.0 + 40.0 * changes.len() as f32,
        _ => 170.0,
    }
}

/// Подпись шага правки полей: «правка «hello»» — карточка, которую поменяли.
fn edit_label(before: &Dialog, after: &Dialog) -> String {
    let changed = after.nodes.iter().find(|n| {
        before
            .nodes
            .iter()
            .find(|b| b.id() == n.id())
            .is_none_or(|b| format!("{b:?}") != format!("{n:?}"))
    });
    match changed {
        Some(n) => format!("правка «{}»", n.id()),
        None => "правка диалога".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Жн.21: карточка «Игра» и «Сцена» с живым фоном открывают свою сцену — там
    /// рисуют пол, преграды и места.
    #[test]
    fn play_card_opens_its_scene() {
        let ctx = egui::Context::default();
        let open = std::cell::Cell::new(None);
        let around = Around {
            speakers: &[],
            dialogs: &[],
            open: &open,
        };
        let mut rect = Rect::NOTHING;
        let mut frame = |events: Vec<egui::Event>, rect: &mut Rect| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 400.0))),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |u| {
                egui::CentralPanel::default().show(u, |ui| {
                    let r = ui.scope(|ui| open_scene_button(ui, "scenes/les-1.rscene", &around));
                    *rect = r.response.rect;
                });
            });
            out.textures_delta.clear();
        };
        frame(Vec::new(), &mut rect);
        let at = rect.center();
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(at), press(true)], &mut rect);
        frame(vec![press(false)], &mut rect);
        assert_eq!(open.take().as_deref(), Some("scenes/les-1.rscene"));
    }

    use reyvec_story::Story;

    fn privet() -> Dialog {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        s.dialogs["kuznec.privet"].clone()
    }

    #[test]
    fn cards_use_canvas_bases_and_line_settings_marks() {
        assert_eq!(Kind::Line.base(), Base::Line);
        assert_eq!(Kind::Check.base(), Base::Branch);
        assert_eq!(Kind::Jump.base(), Base::Subgraph);
        assert_eq!(Kind::Set.base(), Base::Action);
        // У каждого вида карточки есть шапка: «пилюль» в диалоге нет.
        assert!(KINDS.iter().all(|k| k.base().has_header()));
        // Своих настроек больше двух — полоса свёрнута, фишки говорят, что задано.
        const { assert!(LINE_SETTINGS > node_canvas::INLINE_SETTINGS) };
        let s = LineSettings {
            view: Some(View::Bubble),
            mood: Some("zloy".into()),
            camera: Some(true),
            pause: Some(0.5),
            ..Default::default()
        };
        assert_eq!(
            line_marks(&s),
            ["над головой", "zloy", "камера", "пауза 0.5 с"]
        );
        assert!(line_marks(&LineSettings::default()).is_empty());
    }

    #[test]
    fn arrange_puts_start_first_and_keeps_cards_apart() {
        let (s, _) = Story::from_texts(reyvec_story::EXAMPLE);
        for d in s.dialogs.values() {
            let place = arrange(d, &HashMap::new());
            assert_eq!(place.len(), d.nodes.len());
            assert_eq!(place[d.start_node().unwrap()].0, 0.0);
            for a in &d.nodes {
                for b in &d.nodes {
                    let (pa, pb) = (place[a.id()], place[b.id()]);
                    if a.id() != b.id() && pa.0 == pb.0 {
                        assert!((pa.1 - pb.1).abs() >= 110.0, "{} и {}", a.id(), b.id());
                    }
                }
            }
            let mut v: Vec<_> = place.iter().collect();
            v.sort_by(|a, b| a.0.cmp(b.0));
            println!("{}: {v:?}", d.id);
        }
    }

    /// Карточки диалогов демо не лежат друг на друге (раньше у лесника «snova» закрывала
    /// «zapomnit»).
    #[test]
    fn demo_dialog_cards_do_not_overlap() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for dir in [
            root.join("../../games/demo/story"),
            root.join("../../games/novella/story"),
            root.join("tests/syuzhet-proba/story"),
        ] {
            let (s, problems) = Story::load_dir(&dir);
            assert!(problems.is_empty(), "{problems:?}");
            assert!(!s.dialogs.is_empty());
            for d in s.dialogs.values() {
                let rect = |n: &Node| {
                    let (x, y) = node_at(n);
                    Rect::from_min_size(egui::pos2(x, y), egui::vec2(LINE_W, card_height(n)))
                };
                for (i, a) in d.nodes.iter().enumerate() {
                    for b in &d.nodes[i + 1..] {
                        assert!(
                            !rect(a).intersects(rect(b)),
                            "{}: «{}» и «{}» лежат друг на друге",
                            d.id,
                            a.id(),
                            b.id()
                        );
                    }
                }
            }
        }
    }

    /// Конец разговора — правее всех реплик перед ним (раньше «Разложить» ставила его
    /// по кратчайшему пути во второй столбец, и стрелка шла назад через всю схему).
    #[test]
    fn arrange_puts_the_end_after_the_longest_branch() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../games/demo/story");
        let (s, _) = Story::load_dir(&dir);
        let d = &s.dialogs["lesnik.vstrecha"];
        let place = arrange(d, &HashMap::new());
        let right = place.values().map(|p| p.0).fold(f32::MIN, f32::max);
        assert_eq!(place["konec"].0, right, "{place:?}");
        assert!(place["konec"].0 > place["berezhis"].0);
    }

    #[test]
    fn ports_and_targets_cover_all_arrows() {
        let d = privet();
        for n in &d.nodes {
            let mut by_ports: Vec<&str> = ports(n).into_iter().map(|p| target(n, p)).collect();
            let mut by_node = n.targets();
            by_ports.sort();
            by_node.sort();
            assert_eq!(by_ports, by_node, "{}", n.id());
        }
    }

    #[test]
    fn add_remove_undo_redo() {
        let mut g = DialogGraph::default();
        let mut d = privet();
        let before = format!("{:?}", d.nodes);
        let id = g.add(&mut d, Kind::Check, "kuznec");
        assert_eq!(id, "razvilka_1");
        assert_eq!(d.nodes.len(), 15);
        // Удаление «vopros» обрывает стрелки, что в неё вели.
        g.remove(&mut d, "vopros");
        assert!(d.node("vopros").is_none());
        let Some(Node::Line { next, .. }) = d.node("chuzhak") else {
            panic!()
        };
        assert!(next.is_empty());
        assert_eq!(g.labels(&d.id), (Some("удаление «vopros»"), None));
        assert!(g.undo(&mut d));
        assert!(d.node("vopros").is_some());
        assert_eq!(
            g.labels(&d.id),
            (Some("новая карточка"), Some("удаление «vopros»"))
        );
        assert!(g.undo(&mut d));
        assert_eq!(format!("{:?}", d.nodes), before);
        assert!(!g.undo(&mut d));
        assert!(g.redo(&mut d));
        assert_eq!(d.nodes.len(), 15);
    }

    /// Схема на общем холсте узлов: все карточки показаны и дают места (для «Разложить»,
    /// мини-карты и перехода по ссылке), а просто показ диалог не меняет.
    #[test]
    fn canvas_shows_every_card_and_keeps_the_dialog() {
        let ctx = egui::Context::default();
        let mut g = DialogGraph::default();
        let mut d = privet();
        let before = format!("{:?}", d.nodes);
        let around = Around {
            speakers: &[],
            dialogs: &[],
            open: &std::cell::Cell::new(None),
        };
        let raw = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1400.0, 900.0))),
            ..Default::default()
        };
        for _ in 0..3 {
            let mut out = ctx.run_ui(raw(), |u| {
                egui::CentralPanel::default().show(u, |ui| {
                    assert!(!g.draw(ui, &mut d, &around));
                });
            });
            out.textures_delta.clear();
        }
        assert_eq!(g.rects.len(), d.nodes.len());
        assert_eq!(format!("{:?}", d.nodes), before);
        // Переход по ссылке на карточку: выбрана и подсвечена, вид подъедет к ней.
        g.focus(&d.id, "vopros");
        assert_eq!(g.selected.as_deref(), Some("vopros"));
    }

    /// Стрелка, протянутая мышью, — это выход карточки в диалоге; один шаг отмены.
    #[test]
    fn copied_cards_paste_with_new_names_and_inner_arrows() {
        let mut d = privet();
        let mut g = DialogGraph::default();
        let a = d.nodes[0].id().to_string();
        // Карточка, куда ведёт первая, — тоже в группе.
        let b = ports(&d.nodes[0])
            .into_iter()
            .map(|p| target(&d.nodes[0], p).to_string())
            .find(|t| !t.is_empty())
            .expect("у первой карточки есть стрелка");
        let text = cards_text(&d, &[a.clone(), b.clone()]);
        let before = d.nodes.len();
        let new = g.paste(&mut d, &text).unwrap();
        assert_eq!(d.nodes.len(), before + 2);
        assert!(new.iter().all(|id| *id != a && *id != b), "{new:?}");
        // Копия первой ведёт к копии второй, а не к оригиналу.
        let copy = d.node(&new[0]).unwrap();
        let to: Vec<String> = ports(copy)
            .into_iter()
            .map(|p| target(copy, p).to_string())
            .collect();
        assert!(to.contains(&new[1]), "{to:?}");
        // Копии правее и ниже, ключи переводов свои.
        let (x0, y0) = node_at(d.node(&a).unwrap());
        let (x1, y1) = node_at(copy);
        assert_eq!((x1 - x0, y1 - y0), (PASTE_SHIFT, PASTE_SHIFT));
        // Вставить ещё раз — имена опять свободные; Ctrl+Z убирает вставку.
        let again = g.paste(&mut d, &text).unwrap();
        assert!(again.iter().all(|id| !new.contains(id)));
        assert!(g.undo(&mut d));
        assert_eq!(d.nodes.len(), before + 2);
        // Чужой текст карточками не считается.
        assert!(g.paste(&mut d, "просто текст").is_none());
    }

    #[test]
    fn group_frames_follow_cards_and_survive_the_file() {
        let mut d = privet();
        let mut g = DialogGraph::default();
        let a = d.nodes[0].id().to_string();
        let b = d.nodes[1].id().to_string();
        assert!(!g.group(&mut d, &[]));
        assert!(g.group(&mut d, &[a.clone(), b.clone()]));
        assert_eq!(d.groups[0].title, "Группа 1");
        // Карточку в новую рамку — из старой она уходит.
        assert!(g.group(&mut d, std::slice::from_ref(&b)));
        assert_eq!(d.groups[0].nodes, vec![a.clone()]);
        assert_eq!(d.groups[1].title, "Группа 2");
        // Рамка — вокруг карточек, с местом под подпись.
        g.rects.insert(
            a.clone(),
            Rect::from_min_size(Pos2::new(0.0, 0.0), vec2(100.0, 50.0)),
        );
        let frames = g.frames(&d);
        assert_eq!(frames.len(), 1, "у второй рамки мест карточек ещё нет");
        assert!(frames[0].1.contains_rect(g.rects[&a]));
        // Файл диалога хранит рамки.
        let text = reyvec_story::format::write(&d);
        let back: Dialog = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME)
            .from_str(&text)
            .unwrap();
        assert_eq!(back.groups, d.groups);
        // Удалили карточку — пустая рамка исчезла.
        g.remove(&mut d, &b);
        assert_eq!(d.groups.len(), 1);
        assert!(g.ungroup(&mut d, 0));
        assert!(d.groups.is_empty());
        assert!(g.undo(&mut d));
        assert_eq!(d.groups.len(), 1);
    }

    #[test]
    fn canvas_wire_sets_the_target() {
        let mut d = privet();
        let i = d.nodes.iter().position(|n| n.id() == "chuzhak").unwrap();
        let j = d.nodes.iter().position(|n| n.id() == "proshchai").unwrap();
        let mut snarl = Snarl::new();
        for k in 0..d.nodes.len() {
            snarl.insert_node(Pos2::ZERO, k);
        }
        let around = Around {
            speakers: &[],
            dialogs: &[],
            open: &std::cell::Cell::new(None),
        };
        let mut view = CanvasView::default();
        let mut c = Canvas {
            start: String::new(),
            d: &mut d,
            around: &around,
            view: &mut view,
            viewport: Rect::ZERO,
            pass: 0,
            selected: None,
            playing: None,
            changed: false,
            undo: None,
            act: None,
            rects: HashMap::new(),
            frames: Vec::new(),
        };
        let from = snarl.out_pin(OutPinId {
            node: NodeId(i),
            output: 0,
        });
        let to = snarl.in_pin(InPinId {
            node: NodeId(j),
            input: 0,
        });
        c.connect(&from, &to, &mut snarl);
        assert_eq!(c.undo.as_ref().map(|u| u.1.as_str()), Some("стрелка"));
        assert!(c.changed);
        let Some(Node::Line { next, .. }) = c.d.node("chuzhak") else {
            panic!()
        };
        assert_eq!(next, "proshchai");
        c.drop_outputs(&from, &mut snarl);
        let Some(Node::Line { next, .. }) = c.d.node("chuzhak") else {
            panic!()
        };
        assert!(next.is_empty());
    }

    /// Правки полей (текст реплики) отменяются Ctrl+Z: буквы одного поля — один шаг.
    #[test]
    fn field_edits_undo_by_field() {
        let mut g = DialogGraph::default();
        let mut d = privet();
        let text_of = |d: &Dialog| match d.node("chuzhak") {
            Some(Node::Line { text, .. }) => text.clone(),
            _ => panic!(),
        };
        let set = |d: &mut Dialog, t: &str| {
            if let Some(Node::Line { text, .. }) = d.nodes.iter_mut().find(|n| n.id() == "chuzhak")
            {
                *text = t.to_string();
            }
        };
        let orig = text_of(&d);
        g.track(&d, None, false);
        let (a, b) = (egui::Id::unique("a"), egui::Id::unique("b"));
        for t in ["Х", "Хм", "Хм."] {
            set(&mut d, t);
            g.track(&d, Some(a), true);
        }
        g.track(&d, Some(b), false);
        set(&mut d, "Другое");
        g.track(&d, Some(b), true);
        assert!(g.undo(&mut d));
        g.track(&d, None, true);
        assert_eq!(text_of(&d), "Хм.");
        assert!(g.undo(&mut d));
        g.track(&d, None, true);
        assert_eq!(text_of(&d), orig);
        assert!(!g.undo(&mut d));
        assert!(g.redo(&mut d));
        assert_eq!(text_of(&d), "Хм.");
    }

    #[test]
    fn new_nodes_pass_parse_after_write() {
        let mut d = privet();
        let mut g = DialogGraph::default();
        for k in KINDS {
            g.add(&mut d, k, "kuznec");
        }
        let text = reyvec_story::format::write(&d);
        let (s, problems) = Story::from_texts(&[("dialogs/d.ron", text.as_str())]);
        assert!(
            s.dialogs.contains_key("kuznec.privet"),
            "{problems:?}\n{text}"
        );
        assert_eq!(s.dialogs["kuznec.privet"].nodes.len(), d.nodes.len());
    }

    #[test]
    fn values_from_text() {
        assert_eq!(parse_value("mech"), Value::Text("mech".into()));
        assert_eq!(parse_value("3"), Value::Int(3));
        assert_eq!(parse_value("2.5"), Value::Float(2.5));
        assert_eq!(parse_value("да"), Value::Bool(true));
    }
}
