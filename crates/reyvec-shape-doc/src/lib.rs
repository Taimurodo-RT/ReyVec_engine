//! Документ модели формы для редактора IsoClay (этап С.1, `docs/roadmap/isoclay.md`).
//!
//! Модель в редакторе — стопка правок ([`Shape3::Stack`]): список слоёв, у каждого номер,
//! имя, операция, шов и форма. Документ держит стопку, выполняет команды правки, помнит
//! снимки для отмены и пишет файл модели версии 2.
//!
//! - **Старые модели** (дерево форм, версия 1) при открытии переводятся в стопку
//!   ([`to_stack`]): верхняя цепочка объединения, вырезания и пересечения становится
//!   слоями, вложенное остаётся формой слоя. Поле модели от этого не меняется (тест по
//!   всем моделям репозитория).
//! - **Номера правок** постоянны: перестановка и правка текста их не меняют. Правка без
//!   номера или с повторным номером получает новый при открытии ([`assign_ids`]).
//! - **Отмена** — снимки стопки до каждой команды; перетаскивание мышью — одна команда
//!   ([`ShapeDoc::begin_group`]).
//! - **Запись** — файл целиком в одном виде (слой на строку), комментарии в начале файла
//!   сохраняются.

// Ар.7: загрузчики и форматы файлов не падают на чужом файле — ошибка называет файл и
// что не так. `unwrap` вне тестов запрещён; там, где значение есть всегда, — `expect`
// с причиной.
#![cfg_attr(not(test), deny(clippy::unwrap_used))]

pub mod bridge;
pub mod pick;

use std::sync::Arc;

use reyvec_sdf::material_file::{Color3, MaterialEntry};
use reyvec_sdf::shape_model::{FORMAT, ModelFile, ModelStyle};
use reyvec_sdf::shape_param::ModelParam;
use reyvec_sdf::{Edit, EditOp, Shape3};

/// Больше снимков отмены не хранится.
pub const MAX_UNDO: usize = 512;

/// Состояние документа, которое меняют команды (снимок для отмены).
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub edits: Arc<Vec<Edit>>,
    pub style: ModelStyle,
    pub next_id: u32,
    /// Цвета модели (номера — у `Paint`).
    pub materials: Arc<Vec<MaterialEntry>>,
}

/// Команда правки.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Вставить правку на место `at` (0 — первой); номер выдаёт документ.
    Insert {
        at: usize,
        edit: Edit,
    },
    Remove {
        id: u32,
    },
    /// Переставить правку на место `to` (среди остальных).
    Move {
        id: u32,
        to: usize,
    },
    SetOp {
        id: u32,
        op: EditOp,
    },
    SetSmooth {
        id: u32,
        smooth: f32,
    },
    SetHidden {
        id: u32,
        hidden: bool,
    },
    SetShape {
        id: u32,
        shape: Shape3,
    },
    Rename {
        id: u32,
        name: String,
    },
    SetStyle(ModelStyle),
    /// Новый цвет в конец списка; ответ — его номер.
    AddMaterial(MaterialEntry),
    /// Поменять цвет номер `index` (имя, оттенок, блеск…).
    SetMaterial {
        index: u32,
        material: MaterialEntry,
    },
}

/// Почему команда не выполнилась.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocError {
    NoEdit(u32),
    BadPlace(usize),
    NoMaterial(u32),
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoEdit(id) => write!(f, "нет правки №{id}"),
            Self::BadPlace(at) => write!(f, "нет места {at} в стопке"),
            Self::NoMaterial(i) => write!(f, "нет цвета №{i}"),
        }
    }
}

/// Документ модели.
pub struct ShapeDoc {
    state: State,
    params: Vec<ModelParam>,
    /// Комментарии в начале файла.
    header: String,
    undo: Vec<State>,
    redo: Vec<State>,
    /// Идёт группа (перетаскивание): снимок до неё уже в отмене.
    grouped: bool,
    /// Есть несохранённые правки.
    pub dirty: bool,
}

