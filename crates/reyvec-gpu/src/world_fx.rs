//! Эффекты прямо в мире (Эф.3): огонь, портал, щит из библиотеки эффектов в сцене «3D».
//!
//! Сцена (`reyvec_space::effects`) отдаёт записи эффектов с текстом их файлов. Здесь
//! каждый файл собирается в свою программу (`game_ui_fx::compile_world`, один раз на
//! текст файла), шапка с настройками разбирается тем же `reyvec_ui::effect`, что у
//! живых фонов, а каждый кадр эффекты ложатся словами в конец слов сцены
//! ([`words`]): матрица камеры и по [`WORDS`] на эффект. Проход «эффекты 3D»
//! (`demo/space_passes.rs`) рисует их прямоугольниками поверх освещённого кадра.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use ash::vk;
use glam::{Mat3, Mat4, Vec3};
use reyvec_space::effects::{EffectArg, EffectQuad, SceneEffect};
use reyvec_ui::effect::{EffectArgs, EffectSpec, NamedArg};

use crate::GpuError;
use crate::context::GpuContext;
use crate::pipeline::{Blend, graphics_pipeline};
use crate::resources::GpuResources;

/// Слов в начале: матрица «мир → экран» столбцами (`WORLD_FX_HEADER` в шейдере).
pub const HEADER: usize = 16;
/// Слов на эффект (`WORLD_FX_WORDS` в шейдере).
pub const WORDS: usize = 24;
/// Сколько «пикселей» эффекта на метр: `size` в его функции `effect(uv, size, time)`.
/// Эффекты полки рассчитаны на блоки в сотни пикселей — портал в 2 м выходит 600.
pub const PIXELS_PER_METER: f32 = 300.0;
/// Флаг push-констант: сцена 2D (Эф.3б), глубину не сравнивать (`WORLD_FX_FLAT`).
pub const FLAT: u32 = 1;
/// Больше эффектов в кадре не рисуется.
pub const MAX_EFFECTS: usize = 256;

/// Собранная программа файла эффекта и его шапка.
struct Program {
    pipeline: Option<vk::Pipeline>,
    spec: EffectSpec,
}

/// Программы эффектов по тексту файла и то, что сказано про их настройки.
#[derive(Default)]
pub struct WorldFx {
    programs: HashMap<(String, u64, i32), Program>,
    /// Предупреждения уже записаны в журнал (по одному разу на текст).
    warned: std::collections::HashSet<String>,
}

/// Что рисовать в этом кадре: слова (в конец слов сцены) и программа каждого эффекта
/// (номер эффекта в словах — номер в списке).
#[derive(Default)]
pub struct Prepared {
    pub words: Vec<u32>,
    pub pipelines: Vec<vk::Pipeline>,
}

/// Эффект кадра, откуда бы он ни пришёл: из сцены «3D» ([`space_items`]) или из
/// сцены 2D ([`flat_items`]).
pub struct FxItem<'a> {
    /// Путь, как в файле сцены: для сообщений и ключа программы.
    pub path: &'a str,
    pub source: &'a Arc<str>,
    pub args: &'a BTreeMap<String, EffectArg>,
    pub quad: EffectQuad,
    /// Размер в «пикселях» эффекта: `size` в его функции `effect(uv, size, time)`.
    pub pixels: [f32; 2],
    pub glow: f32,
    /// Мягкий край у стены, м (только в 3D).
    pub soft: f32,
    pub fade: f32,
    pub opacity: f32,
}

/// Эффекты сцены «3D» при глазе `eye`; `poses` — где предметы, за которыми едут эффекты
/// (`SpaceScene::effect_poses`), `hidden` — эффекты спрятанных предметов (пусто — все
/// видны).
pub fn space_items<'a>(
    effects: &'a [SceneEffect],
    (poses, hidden): (&[Pose], &[bool]),
    eye: Vec3,
) -> Vec<FxItem<'a>> {
    effects
        .iter()
        .enumerate()
        .filter(|(i, _)| !hidden.get(*i).copied().unwrap_or(false))
        .map(|(i, fx)| space_item(fx, fx.quad_on(eye, poses.get(i).copied().flatten())))
        .collect()
}

