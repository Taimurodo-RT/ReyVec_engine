//! Настройки кадра одной структурой (шаг Д.4а, `docs/engine-modules.md`).
//!
//! Раньше у `WindowRenderer` было по функции `set_*` на каждый переключатель панели и
//! опыта (больше пятидесяти). Теперь программа меняет поля [`RenderSettings`] через
//! `WindowRenderer::settings_mut`, а кадр в начале сам применяет то, что поменялось
//! ([`crate::demo::Demo::apply_settings`]): сбрасывает накопленное, если надо, и не
//! включает то, чего видеокарта не умеет (лучевые ядра, эталон путей).
//!
//! Что видеокарта на самом деле делает, отвечают отдельные функции `WindowRenderer`
//! (например `space_rt()`): желаемое здесь, действительное — там.

use crate::adapter::AdapterKind;
use crate::demo::{EDGE_FAR_METERS, EdgeProbe, SpaceScale, SpaceView, space_triangles_for_adapter};
use crate::level3d::LevelRender;
use crate::vector::FillMode;

/// Как рисовать кадр: переключатели панели и опытов.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderSettings {
    // --- 2D ---
    /// Как рисовать залитые векторные фигуры (F).
    pub fill: FillMode,
    /// Края векторов в линейном цвете, как в редакторах (G).
    pub perceptual_edges: bool,
    /// Свет 2D по полю расстояний (опыт этапа 4).
    pub light_field: bool,
    /// Свечение и мягкие пересветы (B).
    pub glow: bool,
    /// Шум против полос (D).
    pub dither: bool,
    /// Фонтан частиц для замера (6.6).
    pub fountain: bool,

    // --- 3D: основное ---
    /// Режим «треугольники»: сетки из форм вместо лучей (8.20).
    pub space_triangles: bool,
    /// Разрешение 3D.
    pub space_scale: SpaceScale,
    /// Сглаживание 3D лучами по краям (X).
    pub space_smooth: bool,
    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub post_aa: bool,
    /// Отражения 3D.
    pub reflections: bool,
    /// Размытые отражения на шероховатом.
    pub glossy: bool,
    /// Значки над моделями (И.9б).
    pub space_marks: bool,
    /// Значки только над моделями, чьё имя начинается так (пусто — над всеми): лучи
    /// стен дорогие, а игре нужны значки немногих моделей (песочнице — станков).
    pub space_marks_prefix: &'static str,
    /// Режим показа 3D (Ур.8): обычный, без света, только свет, нормали.
    pub space_view: SpaceView,

    // --- 3D: поле расстояний и ускорения ---
    /// Запечённое поле расстояний сцены (7.10).
    pub space_field: bool,
    /// Мягкие углы из поля, а не лучами.
    pub space_ao_field: bool,
    /// Выдавленные фигуры через поле слоя (опыт 7.18б).
    pub space_extrude_field: bool,
    /// Длинный шаг в пустоте (7.18д4).
    pub space_free: bool,
    /// Коробки отсева для лучей.
    pub space_boxes: bool,
    /// Коробки отдельных предметов.
    pub space_object_boxes: bool,
    /// Кусочки моделей из файлов: видеокарта рисует только видимые куски (Кл.1).
    pub model_clusters: bool,
    /// Кусочки сами решают, нужны ли они: только в больших сценах (много моделей или
    /// треугольников, `demo::clusters_pay`). Выключено — всегда, если
    /// `model_clusters`.
    pub model_clusters_auto: bool,
    /// Отсев кусочков моделей, закрытых другими, по пирамиде глубины (Кл.2).
    pub model_occlusion: bool,
    /// Растяжение уменьшенной «3D» через FSR 1 (EASU) вместо кривой Катмулла — Рома.
    pub space_fsr1: bool,
    /// С растяжением FSR 1 — ещё резкость RCAS.
    pub space_rcas: bool,
    /// Тени моделей от плоскостей граней, а не от кирпичей поля.
    pub plane_shadows: bool,
    /// Тени моделей картами (Тр.1): в сцене только из моделей файлов — карты теней
    /// солнца и ламп по треугольникам вместо лучей по кирпичам.
    pub model_shadow_maps: bool,
    /// Лучевые ядра видеокарты для теней (опыт; где их нет — выключено).
    pub space_rt: bool,
    /// Тени моделей из файлов по их треугольникам через RT-ядра (Тр.1б; где их нет —
    /// выключено).
    pub model_rt_shadows: bool,
    /// Тени прошлого кадра там, где ничего не двигалось.
    pub shadow_reuse: bool,
    /// Карта солнца для неподвижного (кэш).
    pub sun_cache: bool,
    /// Счётчики лучей 3D (для замеров, где видеокарта умеет).
    pub space_counters: bool,

    // --- 3D: края ---
    /// Замер частей краёв (картинка при этом неверная).
    pub edge_probe: EdgeProbe,
    /// Сгибы граней без лишних лучей (8.2а).
    pub edge_creases: bool,
    /// Тени краёв из главного кадра, где можно.
    pub edge_shadow_reuse: bool,
    /// Вдали — два луча на пиксель края (8.11б): с какого размера, м; 0 — выключено.
    pub edge_far: f32,

    // --- 3D: эталон путей (опыт «качество») ---
    pub path: PathSettings,
    /// Замер тензорных ядер: включён ли и номер размера.
    pub tensor_bench: (bool, usize),

    // --- 2.5D-вид уровня ---
    /// Уровень из файла рисуется объёмом (F2).
    pub level_view: bool,
    /// Как рисуется 2.5D-вид.
    pub level_render: LevelRender,
}

