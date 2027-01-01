//! Эффекты прямо в мире (Эф.3): запись и кадр — в `reyvec-space-draw` (Ар.5д), здесь
//! чтение файла эффекта при чтении сцены.

use std::path::Path;

pub use reyvec_space_draw::effects::*;

/// Читает файл эффекта записи. `label` — для ошибки.
pub fn load(entry: &EffectEntry, dir: Option<&Path>, label: &str) -> Result<SceneEffect, String> {
    if entry.fx.trim().is_empty() {
        return Err(format!(
            "{label}: какой эффект — fx: \"engine:/fx/ogon.slang\""
        ));
    }
    if !(entry.size[0] > 0.0 && entry.size[1] > 0.0) {
        return Err(format!("{label}: size — ширина и высота больше нуля"));
    }
    let file = reyvec_files::path_of(dir, &entry.fx);
    let source = std::fs::read_to_string(&file)
        .map_err(|e| format!("{label}: файл эффекта {}: {e}", file.display()))?;
    if !source.contains("effect(") {
        return Err(format!(
            "{label}: в {} нет функции effect(uv, size, time)",
            entry.fx
        ));
    }
    Ok(SceneEffect {
        look: reyvec_fx::look(&source, &entry.args),
        entry: entry.clone(),
        path: entry.fx.clone(),
        file,
        source: source.into(),
        object: None,
    })
}