fn space_item(fx: &SceneEffect, quad: EffectQuad) -> FxItem<'_> {
    let e = &fx.entry;
    FxItem {
        path: &fx.path,
        source: &fx.source,
        args: &e.args,
        quad,
        pixels: [e.size[0] * PIXELS_PER_METER, e.size[1] * PIXELS_PER_METER],
        glow: e.glow,
        soft: e.soft,
        fade: e.fade,
        opacity: 1.0,
    }
}

/// Где предмет, за которым едет эффект, и его поворот (нет — эффект стоит сам).
pub type Pose = Option<(Vec3, Mat3)>;

/// Сколько «пикселей» эффекта на единицу сцены 2D: высота экрана без приближения — две
/// единицы, у кадра 1080 строк — по 540 на единицу.
pub const PIXELS_PER_UNIT_2D: f32 = 540.0;

/// Эффекты сцены 2D (Эф.3б) — на плоскости z = 0.
pub fn flat_items(effects: &[reyvec_frame::FlatEffect]) -> Vec<FxItem<'_>> {
    let v = |p: [f32; 2]| Vec3::new(p[0], p[1], 0.0);
    effects
        .iter()
        .map(|e| {
            let f = &*e.file;
            FxItem {
                path: &f.path,
                source: &f.source,
                args: &f.args,
                quad: EffectQuad {
                    center: v(e.center),
                    right: v(e.right),
                    up: v(e.up),
                },
                pixels: [
                    f.size[0] * PIXELS_PER_UNIT_2D,
                    f.size[1] * PIXELS_PER_UNIT_2D,
                ],
                glow: f.glow,
                soft: 0.0,
                fade: f.fade,
                opacity: e.opacity,
            }
        })
        .collect()
}

/// Камера сцены 2D как матрица «сцена → экран»: середина `center`, приближение `zoom`,
/// ширина к высоте `aspect` (как у спрайтов: высота экрана — две единицы).
pub fn flat_view(center: [f64; 2], zoom: f64, aspect: f32) -> Mat4 {
    let z = zoom as f32;
    let a = aspect.max(1e-6);
    Mat4::from_cols_array(&[
        z / a,
        0.0,
        0.0,
        0.0,
        0.0,
        z,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        -z * center[0] as f32 / a,
        -z * center[1] as f32,
        0.5,
        1.0,
    ])
}

fn key(fx: &FxItem, format: vk::Format) -> (String, u64, i32) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fx.source.hash(&mut h);
    (fx.path.to_owned(), h.finish(), format.as_raw())
}

impl WorldFx {
    /// Эффекты кадра `items` при камере `view_proj` для картинки формата `format`.
    /// Программы новых файлов собираются сейчас (ждёт slangc — только при первом показе
    /// и правке файла). Эффект без программы (ошибка сборки, нет slangc) пропускается,
    /// ошибка — в журнал.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        items: &[FxItem],
        view_proj: Mat4,
        format: vk::Format,
    ) -> Prepared {
        let mut out = Prepared::default();
        if items.is_empty() {
            return out;
        }
        out.words
            .extend(view_proj.to_cols_array().map(f32::to_bits));
        debug_assert_eq!(out.words.len(), HEADER);
        for fx in items.iter().take(MAX_EFFECTS) {
            let k = key(fx, format);
            if !self.programs.contains_key(&k) {
                let program = self.build(ctx, res, fx, format);
                self.programs.insert(k.clone(), program);
            }
            let program = &self.programs[&k];
            let Some(pipeline) = program.pipeline else {
                continue;
            };
            let (numbers, tint, notes) = resolve(&program.spec, fx.args);
            if !notes.is_empty() && self.warned.insert(format!("{}|{}", fx.path, k.1)) {
                tracing::warn!("эффект {} в сцене: {}", fx.path, notes.join("; "));
            }
            out.words.extend(effect_words(fx, numbers, tint));
            out.pipelines.push(pipeline);
        }
        if out.pipelines.is_empty() {
            out.words.clear();
        }
        out
    }

    fn build(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        fx: &FxItem,
        format: vk::Format,
    ) -> Program {
        let spec = match EffectSpec::parse(fx.source) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("эффект {}: шапка: {e}", fx.path);
                EffectSpec::default()
            }
        };
        let prelude = reyvec_ui::effect::prelude(&spec);
        let pipeline = match crate::game_ui_fx::compile_world(fx.path, &prelude, fx.source) {
            Ok((vs, fs)) => match pipeline(ctx, res, &vs, &fs, format) {
                Ok(p) => Some(p),
                Err(e) => {
                    tracing::warn!("эффект {} в мире: {e}", fx.path);
                    None
                }
            },
            Err(e) => {
                tracing::warn!("эффект {} в мире не собран: {e}", fx.path);
                None
            }
        };
        Program { pipeline, spec }
    }

    /// Уничтожает программы. Видеокарта не должна их рисовать.
    pub fn destroy(&mut self, ctx: &GpuContext) {
        for (_, p) in self.programs.drain() {
            if let Some(p) = p.pipeline {
                // SAFETY: условие функции.
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
        }
    }
}