/// Эталон путей лучей и всё к нему (опыт «качество», за переключателем).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathSettings {
    pub enabled: bool,
    pub live: bool,
    pub bounces: u32,
    pub denoise: bool,
    pub restir: bool,
    pub gi: bool,
    pub gi_quarter: bool,
    pub cache: bool,
}

impl Default for PathSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            live: false,
            bounces: crate::path_ref::PATH_BOUNCES,
            denoise: true,
            restir: true,
            gi: true,
            gi_quarter: true,
            cache: true,
        }
    }
}

impl RenderSettings {
    /// Настройки по умолчанию для такой видеокарты: на встроенной 3D проще.
    pub fn for_adapter(kind: AdapterKind) -> Self {
        Self {
            fill: FillMode::default(),
            perceptual_edges: false,
            light_field: false,
            glow: true,
            dither: true,
            fountain: false,
            space_triangles: space_triangles_for_adapter(kind),
            space_scale: SpaceScale::for_adapter(kind),
            space_smooth: true,
            post_aa: false,
            reflections: true,
            glossy: true,
            space_marks: false,
            space_marks_prefix: "",
            space_view: SpaceView::Lit,
            space_field: false,
            space_ao_field: true,
            space_extrude_field: false,
            space_free: true,
            space_boxes: true,
            space_object_boxes: true,
            model_clusters: true,
            model_clusters_auto: true,
            model_occlusion: true,
            space_fsr1: false,
            space_rcas: true,
            plane_shadows: false,
            model_shadow_maps: false,
            space_rt: false,
            model_rt_shadows: false,
            shadow_reuse: false,
            sun_cache: false,
            space_counters: false,
            edge_probe: EdgeProbe::Off,
            edge_creases: true,
            edge_shadow_reuse: true,
            edge_far: 0.0,
            path: PathSettings::default(),
            tensor_bench: (false, 0),
            level_view: false,
            level_render: LevelRender::for_adapter(kind),
        }
    }

    /// Вдали два луча (8.11б) включены.
    pub fn edge_far_on(&self) -> bool {
        self.edge_far > 0.0
    }

    /// Включает или выключает два луча вдали с обычным порогом.
    pub fn set_edge_far_on(&mut self, on: bool) {
        self.edge_far = if on { EDGE_FAR_METERS } else { 0.0 };
    }
}

impl Default for RenderSettings {
    fn default() -> Self {
        Self::for_adapter(AdapterKind::Discrete)
    }
}