impl ShapeDoc {
    /// Открыть текст файла модели (версии 1 или 2).
    pub fn parse(text: &str) -> Result<Self, String> {
        let file = ModelFile::parse(text)?;
        Ok(Self::from_file(file, header_of(text)))
    }

    /// Документ из прочитанного файла.
    pub fn from_file(file: ModelFile, header: String) -> Self {
        let mut edits = to_stack(&file.shape);
        let next_id = assign_ids(&mut edits, file.next_id);
        Self {
            state: State {
                edits: Arc::new(edits),
                style: file.style,
                next_id,
                materials: Arc::new(file.materials),
            },
            params: file.params,
            header,
            undo: Vec::new(),
            redo: Vec::new(),
            grouped: false,
            dirty: false,
        }
    }

    pub fn edits(&self) -> &[Edit] {
        &self.state.edits
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn materials(&self) -> &[MaterialEntry] {
        &self.state.materials
    }

    /// Форма модели целиком.
    pub fn shape(&self) -> Shape3 {
        Shape3::Stack {
            edits: self.state.edits.to_vec(),
        }
    }

    /// Место правки с номером `id`.
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.state.edits.iter().position(|e| e.id == id)
    }

    /// Выполнить команду (снимок до неё — в отмену). Возвращает номер затронутой правки.
    pub fn apply(&mut self, cmd: Command) -> Result<u32, DocError> {
        let before = self.state.clone();
        let id = apply_to(&mut self.state, cmd)?;
        if !self.grouped {
            self.undo.push(before);
            if self.undo.len() > MAX_UNDO {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.dirty = true;
        Ok(id)
    }

    /// Начать группу команд (перетаскивание): отмена вернёт всё сразу.
    pub fn begin_group(&mut self) {
        if !self.grouped {
            self.undo.push(self.state.clone());
            self.grouped = true;
        }
    }

    /// Закончить группу. Группа без изменений из отмены убирается.
    pub fn end_group(&mut self) {
        if self.grouped {
            self.grouped = false;
            if self.undo.last() == Some(&self.state) {
                self.undo.pop();
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.end_group();
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.state, prev));
        self.dirty = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.dirty = true;
        true
    }

    /// Текст файла модели версии 2.
    pub fn text(&self) -> String {
        let mut out = self.header.clone();
        out.push_str("(\n");
        out.push_str(&format!("    format: \"{FORMAT}\",\n    version: 2,\n"));
        out.push_str(&format!("    style: {:?},\n", self.state.style));
        out.push_str(&format!("    next_id: {},\n", self.state.next_id));
        if !self.state.materials.is_empty() {
            out.push_str("    materials: [\n");
            for m in self.state.materials.iter() {
                out.push_str(&format!("        {},\n", material_text(m)));
            }
            out.push_str("    ],\n");
        }
        if !self.params.is_empty() {
            out.push_str(&format!(
                "    params: {},\n",
                ron::to_string(&self.params).unwrap_or_else(|_| "[]".into())
            ));
        }
        out.push_str("    shape: Stack(edits: [\n");
        for e in self.state.edits.iter() {
            let text = ron::to_string(e).unwrap_or_default();
            out.push_str(&format!("        {text},\n"));
        }
        out.push_str("    ]),\n)\n");
        out
    }

    /// Записано: несохранённых правок нет.
    pub fn mark_saved(&mut self) {
        self.dirty = false;
    }
}

/// Выполнить команду над состоянием.
fn apply_to(state: &mut State, cmd: Command) -> Result<u32, DocError> {
    let edits = Arc::make_mut(&mut state.edits);
    let find = |edits: &[Edit], id: u32| {
        edits
            .iter()
            .position(|e| e.id == id)
            .ok_or(DocError::NoEdit(id))
    };
    match cmd {
        Command::Insert { at, mut edit } => {
            if at > edits.len() {
                return Err(DocError::BadPlace(at));
            }
            state.next_id = state.next_id.max(1);
            edit.id = state.next_id;
            state.next_id += 1;
            let id = edit.id;
            edits.insert(at, edit);
            Ok(id)
        }
        Command::Remove { id } => {
            let i = find(edits, id)?;
            edits.remove(i);
            Ok(id)
        }
        Command::Move { id, to } => {
            let i = find(edits, id)?;
            if to >= edits.len() {
                return Err(DocError::BadPlace(to));
            }
            let e = edits.remove(i);
            edits.insert(to, e);
            Ok(id)
        }
        Command::SetOp { id, op } => {
            let i = find(edits, id)?;
            edits[i].op = op;
            Ok(id)
        }
        Command::SetSmooth { id, smooth } => {
            let i = find(edits, id)?;
            edits[i].smooth = smooth.max(0.0);
            Ok(id)
        }
        Command::SetHidden { id, hidden } => {
            let i = find(edits, id)?;
            edits[i].hidden = hidden;
            Ok(id)
        }
        Command::SetShape { id, shape } => {
            let i = find(edits, id)?;
            edits[i].shape = shape;
            Ok(id)
        }
        Command::Rename { id, name } => {
            let i = find(edits, id)?;
            edits[i].name = name;
            Ok(id)
        }
        Command::SetStyle(style) => {
            state.style = style;
            Ok(0)
        }
        Command::AddMaterial(m) => {
            let list = Arc::make_mut(&mut state.materials);
            list.push(m);
            Ok(list.len() as u32 - 1)
        }
        Command::SetMaterial { index, material } => {
            let list = Arc::make_mut(&mut state.materials);
            let slot = list
                .get_mut(index as usize)
                .ok_or(DocError::NoMaterial(index))?;
            *slot = material;
            Ok(index)
        }
    }
}

/// Комментарии и пустые строки в начале текста.
fn header_of(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("//") || t.is_empty() {
            out.push_str(line);
            out.push('\n');
        } else {
            break;
        }
    }
    out
}

/// Материал строкой файла.
fn material_text(m: &MaterialEntry) -> String {
    let color = match &m.color {
        Color3::Hex(h) => format!("{h:?}"),
        Color3::Linear([r, g, b]) => format!("({r:?}, {g:?}, {b:?})"),
    };
    let mut out = format!("(name: {:?}, color: {color}", m.name);
    if m.glow != 0.0 {
        out.push_str(&format!(", glow: {:?}", m.glow));
    }
    if m.grid {
        out.push_str(", grid: true");
    }
    if m.shine != 0.0 {
        out.push_str(&format!(", shine: {:?}", m.shine));
    }
    if m.rough != 0.0 {
        out.push_str(&format!(", rough: {:?}", m.rough));
    }
    out.push(')');
    out
}

/// Номера правок: без номера (0) или с повтором — новый, начиная с `next_id`. Ответ —
/// следующий свободный номер.
pub fn assign_ids(edits: &mut [Edit], next_id: u32) -> u32 {
    let mut next = next_id
        .max(edits.iter().map(|e| e.id).max().unwrap_or(0) + 1)
        .max(1);
    let mut seen = std::collections::HashSet::new();
    for e in edits.iter_mut() {
        if e.id == 0 || !seen.insert(e.id) {
            e.id = next;
            seen.insert(next);
            next += 1;
        }
    }
    next
}

/// Имя вида формы для слоя («Шар», «Коробка»…).
pub fn kind_name(shape: &Shape3) -> &'static str {
    match shape {
        Shape3::Sphere { .. } => "Шар",
        Shape3::Box { .. } => "Коробка",
        Shape3::Capsule { .. } => "Капсула",
        Shape3::Cylinder { .. } => "Цилиндр",
        Shape3::Torus { .. } => "Тор",
        Shape3::Cone { .. } => "Конус",
        Shape3::Plane { .. } => "Плоскость",
        Shape3::Extrude { .. } => "Выдавливание",
        Shape3::Revolve { .. } => "Выточка",
        Shape3::Union { .. } => "Группа",
        Shape3::Subtract { .. } => "Вырез",
        Shape3::Intersect { .. } => "Пересечение",
        Shape3::Mirror { .. } => "Зеркало",
        Shape3::Repeat { .. } => "Повтор",
        Shape3::Stack { .. } => "Стопка",
        Shape3::Use { .. } => "Модель",
        Shape3::Clay { .. } | Shape3::Brick { .. } => "Глина",
        Shape3::Field { .. } => "Поле",
        Shape3::Move { shape, .. }
        | Shape3::Paint { shape, .. }
        | Shape3::Animate { shape, .. } => kind_name(shape),
    }
}

