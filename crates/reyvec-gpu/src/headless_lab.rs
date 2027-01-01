//! Испытательные ручки кадра без окна (Ар.5а). Проверки графики живут в крейте
//! `reyvec-gpu-lab`: он сам разбирает сцены и экраны из файлов и через эти ручки
//! включает опыты и замеры, которые обычный кадр не трогает. Без ручек
//! ([`crate::render_headless_play`]) кадр рисуется как в окне по умолчанию.

use reyvec_frame::paint::UiPaint;
use reyvec_text::GlyphAtlas;

use crate::{DemoScene, WorldUi};

/// Что поменять в кадре без окна для проверки. Значения по умолчанию — как у
/// проверок до Ар.5а.
#[derive(Clone, Copy)]
pub struct LabKnobs<'a> {
    /// Слои интерфейса игры поверх кадра (И.1): рисунок, атлас букв, номер слоя.
    pub game_ui: &'a [(UiPaint<'a>, &'a GlyphAtlas, u64)],
    /// Экраны интерфейса в мире (И.7).
    pub world_ui: &'a [WorldUi<'a>],
    /// Правка уровня в редакторе: кадры до снимаемого рисуют эту сцену «3D», снимаемый —
    /// сцену из файлов кадра.
    pub space_before: Option<&'a reyvec_space::SpaceScene>,
    pub field_off: bool,
    /// Кадр с «углами из поля» (7.10г).
    pub ao_from_field: bool,
    /// Разрешение сцены «3D» (7.14).
    pub space_scale: crate::SpaceScale,
    /// 2.5D-вид уровня из файла (7.9).
    pub level_view: bool,
    /// Полигоны без образцов MSAA (7.18е2).
    pub no_mesh_msaa: bool,
    /// Кадр «3D» через картинку сцены, как до 7.20а.
    pub no_direct: bool,
    /// Треугольники без карт теней ламп (7.18е).
    pub no_shadow_maps: bool,
    /// Треугольники с ближней пробой затенения в углах по формам (8.20г).
    pub exact_near_ao: bool,
    /// Как рисуется 2.5D-вид (7.9б).
    pub level_render: crate::LevelRender,
    /// Правка снимка мира в 2.5D-виде (7.18г)…
    pub level_edit: Option<fn(&mut reyvec_frame::Scene)>,
    /// …и кадр до неё, чтобы поле испеклось без правки и перепеклось кусками.
    pub level_warm: bool,
    /// Шаг в пустоте не длиннее клетки сетки, как до 7.18д4.
    pub free_off: bool,
    /// Сетка отсева по шарам-границам, как до 8.8а.
    pub sphere_grid: bool,
    pub spheres_only: bool,
    /// Нормаль по всей сцене, как до 7.18д5.
    pub full_normal: bool,
    /// Поле уровня в общем переборе объектов, как до 7.18д3.
    pub level_field_in_loop: bool,
    /// Кадр со счётчиками лучей (7.18д2).
    pub space_counters: bool,
    /// Замер краёв по частям (8.1).
    pub edge_probe: crate::EdgeProbe,
    /// Складки без доп. лучей (8.2); как в песочнице, по умолчанию включены.
    pub edge_creases: bool,
    /// Точные тени краёв только у границы тени (8.2б); по умолчанию включены.
    pub edge_shadow_reuse: bool,
    /// Края: два луча вдали (8.11б), порог в метрах; как в песочнице, по умолчанию 0 —
    /// выключено.
    pub edge_far: f32,
    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а); по умолчанию выключено.
    pub post_aa: bool,
    /// Режим «треугольники» для 3D (8.20б).
    pub triangles: bool,
    /// Тени моделей от плоскостей граней, как до 8.15 (обычно — от кирпичей поля).
    pub plane_shadows: bool,
    pub model_shadow_maps: bool,
    /// Тени моделей по треугольникам через RT-ядра (Тр.1б).
    pub model_rt_shadows: bool,
    /// Земля треугольниками (Тр.3б): кадр ждёт первый набор кусков земли.
    pub terrain_triangles: bool,
    pub models_per_frame: bool,
    /// Кусочки моделей (Кл.1); по умолчанию, как в песочнице, включены.
    pub model_clusters: bool,
    /// Отсев закрытых кусочков моделей (Кл.2); по умолчанию, как в песочнице, включён.
    pub model_occlusion: bool,
    /// Растяжение FSR 1 уменьшенной «3D»; по умолчанию, как в песочнице, выключено.
    pub space_fsr1: bool,
    /// Резкость RCAS при FSR 1; по умолчанию, как в песочнице, включена.
    pub space_rcas: bool,
    /// Тени через RT-ядра (опыт Р1); по умолчанию, как в песочнице, выключены.
    pub space_rt: bool,
    /// Кэш солнца (опыт Р2); по умолчанию выключен. В тестах карта меньше и печётся
    /// целиком в первом же кадре.
    pub sun_cache: bool,
    /// Тени из прошлого кадра (опыт Р3): снимаемому кадру предшествует кадр с той же
    /// камерой на 1/20 секунды раньше.
    pub shadow_reuse: bool,
    /// Свечение и переход к белому в сцене «3D» (8.16); в тестах по умолчанию выключено.
    pub glow: bool,
    /// Отражения у блестящих материалов (Л1).
    pub reflections: bool,
    /// Эталон 3D: сколько кадров копить (снимается последний); 0 — эталон выключен.
    pub path_frames: u32,
    /// Сколько кадров рисовать подряд и снять последний (0 и 1 — один; Кл.2: второму
    /// кадру есть пирамида глубины прошлого).
    pub frames: u32,
    /// Отскоки путей эталона.
    pub path_bounces: u32,
    /// Размытые отражения шероховатых материалов (Л2).
    pub glossy: bool,
    /// Мусором залиты только картинки с этим именем (8.0).
    pub poison_only: Option<&'static str>,
    /// Сцена кадра перед снимаемым (редактор переключил сцену между кадрами).
    pub warm_scene: Option<DemoScene>,
    /// Временные картинки залиты мусором (8.0).
    pub poison: Option<crate::graph::Poison>,
}

impl Default for LabKnobs<'_> {
    fn default() -> Self {
        Self {
            game_ui: &[],
            world_ui: &[],
            space_before: None,
            field_off: false,
            ao_from_field: false,
            space_scale: crate::SpaceScale::Full,
            level_view: false,
            no_mesh_msaa: false,
            no_direct: false,
            no_shadow_maps: false,
            exact_near_ao: false,
            level_render: crate::LevelRender::Sdf,
            level_edit: None,
            level_warm: false,
            free_off: false,
            sphere_grid: false,
            spheres_only: false,
            full_normal: false,
            level_field_in_loop: false,
            space_counters: false,
            edge_probe: crate::EdgeProbe::Off,
            edge_creases: true,
            edge_shadow_reuse: true,
            edge_far: 0.0,
            post_aa: false,
            triangles: false,
            plane_shadows: false,
            model_shadow_maps: false,
            model_rt_shadows: false,
            terrain_triangles: false,
            models_per_frame: false,
            model_clusters: true,
            model_occlusion: true,
            space_fsr1: false,
            space_rcas: true,
            space_rt: false,
            sun_cache: false,
            shadow_reuse: false,
            glow: false,
            reflections: true,
            path_frames: 0,
            frames: 0,
            path_bounces: crate::path_ref::PATH_BOUNCES,
            glossy: true,
            poison_only: None,
            warm_scene: None,
            poison: None,
        }
    }
}
