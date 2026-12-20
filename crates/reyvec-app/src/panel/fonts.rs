//! Шрифты окон egui: панель песочницы, окно отладки и весь редактор.
//!
//! Встроены в программу; файлы — полка движка `engine-content/fonts` (лицензии в
//! `engine-content/README.md`):
//! - Inter — текст интерфейса, Inter SemiBold — заголовки (семейство [`HEADING`]);
//! - JetBrains Mono — код и числа;
//! - Noto Sans Symbols 2 и Noto Emoji — запасные для значков-символов (✎ ☐ ✦ ⠿ …) и
//!   смайликов, которых нет в Inter: без них вместо знака рисуется пустой квадратик.
//!
//! Китайский, японский и корейский шрифты весят по 10–20 МБ, поэтому в программу не
//! встроены: они берутся из системы, если есть (в Windows — Yu Gothic, Microsoft YaHei,
//! Malgun Gothic; в Linux — Noto Sans CJK). Файлы читаются один раз за запуск и
//! делятся между всеми окнами. Нет файла — нет и запасного шрифта, остальное работает.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use egui::{FontData, FontDefinitions, FontFamily};

/// Имя семейства заголовков (Inter SemiBold): `FontFamily::Name(HEADING.into())`.
pub const HEADING: &str = "heading";

const INTER: &[u8] = include_bytes!("../../../../engine-content/fonts/Inter-Regular.otf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../../engine-content/fonts/Inter-SemiBold.otf");
const MONO: &[u8] = include_bytes!("../../../../engine-content/fonts/JetBrainsMono-Regular.ttf");
const SYMBOLS: &[u8] =
    include_bytes!("../../../../engine-content/fonts/NotoSansSymbols2-Regular.ttf");
const EMOJI: &[u8] = include_bytes!("../../../../engine-content/fonts/NotoEmoji-Regular.ttf");

/// Системные шрифты для китайского, японского и корейского: имя, файл, номер шрифта в
/// файле-сборнике `.ttc`. Первый найденный по порядку подхватывает знаки, которых нет у
/// прошлых.
fn system_candidates() -> Vec<(&'static str, PathBuf, u32)> {
    let mut out = Vec::new();
    if let Some(win) = std::env::var_os("WINDIR") {
        let dir = PathBuf::from(win).join("Fonts");
        out.push(("system-jp", dir.join("YuGothR.ttc"), 0));
        out.push(("system-jp-old", dir.join("msgothic.ttc"), 0));
        out.push(("system-zh", dir.join("msyh.ttc"), 0));
        out.push(("system-ko", dir.join("malgun.ttf"), 0));
    }
    for dir in [
        "/usr/share/fonts/opentype/noto",
        "/usr/share/fonts/noto-cjk",
    ] {
        out.push((
            "system-cjk",
            PathBuf::from(dir).join("NotoSansCJK-Regular.ttc"),
            0,
        ));
    }
    out
}

/// На сколько (в долях размера букв) опустить Yu Gothic: у него в высоту строки входит
/// большой промежуток, egui ставит строку по середине, и японские буквы висели выше
/// соседних. Число — разница базовых линий Inter и Yu Gothic по их файлам.
const YU_GOTHIC_DOWN: f32 = 0.285;

/// Найденные системные шрифты: прочитаны один раз за запуск.
fn system_fonts() -> &'static [(&'static str, FontData)] {
    static FONTS: OnceLock<Vec<(&'static str, FontData)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut out: Vec<(&'static str, FontData)> = Vec::new();
        for (name, path, index) in system_candidates() {
            if out.iter().any(|(n, _)| *n == name) {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                tracing::info!("запасной шрифт из системы: {}", path.display());
                let mut data = FontData::from_blob(Arc::new(bytes), index);
                if name == "system-jp" {
                    data.tweak.y_offset_factor = YU_GOTHIC_DOWN;
                }
                out.push((name, data));
            }
        }
        out
    })
}

/// Шрифты окон egui: Inter, JetBrains Mono, запасные Noto и системные для китайского,
/// японского и корейского.
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in [
        ("inter", INTER),
        ("inter-semibold", INTER_SEMIBOLD),
        ("jetbrains-mono", MONO),
        ("noto-symbols", SYMBOLS),
        ("noto-emoji", EMOJI),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    let mut fallbacks: Vec<String> = vec!["noto-symbols".into(), "noto-emoji".into()];
    for (name, data) in system_fonts() {
        fonts
            .font_data
            .insert((*name).into(), Arc::new(data.clone()));
        fallbacks.push((*name).into());
    }
    let family = |first: &[&str]| -> Vec<String> {
        first
            .iter()
            .map(|s| (*s).to_string())
            .chain(fallbacks.iter().cloned())
            .collect()
    };
    fonts.families.insert(
        FontFamily::Proportional,
        family(&["inter", "jetbrains-mono"]),
    );
    fonts
        .families
        .insert(FontFamily::Monospace, family(&["jetbrains-mono", "inter"]));
    fonts.families.insert(
        FontFamily::Name(HEADING.into()),
        family(&["inter-semibold", "inter", "jetbrains-mono"]),
    );
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Японские буквы стоят на одной строке с остальными, а не выше (есть только там, где
    /// в системе нашёлся шрифт).
    #[test]
    fn japanese_letters_stand_on_the_same_line() {
        if system_fonts().is_empty() {
            return;
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let id = egui::FontId::proportional(14.0);
        let g = ctx.fonts_mut(|f| f.layout_no_wrap("H設".into(), id, egui::Color32::WHITE));
        let bottom: Vec<f32> = g.rows[0]
            .glyphs
            .iter()
            .map(|g| g.pos.y + g.uv_rect.offset.y + g.uv_rect.size.y)
            .collect();
        let down = bottom[1] - bottom[0];
        assert!((-0.5..3.5).contains(&down), "низ «設» ниже «H» на {down}");
    }

    /// Знаки, которые раньше рисовались пустым квадратиком, теперь есть в запасных
    /// шрифтах; заголовок раскладывается полужирным Inter.
    #[test]
    fn symbols_and_emoji_have_letters_and_heading_family_exists() {
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts());
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        for family in [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name(HEADING.into()),
        ] {
            let id = egui::FontId::new(14.0, family);
            for ch in ['ж', '✎', '☐', '✦', '⠿', '💬'] {
                assert!(
                    ctx.fonts_mut(|f| f.has_glyph(&id, ch)),
                    "нет знака {ch:?} в {id:?}"
                );
            }
        }
    }
}
