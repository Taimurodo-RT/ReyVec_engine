//! Живые фоны интерфейса (И.6г): `.background(shader("fx/sparks.slang"))`.
//!
//! В файле игры — одна функция `float4 effect(float2 uv, float2 size, float time)`.
//! Движок ставит перед ней общую часть шейдеров интерфейса
//! (`shaders/include/game_ui_common.slang`: прямоугольник, push-константы, вершинный
//! шейдер), после — пиксельный шейдер (`shaders/include/game_ui_fx.slang`) и собирает
//! программу компилятором slangc на лету, как шейдеры движка при правке. Номера строк в
//! ошибках — по файлу игры (`#line`).

use std::path::Path;

use crate::slangc;

const COMMON: &str = include_str!("../shaders/include/game_ui_common.slang");
const FX_MAIN: &str = include_str!("../shaders/include/game_ui_fx.slang");

/// Полный текст программы живого фона: общая часть, файл игры, пиксельный шейдер.
pub(crate) fn source(path: &str, user: &str) -> String {
    // В `#line` имя файла в кавычках: без кавычек и обратных косых черт внутри.
    let name: String = path
        .chars()
        .map(|c| if c == '\\' { '/' } else { c })
        .filter(|&c| c != '"')
        .collect();
    format!("{COMMON}\n#line 1 \"{name}\"\n{user}\n#line 1 \"game_ui_fx.slang\"\n{FX_MAIN}")
}

/// SPIR-V вершинного и пиксельного шейдера живого фона или текст ошибки.
pub(crate) fn compile(path: &str, user: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let compiler = slangc::find_slangc().ok_or_else(|| {
        "не найден компилятор шейдеров slangc (Vulkan SDK или REYVEC_SLANGC)".to_owned()
    })?;
    compile_with(&compiler, path, user)
}

fn compile_with(compiler: &Path, path: &str, user: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!(
        "reyvec-ui-fx-{}-{}.slang",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&file, source(path, user)).map_err(|e| format!("временный файл: {e}"))?;
    let result = slangc::compile(compiler, &file, "vs_main", "vertex")
        .and_then(|vs| slangc::compile(compiler, &file, "fs_main", "fragment").map(|fs| (vs, fs)));
    let _ = std::fs::remove_file(&file);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Строки файла игры в ошибках — свои: перед ними `#line 1` с его именем.
    #[test]
    fn user_code_keeps_its_line_numbers() {
        let text = source(
            "fx\\a\"b.slang",
            "float4 effect(float2 uv, float2 s, float t) { }",
        );
        let at = text
            .find("#line 1 \"fx/ab.slang\"\nfloat4 effect")
            .expect("метка строк");
        assert!(text[..at].contains("struct Quad"), "общая часть раньше");
        assert!(text[at..].contains("fs_main"), "пиксельный шейдер после");
    }

    /// `Quad` и `Push` одни на оба шейдера интерфейса: общая часть подключена и в
    /// `game_ui.slang`, а не переписана.
    #[test]
    fn main_shader_uses_the_common_part() {
        let main = include_str!("../shaders/game_ui.slang");
        assert!(main.contains("#include \"include/game_ui_common.slang\""));
        assert!(!main.contains("struct Quad"));
        assert!(COMMON.contains("float time;"));
    }
}
