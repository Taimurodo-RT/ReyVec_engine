//! Документы в мире (Сц.6): «Место» с `document: "gazeta"` по действию героя
//! открывает документ из таблицы `dokumenty`. Текст собирается из памяти игры в
//! момент чтения (`reyvec_data::documents::render`) и кладётся в память под ключи
//! [`TITLE`], [`TEXT`], [`KIND`] — их показывает экран игры (`game.doc.*`). Отошёл от
//! места — документ закрылся.

use std::collections::BTreeMap;
use std::sync::Arc;

use bevy_ecs::prelude::*;
use reyvec_data::documents::Document;

/// Ключи памяти открытого документа.
pub const TITLE: &str = "dokument.nazvanie";
pub const TEXT: &str = "dokument.tekst";
pub const KIND: &str = "dokument.vid";

/// Документы проекта по имени строки.
#[derive(Resource, Clone, Default)]
pub(crate) struct Documents(pub(crate) Arc<BTreeMap<String, Document>>);

impl Documents {
    pub(crate) fn of(data: &reyvec_data::Data) -> Self {
        Self(Arc::new(
            reyvec_data::documents::documents(data)
                .into_iter()
                .map(|d| (d.id.clone(), d))
                .collect(),
        ))
    }
}

/// Значение памяти текстом для шаблона: числа без «.0».
fn shown(m: &reyvec_script::Progress, key: &str) -> Option<String> {
    use reyvec_script::Value;
    Some(match m.get(reyvec_script::Layer::Game, key)? {
        Value::Bool(b) => if *b { "1" } else { "0" }.to_owned(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) if f.fract() == 0.0 => format!("{}", *f as i64),
        Value::Float(f) => format!("{f:.1}"),
        Value::Text(t) => t.clone(),
    })
}

/// Открыть документ `id`: собрать текст по памяти и положить в память. Нет такого
/// документа — `Err` с объяснением (его увидит герой у места).
pub(crate) fn open(world: &World, id: &str) -> Result<String, String> {
    let doc = world
        .resource::<Documents>()
        .0
        .get(id)
        .cloned()
        .ok_or_else(|| format!("нет документа «{id}» в таблице dokumenty"))?;
    let shared = world
        .resource::<super::ScriptRes>()
        .scripts
        .progress()
        .clone();
    let mut m = reyvec_script::lock_progress(&shared);
    let text = reyvec_data::documents::render(&doc.text, |k| shown(&m, k));
    use reyvec_script::{Layer, Value};
    m.set(Layer::Game, TITLE, Value::Text(doc.name.clone()));
    m.set(Layer::Game, TEXT, Value::Text(text));
    m.set(Layer::Game, KIND, Value::Text(doc.kind.clone()));
    Ok(doc.name)
}

/// Закрыть открытый документ.
pub(crate) fn close(world: &World) {
    let shared = world
        .resource::<super::ScriptRes>()
        .scripts
        .progress()
        .clone();
    let mut m = reyvec_script::lock_progress(&shared);
    if m.get(reyvec_script::Layer::Game, TITLE).is_some() {
        for k in [TITLE, TEXT, KIND] {
            m.remove(reyvec_script::Layer::Game, k);
        }
    }
}
