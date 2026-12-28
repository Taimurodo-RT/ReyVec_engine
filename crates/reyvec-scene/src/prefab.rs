//! Готовые детали (9.11б): предмет из своего файла, который вставляется в сцену одной
//! строкой — `(part: "parts/door.rpart", name: "дверь", at: (1.0, -0.5))`.
//!
//! Файл детали — один предмет сцены в том же виде, что в `nodes`. В сцене поля предмета с
//! `part` заменяют поля детали, если отличаются от значения по умолчанию: имя, место,
//! провода, своя дверь (`door: (by: (0.0, 1.0))`) — всё что угодно. Свойства (`props`)
//! дописываются к свойствам детали, метки (`tags`) — к меткам, вложенные предметы
//! (`children`) — к вложенным, ручки (`knobs`) — поверх ручек детали. Деталь может сама
//! состоять из деталей.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::{NodeDesc, SceneError};

/// Сколько деталей может быть вложено одна в другую (защита от круга).
const MAX_DEPTH: usize = 8;

/// Читает детали всех предметов (и вложенных) из папки сцены `dir`.
pub(crate) fn expand_all(nodes: &mut [NodeDesc], dir: Option<&Path>) -> Result<(), SceneError> {
    let mut parts = Parts {
        dir: dir.map(Path::to_path_buf),
        cache: HashMap::new(),
        empty: empty(),
    };
    for (i, n) in nodes.iter_mut().enumerate() {
        parts
            .expand(n, 0)
            .map_err(|m| SceneError::new(format!("предмет {}: {m}", i + 1)))?;
    }
    Ok(())
}

/// Предмет, где всё по умолчанию: с ним сравниваются поля предмета в сцене.
fn empty() -> NodeDesc {
    ron::from_str("()").expect("пустой предмет читается")
}

struct Parts {
    dir: Option<PathBuf>,
    cache: HashMap<String, NodeDesc>,
    empty: NodeDesc,
}

impl Parts {
    fn expand(&mut self, n: &mut NodeDesc, depth: usize) -> Result<(), String> {
        for (j, c) in n.children.iter_mut().enumerate() {
            self.expand(c, depth)
                .map_err(|m| format!("вложенный предмет {}: {m}", j + 1))?;
        }
        let Some(part) = n.part.take() else {
            return Ok(());
        };
        if depth >= MAX_DEPTH {
            return Err(format!(
                "деталь «{part}»: детали вложены глубже {MAX_DEPTH} — нет ли круга?"
            ));
        }
        let mut template = self.read(&part)?;
        self.expand(&mut template, depth + 1)
            .map_err(|m| format!("деталь «{part}»: {m}"))?;
        let inst = std::mem::replace(n, template);
        overlay(n, inst, &self.empty);
        Ok(())
    }

    fn read(&mut self, part: &str) -> Result<NodeDesc, String> {
        if let Some(n) = self.cache.get(part) {
            return Ok(n.clone());
        }
        let Some(dir) = &self.dir else {
            return Err(format!(
                "деталь «{part}»: детали читаются из папки сцены, а она неизвестна"
            ));
        };
        let path = reyvec_files::path_of(Some(dir), part);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("деталь «{part}»: не прочитать {}: {e}", path.display()))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let options = ron::Options::default()
            .with_default_extension(ron::extensions::Extensions::IMPLICIT_SOME);
        let node: NodeDesc = options.from_str(text).map_err(|e| {
            format!(
                "деталь «{part}», строка {}, столбец {}: {}",
                e.span.start.line,
                e.span.start.col,
                crate::russian(&e.code)
            )
        })?;
        self.cache.insert(part.to_owned(), node.clone());
        Ok(node)
    }
}

/// Поля предмета из сцены `inst` поверх детали `out`.
fn overlay(out: &mut NodeDesc, inst: NodeDesc, empty: &NodeDesc) {
    // Разбор целиком: новое поле предмета, забытое здесь, не соберётся.
    let NodeDesc {
        id,
        name,
        at,
        depth,
        angle,
        scale,
        shadow,
        opacity,
        shapes,
        lights,
        objects,
        effects,
        children,
        spin,
        swing,
        bob,
        pictures,
        morphs,
        solids,
        tiles,
        player,
        strike,
        dummy,
        bone,
        script,
        behaviours,
        touch,
        body,
        joints,
        soft,
        repeat,
        spawn,
        layer,
        zone,
        props,
        tags,
        button,
        door,
        timer,
        wires,
        path,
        checkpoint,
        key,
        coin,
        heal,
        remember,
        item,
        barrier,
        spot,
        block,
        station,
        spring,
        parallax,
        crumble,
        exit,
        sound,
        start,
        counter,
        part: _,
        story,
        talk,
        hint,
        speak,
        pump,
        sensor,
        light_sensor,
        beam,
        mirror,
        lens,
        steer,
        arena,
        knobs,
        brain,
        material,
        emit,
        director,
        craft,
    } = inst;
    macro_rules! take {
        ($($f:ident),* $(,)?) => {
            $(
                if $f != empty.$f {
                    out.$f = $f;
                }
            )*
        };
    }
    take!(
        id,
        name,
        at,
        depth,
        angle,
        scale,
        shadow,
        opacity,
        shapes,
        lights,
        objects,
        effects,
        spin,
        swing,
        bob,
        pictures,
        morphs,
        solids,
        tiles,
        player,
        strike,
        dummy,
        bone,
        touch,
        body,
        joints,
        soft,
        repeat,
        spawn,
        layer,
        zone,
        button,
        door,
        timer,
        wires,
        path,
        checkpoint,
        key,
        coin,
        heal,
        remember,
        item,
        barrier,
        spot,
        block,
        station,
        spring,
        parallax,
        crumble,
        exit,
        sound,
        start,
        counter,
        story,
        talk,
        hint,
        speak,
        pump,
        sensor,
        light_sensor,
        beam,
        mirror,
        lens,
        steer,
        arena,
        brain,
        material,
        emit,
        director,
        craft,
    );
    // Поведения экземпляра заменяют поведения детали целиком (старое `script` — тоже).
    if script != empty.script || behaviours != empty.behaviours {
        out.script = script;
        out.behaviours = behaviours;
    }
    out.props.extend(props);
    out.knobs.extend(knobs);
    for t in tags {
        if !out.tags.contains(&t) {
            out.tags.push(t);
        }
    }
    out.children.extend(children);
    out.part = None;
}
