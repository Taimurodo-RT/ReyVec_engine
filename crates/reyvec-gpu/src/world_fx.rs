//! Эффекты прямо в мире (Эф.3): огонь, портал, щит из библиотеки эффектов в сцене «3D».
//!
//! Сцена (`reyvec_space::effects`) отдаёт записи эффектов с текстом их файлов. Здесь
//! каждый файл собирается в свою программу (`game_ui_fx::compile_world`, один раз на
//! текст файла), шапка с настройками разбирается тем же `reyvec_ui::effect`, что у
//! живых фонов, а каждый кадр эффекты ложатся словами в конец слов сцены
//! ([`words`]): матрица камеры и по [`WORDS`] на эффект. Проход «эффекты 3D»
//! (`demo/space_passes.rs`) рисует их прямоугольниками поверх освещённого кадра.

use std::collections::HashMap;

use ash::vk;
use glam::{Mat3, Mat4, Vec3};
use reyvec_space::effects::{EffectArg, SceneEffect};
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
    programs: HashMap<(String, u64), Program>,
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

fn key(fx: &SceneEffect) -> (String, u64) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    fx.source.hash(&mut h);
    (fx.path.clone(), h.finish())
}

impl WorldFx {
    /// Эффекты кадра при камере `view_proj` с глазом `eye`; `poses` — где предметы, за
    /// которыми едут эффекты (`SpaceScene::effect_poses`), `hidden` — эффекты спрятанных
    /// предметов (пусто — все видны). Программы новых файлов
    /// собираются сейчас (ждёт slangc — только при первом показе и правке файла).
    /// Эффект без программы (ошибка сборки, нет slangc) пропускается, ошибка — в журнал.
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        effects: &[SceneEffect],
        (poses, hidden): (&[Option<(Vec3, Mat3)>], &[bool]),
        view_proj: Mat4,
        eye: Vec3,
        format: vk::Format,
    ) -> Prepared {
        let mut out = Prepared::default();
        if effects.is_empty() {
            return out;
        }
        out.words
            .extend(view_proj.to_cols_array().map(f32::to_bits));
        debug_assert_eq!(out.words.len(), HEADER);
        for (i, fx) in effects.iter().enumerate().take(MAX_EFFECTS) {
            if hidden.get(i).copied().unwrap_or(false) {
                continue;
            }
            let k = key(fx);
            if !self.programs.contains_key(&k) {
                let program = self.build(ctx, res, fx, format);
                self.programs.insert(k.clone(), program);
            }
            let program = &self.programs[&k];
            let Some(pipeline) = program.pipeline else {
                continue;
            };
            let (numbers, tint, notes) = resolve(&program.spec, fx);
            if !notes.is_empty() && self.warned.insert(format!("{}|{}", fx.path, k.1)) {
                tracing::warn!("эффект {} в сцене: {}", fx.path, notes.join("; "));
            }
            let quad = fx.quad_on(eye, poses.get(i).copied().flatten());
            out.words.extend(effect_words(fx, quad, numbers, tint));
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
        fx: &SceneEffect,
        format: vk::Format,
    ) -> Program {
        let spec = match EffectSpec::parse(&fx.source) {
            Ok(s) => s,
            Err(e) => {
                tracing::warn!("эффект {}: шапка: {e}", fx.path);
                EffectSpec::default()
            }
        };
        let prelude = reyvec_ui::effect::prelude(&spec);
        let pipeline = match crate::game_ui_fx::compile_world(&fx.path, &prelude, &fx.source) {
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
fn resolve(spec: &EffectSpec, fx: &SceneEffect) -> ([f32; 6], [f32; 3], Vec<String>) {
    let (args, mut bad) = EffectArgs::named(fx.entry.args.iter().map(|(name, v)| {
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
/// цвет.
fn effect_words(
    fx: &SceneEffect,
    q: reyvec_space::effects::EffectQuad,
    numbers: [f32; 6],
    tint: [f32; 3],
) -> [u32; WORDS] {
    let e = &fx.entry;
    let glow = if e.glow.is_finite() {
        e.glow.max(0.0)
    } else {
        1.0
    };
    let soft = if e.soft.is_finite() {
        e.soft.max(0.0)
    } else {
        0.0
    };
    let v = [
        q.center.x,
        q.center.y,
        q.center.z,
        glow,
        q.right.x,
        q.right.y,
        q.right.z,
        soft,
        q.up.x,
        q.up.y,
        q.up.z,
        if e.fade.is_finite() {
            e.fade.clamp(0.0, 0.5)
        } else {
            0.0
        },
        numbers[0],
        numbers[1],
        numbers[2],
        numbers[3],
        numbers[4],
        numbers[5],
        e.size[0] * PIXELS_PER_METER,
        e.size[1] * PIXELS_PER_METER,
        tint[0],
        tint[1],
        tint[2],
        0.0,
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
        let (numbers, tint, notes) = resolve(&spec, &f);
        assert_eq!(numbers[..2], [2.5, 0.0]);
        assert!(tint.iter().all(|&c| (c - 1.0).abs() < 1e-4), "{tint:?}");
        assert_eq!(notes, ["нет настройки «nope»"]);
        let (numbers, tint, notes) = resolve(&spec, &fx(&[]));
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
            &f,
            f.quad(Vec3::new(0.0, 1.0, 5.0)),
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
        assert_eq!([f(20), f(21), f(22)], [0.5; 3]);
    }

    /// Раскладка слов в шейдере та же, что здесь.
    #[test]
    fn shader_constants_match() {
        let common = include_str!("../shaders/include/world_fx_common.slang");
        assert!(common.contains(&format!("WORLD_FX_HEADER = {HEADER};")));
        assert!(common.contains(&format!("WORLD_FX_WORDS = {WORDS};")));
    }
}