/// Дерево формы → стопка правок с тем же полем. Верхняя цепочка (первая форма
/// объединения, основа вырезания, первая форма пересечения) раскрывается в слои; формы не
/// на первом месте становятся слоем целиком. `Paint` и `Move` без масштаба вокруг
/// цепочки переносятся на каждый слой.
pub fn to_stack(shape: &Shape3) -> Vec<Edit> {
    let mut out = Vec::new();
    flatten(shape, &Wrap::default(), &mut out);
    out
}

/// Обёртки `Move` и `Paint` над цепочкой, снаружи внутрь.
#[derive(Clone, Default)]
struct Wrap {
    moves: Vec<([f32; 3], [f32; 3])>,
    paint: Option<u32>,
}

impl Wrap {
    fn put(&self, shape: Shape3) -> Shape3 {
        let mut s = shape;
        for &(at, turn) in self.moves.iter().rev() {
            s = Shape3::Move {
                at,
                turn,
                scale: 1.0,
                shape: Box::new(s),
            };
        }
        if let Some(material) = self.paint {
            s = Shape3::Paint {
                material,
                shape: Box::new(s),
            };
        }
        s
    }
}

fn edit(op: EditOp, smooth: f32, shape: Shape3) -> Edit {
    let mut e = Edit::with(op, smooth, shape);
    e.name = kind_name(&e.shape).to_string();
    e
}

