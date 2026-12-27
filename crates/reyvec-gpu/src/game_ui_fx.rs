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
const FX_LIB: &str = include_str!("../shaders/include/game_ui_fx_lib.slang");
const FX_MAIN: &str = include_str!("../shaders/include/game_ui_fx.slang");
const LETTER_MAIN: &str = include_str!("../shaders/include/game_ui_letter.slang");
/// Эффект прямо в мире (Эф.3): свой общий кусок и пиксельный шейдер.
const WORLD_COMMON: &str = include_str!("../shaders/include/world_fx_common.slang");
const WORLD_MAIN: &str = include_str!("../shaders/include/world_fx.slang");

/// Файл игры — эффект букв (ТК.7б, `{fx=имя}`), а не живой фон: в нём своя функция
/// `letter(…)` и нет `effect(…)`.
pub(crate) fn is_letter(user: &str) -> bool {
    let has = |name: &str| {
        user.match_indices(name).any(|(at, _)| {
            let before = user[..at].chars().next_back();
            let after = user[at + name.len()..].trim_start().starts_with('(');
            after && before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
        })
    };
    has("letter") && !has("effect")
}

/// Полный текст программы живого фона или эффекта букв ([`is_letter`]): общая часть,
/// библиотека эффектов (`include/game_ui_fx_lib.slang`), строки `#define` настроек из
/// шапки файла (`prelude`, Эф.1), файл игры, пиксельный шейдер.
pub(crate) fn source(path: &str, prelude: &str, user: &str) -> String {
    let (main, main_name) = if is_letter(user) {
        (LETTER_MAIN, "game_ui_letter.slang")
    } else {
        (FX_MAIN, "game_ui_fx.slang")
    };
    assemble(COMMON, (main, main_name), path, prelude, user)
}

/// Полный текст программы эффекта прямо в мире (Эф.3): свой общий кусок
/// (`include/world_fx_common.slang`), та же библиотека и настройки, файл эффекта и
/// пиксельный шейдер `include/world_fx.slang`.
pub(crate) fn world_source(path: &str, prelude: &str, user: &str) -> String {
    assemble(
        WORLD_COMMON,
        (WORLD_MAIN, "world_fx.slang"),
        path,
        prelude,
        user,
    )
}

fn assemble(
    common: &str,
    (main, main_name): (&str, &str),
    path: &str,
    prelude: &str,
    user: &str,
) -> String {
    // В `#line` имя файла в кавычках: без кавычек и обратных косых черт внутри.
    let name: String = path
        .chars()
        .map(|c| if c == '\\' { '/' } else { c })
        .filter(|&c| c != '"')
        .collect();
    format!(
        "{common}\n#line 1 \"game_ui_fx_lib.slang\"\n{FX_LIB}\n{prelude}#line 1 \"{name}\"\n{user}\n#line 1 \"{main_name}\"\n{main}"
    )
}

/// SPIR-V вершинного и пиксельного шейдера живого фона или текст ошибки.
pub(crate) fn compile(path: &str, prelude: &str, user: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    compile_text(&source(path, prelude, user))
}

/// SPIR-V эффекта прямо в мире (Эф.3, [`world_source`]) или текст ошибки.
pub(crate) fn compile_world(
    path: &str,
    prelude: &str,
    user: &str,
) -> Result<(Vec<u8>, Vec<u8>), String> {
    compile_text(&world_source(path, prelude, user))
}

fn compile_text(text: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    let compiler = slangc::find_slangc().ok_or_else(|| {
        "не найден компилятор шейдеров slangc (Vulkan SDK или REYVEC_SLANGC)".to_owned()
    })?;
    compile_with(&compiler, text)
}

fn compile_with(compiler: &Path, text: &str) -> Result<(Vec<u8>, Vec<u8>), String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let file = std::env::temp_dir().join(format!(
        "reyvec-ui-fx-{}-{}.slang",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&file, text).map_err(|e| format!("временный файл: {e}"))?;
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
            "#define speed (fx_numbers[0])\n",
            "float4 effect(float2 uv, float2 s, float t) { }",
        );
        let at = text
            .find("#line 1 \"fx/ab.slang\"\nfloat4 effect")
            .expect("метка строк");
        assert!(text[..at].contains("struct Quad"), "общая часть раньше");
        assert!(text[at..].contains("fs_main"), "пиксельный шейдер после");
        // Библиотека эффектов и имена настроек (Эф.1) — перед файлом игры.
        assert!(text[..at].contains("float fx_noise(float2 p)"));
        assert!(text[..at + 8].contains("#define speed (fx_numbers[0])\n#line 1"));
    }

    /// Эффект букв (`letter`) получает свой пиксельный шейдер, живой фон — свой.
    #[test]
    fn letter_effects_get_their_own_pixel_shader() {
        let letter = "float4 letter(float4 c, float2 p, float i, float t) { return c; }";
        assert!(is_letter(letter));
        assert!(source("fx/blesk.slang", "", letter).contains("glyph_cover(input.local"));
        let fx = "float4 effect(float2 uv, float2 s, float t) { return 1; }";
        assert!(!is_letter(fx));
        assert!(!source("fx/a.slang", "", fx).contains("#line 1 \"game_ui_letter.slang\""));
        assert!(source("fx/a.slang", "", fx).contains("#line 1 \"game_ui_fx.slang\""));
        // Слово внутри другого имени — не функция.
        assert!(!is_letter(
            "float4 effect(float2 uv) { float my_letter (1); }"
        ));
        assert!(!is_letter("float newsletter(float x) { return x; }"));
    }

    /// Эффекты полки движка (`engine-content/fx`, Эф.1) собираются вместе со своей шапкой —
    /// и для экрана, и прямо в мире (Эф.3).
    /// Компилятор — тот же, что у шейдеров движка (в CI — настоящий slangc).
    #[test]
    fn engine_effects_compile() {
        let Some(compiler) = slangc::find_slangc() else {
            eprintln!("slangc не найден: эффекты полки не проверены");
            return;
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine-content/fx");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "slang"))
            .collect();
        files.sort();
        assert!(files.len() >= 10, "на полке эффектов: {}", files.len());
        let mut errors = Vec::new();
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            let spec = match reyvec_ui::effect::EffectSpec::parse(&text) {
                Ok(s) => s,
                Err(e) => {
                    errors.push(format!("{}: шапка: {e}", f.display()));
                    continue;
                }
            };
            assert!(!spec.title.is_empty(), "{}: нет @name", f.display());
            let name = f.file_name().unwrap().to_string_lossy();
            let prelude = reyvec_ui::effect::prelude(&spec);
            if let Err(e) = compile_with(&compiler, &source(&name, &prelude, &text)) {
                errors.push(format!("{name}: {e}"));
            }
            // Тот же эффект прямо в мире (Эф.3): свой вершинный и пиксельный шейдер.
            if let Err(e) = compile_with(&compiler, &world_source(&name, &prelude, &text)) {
                errors.push(format!("{name} в мире: {e}"));
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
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