impl crate::demo::Demo {
    /// Применяет настройки кадра: зовёт старые переключатели только для того, что
    /// поменялось с прошлого раза (`last` — что применяли тогда; `None` — всё заново).
    /// Чего видеокарта не умеет, переключатель сам не включает.
    pub(crate) fn apply_settings(
        &mut self,
        s: &RenderSettings,
        last: Option<&RenderSettings>,
        ctx: &crate::context::GpuContext,
        res: &crate::resources::GpuResources,
        shaders: &crate::shaders::ShaderLibrary,
    ) {
        macro_rules! changed {
            ($($f:ident).+) => {
                last.is_none_or(|l| l.$($f).+ != s.$($f).+)
            };
        }
        // 2D.
        if changed!(fill) {
            self.set_fill(s.fill);
        }
        if changed!(perceptual_edges) {
            self.set_perceptual_edges(s.perceptual_edges);
        }
        if changed!(light_field) {
            self.set_light_field(s.light_field);
        }
        if changed!(glow) {
            self.set_glow(s.glow);
        }
        if changed!(dither) {
            self.set_dither(s.dither);
        }
        if changed!(fountain) {
            self.set_fountain(s.fountain);
        }
        // 3D: основное. Разрешение и режим — первыми: от них зависит остальное.
        if changed!(space_scale) {
            self.set_space_scale(s.space_scale);
        }
        if changed!(space_triangles) {
            self.set_space_triangles(s.space_triangles);
        }
        if changed!(space_smooth) {
            self.set_space_smooth(s.space_smooth);
        }
        if changed!(post_aa) {
            self.set_post_aa(s.post_aa);
        }
        if changed!(reflections) {
            self.set_reflections(s.reflections);
        }
        if changed!(glossy) {
            self.set_glossy(s.glossy);
        }
        if changed!(space_marks) {
            self.set_space_marks(s.space_marks);
        }
        if changed!(space_marks_prefix) {
            self.set_space_marks_prefix(s.space_marks_prefix);
        }
        if changed!(space_view) {
            self.set_space_view(s.space_view);
        }
        // 3D: поле и ускорения.
        if changed!(space_field) {
            self.set_space_field(s.space_field);
        }
        if changed!(space_ao_field) {
            self.set_space_ao_field(s.space_ao_field);
        }
        if changed!(space_extrude_field) {
            self.set_space_extrude_field(s.space_extrude_field);
        }
        if changed!(space_free) {
            self.set_space_free(s.space_free);
        }
        if changed!(space_boxes) {
            self.set_space_boxes(s.space_boxes);
        }
        if changed!(space_object_boxes) {
            self.set_space_object_boxes(s.space_object_boxes);
        }
        if changed!(model_clusters) {
            self.set_model_clusters(s.model_clusters);
        }
        if changed!(model_clusters_auto) {
            self.set_model_clusters_auto(s.model_clusters_auto);
        }
        if changed!(space_fsr1) {
            self.set_space_fsr1(s.space_fsr1);
        }
        if changed!(space_rcas) {
            self.set_space_rcas(s.space_rcas);
        }
        if changed!(model_occlusion) {
            self.set_model_occlusion(s.model_occlusion);
        }
        if changed!(plane_shadows) {
            self.set_plane_shadows(s.plane_shadows);
        }
        if changed!(model_shadow_maps) {
            self.set_model_shadow_maps(s.model_shadow_maps);
        }
        if changed!(space_rt) {
            self.set_space_rt(s.space_rt);
        }
        if changed!(model_rt_shadows) {
            self.set_model_rt_shadows(s.model_rt_shadows);
        }
        if changed!(shadow_reuse) {
            self.set_shadow_reuse(s.shadow_reuse);
        }
        if changed!(sun_cache) {
            self.set_sun_cache(s.sun_cache);
        }
        if changed!(space_counters)
            && let Err(e) = self.set_space_counters(ctx, res, shaders, s.space_counters)
        {
            tracing::error!("счётчики лучей 3D не включились: {e}");
        }
        // 3D: края.
        if changed!(edge_probe) {
            self.set_edge_probe(s.edge_probe);
        }
        if changed!(edge_creases) {
            self.set_edge_creases(s.edge_creases);
        }
        if changed!(edge_shadow_reuse) {
            self.set_edge_shadow_reuse(s.edge_shadow_reuse);
        }
        if changed!(edge_far) {
            self.set_edge_far_meters(s.edge_far);
        }
        // 3D: эталон путей.
        let p = &s.path;
        if changed!(path.enabled) {
            self.set_path_ref(p.enabled);
        }
        if changed!(path.live) {
            self.set_path_live(p.live);
        }
        if changed!(path.bounces) {
            self.set_path_bounces(p.bounces);
        }
        if changed!(path.denoise) {
            self.set_path_denoise(p.denoise);
        }
        if changed!(path.restir) {
            self.set_path_restir(p.restir);
        }
        if changed!(path.gi) {
            self.set_path_gi(p.gi);
        }
        if changed!(path.gi_quarter) {
            self.set_path_gi_quarter(p.gi_quarter);
        }
        if changed!(path.cache) {
            self.set_path_cache(p.cache);
        }
        if changed!(tensor_bench) {
            self.set_tensor_bench(s.tensor_bench.0, s.tensor_bench.1);
        }
        // 2.5D-вид: способ рисования раньше включения.
        if changed!(level_render) {
            self.set_level_render(s.level_render);
        }
        if changed!(level_view) {
            self.set_level_view(s.level_view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Настройки по умолчанию совпадают с тем, с чем рождается кадр: иначе первое
    /// применение поменяло бы картинку песочницы.
    #[test]
    fn defaults_match_fresh_frame() {
        let s = RenderSettings::default();
        assert!(s.glow && s.dither && s.space_smooth && s.reflections && s.glossy);
        assert!(!s.space_field && !s.post_aa && !s.space_rt && !s.path.enabled);
        assert!(!s.edge_far_on());
        let mut t = s;
        t.set_edge_far_on(true);
        assert!(t.edge_far_on());
        assert_ne!(s, t);
    }
}
