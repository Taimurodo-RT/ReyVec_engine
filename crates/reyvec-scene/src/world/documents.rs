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
/// Ссылки открытой страницы (Ин.1): строки «id<TAB>заголовок».
pub const LINKS: &str = "dokument.ssylki";
/// Имя открытого документа и путь назад (имена через перевод строки).
pub const ID: &str = "dokument.id";
pub const BACK: &str = "dokument.nazad";

/// Прочитанный документ (Ин.4): `prochital.<имя>` = 1.
pub const READ: &str = "prochital.";

const ALL: [&str; 6] = [TITLE, TEXT, KIND, LINKS, ID, BACK];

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
    let (text, links) = reyvec_data::documents::links(&text);
    use reyvec_script::{Layer, Value};
    m.set(Layer::Game, TITLE, Value::Text(doc.name.clone()));
    m.set(Layer::Game, TEXT, Value::Text(text));
    m.set(Layer::Game, KIND, Value::Text(doc.kind.clone()));
    let links: Vec<String> = links
        .iter()
        .map(|l| format!("{}\t{}", l.id, l.title))
        .collect();
    m.set(Layer::Game, LINKS, Value::Text(links.join("\n")));
    m.set(Layer::Game, ID, Value::Text(id.to_owned()));
    // Ин.4: прочитанное помнится — от него зависят другие страницы.
    m.set(Layer::Game, &format!("{READ}{id}"), Value::Float(1.0));
    Ok(doc.name)
}

fn text_of(world: &World, key: &str) -> Option<String> {
    let shared = world
        .resource::<super::ScriptRes>()
        .scripts
        .progress()
        .clone();
    let m = reyvec_script::lock_progress(&shared);
    match m.get(reyvec_script::Layer::Game, key)? {
        reyvec_script::Value::Text(t) => Some(t.clone()),
        _ => None,
    }
}

fn set_back(world: &World, back: &[String]) {
    let shared = world
        .resource::<super::ScriptRes>()
        .scripts
        .progress()
        .clone();
    let mut m = reyvec_script::lock_progress(&shared);
    m.set(
        reyvec_script::Layer::Game,
        BACK,
        reyvec_script::Value::Text(back.join("\n")),
    );
}

fn back_list(world: &World) -> Vec<String> {
    text_of(world, BACK)
        .map(|t| {
            t.split('\n')
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Ссылка открытой страницы (Ин.1): открыть документ `id`, текущий — в путь назад.
/// Ничего не открыто — нельзя: страницы читают у «Места».
pub(crate) fn follow(world: &World, id: &str) -> Result<String, String> {
    let Some(now) = text_of(world, ID) else {
        return Err("сейчас ничего не открыто".into());
    };
    let mut back = back_list(world);
    let name = open(world, id)?;
    back.push(now);
    set_back(world, &back);
    Ok(name)
}

/// «Назад»: прошлая страница. Пути назад нет — `Err`.
pub(crate) fn back(world: &World) -> Result<String, String> {
    let mut back = back_list(world);
    let Some(prev) = back.pop() else {
        return Err("назад некуда: это первая страница".into());
    };
    let name = open(world, &prev)?;
    set_back(world, &back);
    Ok(name)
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
        for k in ALL {
            m.remove(reyvec_script::Layer::Game, k);
        }
    }
}