/// Настройки эффекта: по умолчанию из шапки, поверх — записанные в сцене.
fn resolve(
    spec: &EffectSpec,
    args: &BTreeMap<String, EffectArg>,
) -> ([f32; 6], [f32; 3], Vec<String>) {
    let (args, mut bad) = EffectArgs::named(args.iter().map(|(name, v)| {
        let v = match v {
            EffectArg::Number(n) => NamedArg::Number(*n),
            EffectArg::Text(t) => NamedArg::Text(t),
        };
        (name.as_str(), v)
    }));
    let (numbers, tint, unknown) = spec.resolve(&args);
    bad.extend(unknown.into_iter().map(|u| format!("нет настройки «{u}»")));
    (numbers, tint, bad)
}

/// Слова одного эффекта, как их читает `world_fx.slang`: середина и яркость, половина
/// ширины и мягкий край, половина высоты и угасание краёв, шесть настроек, «пиксели»,
/// цвет и прозрачность.
fn effect_words(e: &FxItem, numbers: [f32; 6], tint: [f32; 3]) -> [u32; WORDS] {
    let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
    let q = e.quad;
    let v = [
        q.center.x,
        q.center.y,
        q.center.z,
        finite(e.glow, 1.0).max(0.0),
        q.right.x,
        q.right.y,
        q.right.z,
        finite(e.soft, 0.0).max(0.0),
        q.up.x,
        q.up.y,
        q.up.z,
        finite(e.fade, 0.0).clamp(0.0, 0.5),
        numbers[0],
        numbers[1],
        numbers[2],
        numbers[3],
        numbers[4],
        numbers[5],
        e.pixels[0],
        e.pixels[1],
        tint[0],
        tint[1],
        tint[2],
        finite(e.opacity, 1.0).clamp(0.0, 1.0),
    ];
    v.map(f32::to_bits)
}