/// Раскрыть форму на месте «итога» стопки.
fn flatten(shape: &Shape3, wrap: &Wrap, out: &mut Vec<Edit>) {
    match shape {
        Shape3::Stack { edits } => {
            for e in edits {
                let mut e = e.clone();
                e.shape = wrap.put(e.shape);
                out.push(e);
            }
        }
        Shape3::Union { shapes, smooth } if !shapes.is_empty() => {
            flatten(&shapes[0], wrap, out);
            for s in &shapes[1..] {
                out.push(edit(EditOp::Add, *smooth, wrap.put(s.clone())));
            }
        }
        Shape3::Subtract { base, cut, smooth } => {
            flatten(base, wrap, out);
            for s in cut {
                out.push(edit(EditOp::Cut, *smooth, wrap.put(s.clone())));
            }
        }
        Shape3::Intersect { shapes, smooth } if !shapes.is_empty() => {
            flatten(&shapes[0], wrap, out);
            for s in &shapes[1..] {
                out.push(edit(EditOp::Keep, *smooth, wrap.put(s.clone())));
            }
        }
        // Внутренний цвет главнее внешнего: снаружи `Paint` уже ничего не красит.
        Shape3::Paint { material, shape } if wrap.paint.is_none() => {
            let inner = Wrap {
                paint: Some(*material),
                ..wrap.clone()
            };
            flatten(shape, &inner, out);
        }
        Shape3::Move {
            at,
            turn,
            scale,
            shape,
        } if *scale == 1.0 && wrap.paint.is_none() => {
            let mut inner = wrap.clone();
            inner.moves.push((*at, *turn));
            flatten(shape, &inner, out);
        }
        other => out.push(edit(EditOp::Add, 0.0, wrap.put(other.clone()))),
    }
}

#[cfg(test)]
mod tests;