/// Программа эффекта: смешивание с умноженной прозрачностью, как у живых фонов.
fn pipeline(
    ctx: &GpuContext,
    res: &GpuResources,
    vs: &[u8],
    fs: &[u8],
    format: vk::Format,
) -> Result<vk::Pipeline, GpuError> {
    graphics_pipeline(
        &ctx.device,
        res.bindless.pipeline_layout,
        vs,
        fs,
        format,
        Blend::Premultiplied,
        vk::SampleCountFlags::TYPE_1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use reyvec_space::effects::{EffectEntry, EffectFace};
    use std::collections::BTreeMap;

    const FILE: &str = r#"// @name "Проба"
// @param speed "Скорость" 0..3 = 1
// @choice shape "Форма" Линия|Круг = Круг
// @color tint "Цвет" #FF0000
float4 effect(float2 uv, float2 size, float time) { return 1; }
"#;

    fn fx(args: &[(&str, EffectArg)]) -> SceneEffect {
        SceneEffect {
            entry: EffectEntry {
                name: String::new(),
                on: String::new(),
                fx: "fx/a.slang".into(),
                at: [0.0, 1.0, 0.0],
                size: [2.0, 1.0],
                face: EffectFace::Fixed,
                turn: [0.0; 3],
                args: args
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect::<BTreeMap<_, _>>(),
                glow: 2.0,
                soft: 0.3,
                fade: 0.25,
            },
            path: "fx/a.slang".into(),
            file: Default::default(),
            source: FILE.into(),
            object: None,
        }
    }

    /// Настройки из сцены ложатся поверх шапки, слово выбора — номером варианта, цвет —
    /// линейным.
    #[test]
    fn scene_args_override_the_header() {
        let spec = EffectSpec::parse(FILE).unwrap();
        let f = fx(&[
            ("speed", EffectArg::Number(2.5)),
            ("shape", EffectArg::Text("Линия".into())),
            ("tint", EffectArg::Text("#FFFFFF".into())),
            ("nope", EffectArg::Number(1.0)),
        ]);
        let (numbers, tint, notes) = resolve(&spec, &f.entry.args);
        assert_eq!(numbers[..2], [2.5, 0.0]);
        assert!(tint.iter().all(|&c| (c - 1.0).abs() < 1e-4), "{tint:?}");
        assert_eq!(notes, ["нет настройки «nope»"]);
        let (numbers, tint, notes) = resolve(&spec, &fx(&[]).entry.args);
        assert_eq!(numbers[..2], [1.0, 1.0]);
        assert!(tint[0] > 0.99 && tint[1] < 0.01, "{tint:?}");
        assert!(notes.is_empty());
    }

    /// Слова эффекта — как их читает шейдер: середина, яркость, стороны, мягкость,
    /// настройки, «пиксели», цвет.
    #[test]
    fn words_follow_the_shader_layout() {
        let f = fx(&[]);
        let w = effect_words(
            &space_item(&f, f.quad(Vec3::new(0.0, 1.0, 5.0))),
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            [0.5; 3],
        );
        let f = |i: usize| f32::from_bits(w[i]);
        assert_eq!([f(0), f(1), f(2), f(3)], [0.0, 1.0, 0.0, 2.0]);
        assert_eq!([f(4), f(5), f(6), f(7)], [1.0, 0.0, 0.0, 0.3]);
        assert_eq!([f(8), f(9), f(10), f(11)], [0.0, 0.5, 0.0, 0.25]);
        assert_eq!(
            (12..18).map(f).collect::<Vec<_>>(),
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
        );
        assert_eq!([f(18), f(19)], [600.0, 300.0]);
        assert_eq!([f(20), f(21), f(22), f(23)], [0.5, 0.5, 0.5, 1.0]);
    }

    /// Камера 2D: середина кадра — в середине экрана, единица вверх при приближении 1 —
    /// верхний край, вправо — на `aspect` единиц.
    #[test]
    fn flat_view_matches_sprites() {
        let m = flat_view([1.0, 2.0], 2.0, 1.5);
        let p = |x: f32, y: f32| {
            let c = m * glam::Vec4::new(x, y, 0.0, 1.0);
            [c.x / c.w, c.y / c.w]
        };
        assert_eq!(p(1.0, 2.0), [0.0, 0.0]);
        assert_eq!(p(1.0, 2.5), [0.0, 1.0]);
        let r = p(1.75, 2.0);
        assert!((r[0] - 1.0).abs() < 1e-6, "{r:?}");
    }

    /// Эффект сцены 2D: середина и стороны — на плоскости, «пиксели» по единицам сцены.
    #[test]
    fn flat_effect_becomes_an_item() {
        let file = std::sync::Arc::new(reyvec_frame::FlatEffectFile {
            path: "engine:/fx/ogon.slang".into(),
            source: FILE.into(),
            args: BTreeMap::new(),
            glow: 2.0,
            fade: 0.2,
            size: [0.5, 1.0],
        });
        let e = reyvec_frame::FlatEffect {
            file,
            center: [1.0, 2.0],
            right: [0.25, 0.0],
            up: [0.0, 0.5],
            opacity: 0.5,
        };
        let items = flat_items(std::slice::from_ref(&e));
        let i = &items[0];
        assert_eq!(i.quad.center, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(i.quad.up, Vec3::new(0.0, 0.5, 0.0));
        assert_eq!(i.pixels, [270.0, 540.0]);
        assert_eq!((i.soft, i.opacity), (0.0, 0.5));
    }

    /// Раскладка слов в шейдере та же, что здесь.
    #[test]
    fn shader_constants_match() {
        let common = include_str!("../shaders/include/world_fx_common.slang");
        assert!(common.contains(&format!("WORLD_FX_HEADER = {HEADER};")));
        assert!(common.contains(&format!("WORLD_FX_WORDS = {WORDS};")));
        assert!(common.contains(&format!("WORLD_FX_FLAT = {FLAT};")));
    }
}
