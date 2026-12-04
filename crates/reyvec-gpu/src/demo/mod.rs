//! Сцены песочницы. Их восемь, переключаются клавишами 1–8 ([`DemoScene`]):
//!
//! - «GPU-фундамент» (этап 2): треугольник этапа 1 плюс спрайты с текстурами;
//! - «Векторы» (этап 3): векторные фигуры, см. `demo_vector.rs`;
//! - «Перетекание» (этап 3): фигуры, которые плавно меняют форму, там же;
//! - «Слои» (этап 3): прозрачность группы фигур и режимы смешивания, там же;
//! - «Маски» (этап 3): обрезка по силуэту, маска по яркости и обратная, там же;
//! - «SVG» (этап 3): тестовые рисунки SVG или свой файл (`--svg`), там же;
//! - «Motif» (этап 3): перетекающие фигуры из файла Motif (`--motif`), там же;
//! - «поток» (этап 3): новые фигуры появляются во время работы, там же.
//!
//! Про сцену этапа 2.
//!
//! Показывает, что работают память видеокарты, загрузка текстур, общий список
//! текстур (bindless), чтение данных спрайтов из буфера по адресу и граф кадра:
//! сцена рисуется во временную картинку (проход «сцена»), а потом копируется в окно
//! (проход «вывод»). Позже спрайты станут частью векторного слоя.

use ash::vk;

use crate::GpuError;
use crate::adapter::AdapterKind;
use crate::bindless::{Bindless, SamplerKind};
use crate::blobs::{BLOB_SIZE, MAX_BLOBS, MAX_OBJECTS, OBJECT_SIZE};
use crate::context::GpuContext;
use crate::demo_vector::VectorDemo;
use crate::graph::{Access, ImageHandle, PassContext, RenderGraph};
use crate::lights::{LIGHT_SIZE, MAX_LIGHTS};
use crate::pipeline::Blend;
use crate::pipeline::{
    CLEAR_COLOR, Stencil, StencilUse, begin_color_pass, begin_color_pass_with, begin_depth_pass,
    begin_depth_pass_targets, begin_scene_pass, graphics_pipeline_stencil,
};
use crate::resources::{BufferId, BufferMemory, GpuResources, TextureId};
use crate::shaders::ShaderLibrary;
use crate::vector::{FillMode, LayerTexture, Uploads, VectorData, VectorRenderer};

/// Время процессора на векторный кадр (сглаженное по кадрам), раздельно: сколько
/// заняла сама сцена песочницы (расчёт движения фигур — то, что в игре делает её
/// логика) и сколько движок (раскладка фигур, отсечение, пачки, запись для видеокарты).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VectorCpu {
    /// Сцена песочницы: построить список фигур кадра, мс.
    pub scene_ms: f64,
    /// Движок: подготовить векторный кадр из списка фигур, мс.
    pub engine_ms: f64,
    /// Фигур в кадре.
    pub shapes: usize,
    /// Из них нарисовано после отсечения.
    pub drawn: usize,
}

/// Счётчики сцены «3D» и 2.5D-вида для панели (7.18б): до поля слоя ни одна цифра,
/// определяющая цену кадра, не измерялась (перепроверка разбора 2026-11-07).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpaceStats {
    /// Процессор: собрать формы кадра (уровень из снимка мира и лампы или предметы файла
    /// сцены «3D»), мс, сглажено по кадрам.
    pub build_ms: f64,
    /// Процессор: отсев по взгляду, программы форм, сетка отсева, запись в буфер (и
    /// подготовка поля 7.10 в сцене «3D»), мс, сглажено по кадрам.
    pub pack_ms: f64,
    /// Объектов в списке сцены (предметы, заменители моделей, светящиеся шарики ламп).
    pub objects: u32,
    /// Слов сцены в буфере кадра (по 4 байта).
    pub words: usize,
    /// Объектов сверх предела шейдера ([`MAX_SCENE_OBJECTS`]): они не рисуются.
    pub dropped: usize,
    /// Сцена не поместилась в буфер ([`MAX_SCENE_WORDS`] слов): сколько было нужно;
    /// рисуется пустая.
    pub overflow: Option<usize>,
    /// Пикселей края в последнем кадре этой ячейки со сглаживанием (счётчик прохода
    /// «края 3D: поиск», прочитан с видеокарты; в первом кадре ячейки — 0); `None` —
    /// сглаживание краёв выключено или список не создан.
    pub edge_pixels: Option<u32>,
    /// Из них «ненадёжных» (7.19а): тени из половинного размера для них не подходят, и
    /// проход «края 3D» считает им свои лучи тени. `None` — как у `edge_pixels`.
    pub edge_unreliable: Option<u32>,
    /// Из них с двумя лучами вместо четырёх (8.11б). `None` — как у `edge_pixels`.
    pub edge_pairs: Option<u32>,
    /// Пикселей в кадре 3D (с учётом «Разрешения 3D»): для доли краёв.
    pub pixels: u32,
    /// Счётчики лучей по проходам (7.18д2) последнего законченного кадра этой ячейки, если
    /// он считал (флажок «Счётчики лучей 3D»); `None` — не считал.
    pub rays: Option<[crate::counters::RayCounts; crate::counters::RAY_PASSES]>,
    /// Счётчики краёв по причине (8.11а) того же кадра; `None` — как у `rays` или
    /// сглаживание краёв выключено.
    pub edge_kinds: Option<crate::counters::EdgeCounts>,
    /// Кадр сцены до отсева по взгляду (8.7): предметов (формы и светящиеся), заменителей
    /// моделей для теней, частей моделей и их граней.
    pub frame: FrameCounts,
    /// Сколько предметов и моделей сцены движется (8.7; у 2.5D-вида 0).
    pub moving: usize,
    /// Сетки из форм сцены из файла (8.20а): разных сеток и треугольников в них; `None` —
    /// ещё строятся или сцена не из файла.
    pub shape_meshes: Option<(usize, usize)>,
    /// Тени из прошлого кадра (опыт Р3): квадратов пересчитано и всего; `None` — в этом
    /// кадре тени считались целиком (камера двигалась, опыт выключен).
    pub shadow_tiles: Option<(u32, u32)>,
}

/// Значок над моделью сцены «3D» (И.9б): имя модели из файла, где на экране точка над
/// её верхом (x, y от -1 до 1, y вверх; `None` — позади камеры) и не загорожена ли
/// точка от камеры стеной или другим предметом.
#[derive(Clone, Debug, PartialEq)]
pub struct SpaceMark {
    pub name: String,
    pub at: Option<[f32; 2]>,
    pub seen: bool,
}

/// На сколько метров над верхом модели висит точка значка: выше того, что лежит на
/// модели сверху (лопасти вентилятора на станке завода).
const MARK_LIFT: f32 = 0.45;

/// За сколько кадров проверяются стены у всех значков.
const MARK_TURNS: usize = 4;

/// Из чего состоит кадр сцены «3D» до отсева по взгляду (8.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameCounts {
    pub shapes: usize,
    pub proxies: usize,
    pub mesh_parts: usize,
    pub triangles: usize,
}

/// Конвейеры проходов лучей 3D со счётчиками (7.18д2, шейдеры `*_counted.slang`).
/// Собираются, когда счётчики включают впервые. Вычислительные — null, если видеокарта
/// не умеет писать в картинки через общий список.
#[derive(Clone, Copy, Debug)]
struct CountedPipelines {
    cone: vk::Pipeline,
    march: vk::Pipeline,
    march_compute: vk::Pipeline,
    shadow: vk::Pipeline,
    /// Тени через RT-ядра (опыт Р1); null — видеокарта не умеет ray query.
    shadow_rt: vk::Pipeline,
    edges: vk::Pipeline,
    edge_find: vk::Pipeline,
    edge_shadow_rays: vk::Pipeline,
}

impl CountedPipelines {
    fn build(
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
    ) -> Result<Self, GpuError> {
        let mut made = Self {
            cone: vk::Pipeline::null(),
            march: vk::Pipeline::null(),
            march_compute: vk::Pipeline::null(),
            shadow: vk::Pipeline::null(),
            shadow_rt: vk::Pipeline::null(),
            edges: vk::Pipeline::null(),
            edge_find: vk::Pipeline::null(),
            edge_shadow_rays: vk::Pipeline::null(),
        };
        let result = (|| {
            made.cone = build(
                ctx,
                res,
                shaders,
                "raymarch_cone_counted",
                CONE_FORMAT,
                Msaa::Off,
                None,
            )?;
            made.march = build(
                ctx,
                res,
                shaders,
                "raymarch_counted",
                GBUFFER_FORMAT,
                Msaa::Off,
                None,
            )?;
            made.shadow = build(
                ctx,
                res,
                shaders,
                "raymarch_shadow_counted",
                SHADOW3D_FORMAT,
                Msaa::Off,
                None,
            )?;
            if ctx.ray_query {
                made.shadow_rt = build(
                    ctx,
                    res,
                    shaders,
                    "raymarch_shadow_rt_counted",
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                )?;
            }
            if res.bindless.storage_images {
                let layout = res.bindless.pipeline_layout;
                made.march_compute = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_counted"),
                )?;
                made.edges = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edges_counted"),
                )?;
                made.edge_find = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edge_find_counted"),
                )?;
                made.edge_shadow_rays = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edge_shadow_rays_counted"),
                )?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => Ok(made),
            Err(e) => {
                made.destroy(ctx);
                Err(e)
            }
        }
    }

    fn destroy(&self, ctx: &GpuContext) {
        // SAFETY: конвейеры этого набора больше не записываются в кадры (их дождались);
        // уничтожение null ничего не делает.
        unsafe {
            for p in [
                self.cone,
                self.march,
                self.march_compute,
                self.shadow,
                self.shadow_rt,
                self.edges,
                self.edge_find,
                self.edge_shadow_rays,
            ] {
                ctx.device.destroy_pipeline(p, None);
            }
        }
    }
}

/// Больше объектов шейдер сцены «3D» не читает (`MAX_OBJECTS` в `include/space.slang`).
pub const MAX_SCENE_OBJECTS: usize = reyvec_sdf::shape3d::MAX_OBJECTS;
/// Больше слов в буфер сцены кадра не помещается.
pub const MAX_SCENE_WORDS: usize = crate::space::MAX_WORDS;
/// Больше пикселей края в список не входит (`MAX_EDGES` в `raymarch_edge_find.slang`);
/// остальные рисуются одним лучом.
pub const MAX_EDGE_PIXELS: u32 = 65532 * 16;
/// Слов в заголовке списка краёв (`EDGE_HEADER` в `include/edges.slang`).
const EDGE_HEADER: usize = 20;
/// Слово заголовка с размерами запуска «края 3D: тени» (`EDGE_SHADOW_GROUPS_WORD` в
/// `include/edges.slang`, 8.22).
const EDGE_SHADOW_GROUPS_WORD: u64 = 10;
/// Слово заголовка с размерами запуска «лучей теней краёв» (`EDGE_TASK_GROUPS_WORD`,
/// 8.25).
const EDGE_TASK_GROUPS_WORD: u64 = 16;
/// «Края: два луча вдали» (8.11б): с какого размера пикселя на поверхности (метров, при
/// высоте кадра 1080; при другой высоте порог меняется так же, как размер пикселя) край
/// получает два луча вместо четырёх. На заводе при виде сверху пиксель накрывает от 1 до
/// 10 см: с порогом 4 см два луча получает дальняя часть цеха.
pub const EDGE_FAR_METERS: f32 = 0.04;
/// Полоса `B` поля слоя у выдавливания через поле (опыт 7.18б), м: как у поля уровня в
/// `docs/decisions/0020-level-field.md`. На собственной сетке профиля значения до неё не
/// доходят; в заголовке примитива она нужна порогу «только оценка».
const EXTRUDE_FIELD_BAND: f32 = 1.0;

/// Сколько времени кадра можно тратить на постройку недостающих уровней детализации, мс.
const DETAIL_BUDGET_MS: f64 = 1.0;

/// Какую сцену песочницы рисовать.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DemoScene {
    /// Этап 2: треугольник и спрайты с текстурами.
    Gpu,
    /// Этап 3: векторные фигуры.
    #[default]
    Vector,
    /// Этап 3: перетекающие фигуры (большая в центре и сетка маленьких).
    Morph,
    /// Этап 3: слои с общей прозрачностью и режимами смешивания.
    Layers,
    /// Этап 3: маски и обрезка.
    Masks,
    /// Этап 3: рисунки SVG (тестовые или свой файл).
    Svg,
    /// Этап 3: перетекающие фигуры из файла Motif (пример или свой файл).
    Motif,
    /// Этап 3: новые фигуры появляются во время работы и загружаются внутри кадра.
    Stream,
    /// Этап 3: текст (кириллица и латиница, переносы, выравнивание, слои и маски).
    Text,
    /// Этап 3: 10 000 движущихся фигур (замер нагрузки на процессор и видеокарту).
    Stress,
    /// Этап 3: 10 000 перетекающих фигур, все меняют форму каждый кадр.
    StressMorph,
    /// Этап 4: свет на полях расстояний (SDF). Пока фигуры библиотеки SDF и их поле.
    Light,
    /// Этап 4: те же фигуры, освещённые лампами, с мягкими тенями по полю (4.3).
    Lamps,
    /// Этап 4: объекты целиком из SDF (слизь, капли, магический шар) рядом с векторными,
    /// со светом и тенями (4.5).
    Blobs,
    /// Этап 4: демо-сцена «лаборатория мага» (4.6): всё вместе — векторные предметы с
    /// тенями, светящиеся зелья, неон, свеча, котёл и магический шар.
    Lab,
    /// Этап 5: сцена из файла (`scenes/first-room.ron` или свой файл): правка файла
    /// сразу видна в окне (5.1).
    File,
    /// Этап 7: объёмный мир реймарчингом (7.1 — камера 3D, пол с сеткой, простые формы).
    Space,
}

/// Свои файлы для сцен песочницы (содержимое файлов). Без них сцены показывают примеры.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserFiles {
    /// Рисунок SVG для сцены «SVG».
    pub svg: Option<std::sync::Arc<[u8]>>,
    /// Перетекающие фигуры от Motif (`*.reyvec.json`) для сцены «Motif».
    pub motif: Option<std::sync::Arc<[u8]>>,
    /// Текст файла сцены (RON) для сцены «из файла». Без него — пример «первая комната».
    pub scene: Option<std::sync::Arc<str>>,
    /// Папка файла сцены: от неё считаются пути к рисункам SVG и файлам Motif в сцене.
    /// Для встроенного примера не нужна (её даёт игра).
    pub scene_dir: Option<std::path::PathBuf>,
    /// Текст файла объёмной сцены «3D» (RON, этап 7.5). Без него — пример `scenes/3d/space.ron`.
    pub space: Option<std::sync::Arc<str>>,
    /// Папка файла сцены «3D»: от неё считаются пути к моделям glTF (8.14). Без неё — от
    /// рабочей папки.
    pub space_dir: Option<std::path::PathBuf>,
}

impl UserFiles {
    /// Текст сцены «из файла» и папка, от которой считать пути в нём.
    /// Своего файла нет — пример игры (`example`: текст и папка, обычно «первая комната»).
    pub fn scene_text<'a>(
        &'a self,
        example: (&'a str, &'a std::path::Path),
    ) -> (&'a str, Option<&'a std::path::Path>) {
        match &self.scene {
            Some(text) => (text, self.scene_dir.as_deref()),
            None => (example.0, Some(example.1)),
        }
    }

    /// Текст сцены «3D» и папка моделей. Своего файла нет — пример `space.ron`.
    pub fn space_text(&self) -> (&str, Option<&std::path::Path>) {
        (
            self.space
                .as_deref()
                .unwrap_or(reyvec_space::space_file::EXAMPLE),
            self.space_dir.as_deref(),
        )
    }
}

/// Отладочный показ 3D берёт тела не дальше стольких метров от камеры (9.19).
pub const SPACE_DEBUG_RADIUS: f32 = 25.0;

/// Взрыв Y (10.17): как далеко взгляд ищет землю, радиус и глубина воронки, м.
const BLAST_REACH: f32 = 120.0;
const CRATER_RADIUS: f32 = 2.5;
const CRATER_DEPTH: f32 = 1.2;

impl DemoScene {
    /// Название для панели и лога.
    pub fn title(self) -> &'static str {
        match self {
            Self::Gpu => "GPU-фундамент",
            Self::Vector => "векторы",
            Self::Morph => "перетекание",
            Self::Layers => "слои",
            Self::Masks => "маски",
            Self::Svg => "SVG",
            Self::Motif => "Motif",
            Self::Stream => "поток",
            Self::Text => "текст",
            Self::Stress => "стресс: движение",
            Self::StressMorph => "стресс: перетекание",
            Self::Light => "свет (SDF)",
            Self::Lamps => "лампы и тени",
            Self::Blobs => "слизь и магия",
            Self::Lab => "лаборатория мага",
            Self::File => "из файла",
            Self::Space => "3D",
        }
    }

    /// Сцена по имени из командной строки: `gpu`, `vector`, `morph`, `layers`, `masks`,
    /// `svg`, `motif`, `stream`, `text`, `stress`, `stress-morph`, `light`, `lamps`,
    /// `blobs`, `lab`, `file` или `3d`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "gpu" => Some(Self::Gpu),
            "vector" => Some(Self::Vector),
            "morph" => Some(Self::Morph),
            "layers" => Some(Self::Layers),
            "masks" => Some(Self::Masks),
            "svg" => Some(Self::Svg),
            "motif" => Some(Self::Motif),
            "stream" => Some(Self::Stream),
            "text" => Some(Self::Text),
            "stress" => Some(Self::Stress),
            "stress-morph" => Some(Self::StressMorph),
            "light" => Some(Self::Light),
            "lamps" => Some(Self::Lamps),
            "blobs" => Some(Self::Blobs),
            "lab" => Some(Self::Lab),
            "file" => Some(Self::File),
            "3d" | "space" => Some(Self::Space),
            _ => None,
        }
    }

    /// Сцены этапа 4 с SDF-фигурами и полем расстояний.
    pub fn uses_field(self) -> bool {
        matches!(
            self,
            Self::Light | Self::Lamps | Self::Blobs | Self::Lab | Self::File
        )
    }

    /// Сцены с SDF-фигурами библиотеки на весь экран (`sdf_demo.slang`); у остальных
    /// сцен этапа 4 шейдер рисует только фон.
    fn has_demo_shapes(self) -> bool {
        matches!(self, Self::Light | Self::Lamps)
    }

    /// Сцены этапа 4, освещённые лампами (свет, тени, свечение).
    pub fn uses_lights(self) -> bool {
        matches!(self, Self::Lamps | Self::Blobs | Self::Lab | Self::File)
    }

    /// Другой вариант стресс-теста (движение ↔ перетекание). У остальных сцен `None`.
    pub fn stress_variant(self) -> Option<Self> {
        match self {
            Self::Stress => Some(Self::StressMorph),
            Self::StressMorph => Some(Self::Stress),
            _ => None,
        }
    }
}

/// Сглаживание краёв сцены через MSAA: видеокарта берёт несколько точек на пиксель, но
/// пиксельный шейдер считает один раз на пиксель, поэтому дорого только на краях фигур.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Msaa {
    /// Без сглаживания: края «лесенкой».
    Off,
    /// 2 точки на пиксель: по умолчанию на встроенных видеокартах.
    X2,
    /// 4 точки на пиксель.
    #[default]
    X4,
    /// 8 точек на пиксель.
    X8,
}

impl Msaa {
    /// Название для панели и лога.
    pub fn title(self) -> &'static str {
        match self {
            Self::Off => "выкл",
            Self::X2 => "MSAA 2×",
            Self::X4 => "MSAA 4×",
            Self::X8 => "MSAA 8×",
        }
    }

    /// Следующий вариант по кругу: выкл → 2× → 4× → 8× → выкл.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::X2,
            Self::X2 => Self::X4,
            Self::X4 => Self::X8,
            Self::X8 => Self::Off,
        }
    }

    /// Сглаживание по умолчанию для видеокарты этого типа (задача 4.0). Встроенная делит
    /// память с процессором, и MSAA 4× съедает на ней около 1,6 мс кадра (узкие места 9 и
    /// 40): берём 2×, а края обводок и текста и так сглаживает шейдер. Остальным 4×.
    pub fn for_adapter(kind: AdapterKind) -> Self {
        match kind {
            AdapterKind::Integrated => Self::X2,
            _ => Self::X4,
        }
    }

    /// Вариант по имени из командной строки: `off`, `2`, `4` или `8`.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" | "0" | "1" => Some(Self::Off),
            "2" => Some(Self::X2),
            "4" => Some(Self::X4),
            "8" => Some(Self::X8),
            _ => None,
        }
    }

    pub(crate) fn samples(self) -> vk::SampleCountFlags {
        match self {
            Self::Off => vk::SampleCountFlags::TYPE_1,
            Self::X2 => vk::SampleCountFlags::TYPE_2,
            Self::X4 => vk::SampleCountFlags::TYPE_4,
            Self::X8 => vk::SampleCountFlags::TYPE_8,
        }
    }

    /// Самый близкий вариант не больше `self`, который видеокарта умеет для кадра сцены.
    pub(crate) fn supported(self, counts: vk::SampleCountFlags) -> Self {
        [Self::X8, Self::X4, Self::X2, Self::Off]
            .into_iter()
            .find(|m| *m <= self && counts.contains(m.samples()))
            .unwrap_or(Self::Off)
    }
}

/// Режим «треугольники» для сцены «3D» по умолчанию (8.20д): на встроенной видеокарте —
/// да (Radeon на заводе: кадр 43,5 → около 28 мс уже с первыми шагами 8.20), на отдельной —
/// нет (RTX 5080 и так в бюджете, а лучи точнее), на программной и виртуальной — нет, как
/// в тестах. Переключить можно на панели; пока сетки строятся, кадр рисуется лучами.
pub fn space_triangles_for_adapter(kind: AdapterKind) -> bool {
    kind == AdapterKind::Integrated
}

/// Разрешение сцены «3D» (7.14): в какой доле кадра по каждой стороне шагают лучи,
/// считаются тени, края и освещение. Меньше — вчетверо меньше лучей на половине, а
/// картинка растягивается на весь кадр одним проходом без накопления по кадрам (без
/// сглаживания по времени). Встроенной видеокарте иначе не хватает на 60 кадров.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpaceScale {
    /// Каждый пиксель кадра — свой луч.
    #[default]
    Full,
    /// Три четверти по каждой стороне: около 56 % лучей.
    ThreeQuarters,
    /// Половина по каждой стороне: четверть лучей. По умолчанию на встроенных.
    Half,
}

/// Замер «краёв 3D» по частям (8.1): что проход краёв пропускает, чтобы по разнице времени
/// на ПК было видно, сколько стоит каждая часть. Картинка краёв при этом неверная — это
/// только для замера.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeProbe {
    /// Края считаются как обычно.
    #[default]
    Off,
    /// Без точных теней на ненадёжных краях (доли света = 1).
    NoExactShadows,
    /// Без дополнительных лучей: все лучи пикселя берут точку его середины.
    NoSubRays,
    /// Лучи идут, но без освещения: цвет — просто нормаль.
    NoShading,
    /// Проход краёв сразу выходит: остаётся только запуск и чтение списка.
    Empty,
}

impl EdgeProbe {
    /// Все варианты для панели.
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::NoExactShadows,
        Self::NoSubRays,
        Self::NoShading,
        Self::Empty,
    ];

    /// Название для панели и лога.
    pub fn title(self) -> &'static str {
        match self {
            Self::Off => "как обычно",
            Self::NoExactShadows => "без точных теней",
            Self::NoSubRays => "без доп. лучей",
            Self::NoShading => "без освещения",
            Self::Empty => "пустой проход",
        }
    }

    /// Слово 6 заголовка списка краёв (как EDGE_PROBE_* в raymarch_edges.slang).
    fn word(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::NoExactShadows => 1,
            Self::NoSubRays => 2,
            Self::NoShading => 3,
            Self::Empty => 4,
        }
    }
}

impl SpaceScale {
    /// Все варианты для панели.
    pub const ALL: [Self; 3] = [Self::Full, Self::ThreeQuarters, Self::Half];

    /// Название для панели и лога.
    pub fn title(self) -> &'static str {
        match self {
            Self::Full => "100 %",
            Self::ThreeQuarters => "75 %",
            Self::Half => "50 %",
        }
    }

    /// Разрешение по умолчанию для видеокарты этого типа. Встроенная Radeon на полном
    /// разрешении рисует сцену «3D» за 43 мс (23 кадра, замер 2026-11-07), а лучей и
    /// теней на половине вчетверо меньше.
    pub fn for_adapter(kind: AdapterKind) -> Self {
        match kind {
            AdapterKind::Integrated => Self::Half,
            _ => Self::Full,
        }
    }

    /// Размер картинок сцены «3D» для кадра размера `extent` (не меньше 1×1).
    pub fn apply(self, extent: vk::Extent2D) -> vk::Extent2D {
        let (num, den) = match self {
            Self::Full => return extent,
            Self::ThreeQuarters => (3, 4),
            Self::Half => (1, 2),
        };
        vk::Extent2D {
            width: (extent.width * num).div_ceil(den).max(1),
            height: (extent.height * num).div_ceil(den).max(1),
        }
    }
}

/// Данные одного спрайта. Раскладка совпадает со структурой `Sprite` в `sprite.vert` (std430).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sprite {
    pub pos: [f32; 2],
    pub size: [f32; 2],
    pub tint: [f32; 4],
    pub rotation: f32,
    pub texture: u32,
    pub sampler: u32,
    pub pad: u32,
}

const SPRITE_SIZE: usize = std::mem::size_of::<Sprite>();
/// Формат картинок слоёв векторов: линейный цвет с прозрачностью и запасом точности.
pub(crate) const LAYER_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
/// Формат кадра сцены, если видеокарта его умеет: линейный цвет с запасом яркости (HDR),
/// но без прозрачности и вдвое компактнее [`LAYER_FORMAT`] (4 байта на точку вместо 8).
/// Кадр сцены очищается, рисуется и сводится из MSAA каждый кадр во весь экран, и на
/// встроенной видеокарте с общей памятью это главная постоянная цена кадра (узкое место
/// 40 в `docs/vector-bottlenecks.md`). Прозрачность кадру сцены не нужна: слои с
/// прозрачностью рисуются в свои картинки.
const COMPACT_SCENE_FORMAT: vk::Format = vk::Format::B10G11R11_UFLOAT_PACK32;
const MAX_SPRITES: usize = 64;
/// Размеры клеток шахматки по очереди, в пикселях текстуры.
const CHECKER_CELLS: [u32; 3] = [16, 32, 8];
/// Маленькие круги вокруг треугольника.
const ORBITERS: usize = 12;

impl Sprite {
    fn to_bytes(self) -> [u8; SPRITE_SIZE] {
        let mut out = [0u8; SPRITE_SIZE];
        let words: [u32; 12] = [
            self.pos[0].to_bits(),
            self.pos[1].to_bits(),
            self.size[0].to_bits(),
            self.size[1].to_bits(),
            self.tint[0].to_bits(),
            self.tint[1].to_bits(),
            self.tint[2].to_bits(),
            self.tint[3].to_bits(),
            self.rotation.to_bits(),
            self.texture,
            self.sampler,
            self.pad,
        ];
        for (i, w) in words.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_ne_bytes());
        }
        out
    }
}

/// Сетки из форм сцены на видеокарте (8.20б).
struct ShapeBuffer {
    id: BufferId,
    /// У каждой сетки: первый номер и число номеров вершин в буфере.
    ranges: Vec<(u32, u32)>,
    /// Шар каждой сетки в её координатах (середина, радиус): отсев мест по взгляду.
    bounds: Vec<(glam::Vec3, f32)>,
    /// Для каких сеток собран (`Demo::space_meshes_generation`).
    source: u64,
}

/// Всё, что проходам кадра нужно знать о сцене. Готовится до сборки графа.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameData {
    scene: DemoScene,
    msaa: Msaa,
    perceptual_edges: bool,
    vector: Option<VectorData>,
    sprites_address: vk::DeviceAddress,
    sprite_count: u32,
    /// Сцена «3D» (7.2): объекты, материалы и программы форм в буфере кадра.
    space_address: vk::DeviceAddress,
    /// Вершин полигональных моделей сцены «3D» (7.6ж; 0 — моделей нет, проход
    /// «полигоны 3D» не нужен).
    space_vertices: u32,
    /// В кадре есть полигоны с текстурой цвета (8.14б2): «полигоны 3D» пишут ещё
    /// картинку «цвет полигонов 3D», освещение умножает на неё цвет материала.
    space_textured: bool,
    /// Есть ли в кадре сетки из форм (8.20б): проход «полигоны 3D» нужен и без моделей.
    space_shapes: bool,
    /// Карт теней ламп от треугольников (7.9б; 0 — тени ламп только по формам SDF).
    space_shadow_maps: u32,
    /// Карт теней солнца по сеткам из форм (8.20в): квадраты сразу после карт ламп.
    space_sun_maps: u32,
    /// Кэш солнца (опыт Р2): печь этого кадра и готова ли карта; `None` — кэша нет.
    space_sun: Option<crate::sun_cache::SunFrame>,
    /// Тени из прошлого кадра (опыт Р3); `None` — опыт выключен.
    space_reuse: Option<crate::shadow_reuse::ReuseFrame>,
    /// Замер фильтра на тензорных ядрах (опыт Р4); `None` — выключен.
    space_bench: Option<crate::tensor_bench::BenchFrame>,
    /// Опыт 7.6м: лучи вычислительным шейдером, он пишет буфер геометрии прямо в
    /// картинку. `false` — пиксельным шейдером.
    space_compute: bool,
    /// Проход «отражения 3D» (Л1): в кадре есть блестящие материалы и флажок включён.
    space_reflect: bool,
    /// Размытие отражений (Л2): в кадре есть блестящие шероховатые материалы.
    space_rough: bool,
    /// Эталон 3D (путь ReSTIR, шаг 1): кадр — трассировка путей с накоплением.
    space_path: Option<crate::path_ref::PathFrame>,
    /// Сглаживание краёв форм (7.6о): список пикселей краёв (адрес и сам буфер) и буфер
    /// для чтения его счётчика процессором (7.18б). `None` — выключено.
    space_edges: Option<(vk::DeviceAddress, vk::Buffer, vk::Buffer)>,
    /// Счётчики лучей (7.18д2): конвейеры со счётчиками, буфер, куда они складывают, и
    /// буфер для процессора. `None` — кадр не считает.
    space_counters: Option<(CountedPipelines, vk::Buffer, vk::Buffer)>,
    /// Тени через RT-ядра (опыт Р1): ячейка кадра в полёте, адрес коробок в буфере
    /// сцены и их число на уровень. `None` — тени по сетке отсева.
    space_ray: Option<(usize, vk::DeviceAddress, u32)>,
    /// Запечённое поле расстояний (7.10б): что пересчитать в проходе «поле». `None` —
    /// поле выключено.
    space_field: Option<crate::field::FieldFrame>,
    /// Источники света сцены «лампы и тени» в буфере кадра (адрес и сколько их).
    lights_address: vk::DeviceAddress,
    light_count: u32,
    /// Объекты из SDF (4.5): записи объектов и их частей.
    objects_address: vk::DeviceAddress,
    blobs_address: vk::DeviceAddress,
    object_count: u32,
    /// Общий тусклый свет (линейный цвет) и фон «лаборатории» (каменная стена и пол).
    ambient: [f32; 3],
    lab_backdrop: bool,
    time: f32,
    aspect: f32,
    extent: vk::Extent2D,
    /// Размер картинок сцены «3D» (7.14): `extent` или меньше (см. [`SpaceScale`]).
    space_extent: vk::Extent2D,
    /// Камера объёма этого кадра: сцены «3D» или 2.5D-вида уровня (7.9).
    space_camera: reyvec_sdf::Camera3D,
}

/// Загрузка кусков поля уровня в кадре (7.18г): буфер-источник и области копий по
/// картинкам (значения, номера материалов).
struct LevelPatch {
    src: vk::Buffer,
    images: Vec<(vk::Image, Vec<vk::BufferImageCopy>)>,
}

/// Проход «2.5D-вид уровня» (Д.4б): уровень из файла объёмом.
pub(crate) struct Level25dPass {
    /// 2.5D-вид уровня из файла (7.9): та же игра, нарисованная объёмом.
    level_view: bool,
    /// Облёт 2.5D-вида: влево-вправо и вверх-вниз от обычного вида, градусы.
    level_orbit: [f32; 2],
    /// Как рисуется 2.5D-вид: формами SDF или треугольниками (7.9б).
    level_render: crate::level3d::LevelRender,
    level: crate::level3d::Level3d,
    /// Картинки полей уровня (7.18в) по номеру запроса: значения и номера материалов.
    /// Остаются только у готового поля, остальные удаляются (отложенно).
    level_field_textures: Vec<(u64, [TextureId; 2])>,
    /// Куски поля уровня, перепечённые в этом кадре (7.18г): буфер-источник (удаляется,
    /// когда видеокарта закончит кадр) и области копий в обе картинки поля.
    level_patch: Option<LevelPatch>,
    /// Принят другой уровень, а кадры ещё рисуют прежний (поток логики берёт новый мир на
    /// следующем шаге): поле сбрасывается на первом снимке нового мира, а не печёт прежний.
    /// Здесь — номер прежнего мира.
    level_clear_from: Option<u64>,
    /// Правка снимка мира перед 2.5D-видом (тесты перепекания поля 7.18г).
    #[cfg(test)]
    level_edit: Option<fn(&mut reyvec_frame::Scene)>,
    /// Поле уровня считается до перебора объектов (7.18д3); `false` — как раньше, в общем
    /// переборе (только для сравнения в тестах).
    level_field_apart: bool,
}

/// Проход «частицы» (Д.4б): частицы сцены из файла и фонтан.
pub(crate) struct ParticlesPass {
    /// Частицы (6.6): кольцо на видеокарте, расчёт и рисование, шаги расчёта этого кадра.
    particles: crate::particles::ParticleSystem,
    particle_update: vk::Pipeline,
    particle_draw: vk::Pipeline,
    /// Светящиеся частицы (искры) поверх освещённого кадра, в проходе «вывод».
    particle_glow: vk::Pipeline,
    particle_steps: Vec<crate::particles::ParticleFrame>,
    /// Препятствий для частиц у экрана в последнем кадре и сколько не влезло (9.5).
    particle_obstacles: (u32, u32),
    /// Новые частицы по шагам логики, пока мир шагает по сценарию без окна.
    particle_queue: Vec<(f64, f32, Vec<crate::particles::Particle>)>,
    /// Фонтан для замера скорости частиц (около 100 000 живых).
    fountain: bool,
    /// Время прошлого кадра с частицами (в окне шаг расчёта — время между кадрами).
    particle_time: Option<f64>,
}

/// Проход «свет 2D» (Д.4б): поле расстояний, лампы, тени, свечение.
pub(crate) struct Light2dPass {
    /// Поле расстояний сцены «свет» (4.2): маска теней и проходы jump flooding.
    field: FieldPipelines,
    /// Линии фона сцены «свет» по полю из картинки (jump flooding), а не точному.
    light_field: bool,
    /// Во сколько раз поле расстояний меньше кадра по каждой стороне (по видеокарте).
    field_downscale: u32,
    /// Свет сцены «лампы и тени» (4.3): проход «свет» и источники каждого кадра.
    light: vk::Pipeline,
    light_buffers: Vec<BufferId>,
    /// Объекты из SDF (4.5): в кадр сцены и в маску теней; буферы объектов и частей.
    object: vk::Pipeline,
    object_mask: vk::Pipeline,
    object_buffers: Vec<BufferId>,
    /// Свечение ярких мест (4.4): шаги вниз и вверх по цепочке уменьшенных картинок.
    bloom_down: vk::Pipeline,
    bloom_up: vk::Pipeline,
    /// Свечение и мягкий переход к белому в сцене «лампы и тени».
    glow: bool,
    /// Лёгкий шум при выводе против полос на плавных переходах.
    dither: bool,
}

/// Проход «вектор 2D» (Д.4б): векторные фигуры, заливка, камера векторных сцен.
pub(crate) struct Vector2dPass {
    vector: VectorRenderer,
    vector_demo: VectorDemo,
    /// Время процессора на подготовку векторного кадра, мс (сглаженное).
    vector_cpu: VectorCpu,
    /// Векторных фигур и блоков текста в последнем кадре и сколько из них нарисовано
    /// (остальные за краем экрана).
    vector_items: usize,
    vector_drawn: usize,
    /// Сводить MSAA «как в редакторах» (в цвете экрана), а не в линейном цвете.
    perceptual_edges: bool,
    /// Формат трафарета прохода сцены (нужен заливке через трафарет).
    stencil_format: vk::Format,
    /// Камера векторных сцен (сдвиг и приближение). Лупа — одно её положение.
    camera: reyvec_vector::Camera2D,
}

/// Простые сцены песочницы (Д.4б): треугольник, SDF-фигуры, спрайты.
pub(crate) struct BasicScenes {
    triangle: vk::Pipeline,
    /// Сцена «свет»: SDF-фигуры одним треугольником на весь экран (`sdf_demo.slang`).
    sdf: vk::Pipeline,
    sprites: vk::Pipeline,
    checker: TextureId,
    /// Какой вариант шахматки сейчас загружен (меняется каждые 2 секунды).
    checker_phase: u32,
    disk: TextureId,
    /// Белая точка 1×1: из неё рисуются одноцветные прямоугольники (рамка ошибки шейдера).
    white: TextureId,
    /// Свой буфер спрайтов на каждый кадр в работе: пока видеокарта читает один,
    /// процессор пишет в другой.
    instance_buffers: Vec<BufferId>,
}

/// Проход «3D» (Д.4б): лучи, треугольники, края, тени, отражения, эталон путей и всё, что к ним.
pub(crate) struct Space3dPass {
    /// Сцена «3D» (7.3): шагание лучей в буфер геометрии (`raymarch.slang`)…
    space_march: vk::Pipeline,
    /// Полигональные модели сцены «3D» (7.6ж, `mesh3d.slang`) в свой буфер геометрии.
    space_mesh: vk::Pipeline,
    /// …то же с образцами MSAA 2× и 4× (7.18е2): ровные края призм; null — не умеет.
    space_mesh_ms: [vk::Pipeline; 2],
    /// Полигоны с цветом текстур (8.14б2, `mesh3d_color.slang`): без MSAA, 2× и 4×.
    space_mesh_color: [vk::Pipeline; 3],
    /// Текстуры моделей сцены «3D» (8.14б2): картинка сцены и её номер в общем списке
    /// (None — не загрузилась, материал рисуется своим цветом).
    space_textures: Vec<(
        std::sync::Arc<reyvec_sdf::model3d::ModelTexture>,
        Option<TextureId>,
    )>,
    /// Картинки экранов интерфейса в мире (И.7): имя экрана и номер картинки в общем
    /// списке текстур. Их получают материалы экранов сцены вместо заглушки.
    world_screens: Vec<(String, u32)>,
    /// Момент, в котором сцена «3D» нарисована в последний раз (для мыши по экранам в
    /// мире, И.7б). `None` — последний кадр был не сценой из файла «3D».
    space_time: Option<f32>,
    /// Насколько достано то, что в руке, и поднесено к лицу (И.7г), от 0 до 1.
    space_hand: [f32; 2],
    /// Считать ли значки над моделями сцены «3D» (И.9б) и они сами в последнем кадре.
    space_marks_on: bool,
    space_marks: Vec<SpaceMark>,
    /// Номер кадра для значков: стены проверяются у четверти значков за кадр.
    space_mark_turn: usize,
    /// Кирпичи поля моделей сцены «3D» (8.15): кирпич сцены и его картинка (None — не
    /// загрузилась, модель без тени).
    space_bricks: Vec<(reyvec_sdf::brick3d::BrickRef, Option<TextureId>)>,
    /// Тени моделей от плоскостей граней, как до 8.15 (для сравнения с кирпичами).
    space_plane_shadows: bool,
    /// Сколько образцов видеокарта умеет для картинки полигонов (2× и 4×, только при
    /// стандартных точках образцов).
    mesh_counts: vk::SampleCountFlags,
    /// Карты теней ламп от треугольников (7.9б, `mesh_shadow.slang`).
    space_mesh_shadow: vk::Pipeline,
    space_cone: vk::Pipeline,
    /// …тени и затенение в углах по нему (7.4, `raymarch_shadow.slang`)…
    space_shadow: vk::Pipeline,
    /// То же через RT-ядра (опыт Р1, `raymarch_shadow_rt.slang`); null — видеокарта не
    /// умеет ray query.
    space_shadow_rt: vk::Pipeline,
    /// Деревья коробок предметов для RT-ядер (опыт Р1); `None` — видеокарта не умеет.
    ray_boxes: Option<crate::rt::RayBoxes>,
    /// Флажок «Тени через RT-ядра (опыт)» на панели (по умолчанию выключен).
    space_rt: bool,
    /// Кэш солнца (опыт Р2, `sun_bake.slang`): карта тени солнца от неподвижного.
    sun_cache: crate::sun_cache::SunCache,
    space_sun_bake: vk::Pipeline,
    /// Запас карты кэша солнца (`sun_envelope.slang`).
    space_sun_envelope: vk::Pipeline,
    /// Тени из прошлого кадра, пока камера стоит (опыт Р3).
    shadow_reuse: crate::shadow_reuse::ShadowReuse,
    /// Замер фильтра на тензорных ядрах (опыт Р4) и его конвейеры (`filter_plain.slang`,
    /// `filter_tensor.slang`; второй — null, если тензорных ядер нет).
    tensor_bench: crate::tensor_bench::TensorBench,
    bench_plain: vk::Pipeline,
    bench_tensor: vk::Pipeline,
    /// Опыт 7.6м: те же лучи вычислительным шейдером (`cs_main` в `raymarch.slang`),
    /// если в файле сцены нет `compute: false` и видеокарта умеет писать в картинки через
    /// общий список (иначе конвейера нет, null).
    space_march_compute: vk::Pipeline,
    /// Шли ли лучи последнего кадра «3D» вычислительным шейдером.
    space_compute_running: bool,
    /// Сглаживание краёв форм сцены «3D» (7.6о): поиск краёв и лучи внутри их пикселей
    /// (`raymarch_edge_find.slang`, `raymarch_edges.slang`). Null — видеокарта не умеет
    /// писать в картинки через общий список.
    space_edge_find: vk::Pipeline,
    space_edges: vk::Pipeline,
    /// Точные тени ненадёжных пикселей края (8.22, 8.25): какие доли нужны
    /// (`raymarch_edge_shadows.slang`) и лучи по списку работ
    /// (`raymarch_edge_shadow_rays.slang`).
    space_edge_shadows: vk::Pipeline,
    space_edge_shadow_rays: vk::Pipeline,
    /// Список пикселей краёв, свой у каждого кадра в полёте (буфер и его размер).
    space_edge_lists: Vec<Option<(BufferId, u64)>>,
    /// Начало списка краёв (16 байт, в том числе число пикселей), скопированное для
    /// процессора; свой у каждого кадра в полёте (7.18б).
    space_edge_counts: Vec<Option<BufferId>>,
    /// Включено ли сглаживание краёв (настройка, X).
    space_smooth: bool,
    /// Сглаживание 3D по готовой картинке вместо лучей краёв (8.12а, для слабых видеокарт;
    /// действует, только если сглаживание включено).
    post_aa: bool,
    /// Шейдер этого сглаживания (raymarch_post_aa.slang) в картинку «цвет 3D».
    space_post_aa: vk::Pipeline,
    /// Отражения у блестящих материалов (Л1, флажок «Отражения 3D»).
    reflections: bool,
    /// Их проход (raymarch_reflect.slang); null — нет записи в картинки.
    space_reflect: vk::Pipeline,
    /// Размытые отражения шероховатых материалов (Л2, флажок «Размытые отражения 3D»).
    glossy: bool,
    /// Их размытие (raymarch_reflect_blur.slang).
    space_reflect_blur: vk::Pipeline,
    /// Эталон 3D: трассировка путей с накоплением (флажок «Эталон 3D»).
    path_ref: crate::path_ref::PathRef,
    /// Его проход (raymarch_path.slang).
    space_path: vk::Pipeline,
    /// Кандидаты ReSTIR DI режима «качество» (raymarch_restir.slang).
    space_restir: vk::Pipeline,
    /// Шумодав режима «качество» (raymarch_denoise.slang).
    space_denoise: vk::Pipeline,
    /// Счётчики лучей 3D включены (флажок на панели, 7.18д2).
    space_counters_on: bool,
    /// Длинный шаг в пустоте (7.18д4, флажок на панели).
    space_free: bool,
    /// Сетка отсева по плотным коробкам (8.8а, флажок на панели).
    space_boxes: bool,
    /// Шаг луча отсеивает предметы и по коробке (М.1в).
    space_object_boxes: bool,
    /// Готовое из прошлых кадров для упаковки сцены «3D» (8.8б).
    space_pack_cache: crate::space::PackCache,
    /// Замер «краёв 3D» по частям (8.1).
    edge_probe: EdgeProbe,
    /// Складки без доп. лучей в «краях 3D» (8.2; `false` — как до 8.2, для сравнения).
    edge_creases: bool,
    /// Точные тени краёв только у границы тени (8.2б; `false` — как до 8.2б).
    edge_shadow_reuse: bool,
    /// Края: два луча вместо четырёх там, где пиксель накрывает больше
    /// этого числа метров (8.11б, опыт; 0 — выключено, как по умолчанию; во включённом
    /// виде — [`EDGE_FAR_METERS`]).
    edge_far: f32,
    /// Нормаль всегда по всей сцене (7.18д5; только для сравнения в тестах).
    #[cfg(test)]
    full_normal: bool,
    /// Без карт теней ламп в режиме треугольников (7.18е; только для тестов).
    #[cfg(test)]
    no_shadow_maps: bool,
    /// Ближняя проба затенения в углах по формам и в режиме «треугольники» (для сравнения).
    #[cfg(test)]
    exact_near_ao: bool,
    /// Картинка полигонов без образцов MSAA (7.18е2; только для тестов).
    #[cfg(test)]
    no_mesh_msaa: bool,
    /// Без прямого вывода «3D» в окно (7.20а; только для тестов): через кадр сцены.
    #[cfg(test)]
    no_direct: bool,
    /// Конвейеры со счётчиками; `None` — ещё не собраны.
    space_counted: Option<CountedPipelines>,
    /// Буфер счётчиков и его копия для процессора, свои у каждого кадра в полёте.
    space_counter_buffers: Vec<Option<(BufferId, BufferId)>>,
    /// Считал ли последний кадр ячейки (иначе в её копии — старые числа).
    space_counted_slots: Vec<bool>,
    /// Выдавливание через поле слоя (опыт 7.18б): подменять ли в сцене «3D» выдавленные
    /// фигуры верхнего уровня примитивом «поле слоя».
    space_extrude_field: bool,
    /// Поля слоя опытных фигур по контуру и шагу сетки профиля: картинка и само поле.
    field_textures:
        std::collections::HashMap<(String, u32), (TextureId, reyvec_sdf::shape3d::FieldRef)>,
    /// Сбросить поля слоя при следующей подготовке кадра (сменился файл сцены).
    field_textures_stale: bool,
    /// Сетки форм сцены «3D» из файла (8.20а, режим «треугольники»): строятся в фоне
    /// после чтения файла; пока только считаются и пишутся в журнал.
    space_meshes: Option<reyvec_sdf::shape_mesh::SceneMeshes>,
    space_meshes_job: Option<std::thread::JoinHandle<reyvec_sdf::shape_mesh::SceneMeshes>>,
    /// Сцена сменилась, а сетки для неё не строились: построятся при режиме «треугольники».
    space_meshes_stale: bool,
    /// Режим «треугольники» для 3D (8.20б, флажок на панели): формы с сетками рисует
    /// проход «полигоны 3D», лучи глаза их не видят (тени — по формам).
    space_triangles: bool,
    /// Номер последних построенных сеток: буфер на видеокарте знает, для каких он.
    space_meshes_generation: u64,
    /// Буфер сеток из форм на видеокарте (`space::shape_mesh_words`) для `space_meshes`.
    shape_buffer: Option<ShapeBuffer>,
    /// Вызовы рисования сеток этого кадра: первый номер, число номеров, мест, первое
    /// место (+1: место 0 — модели).
    shape_draws: Vec<[u32; 4]>,
    /// Те же вызовы для карты теней солнца (8.20в): места, видимые солнцу.
    sun_draws: Vec<Vec<[u32; 4]>>,
    /// Те же вызовы для карт ламп сцены «3D» (8.20в2), по лампе.
    lamp_draws: Vec<Vec<[u32; 4]>>,
    /// Сколько фигур последнего кадра сцены «3D» нарисовано через поле слоя и сколько
    /// выдавленных фигур верхнего уровня в кадре было.
    field_shapes: (usize, usize),
    /// Запечённое поле расстояний (7.10б) и его проход «поле» (`field_bake.slang`).
    space_field: crate::field::SpaceField,
    space_field_bake: vk::Pipeline,
    /// …и его освещение в проходе «сцена» (`raymarch_shade.slang`).
    space_shade: vk::Pipeline,
    /// Разрешение сцены «3D» (7.14). Если меньше полного, освещение идёт своим проходом
    /// в картинку [`SPACE_COLOR_FORMAT`] (`space_shade_small`), а «сцена» растягивает её
    /// на весь кадр (`raymarch_upscale.slang`).
    space_scale: SpaceScale,
    space_shade_small: vk::Pipeline,
    space_upscale: vk::Pipeline,
    /// Тот же шейдер растяжения, но прямо в окно (формат окна, без MSAA): кадр, где нет
    /// ничего, кроме «3D» (7.20а, [`DemoRenderer::direct_space`]).
    space_present: vk::Pipeline,
    /// Освещение «3D» прямо в окно при разрешении 3D 100 % (7.20а): тот же шейдер, что у
    /// `space_shade`, формат окна, без MSAA.
    space_shade_present: vk::Pipeline,
    /// Камера сцены «3D».
    space_camera: reyvec_sdf::Camera3D,
    /// Отсев по взгляду в последнем кадре сцены «3D» (7.6к).
    space_view: reyvec_space::view3d::ViewCullStats,
    /// Сетка отсева последнего кадра сцены «3D» (`None` — сетки не было).
    space_grid: Option<crate::space::GridStats>,
    /// Был ли в последнем кадре сцены «3D» отсев по взгляду (у уровня — всегда).
    space_view_culled: bool,
    /// Была ли в последнем кадре сцены «3D» сетка отсева (у уровня — всегда).
    space_culled: bool,
    /// Счётчики последнего кадра сцены «3D» или 2.5D-вида (7.18б); `None` — кадр был
    /// не объёмный.
    space_stats: Option<SpaceStats>,
    /// Сцена «3D» (7.2): список слов сцены на каждый кадр в работе.
    space_buffers: Vec<BufferId>,
    /// Сцена «3D» из файла (7.5): последняя, что прочиталась без ошибок, и ошибка
    /// последнего сохранения файла (если была).
    space: reyvec_space::SpaceScene,
}

pub(crate) struct Demo {
    blob_buffers: Vec<BufferId>,
    /// Докуда частицы прочитали события игры (у звука свой счёт в программе, Д.6).
    event_cursor: reyvec_frame::EventCursor,
    /// Копирует кадр сцены в окно; зависит от формата окна.
    present: vk::Pipeline,
    /// Сводит картинку MSAA в обычный кадр сцены.
    resolve: vk::Pipeline,
    /// Формат картинки, в которую выводится кадр (окно или картинка теста).
    format: vk::Format,
    /// Копирования новых фигур на видеокарту в начале этого кадра.
    uploads: Uploads,
    /// Сглаживание, под которое собраны конвейеры сцены.
    msaa: Msaa,
    /// Какие числа точек на пиксель видеокарта умеет для кадра сцены.
    msaa_counts: vk::SampleCountFlags,
    /// Формат кадра сцены: компактный ([`COMPACT_SCENE_FORMAT`]) или [`LAYER_FORMAT`].
    scene_format: vk::Format,
    /// Видеокарта умеет компактный кадр сцены ([`pick_scene_format`]).
    compact_supported: bool,
    /// Игра сцены «из файла» (5.1, Д.3а): файл, мир, поток логики, последний снимок.
    /// Последний снимок 2D-мира (Д.3в): игрой владеет хозяин, кадр берёт снимок у неё.
    scene: std::sync::Arc<reyvec_frame::Scene>,
    /// Идёт сценарий без окна: частицы шагают по шагам логики.
    playing: bool,
    /// Отсечение света и объектов в прошлом кадре (5.5в).
    cull: crate::CullStats,
    /// Загрузка в фоне (5.4): файл сцены, уровни детализации, проверочная картина.
    loading: crate::demo_load::DemoLoading,
    /// Камера идёт за персонажем игрока (6.1). Мышь выключает, R включает снова.
    follow: bool,
    /// Время прошлого кадра, когда камера шла за персонажем.
    follow_time: Option<f32>,
    /// Сдвиг камеры от тряски в этом кадре (6.5): перед следующим кадром снимается.
    shake_offset: [f64; 2],
    /// Проход «2.5D-вид уровня» (Д.4б): уровень из файла объёмом.
    level25d: Level25dPass,
    /// Проход «частицы» (Д.4б): частицы сцены из файла и фонтан.
    particles2d: ParticlesPass,
    /// Проход «свет 2D» (Д.4б): поле расстояний, лампы, тени, свечение.
    light2d: Light2dPass,
    /// Проход «вектор 2D» (Д.4б): векторные фигуры, заливка, камера векторных сцен.
    vector2d: Vector2dPass,
    /// Простые сцены песочницы (Д.4б): треугольник, SDF-фигуры, спрайты.
    basic: BasicScenes,
    /// Проход «3D» (Д.4б): лучи, треугольники, края, тени, отражения, эталон путей и всё, что к ним.
    space3d: Space3dPass,
}

/// Персонаж игрока для панели (6.1, 6.3).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerStats {
    pub view: reyvec_frame::PlayerView,
    /// Сколько нажатие в среднем ждёт шага логики, мс.
    pub input_ms: Option<f64>,
    /// Сколько от нажатия до кадра, в котором уже виден ответ (до отправки кадра
    /// видеокарте; ещё до одного кадра добавляет очередь показа с VSync), мс.
    pub frame_ms: Option<f64>,
}

/// Рамка камеры за персонажем (в высотах экрана от середины, экран от -1 до 1): по
/// бокам, снизу и сверху. Персонаж обычно ниже середины: впереди видно больше.
const FOLLOW_X: f64 = 0.3;
/// Облёт 2.5D-вида (7.9): влево-вправо до этого угла, вниз до вида прямо сбоку, вверх
/// почти до вида сверху (к обычным 12° сверху).
const LEVEL_ORBIT_YAW: f32 = 75.0;
const LEVEL_ORBIT_DOWN: f32 = 12.0;
const LEVEL_ORBIT_UP: f32 = 63.0;
const FOLLOW_BELOW: f64 = 0.75;
const FOLLOW_ABOVE: f64 = 0.3;
/// Как быстро камера догоняет (за 0,1 с проходит 63% пути).
const FOLLOW_RATE: f64 = 10.0;

/// Во сколько раз увеличивает лупа векторной сцены.
pub(crate) const ZOOM: f64 = 8.0;
/// Точка сцены, которая под лупой оказывается в центре окна: край левой половинки сердца.
const ZOOM_CENTER: (f64, f64) = (0.95, 0.6);

/// Камера в положении лупы.
fn lens() -> reyvec_vector::Camera2D {
    reyvec_vector::Camera2D::new(ZOOM_CENTER, ZOOM)
}

mod flat;
mod level;
mod light_passes;
mod space;
mod space_passes;

impl Demo {
    pub fn new(
        ctx: &GpuContext,
        res: &mut GpuResources,
        shaders: &ShaderLibrary,
        format: vk::Format,
        frames_in_flight: usize,
        files: &UserFiles,
    ) -> Result<Self, GpuError> {
        let checker = res.create_texture_rgba8(
            ctx,
            128,
            128,
            &checker_pixels(128, CHECKER_CELLS[0]),
            true,
            "шахматка",
        )?;
        let disk = res.create_texture_rgba8(ctx, 128, 128, &disk_pixels(128), true, "круг")?;
        let white = res.create_texture_rgba8(ctx, 1, 1, &[255; 4], true, "белый")?;
        let mut instance_buffers = Vec::new();
        for i in 0..frames_in_flight {
            instance_buffers.push(res.create_buffer(
                ctx,
                (MAX_SPRITES * SPRITE_SIZE) as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::CpuToGpu,
                &format!("спрайты кадра {i}"),
            )?);
        }
        let particles = crate::particles::ParticleSystem::new(ctx, res, frames_in_flight)?;
        let mut light_buffers = Vec::new();
        for i in 0..frames_in_flight {
            light_buffers.push(res.create_buffer(
                ctx,
                (MAX_LIGHTS * LIGHT_SIZE) as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::CpuToGpu,
                &format!("свет кадра {i}"),
            )?);
        }
        let mut space_buffers = Vec::new();
        for i in 0..frames_in_flight {
            // С RT-ядрами (опыт Р1) деревья коробок строятся прямо из слов сцены.
            let rt_input = if ctx.ray_query {
                vk::BufferUsageFlags::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR
            } else {
                vk::BufferUsageFlags::empty()
            };
            space_buffers.push(res.create_buffer(
                ctx,
                (crate::space::MAX_WORDS * 4) as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER | rt_input,
                BufferMemory::CpuToGpu,
                &format!("сцена 3D кадра {i}"),
            )?);
        }
        let mut object_buffers = Vec::new();
        let mut blob_buffers = Vec::new();
        for i in 0..frames_in_flight {
            object_buffers.push(res.create_buffer(
                ctx,
                (MAX_OBJECTS * OBJECT_SIZE) as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::CpuToGpu,
                &format!("SDF-объекты кадра {i}"),
            )?);
            blob_buffers.push(res.create_buffer(
                ctx,
                (MAX_BLOBS * BLOB_SIZE) as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER,
                BufferMemory::CpuToGpu,
                &format!("части SDF-объектов кадра {i}"),
            )?);
        }
        let vector_demo = VectorDemo::new(files);
        let stencil_format = pick_stencil_format(ctx)?;
        // SAFETY: physical получен из этого экземпляра.
        let limits = unsafe {
            ctx.instance()
                .get_physical_device_properties(ctx.physical)
                .limits
        };
        // Картинку MSAA и рисуют, и читают в шейдере сведения; трафарет того же размера.
        let msaa_counts = limits.framebuffer_color_sample_counts
            & limits.sampled_image_color_sample_counts
            & limits.framebuffer_stencil_sample_counts;
        let scene_format = pick_scene_format(ctx, msaa_counts);
        tracing::info!("Формат кадра сцены: {scene_format:?}");
        let mesh_counts = pick_mesh_counts(ctx, &limits);
        tracing::info!("Образцы картинки полигонов 3D: {mesh_counts:?}");
        tracing::info!(
            "Поле расстояний света: в {} раза меньше кадра по каждой стороне",
            field_downscale_for(ctx.adapter.kind)
        );
        let mut vector = VectorRenderer::new(
            ctx,
            res,
            shaders,
            frames_in_flight,
            stencil_format,
            scene_format,
        )?;
        if let Err(e) = vector
            .upload(ctx, res, &vector_demo.library)
            .and_then(|()| vector.upload_text(ctx, res, &vector_demo.text))
        {
            vector.destroy(ctx);
            return Err(e);
        }
        let mut demo = Self {
            scene: std::sync::Arc::default(),
            playing: false,
            cull: crate::CullStats::default(),
            loading: crate::demo_load::DemoLoading::default(),
            follow: true,
            follow_time: None,
            shake_offset: [0.0, 0.0],
            blob_buffers,
            event_cursor: Default::default(),
            present: vk::Pipeline::null(),
            resolve: vk::Pipeline::null(),
            format: vk::Format::UNDEFINED,
            uploads: Uploads::default(),
            msaa: Msaa::Off,
            msaa_counts,
            scene_format,
            compact_supported: scene_format == COMPACT_SCENE_FORMAT,
            level25d: Level25dPass {
                level_view: false,
                level_orbit: [0.0, 0.0],
                level_render: crate::level3d::LevelRender::for_adapter(ctx.adapter.kind),
                level: {
                    let mut level = crate::level3d::Level3d::default();
                    level.set_field_limit(limits.max_image_dimension2_d);
                    level
                },
                level_field_textures: Vec::new(),
                level_patch: None,
                level_clear_from: None,
                #[cfg(test)]
                level_edit: None,
                level_field_apart: true,
            },
            particles2d: ParticlesPass {
                particles,
                particle_update: vk::Pipeline::null(),
                particle_draw: vk::Pipeline::null(),
                particle_glow: vk::Pipeline::null(),
                particle_steps: Vec::new(),
                particle_obstacles: (0, 0),
                particle_queue: Vec::new(),
                fountain: false,
                particle_time: None,
            },
            light2d: Light2dPass {
                field: FieldPipelines::default(),
                light_field: false,
                field_downscale: field_downscale_for(ctx.adapter.kind),
                light: vk::Pipeline::null(),
                light_buffers,
                object: vk::Pipeline::null(),
                object_mask: vk::Pipeline::null(),
                object_buffers,
                bloom_down: vk::Pipeline::null(),
                bloom_up: vk::Pipeline::null(),
                glow: true,
                dither: true,
            },
            vector2d: Vector2dPass {
                vector,
                vector_demo,
                vector_cpu: VectorCpu::default(),
                vector_items: 0,
                vector_drawn: 0,
                perceptual_edges: false,
                stencil_format,
                camera: reyvec_vector::Camera2D::default(),
            },
            basic: BasicScenes {
                triangle: vk::Pipeline::null(),
                sdf: vk::Pipeline::null(),
                sprites: vk::Pipeline::null(),
                checker,
                checker_phase: 0,
                disk,
                white,
                instance_buffers,
            },
            space3d: Space3dPass {
                space_march: vk::Pipeline::null(),
                space_mesh: vk::Pipeline::null(),
                space_mesh_ms: [vk::Pipeline::null(); 2],
                space_mesh_color: [vk::Pipeline::null(); 3],
                space_textures: Vec::new(),
                world_screens: Vec::new(),
                space_time: None,
                space_hand: [0.0; 2],
                space_marks_on: false,
                space_marks: Vec::new(),
                space_mark_turn: 0,
                space_bricks: Vec::new(),
                space_plane_shadows: false,
                mesh_counts,
                space_mesh_shadow: vk::Pipeline::null(),
                space_cone: vk::Pipeline::null(),
                space_shadow: vk::Pipeline::null(),
                space_shadow_rt: vk::Pipeline::null(),
                ray_boxes: None,
                space_rt: false,
                sun_cache: crate::sun_cache::SunCache::new(),
                space_sun_bake: vk::Pipeline::null(),
                space_sun_envelope: vk::Pipeline::null(),
                shadow_reuse: crate::shadow_reuse::ShadowReuse::new(),
                tensor_bench: crate::tensor_bench::TensorBench::new(),
                bench_plain: vk::Pipeline::null(),
                bench_tensor: vk::Pipeline::null(),
                space_march_compute: vk::Pipeline::null(),
                space_compute_running: false,
                space_edge_find: vk::Pipeline::null(),
                space_edges: vk::Pipeline::null(),
                space_edge_shadows: vk::Pipeline::null(),
                space_edge_shadow_rays: vk::Pipeline::null(),
                space_edge_lists: vec![None; frames_in_flight],
                space_edge_counts: vec![None; frames_in_flight],
                space_smooth: true,
                post_aa: false,
                space_post_aa: vk::Pipeline::null(),
                reflections: true,
                space_reflect: vk::Pipeline::null(),
                glossy: true,
                space_reflect_blur: vk::Pipeline::null(),
                path_ref: crate::path_ref::PathRef::new(),
                space_path: vk::Pipeline::null(),
                space_restir: vk::Pipeline::null(),
                space_denoise: vk::Pipeline::null(),
                space_counters_on: false,
                space_free: true,
                space_boxes: true,
                space_object_boxes: true,
                space_pack_cache: Default::default(),
                edge_probe: EdgeProbe::Off,
                edge_creases: true,
                edge_shadow_reuse: true,
                edge_far: 0.0,
                #[cfg(test)]
                full_normal: false,
                #[cfg(test)]
                no_shadow_maps: false,
                #[cfg(test)]
                exact_near_ao: false,
                #[cfg(test)]
                no_mesh_msaa: false,
                #[cfg(test)]
                no_direct: false,
                space_counted: None,
                space_counter_buffers: vec![None; frames_in_flight],
                space_counted_slots: vec![false; frames_in_flight],
                space_extrude_field: false,
                field_textures: std::collections::HashMap::new(),
                field_textures_stale: false,
                space_meshes: None,
                space_meshes_job: None,
                space_meshes_stale: false,
                space_triangles: space_triangles_for_adapter(ctx.adapter.kind),
                space_meshes_generation: 0,
                shape_buffer: None,
                shape_draws: Vec::new(),
                sun_draws: Vec::new(),
                lamp_draws: Vec::new(),
                field_shapes: (0, 0),
                space_field: crate::field::SpaceField::new(
                    frames_in_flight,
                    reyvec_sdf::field3d::FIELD_SIZE,
                ),
                space_field_bake: vk::Pipeline::null(),
                space_shade: vk::Pipeline::null(),
                space_scale: SpaceScale::for_adapter(ctx.adapter.kind),
                space_shade_small: vk::Pipeline::null(),
                space_upscale: vk::Pipeline::null(),
                space_present: vk::Pipeline::null(),
                space_shade_present: vk::Pipeline::null(),
                space_camera: reyvec_sdf::Camera3D::default(),
                space_view: Default::default(),
                space_grid: None,
                space_view_culled: false,
                space_culled: true,
                space_stats: None,
                space_buffers,
                space: reyvec_space::SpaceScene::default(),
            },
        };
        // Если что-то не соберётся, Drop не нужен: destroy() убирает null-конвейеры спокойно.
        let built = (|| {
            demo.basic.triangle = build(
                ctx,
                res,
                shaders,
                "triangle",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.basic.sprites = build(
                ctx,
                res,
                shaders,
                "sprite",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.basic.sdf = build(
                ctx,
                res,
                shaders,
                "sdf_demo",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.space3d.space_shade = build(
                ctx,
                res,
                shaders,
                "raymarch_shade",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.space3d.space_shade_small = build(
                ctx,
                res,
                shaders,
                "raymarch_shade",
                SPACE_COLOR_FORMAT,
                Msaa::Off,
                None,
            )?;
            demo.space3d.space_post_aa = build(
                ctx,
                res,
                shaders,
                "raymarch_post_aa",
                SPACE_COLOR_FORMAT,
                Msaa::Off,
                None,
            )?;
            demo.space3d.space_upscale = build(
                ctx,
                res,
                shaders,
                "raymarch_upscale",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.space3d.space_march = build(
                ctx,
                res,
                shaders,
                "raymarch",
                GBUFFER_FORMAT,
                Msaa::Off,
                None,
            )?;
            demo.space3d.space_mesh = build(
                ctx,
                res,
                shaders,
                "mesh3d",
                MESH_FORMAT,
                Msaa::Off,
                Some(MESH_DEPTH_FORMAT),
            )?;
            for (slot, msaa) in [Msaa::X2, Msaa::X4].into_iter().enumerate() {
                if demo.space3d.mesh_counts.contains(msaa.samples()) {
                    demo.space3d.space_mesh_ms[slot] = build(
                        ctx,
                        res,
                        shaders,
                        "mesh3d",
                        MESH_FORMAT,
                        msaa,
                        Some(MESH_DEPTH_FORMAT),
                    )?;
                }
            }
            for (slot, msaa) in [Msaa::Off, Msaa::X2, Msaa::X4].into_iter().enumerate() {
                if msaa == Msaa::Off || demo.space3d.mesh_counts.contains(msaa.samples()) {
                    demo.space3d.space_mesh_color[slot] =
                        build_mesh_color(ctx, res, shaders, msaa)?;
                }
            }
            demo.space3d.space_mesh_shadow = build(
                ctx,
                res,
                shaders,
                "mesh_shadow",
                SHADOW_MAP_FORMAT,
                Msaa::Off,
                Some(MESH_DEPTH_FORMAT),
            )?;
            demo.space3d.space_cone = build(
                ctx,
                res,
                shaders,
                "raymarch_cone",
                CONE_FORMAT,
                Msaa::Off,
                None,
            )?;
            demo.space3d.space_shadow = build(
                ctx,
                res,
                shaders,
                "raymarch_shadow",
                SHADOW3D_FORMAT,
                Msaa::Off,
                None,
            )?;
            if ctx.ray_query {
                demo.space3d.space_shadow_rt = build(
                    ctx,
                    res,
                    shaders,
                    "raymarch_shadow_rt",
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                )?;
                demo.space3d.ray_boxes = crate::rt::RayBoxes::new(
                    ctx,
                    frames_in_flight,
                    reyvec_sdf::shape3d::MAX_OBJECTS as u32,
                )?;
            }
            demo.resolve = build(ctx, res, shaders, "resolve", scene_format, Msaa::Off, None)?;
            for name in FIELD_SHADERS {
                *demo.light2d.field.slot(name) =
                    build(ctx, res, shaders, name, field_format(name), Msaa::Off, None)?;
            }
            demo.light2d.light = build(ctx, res, shaders, "light", LIGHT_FORMAT, Msaa::Off, None)?;
            demo.light2d.object = build(
                ctx,
                res,
                shaders,
                "sdf_object",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.light2d.object_mask = build_object_mask(ctx, res, shaders)?;
            demo.particles2d.particle_draw = build(
                ctx,
                res,
                shaders,
                "particles",
                scene_format,
                Msaa::Off,
                Some(stencil_format),
            )?;
            demo.particles2d.particle_update = crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute("particles"),
            )?;
            demo.space3d.space_field_bake = crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute("field_bake"),
            )?;
            demo.space3d.space_sun_bake = crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute("sun_bake"),
            )?;
            demo.space3d.space_sun_envelope = crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute("sun_envelope"),
            )?;
            demo.space3d.bench_plain = crate::pipeline::compute_pipeline(
                &ctx.device,
                res.bindless.pipeline_layout,
                shaders.compute("filter_plain"),
            )?;
            // Тензорные ядра (опыт Р4): матрицы 16×16 у NVIDIA, 8×8 у lavapipe.
            let tensor_shader = match ctx.tensor {
                16 => Some("filter_tensor"),
                8 => Some("filter_tensor8"),
                _ => None,
            };
            if let Some(name) = tensor_shader {
                demo.space3d.bench_tensor = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    res.bindless.pipeline_layout,
                    shaders.compute(name),
                )?;
            }
            if res.bindless.storage_images {
                let layout = res.bindless.pipeline_layout;
                demo.space3d.space_march_compute = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch"),
                )?;
                demo.space3d.space_edge_find = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edge_find"),
                )?;
                demo.space3d.space_edges = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edges"),
                )?;
                demo.space3d.space_edge_shadows = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edge_shadows"),
                )?;
                demo.space3d.space_edge_shadow_rays = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_edge_shadow_rays"),
                )?;
                demo.space3d.space_reflect = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_reflect"),
                )?;
                demo.space3d.space_reflect_blur = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_reflect_blur"),
                )?;
                demo.space3d.space_path = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_path"),
                )?;
                demo.space3d.space_restir = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_restir"),
                )?;
                demo.space3d.space_denoise = crate::pipeline::compute_pipeline(
                    &ctx.device,
                    layout,
                    shaders.compute("raymarch_denoise"),
                )?;
            }
            demo.light2d.bloom_down = build(
                ctx,
                res,
                shaders,
                "bloom_down",
                BLOOM_FORMAT,
                Msaa::Off,
                None,
            )?;
            demo.light2d.bloom_up =
                build(ctx, res, shaders, "bloom_up", BLOOM_FORMAT, Msaa::Off, None)?;
            demo.set_format(ctx, res, shaders, format)
        })();
        match built {
            Ok(()) => Ok(demo),
            Err(e) => {
                demo.destroy_pipelines(ctx);
                Err(e)
            }
        }
    }

    /// Сглаживание, с которым рисуется сцена.
    pub fn msaa(&self) -> Msaa {
        self.msaa
    }

    /// Как рисуются залитые векторные фигуры.
    pub fn fill(&self) -> FillMode {
        self.vector2d.vector.fill()
    }

    /// Способ рисования залитых фигур со следующего кадра.
    pub fn set_fill(&mut self, fill: FillMode) {
        self.vector2d.vector.set_fill(fill);
    }

    /// Камера стоит в положении лупы.
    pub fn zoom(&self) -> bool {
        self.vector2d.camera == lens()
    }

    /// Лупа векторной сцены: камера с увеличением в [`ZOOM`] раз у края сердца, чтобы были
    /// видны изгибы кривых. Выключение возвращает камеру в начало.
    pub fn set_zoom(&mut self, on: bool) {
        self.vector2d.camera = if on {
            lens()
        } else {
            reyvec_vector::Camera2D::default()
        };
    }

    /// Линии фона сцены «свет» по полю из картинки (jump flooding), а не точному.
    pub fn light_field(&self) -> bool {
        self.light2d.light_field
    }

    /// Включает линии фона сцены «свет» по полю из картинки.
    pub fn set_light_field(&mut self, on: bool) {
        self.light2d.light_field = on;
    }

    /// Свечение ярких мест и мягкий переход к белому в сцене «лампы и тени» (4.4).
    pub fn glow(&self) -> bool {
        self.light2d.glow
    }

    /// Включает свечение и мягкий переход к белому со следующего кадра.
    pub fn set_glow(&mut self, on: bool) {
        self.light2d.glow = on;
    }

    /// Лёгкий шум при выводе против полос на плавных переходах (4.4).
    pub fn dither(&self) -> bool {
        self.light2d.dither
    }

    /// Включает шум против полос со следующего кадра.
    pub fn set_dither(&mut self, on: bool) {
        self.light2d.dither = on;
    }

    /// Камера векторных сцен.
    pub fn camera(&self) -> reyvec_vector::Camera2D {
        self.vector2d.camera
    }

    /// Ставит камеру векторных сцен со следующего кадра.
    pub fn set_camera(&mut self, camera: reyvec_vector::Camera2D) {
        self.vector2d.camera = camera;
    }

    /// Камера сцены «3D».
    pub fn space_camera(&self) -> reyvec_sdf::Camera3D {
        self.space3d.space_camera
    }

    /// Камера сцены «3D» по R: из файла сцены или вид по умолчанию.
    pub fn space_home_camera(&self) -> reyvec_sdf::Camera3D {
        self.space3d.space.home_camera()
    }

    /// Ставит камеру сцены «3D» со следующего кадра.
    pub fn set_space_camera(&mut self, camera: reyvec_sdf::Camera3D) {
        self.space3d.space_camera = camera;
    }

    /// Сколько процессор тратит на подготовку векторного кадра (раскладка фигур, запись
    /// экземпляров и команд), мс, сглажено за последние кадры, сколько в кадре фигур и
    /// сколько из них нарисовано (остальные целиком за краем экрана).
    pub fn vector_cpu(&self) -> VectorCpu {
        VectorCpu {
            shapes: self.vector2d.vector_items,
            drawn: self.vector2d.vector_drawn,
            ..self.vector2d.vector_cpu
        }
    }

    /// Края сводятся «как в редакторах» (`true`) или физически точно.
    pub fn perceptual_edges(&self) -> bool {
        self.vector2d.perceptual_edges
    }

    /// Как сводить края при MSAA, см. `resolve.slang`.
    pub fn set_perceptual_edges(&mut self, on: bool) {
        self.vector2d.perceptual_edges = on;
    }

    /// Что получится, если попросить `wanted`: видеокарта может уметь меньше.
    pub fn msaa_supported(&self, wanted: Msaa) -> Msaa {
        wanted.supported(self.msaa_counts)
    }

    /// Пересобирает конвейеры сцены под сглаживание `wanted` (или ближайшее, которое
    /// умеет видеокарта). Вызывать, когда видеокарта простаивает. Возвращает, что вышло.
    pub fn set_msaa(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        wanted: Msaa,
    ) -> Result<Msaa, GpuError> {
        let msaa = self.msaa_supported(wanted);
        if msaa == self.msaa {
            return Ok(msaa);
        }
        self.set_targets(ctx, res, shaders, msaa, self.scene_format)?;
        if msaa != wanted {
            tracing::warn!(
                "Видеокарта не умеет {}, сглаживание: {}",
                wanted.title(),
                msaa.title()
            );
        }
        tracing::info!("Сглаживание сцены: {}", msaa.title());
        Ok(msaa)
    }

    /// Компактный ли кадр сцены (4 байта на точку, без прозрачности) или точный
    /// (16 бит на канал, как у слоёв).
    pub fn compact_scene(&self) -> bool {
        self.scene_format != LAYER_FORMAT
    }

    /// Умеет ли видеокарта компактный кадр сцены.
    pub fn compact_scene_supported(&self) -> bool {
        self.compact_supported
    }

    /// Компактный или точный кадр сцены (для сравнения скорости и вида). Если видеокарта
    /// компактный не умеет, остаётся точный. Вызывать, когда видеокарта простаивает.
    pub fn set_compact_scene(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        compact: bool,
    ) -> Result<(), GpuError> {
        let format = if compact && self.compact_supported {
            COMPACT_SCENE_FORMAT
        } else {
            LAYER_FORMAT
        };
        if format == self.scene_format {
            return Ok(());
        }
        self.set_targets(ctx, res, shaders, self.msaa, format)?;
        tracing::info!("Кадр сцены: {format:?}");
        Ok(())
    }

    /// Пересобирает конвейеры, которые рисуют в кадр сцены, под сглаживание `msaa` и
    /// формат `format`. Видеокарта простаивает.
    fn set_targets(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        msaa: Msaa,
        format: vk::Format,
    ) -> Result<(), GpuError> {
        let stencil = Some(self.vector2d.stencil_format);
        let mut made: Vec<vk::Pipeline> = Vec::new();
        let result = (|| {
            for (name, samples, stencil) in [
                ("triangle", msaa, stencil),
                ("sprite", msaa, stencil),
                ("resolve", Msaa::Off, None),
                ("sdf_demo", msaa, stencil),
                ("sdf_object", msaa, stencil),
                ("particles", msaa, stencil),
                ("raymarch_shade", msaa, stencil),
                ("raymarch_upscale", msaa, stencil),
            ] {
                made.push(build(ctx, res, shaders, name, format, samples, stencil)?);
            }
            self.vector2d
                .vector
                .set_targets(ctx, res, shaders, msaa, format)
        })();
        if let Err(e) = result {
            // SAFETY: конвейеры только что созданы и нигде не используются.
            for p in made {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
            return Err(e);
        }
        // SAFETY: видеокарта простаивает (условие функции).
        unsafe {
            ctx.device.destroy_pipeline(self.basic.triangle, None);
            ctx.device.destroy_pipeline(self.basic.sprites, None);
            ctx.device.destroy_pipeline(self.resolve, None);
            ctx.device.destroy_pipeline(self.basic.sdf, None);
            ctx.device.destroy_pipeline(self.light2d.object, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_draw, None);
            ctx.device.destroy_pipeline(self.space3d.space_shade, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_upscale, None);
        }
        self.basic.triangle = made[0];
        self.basic.sprites = made[1];
        self.resolve = made[2];
        self.basic.sdf = made[3];
        self.light2d.object = made[4];
        self.particles2d.particle_draw = made[5];
        self.space3d.space_shade = made[6];
        self.space3d.space_upscale = made[7];
        self.msaa = msaa;
        self.scene_format = format;
        Ok(())
    }

    /// Формат картинки, в которую выводится кадр.
    pub fn output_format(&self) -> vk::Format {
        self.format
    }

    /// Пересобирает конвейер вывода, если поменялся формат окна. Вызывать, когда
    /// видеокарта не использует старый конвейер вывода.
    pub fn set_format(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        format: vk::Format,
    ) -> Result<(), GpuError> {
        if format == self.format {
            return Ok(());
        }
        let mut made = Vec::with_capacity(4);
        let result = (|| {
            for name in ["present", "particles", "raymarch_upscale", "raymarch_shade"] {
                made.push(build(ctx, res, shaders, name, format, Msaa::Off, None)?);
            }
            Ok(())
        })();
        if let Err(e) = result {
            // SAFETY: конвейеры только что созданы и нигде не используются.
            for p in made {
                unsafe { ctx.device.destroy_pipeline(p, None) };
            }
            return Err(e);
        }
        // SAFETY: условие функции; null допустим.
        unsafe {
            ctx.device.destroy_pipeline(self.present, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_glow, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_present, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_present, None);
        }
        self.present = made[0];
        self.particles2d.particle_glow = made[1];
        self.space3d.space_present = made[2];
        self.space3d.space_shade_present = made[3];
        self.format = format;
        Ok(())
    }

    /// Пересобирает конвейеры шейдеров `names` после их перезагрузки. Если драйвер не
    /// принял новый шейдер, остаётся прошлый конвейер, а ошибка записывается в библиотеку.
    /// Вызывать, когда видеокарта простаивает.
    pub fn reload(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &mut ShaderLibrary,
        names: &[String],
    ) {
        self.vector2d.vector.reload(ctx, res, shaders, names);
        // Счётчики лучей (7.18д2): собранный набор — заново целиком.
        if let Some(old) = self.space3d.space_counted
            && names.iter().any(|n| n.ends_with("_counted"))
        {
            match CountedPipelines::build(ctx, res, shaders) {
                Ok(new) => {
                    old.destroy(ctx);
                    self.space3d.space_counted = Some(new);
                }
                Err(e) => shaders.set_error("raymarch_counted", e.to_string()),
            }
        }
        for name in names {
            let stencil = Some(self.vector2d.stencil_format);
            let (slot, format, msaa, stencil) = match name.as_str() {
                "triangle" => (
                    &mut self.basic.triangle,
                    self.scene_format,
                    self.msaa,
                    stencil,
                ),
                "sprite" => (
                    &mut self.basic.sprites,
                    self.scene_format,
                    self.msaa,
                    stencil,
                ),
                "present" => (&mut self.present, self.format, Msaa::Off, None),
                "resolve" => (&mut self.resolve, self.scene_format, Msaa::Off, None),
                "sdf_demo" => (&mut self.basic.sdf, self.scene_format, self.msaa, stencil),
                "raymarch_shade" => {
                    for (slot, format) in [
                        (&mut self.space3d.space_shade_small, SPACE_COLOR_FORMAT),
                        (&mut self.space3d.space_shade_present, self.format),
                    ] {
                        match build(ctx, res, shaders, name, format, Msaa::Off, None) {
                            Ok(new) => {
                                let old = std::mem::replace(slot, new);
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    (
                        &mut self.space3d.space_shade,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "raymarch_upscale" => {
                    match build(ctx, res, shaders, name, self.format, Msaa::Off, None) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.space3d.space_present, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.space3d.space_upscale,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "raymarch" => (
                    &mut self.space3d.space_march,
                    GBUFFER_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_post_aa" => (
                    &mut self.space3d.space_post_aa,
                    SPACE_COLOR_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_cone" => (&mut self.space3d.space_cone, CONE_FORMAT, Msaa::Off, None),
                "mesh3d" => {
                    // Варианты с образцами MSAA (7.18е2) — те же шейдеры.
                    for (slot, msaa) in [Msaa::X2, Msaa::X4].into_iter().enumerate() {
                        if !self.space3d.mesh_counts.contains(msaa.samples()) {
                            continue;
                        }
                        let built = build(
                            ctx,
                            res,
                            shaders,
                            name,
                            MESH_FORMAT,
                            msaa,
                            Some(MESH_DEPTH_FORMAT),
                        );
                        match built {
                            Ok(new) => {
                                let old =
                                    std::mem::replace(&mut self.space3d.space_mesh_ms[slot], new);
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    (
                        &mut self.space3d.space_mesh,
                        MESH_FORMAT,
                        Msaa::Off,
                        Some(MESH_DEPTH_FORMAT),
                    )
                }
                "mesh3d_color" => {
                    for (slot, msaa) in [Msaa::Off, Msaa::X2, Msaa::X4].into_iter().enumerate() {
                        if msaa != Msaa::Off && !self.space3d.mesh_counts.contains(msaa.samples()) {
                            continue;
                        }
                        match build_mesh_color(ctx, res, shaders, msaa) {
                            Ok(new) => {
                                let old = std::mem::replace(
                                    &mut self.space3d.space_mesh_color[slot],
                                    new,
                                );
                                // SAFETY: видеокарта простаивает (условие функции).
                                unsafe { ctx.device.destroy_pipeline(old, None) };
                            }
                            Err(e) => shaders.set_error(name, e.to_string()),
                        }
                    }
                    continue;
                }
                "mesh_shadow" => (
                    &mut self.space3d.space_mesh_shadow,
                    SHADOW_MAP_FORMAT,
                    Msaa::Off,
                    Some(MESH_DEPTH_FORMAT),
                ),
                "raymarch_shadow" => (
                    &mut self.space3d.space_shadow,
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "raymarch_shadow_rt" if ctx.ray_query => (
                    &mut self.space3d.space_shadow_rt,
                    SHADOW3D_FORMAT,
                    Msaa::Off,
                    None,
                ),
                "particles" => {
                    match build(ctx, res, shaders, name, self.format, Msaa::Off, None) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.particles2d.particle_glow, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.particles2d.particle_draw,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "light" => (&mut self.light2d.light, LIGHT_FORMAT, Msaa::Off, None),
                "sdf_object" => {
                    match build_object_mask(ctx, res, shaders) {
                        Ok(new) => {
                            let old = std::mem::replace(&mut self.light2d.object_mask, new);
                            // SAFETY: видеокарта простаивает (условие функции).
                            unsafe { ctx.device.destroy_pipeline(old, None) };
                        }
                        Err(e) => shaders.set_error(name, e.to_string()),
                    }
                    (
                        &mut self.light2d.object,
                        self.scene_format,
                        self.msaa,
                        stencil,
                    )
                }
                "bloom_down" => (&mut self.light2d.bloom_down, BLOOM_FORMAT, Msaa::Off, None),
                "bloom_up" => (&mut self.light2d.bloom_up, BLOOM_FORMAT, Msaa::Off, None),
                n if FIELD_SHADERS.contains(&n) => {
                    (self.light2d.field.slot(n), field_format(n), Msaa::Off, None)
                }
                _ => continue,
            };
            match build(ctx, res, shaders, name, format, msaa, stencil) {
                Ok(new) => {
                    let old = std::mem::replace(slot, new);
                    // SAFETY: видеокарта простаивает (условие функции).
                    unsafe { ctx.device.destroy_pipeline(old, None) };
                }
                Err(e) => shaders.set_error(name, e.to_string()),
            }
        }
    }

    /// Обновляет сцену перед записью кадра. Каждые 2 секунды загружает новую шахматку
    /// (другой размер клеток), а старую отдаёт в очередь отложенного удаления: так в
    /// песочнице всё время работают загрузка текстур и безопасное удаление.
    pub fn update(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        time: f32,
    ) -> Result<(), GpuError> {
        let phase = (time / 2.0) as u32 % CHECKER_CELLS.len() as u32;
        if phase == self.basic.checker_phase {
            return Ok(());
        }
        let cell = CHECKER_CELLS[phase as usize];
        let new =
            res.create_texture_rgba8(ctx, 128, 128, &checker_pixels(128, cell), true, "шахматка")?;
        res.destroy_texture(self.basic.checker);
        self.basic.checker = new;
        self.basic.checker_phase = phase;
        Ok(())
    }

    /// Спрайты сцены в момент `time` (секунды). `shader_error`: обвести окно красной рамкой.
    /// В векторной сцене спрайты нужны только для рамки.
    pub fn sprites_at(
        &self,
        scene: DemoScene,
        time: f32,
        aspect: f32,
        shader_error: bool,
    ) -> Vec<Sprite> {
        let mut out = Vec::with_capacity(6 + ORBITERS);
        if scene == DemoScene::Gpu {
            self.stage2_sprites(time, &mut out);
        }
        if shader_error {
            error_frame(aspect, self.basic.white, &mut out);
        }
        out
    }

    fn stage2_sprites(&self, time: f32, out: &mut Vec<Sprite>) {
        out.push(Sprite {
            pos: [-1.15, 0.0],
            size: [0.7, 0.7],
            tint: [1.0, 1.0, 1.0, 1.0],
            rotation: -time * 0.3,
            texture: self.basic.checker.0,
            sampler: SamplerKind::Nearest as u32,
            pad: 0,
        });
        let pulse = 0.85 + 0.15 * (time * 2.0).sin();
        out.push(Sprite {
            pos: [1.15, 0.0],
            size: [0.7 * pulse, 0.7 * pulse],
            tint: [1.0, 0.75, 0.2, 1.0],
            rotation: 0.0,
            texture: self.basic.disk.0,
            sampler: SamplerKind::Linear as u32,
            pad: 0,
        });
        for i in 0..ORBITERS {
            let a = time * 0.8 + i as f32 * std::f32::consts::TAU / ORBITERS as f32;
            let hue = i as f32 / ORBITERS as f32;
            let [r, g, b] = hue_to_rgb(hue);
            out.push(Sprite {
                pos: [a.cos() * 0.8, a.sin() * 0.8],
                size: [0.12, 0.12],
                tint: [r, g, b, 0.9],
                rotation: 0.0,
                texture: self.basic.disk.0,
                sampler: SamplerKind::Linear as u32,
                pad: 0,
            });
        }
    }

    /// Список векторных фигур кадра сцены `scene` в момент `time`.
    fn scene_items(
        &mut self,
        scene: DemoScene,
        time: f32,
        aspect: f32,
    ) -> Vec<reyvec_vector::SceneItem> {
        match scene {
            DemoScene::Morph => self
                .vector2d
                .vector_demo
                .morph_instances(time)
                .into_iter()
                .map(Into::into)
                .collect(),
            DemoScene::Layers => self.vector2d.vector_demo.layer_items(time),
            DemoScene::Masks => self.vector2d.vector_demo.mask_items(time),
            DemoScene::Svg => self.vector2d.vector_demo.svg_items(aspect),
            DemoScene::Motif => self.vector2d.vector_demo.motif_items(time, aspect),
            DemoScene::Stream => self.vector2d.vector_demo.stream_items(time, aspect),
            DemoScene::Text => self.vector2d.vector_demo.text_items(time, aspect),
            DemoScene::Light | DemoScene::Lamps | DemoScene::Blobs => {
                self.vector2d.vector_demo.light_items(time)
            }
            DemoScene::Lab => self.vector2d.vector_demo.lab.items(time),
            DemoScene::File => {
                let mut items = self.scene.items.clone();
                items.extend(self.loading.picture_items());
                items
            }
            DemoScene::Stress | DemoScene::StressMorph => self
                .vector2d
                .vector_demo
                .stress_instances(time, aspect, scene == DemoScene::StressMorph)
                .into_iter()
                .map(Into::into)
                .collect(),
            _ => self
                .vector2d
                .vector_demo
                .instances(time)
                .into_iter()
                .map(Into::into)
                .collect(),
        }
    }

    /// Строит уровни детализации, которых не хватило последнему кадру, пока не потрачено
    /// `budget_ms` (хотя бы один). Построенные уровни загрузит следующий кадр; до тех пор
    /// фигура рисуется ближайшим готовым уровнем.
    fn build_details(&mut self, budget_ms: f64) {
        let requests = self.vector2d.vector.detail_requests().to_vec();
        if requests.is_empty()
            || self
                .loading
                .submit_details(&self.vector2d.vector_demo.library, &requests)
        {
            return;
        }
        let _zone = crate::cpu_zone!("уровни детализации");
        let started = std::time::Instant::now();
        for (id, level) in requests {
            if let Err(e) = self.vector2d.vector_demo.library.build_detail(id, level) {
                tracing::warn!("уровень детализации {level} фигуры {}: {e}", id.0);
            }
            if started.elapsed().as_secs_f64() * 1000.0 > budget_ms {
                break;
            }
        }
    }

    /// Для картинок тестов: строит и загружает все уровни детализации, нужные кадру
    /// сцены `scene` в момент `time`, до первого кадра (в окне они строятся по ходу).
    pub fn settle_details(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        extent: vk::Extent2D,
        time: f32,
        scene: DemoScene,
        world: crate::WorldFeed,
    ) -> Result<(), GpuError> {
        let aspect = extent.width as f32 / extent.height.max(1) as f32;
        if scene == DemoScene::File
            && world.playing
            && let Some(flat) = world.scene
        {
            // По сценарию: детали нужны там, где герой будет в момент кадра.
            self.take_flat(flat, world.steps, true);
            self.follow_player(time);
        }
        let items = self.scene_items(scene, time, aspect);
        self.vector2d
            .vector
            .upload(ctx, res, &self.vector2d.vector_demo.library)?;
        let requests =
            self.vector2d
                .vector
                .plan_details(&items, extent, self.vector2d.camera.view());
        for (id, level) in requests {
            if let Err(e) = self.vector2d.vector_demo.library.build_detail(id, level) {
                tracing::warn!("уровень детализации {level} фигуры {}: {e}", id.0);
            }
        }
        self.vector2d
            .vector
            .upload(ctx, res, &self.vector2d.vector_demo.library)
    }

    /// Картина или уровни детализации ещё грузятся в фоне (кадр нужен, чтобы забирать
    /// готовое). Мир сцены грузит игра: её [`crate::WorldFeed::loading`].
    pub fn loading_busy(&self) -> bool {
        self.loading.busy()
    }

    /// Что кадру сцены `scene` в момент `time` нужно от игры (шаг Д.7г): хозяин берёт
    /// это у игры ([`crate::GamePort::world`]) и отдаёт в [`Self::prepare`].
    pub fn world_ask(&mut self, scene: DemoScene, time: f32) -> crate::WorldAsk {
        let level = scene == DemoScene::File && self.level25d.level_view;
        crate::WorldAsk {
            time,
            poll: self.loading.is_background(),
            flat: scene == DemoScene::File,
            // Пока копит эталон 3D, сцена стоит (то же время берёт и кадр).
            space_time: (scene == DemoScene::Space && !level)
                .then(|| self.space3d.path_ref.time(time)),
            freeze_if_idle: false,
        }
    }

    /// Набор фигур: в него игра кладёт формы мира, когда грузит файл или шагает.
    pub fn shapes_mut(&mut self) -> &mut reyvec_vector::ShapeLibrary {
        &mut self.vector2d.vector_demo.library
    }

    /// Готовит данные кадра: пишет спрайты в буфер `slot` (номер кадра в работе).
    /// Буфер `slot` видеокарта в этот момент читать не должна.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
        time: f32,
        shader_error: bool,
        scene: DemoScene,
        world: crate::WorldFeed,
    ) -> FrameData {
        let aspect = extent.width as f32 / extent.height.max(1) as f32;
        // Буфер кусков прошлого кадра уже отдан на удаление.
        self.level25d.level_patch = None;
        // Новый мир уже принят до кадра (`accept_world`); здесь — шаги и места тел.
        self.accept_world(world.accepted, world.last_load);
        let crate::WorldFeed {
            scene: flat,
            steps,
            playing,
            space: mut space_motion,
            ..
        } = world;
        if self.loading.is_background() {
            let _zone = crate::cpu_zone!("готовое из загрузки");
            self.poll_loading();
        }
        if scene == DemoScene::File {
            if let Some(flat) = flat {
                self.take_flat(flat, steps, playing);
            }
            self.follow_player(time);
        }
        // 2.5D-вид (7.9): мир уровня обновлён как обычно, а рисуется он объёмом — дальше
        // кадр готовится как кадр сцены «3D».
        let level = scene == DemoScene::File && self.level25d.level_view;
        let scene = if level { DemoScene::Space } else { scene };
        self.prepare_particles(res, slot, time, scene, aspect);
        // Загрузки прошлого кадра уже выполнены, а их временные буферы могут быть удалены
        // или переписаны: без своей загрузки в этом кадре проход «загрузка фигур» пуст.
        // Иначе кадр «3D» после кадра 2D повторял копирование из удалённого буфера
        // (ERROR_DEVICE_LOST в редакторе при переходе между уровнем 3D и сценой 2D).
        self.uploads = Uploads::default();
        let vector = match scene {
            DemoScene::Gpu | DemoScene::Space => {
                self.vector2d.vector_items = 0;
                None
            }
            _ => {
                let _zone = crate::cpu_zone!("векторные фигуры");
                let started = std::time::Instant::now();
                let items = self.scene_items(scene, time, aspect);
                let built = std::time::Instant::now();
                // Фигуры, добавленные с прошлого кадра, едут на видеокарту в этом же
                // кадре (копирование в начале кадра, без ожидания).
                self.uploads = match self.vector2d.vector.stream(
                    ctx,
                    res,
                    slot,
                    &self.vector2d.vector_demo.library,
                ) {
                    Ok(u) => u,
                    Err(e) => {
                        tracing::error!("загрузка новых векторных фигур: {e}");
                        Uploads::default()
                    }
                };
                if !self.uploads.is_empty() {
                    tracing::debug!(
                        "внутри кадра загружено фигур: {} ({} КБ), всего на видеокарте {}",
                        self.uploads.shapes,
                        self.uploads.bytes / 1024,
                        self.vector2d.vector.uploaded_shapes()
                    );
                }
                let data = self.vector2d.vector.prepare(
                    res,
                    slot,
                    &items,
                    extent,
                    self.vector2d.camera.view(),
                );
                self.build_details(DETAIL_BUDGET_MS);
                let scene_ms = (built - started).as_secs_f64() * 1000.0;
                let engine_ms = built.elapsed().as_secs_f64() * 1000.0;
                // Сглаживание: число на панели не прыгает от кадра к кадру.
                let smooth = |old: f64, new: f64| {
                    if self.vector2d.vector_items == 0 {
                        new
                    } else {
                        old * 0.9 + new * 0.1
                    }
                };
                self.vector2d.vector_cpu.scene_ms =
                    smooth(self.vector2d.vector_cpu.scene_ms, scene_ms);
                self.vector2d.vector_cpu.engine_ms =
                    smooth(self.vector2d.vector_cpu.engine_ms, engine_ms);
                self.vector2d.vector_items = items.len();
                self.vector2d.vector_drawn = self.vector2d.vector.drawn() as usize;
                data
            }
        };
        let sprites = self.sprites_at(scene, time, aspect, shader_error);
        let count = sprites.len().min(MAX_SPRITES);
        let bytes: Vec<u8> = sprites[..count].iter().flat_map(|s| s.to_bytes()).collect();
        let buffer = self.basic.instance_buffers[slot];
        res.write_buffer(buffer, 0, &bytes);
        let lights = match scene {
            DemoScene::Lamps => crate::lights::demo_lights(time),
            DemoScene::Blobs => crate::blobs::demo_lights(time),
            DemoScene::Lab => crate::lab::lights(time),
            DemoScene::File => self.scene.lights.iter().map(Into::into).collect(),
            _ => Vec::new(),
        };
        // Отсечение (5.5в): в кадр только свет и объекты, которые что-то меняют на экране.
        let view = crate::cull::ViewRect::new(
            [
                self.vector2d.camera.center.x as f32,
                self.vector2d.camera.center.y as f32,
            ],
            self.vector2d.camera.zoom as f32,
            aspect,
        );
        let mut cull = crate::cull::CullStats::default();
        let lights = crate::cull::lights(lights, &view, &mut cull);
        let light_count = lights.len().min(MAX_LIGHTS);
        let light_bytes: Vec<u8> = lights[..light_count]
            .iter()
            .flat_map(|l| l.to_bytes())
            .collect();
        let light_buffer = self.light2d.light_buffers[slot];
        res.write_buffer(light_buffer, 0, &light_bytes);
        let objects = match scene {
            DemoScene::Blobs => crate::blobs::demo_objects(time),
            DemoScene::Lab => crate::lab::objects(time),
            DemoScene::File => self.scene.objects.iter().map(Into::into).collect(),
            _ => Vec::new(),
        };
        let objects = crate::cull::objects(objects, &view, &mut cull);
        self.cull = cull;
        let (object_bytes, blob_bytes, object_count) = crate::blobs::pack(&objects);
        let (object_buffer, blob_buffer) =
            (self.light2d.object_buffers[slot], self.blob_buffers[slot]);
        res.write_buffer(object_buffer, 0, &object_bytes);
        res.write_buffer(blob_buffer, 0, &blob_bytes);
        let space_buffer = self.space3d.space_buffers[slot];
        let mut space_vertices = 0;
        let mut space_textured = false;
        let mut space_reflect = false;
        let mut space_rough = false;
        let mut space_path = None;
        let mut space_shadow_maps = 0;
        let mut space_counters = None;
        let mut space_ray = None;
        let mut space_sun = None;
        let mut space_reuse = None;
        let space_bench = if scene == DemoScene::Space {
            self.space3d.tensor_bench.prepare(ctx, res)
        } else {
            None
        };
        let space_compute = (level || self.space3d.space.compute)
            && self.space3d.space_march_compute != vk::Pipeline::null();
        if scene == DemoScene::Space {
            self.space3d.space_compute_running = space_compute;
        }
        // Со сглаживанием по картинке (8.12а) лучей краёв нет.
        let space_edges = if scene == DemoScene::Space
            && self.space3d.space_smooth
            && !self.post_aa_on()
            && self.space3d.space_edges != vk::Pipeline::null()
        {
            self.edge_list(ctx, res, slot, self.space3d.space_scale.apply(extent))
        } else {
            None
        };
        let mut space_field = None;
        let mut space_camera = self.space3d.space_camera;
        if scene == DemoScene::Space {
            // Счётчики для панели (7.18б): число краёв — из прошлого кадра этой ячейки
            // (он закончен: его забор дождались перед подготовкой), времена — отсюда.
            let edge_pixels = space_edges.and_then(|_| self.edge_pixels(res, slot));
            let edge_unreliable = space_edges.and_then(|_| self.edge_unreliable(res, slot));
            let edge_pairs = space_edges.and_then(|_| self.edge_pairs(res, slot));
            let (rays, edge_kinds) = match self.ray_counts(res, slot) {
                Some((rays, edges)) => (Some(rays), space_edges.map(|_| edges)),
                None => (None, None),
            };
            let started = std::time::Instant::now();
            let mut baked_inline = std::time::Duration::ZERO;
            let (mut frame, level_materials) = if level {
                let _zone = crate::cpu_zone!("уровень в объёме");
                let center = [self.vector2d.camera.center.x, self.vector2d.camera.center.y];
                space_camera = crate::level3d::camera(
                    center,
                    self.vector2d.camera.zoom,
                    self.level25d.level_orbit,
                );
                #[cfg(test)]
                if let Some(edit) = self.level25d.level_edit {
                    edit(std::sync::Arc::make_mut(&mut self.scene));
                }
                self.space3d.space_time = None;
                let (made, inline) = self.level_frame(ctx, res);
                baked_inline = inline;
                let mut frame = made.frame;
                frame.lamps =
                    crate::level3d::lamps(&self.scene, [center[0] as f32, center[1] as f32]);
                (frame, Some(made.materials))
            } else {
                // Кирпичи поля (8.15) — до сборки кадра: их программы берут номера картинок.
                self.sync_space_bricks(ctx, res);
                self.poll_space_meshes();
                self.sync_shape_buffer(ctx, res);
                self.space3d.space.plane_shadows = self.space3d.space_plane_shadows;
                // Пока копит эталон 3D, сцена стоит: иначе сумма сбрасывалась бы каждый кадр.
                let time = self.space3d.path_ref.time(time);
                self.space3d.space_time = Some(time);
                let c = &self.space3d.space_camera;
                self.space3d.space.set_hand(reyvec_space::Hand {
                    eye: c.eye,
                    turn: glam::Mat3::from_cols(c.right(), c.up(), -c.forward()),
                    lift: self.space3d.space_hand[0],
                    face: self.space3d.space_hand[1],
                    aspect: extent.width as f32 / extent.height.max(1) as f32,
                });
                // Физика шагает в своём потоке (10.2) по времени сцены: стоп-кадр и
                // замедление — тоже. Здесь только места между двумя шагами.
                let frame = match space_motion.take() {
                    Some(game) => {
                        // Правки земли из скриптов (10.17): поток уже перестроил свою
                        // физику, рисование повторяет их у себя.
                        for edit in &game.terrain_edits {
                            self.space3d.space.edit_terrain(edit);
                        }
                        let mut frame = self.space3d.space.frame_with(time, &game.places);
                        // Текущая вода (10.20): последняя карта верха воды от потока.
                        frame.flow = game.flow;
                        frame
                    }
                    None => self.space3d.space.frame(time),
                };
                self.space3d.space_marks = if self.space3d.space_marks_on {
                    let _zone = crate::cpu_zone!("значки над моделями");
                    let aspect = extent.width as f32 / extent.height.max(1) as f32;
                    self.space3d.space_mark_turn = self.space3d.space_mark_turn.wrapping_add(1);
                    space_marks(
                        &self.space3d.space,
                        &frame,
                        &self.space3d.space_camera,
                        time,
                        aspect,
                        (&self.space3d.space_marks, self.space3d.space_mark_turn),
                    )
                } else {
                    Vec::new()
                };
                (frame, None)
            };
            if level {
                self.space3d.field_shapes = (0, 0);
            } else {
                self.swap_extrudes(ctx, res, &mut frame);
            }
            // Режим «треугольники» (8.20б): формы с сетками глаз не видит, их места —
            // для прохода «полигоны 3D».
            let mut shape_places = Vec::new();
            if !level
                && self.triangles_on()
                && let Some(meshes) = self.space3d.space_meshes.as_ref()
                && meshes.instances.len() == frame.shapes.len()
            {
                let hide: Vec<bool> = meshes.instances.iter().map(Option::is_some).collect();
                for (shape, instance) in frame.shapes.iter().zip(&meshes.instances) {
                    if let Some(instance) = instance {
                        let (place, _) = reyvec_sdf::shape_mesh::split_rigid(shape);
                        shape_places.push((instance.index, place));
                    }
                }
                frame.hide_from_eye(&hide);
            }
            // Кэш солнца (опыт Р2) — по всему неподвижному, до отсева по взгляду. В режиме
            // «треугольники» у солнца свои карты.
            if !level
                && shape_places.is_empty()
                && self.space3d.space_sun_bake != vk::Pipeline::null()
            {
                space_sun =
                    self.space3d
                        .sun_cache
                        .prepare(ctx, res, &frame, &self.space3d.space.materials);
            }
            // Тени из прошлого кадра (опыт Р3): неподвижное сверяется до отсева.
            let path_on = self.space3d.path_ref.enabled && !level;
            let reuse_on =
                self.space3d.shadow_reuse.enabled && !level && shape_places.is_empty() && !path_on;
            let reuse_still = reuse_on && self.space3d.shadow_reuse.same_still(&frame);
            if !reuse_on {
                self.space3d.shadow_reuse.forget(res);
            }
            let built = std::time::Instant::now();
            let frame_counts = FrameCounts {
                shapes: frame.shapes.len() + frame.glows.len(),
                proxies: frame.proxies.len(),
                mesh_parts: frame.meshes.len(),
                triangles: frame.meshes.iter().map(|m| m.triangles.len()).sum(),
            };
            // Поле расстояний — только у сцены «3D»: у уровня почти всё движется вместе
            // с камерой и героем, пересчёт стоил бы дороже, чем экономит (7.12).
            if level {
                self.space3d.space_field.skip();
            } else if self.space3d.space_field_bake != vk::Pipeline::null() {
                // Поле — по всем предметам, до отсева по взгляду.
                // Выключенному полю (7.12) формы не нужны: раньше они всё равно собирались
                // каждый кадр (в городе — 2–3 мс процессора впустую).
                let programs = if self.space3d.space_field.enabled {
                    crate::space::field_programs(&frame)
                } else {
                    Vec::new()
                };
                space_field =
                    self.space3d
                        .space_field
                        .prepare(ctx, res, slot, space_camera.eye, programs);
            }
            // Соотношение сторон — картинки лучей 3D, а не окна: при уменьшенном
            // разрешении 3D с нечётным размером окна (div_ceil) они чуть расходятся, и
            // образцы картинки полигонов сдвинулись бы от лучей края к бокам экрана (7.18е2).
            let ray_extent = self.space3d.space_scale.apply(extent);
            let ray_aspect = ray_extent.width as f32 / ray_extent.height.max(1) as f32;
            let view_proj = space_camera.view_proj(ray_aspect);
            let materials = level_materials
                .as_deref()
                .unwrap_or(&self.space3d.space.materials);
            // Большой мир (в прошлом кадре у сетки отсева была мелкая сетка, 8.10б) по
            // взгляду не отсеивается: сетке всё равно, сколько предметов за кадром, а
            // готовое с прошлого кадра (программы форм, списки клеток) годится, только
            // пока набор предметов тот же. С отсевом каждый поворот камеры пересобирал
            // сетку города — 6–12 мс процессора вместо 2.
            let big_world = !level && self.space3d.space_grid.is_some_and(|g| g.fine.is_some());
            self.space3d.space_view_culled =
                level || !(self.space3d.space.view_culling_off || big_world);
            if self.space3d.space_view_culled {
                // У уровня солнца нет: его заслонки не держим, иначе в кадр комнаты
                // тянулся бы коридор (разбор 2026-11-07).
                // Без прохода отражений зеркал нет: блеск материалов отсеву не важен.
                let mirrors: &[_] = if self.space3d.reflections {
                    materials
                } else {
                    &[]
                };
                self.space3d.space_view =
                    reyvec_space::view3d::cull_frame(&mut frame, view_proj, !level, mirrors);
            }
            space_reflect = self.space3d.reflections
                && self.space3d.space_reflect != vk::Pipeline::null()
                && materials.iter().any(|m| m.shine > 0.0);
            space_rough = space_reflect
                && self.space3d.glossy
                && self.space3d.space_reflect_blur != vk::Pipeline::null()
                && materials.iter().any(|m| m.shine > 0.0 && m.rough > 0.0);
            let culling = level || !self.space3d.space.culling_off;
            self.space3d.space_culled = culling;
            let mut packed = crate::space::pack_cached(
                &frame,
                materials,
                culling,
                self.level25d.level_field_apart,
                reyvec_sdf::grid3d::GridOptions {
                    free: self.space3d.space_free,
                    boxes: self.space3d.space_boxes,
                    object_boxes: self.space3d.space_object_boxes,
                },
                &mut self.space3d.space_pack_cache,
            );
            self.space3d.space_grid = packed.grid;
            // Эталон 3D сверяет сцену по словам до адресов кадра (они у ячеек кадров разные).
            let mut restir_prev = None;
            if path_on {
                self.space3d.path_ref.forget_live(res);
                space_path =
                    self.space3d
                        .path_ref
                        .prepare(ctx, res, view_proj, ray_extent, &packed.words);
            } else {
                self.space3d.path_ref.forget(res);
                if self.space3d.path_ref.live
                    && !level
                    && self.space3d.space_restir != vk::Pipeline::null()
                    && self.space3d.space_denoise != vk::Pipeline::null()
                {
                    let (frame, prev) = self
                        .space3d
                        .path_ref
                        .live_frame(ctx, res, view_proj, ray_extent);
                    space_path = Some(frame);
                    restir_prev = prev;
                } else {
                    self.space3d.path_ref.forget_live(res);
                }
            }
            crate::space::set_prev_view_proj(&mut packed.words, restir_prev);
            crate::space::set_view_proj(&mut packed.words, view_proj);
            if !level {
                crate::space::set_haze(&mut packed.words, self.space3d.space.haze);
            }
            crate::space::set_field(
                &mut packed.words,
                space_field.map(|f| (f.field, &self.space3d.space_field.window)),
                self.space3d.space_field.ao_from_field,
            );
            crate::space::set_terrain(
                &mut packed.words,
                frame.terrain.as_deref(),
                frame.flow.as_deref(),
            );
            space_vertices = packed.vertices;
            self.space3d.shape_draws.clear();
            self.space3d.sun_draws.clear();
            self.space3d.lamp_draws.clear();
            // Карта теней солнца (8.20в): в режиме «треугольники» тени солнца вблизи — по
            // сеткам, растеризацией.
            #[cfg(not(test))]
            let sun_on = true;
            #[cfg(test)]
            let sun_on = !self.space3d.no_shadow_maps;
            // Карты по кускам взгляда: ближняя подробная, дальняя грубая.
            let sun_maps: Vec<glam::Mat4> = if !level
                && sun_on
                && !shape_places.is_empty()
                && self.space3d.space_mesh_shadow != vk::Pipeline::null()
            {
                crate::space::SUN_SPLITS
                    .windows(2)
                    .map(|w| {
                        crate::space::sun_view_proj(
                            &space_camera,
                            ray_aspect,
                            w[0],
                            w[1],
                            SHADOW_MAP_SIZE,
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };
            // Карты двух первых ламп (8.20в2): лампы смотрят вниз.
            let lamp_maps: Vec<glam::Mat4> = if sun_maps.is_empty() {
                Vec::new()
            } else {
                frame
                    .lamps
                    .iter()
                    .take(crate::space::MAX_SHADOW_MAPS)
                    .map(crate::space::lamp_down_view_proj)
                    .collect()
            };
            if let Some(buffer) = self
                .space3d
                .shape_buffer
                .as_ref()
                .filter(|_| !shape_places.is_empty())
            {
                // Места сеток: сначала видимые глазу, за ними — видимые солнцу и лампам.
                let mut words = Vec::new();
                let mut lists = |view: glam::Mat4| {
                    let frustum = reyvec_space::view3d::Frustum::new(view);
                    let mut by_mesh = vec![Vec::new(); buffer.ranges.len()];
                    for (index, place) in &shape_places {
                        let Some(&(c, r)) = buffer.bounds.get(*index) else {
                            continue;
                        };
                        if frustum.sphere(place.apply(c), r * place.scale.abs()) {
                            by_mesh[*index].push(crate::space::shape_instance(place));
                        }
                    }
                    let mut draws = Vec::new();
                    for (k, list) in by_mesh.iter().enumerate() {
                        if list.is_empty() {
                            continue;
                        }
                        let (first, count) = buffer.ranges[k];
                        let at = (words.len() / crate::space::SHAPE_INSTANCE_WORDS) as u32;
                        draws.push([first, count, list.len() as u32, 1 + at]);
                        words.extend(list.iter().flatten());
                    }
                    draws
                };
                let draws = lists(view_proj);
                let sun_draws: Vec<Vec<[u32; 4]>> = sun_maps.iter().map(|&m| lists(m)).collect();
                let lamp_draws: Vec<Vec<[u32; 4]>> = lamp_maps.iter().map(|&m| lists(m)).collect();
                if crate::space::set_shape_meshes(
                    &mut packed.words,
                    res.buffer_address(buffer.id),
                    &words,
                ) {
                    self.space3d.shape_draws = draws;
                    // Затенение в углах без расчёта форм (8.20г): формы видны сетками, и
                    // ближняя проба тоже берётся из поля.
                    #[cfg(not(test))]
                    let field_ao = true;
                    #[cfg(test)]
                    let field_ao = !self.space3d.exact_near_ao;
                    if field_ao {
                        crate::space::set_ao_field_only(&mut packed.words);
                    }
                    if sun_draws.iter().any(|d| !d.is_empty()) {
                        crate::space::set_sun_maps(&mut packed.words, &sun_maps);
                        self.space3d.sun_draws = sun_draws;
                        if !lamp_maps.is_empty() {
                            crate::space::set_shadow_maps(&mut packed.words, &lamp_maps);
                            crate::space::set_lamp_maps_down(&mut packed.words);
                            space_shadow_maps = lamp_maps.len() as u32;
                            self.space3d.lamp_draws = lamp_draws;
                        }
                    }
                }
            }
            // Текстуры моделей (8.14б2): номера их картинок — в записи материалов.
            if !level {
                let mut slots = self.sync_space_textures(ctx, res);
                // Экраны в мире (И.7): вместо заглушки — картинка экрана, если она есть.
                for screen in &self.space3d.space.screens {
                    if let Some((_, slot)) = self
                        .space3d
                        .world_screens
                        .iter()
                        .find(|(n, _)| *n == screen.ui)
                        && let Some(at) = slots.get_mut(screen.texture as usize - 1)
                    {
                        *at = Some(*slot);
                    }
                }
                crate::space::set_texture_slots(&mut packed.words, &slots);
                space_textured = space_vertices > 0
                    && crate::space::has_textures(&packed.words)
                    && self.space3d.space_mesh_color[0] != vk::Pipeline::null();
            }
            if level {
                crate::space::set_no_sun(&mut packed.words);
                // Треугольники (7.9б): карты теней двух первых ламп, если есть чем рисовать.
                #[cfg(not(test))]
                let maps_on = true;
                #[cfg(test)]
                let maps_on = !self.space3d.no_shadow_maps;
                if maps_on
                    && space_vertices > 0
                    && self.space3d.space_mesh_shadow != vk::Pipeline::null()
                {
                    let maps: Vec<glam::Mat4> = frame
                        .lamps
                        .iter()
                        .take(crate::space::MAX_SHADOW_MAPS)
                        .map(crate::level3d::lamp_view_proj)
                        .collect();
                    crate::space::set_shadow_maps(&mut packed.words, &maps);
                    space_shadow_maps = maps.len() as u32;
                }
            }
            #[cfg(test)]
            if self.space3d.full_normal {
                crate::space::set_full_normal(&mut packed.words);
            }
            // Счётчики лучей (7.18д2): адрес их буфера — в слова сцены, иначе 0 (не считать).
            space_counters = match self.space3d.space_counted {
                Some(pipelines) if self.space3d.space_counters_on => self
                    .counter_buffers(ctx, res, slot)
                    .map(|(address, gpu, host)| (pipelines, address, gpu, host)),
                _ => None,
            }
            .filter(|&(_, address, _, _)| crate::space::set_counters(&mut packed.words, address))
            .map(|(pipelines, _, gpu, host)| (pipelines, gpu, host));
            // Тени через RT-ядра (опыт Р1): коробки предметов в конец слов сцены, деревья
            // строятся из них в начале кадра. Без коробок (поле уровня, слова не влезли) —
            // тени по сетке отсева.
            if self.space3d.space_rt
                && let Some(rt) = self.space3d.ray_boxes.as_ref()
                && let Some(boxes) = packed.ray_boxes.as_ref()
                && boxes.len() <= rt.max_boxes() as usize
                && let Some(at) =
                    crate::space::set_ray_boxes(&mut packed.words, rt.tlas_address(slot), boxes)
            {
                let address = res.buffer_address(space_buffer) + (at * 4) as u64;
                space_ray = Some((slot, address, boxes.len() as u32));
            }
            if let Some(sun) = space_sun.filter(|s| s.ready) {
                crate::space::set_sun_maps(&mut packed.words, &[sun.matrix]);
                crate::space::set_sun_static(&mut packed.words);
            }
            if reuse_on {
                let full = (ray_extent.width, ray_extent.height);
                // Всё, кроме камеры, ламп и неподвижного, от чего зависят тени.
                let bits = [
                    self.space3d.space_free,
                    self.space3d.space_boxes,
                    self.space3d.space_plane_shadows,
                    space_ray.is_some(),
                    space_sun.is_some_and(|s| s.ready),
                    space_counters.is_some(),
                    space_field.is_some(),
                    culling,
                    self.space3d.space_view_culled,
                ];
                let settings = bits
                    .iter()
                    .enumerate()
                    .fold(0u64, |a, (i, &b)| a | (u64::from(b) << i));
                let key = crate::shadow_reuse::Key {
                    view_proj,
                    full,
                    lamps: frame.lamps.len(),
                    settings,
                };
                let lamps_moved = self.space3d.shadow_reuse.moved_lamps(&frame.lamps);
                let dirty = packed.movers.as_deref().and_then(|m| {
                    crate::space::dirty_tiles(
                        m,
                        &frame.lamps,
                        &lamps_moved,
                        view_proj,
                        full,
                        // Тень движущегося может упасть и на землю ниже форм (10.14).
                        frame
                            .terrain
                            .as_ref()
                            .map_or(packed.floor, |t| packed.floor.min(t.lowest())),
                    )
                });
                let half = vk::Extent2D {
                    width: full.0.div_ceil(2),
                    height: full.1.div_ceil(2),
                };
                space_reuse = self.space3d.shadow_reuse.prepare(
                    ctx,
                    res,
                    key,
                    reuse_still,
                    dirty,
                    half,
                    SHADOW3D_FORMAT,
                    &mut packed.words,
                );
            }
            res.write_words(space_buffer, 0, &packed.words);
            // Запекание поля уровня прямо в кадре (снимки, тесты) — не сборка кадра.
            let build_ms = (built - started).saturating_sub(baked_inline).as_secs_f64() * 1000.0;
            let pack_ms = built.elapsed().as_secs_f64() * 1000.0;
            // Сглаживание, как у векторного кадра: числа на панели не прыгают.
            let smooth = |old: Option<f64>, new: f64| old.map_or(new, |o| o * 0.9 + new * 0.1);
            let prev = self.space3d.space_stats;
            let space_extent = self.space3d.space_scale.apply(extent);
            self.space3d.space_stats = Some(SpaceStats {
                build_ms: smooth(prev.map(|p| p.build_ms), build_ms),
                pack_ms: smooth(prev.map(|p| p.pack_ms), pack_ms),
                objects: packed.objects,
                words: packed.words.len(),
                dropped: packed.dropped,
                overflow: packed.overflow,
                edge_pixels,
                edge_unreliable,
                edge_pairs,
                pixels: space_extent.width * space_extent.height,
                rays,
                edge_kinds,
                frame: frame_counts,
                moving: if level {
                    0
                } else {
                    self.space3d.space.moving_count()
                },
                shape_meshes: self.space_meshes().map(|m| (m.unique, m.triangles)),
                shadow_tiles: space_reuse
                    .filter(|r| r.reuse)
                    .and(self.space3d.shadow_reuse.last_counts),
            });
            self.space3d.space_pack_cache.recycle(packed.words);
        } else {
            self.space3d.space_field.skip();
            self.space3d.space_stats = None;
            self.space3d.path_ref.forget(res);
            self.space3d.path_ref.forget_live(res);
        }
        if let Some(counted) = self.space3d.space_counted_slots.get_mut(slot) {
            *counted = space_counters.is_some();
        }
        FrameData {
            scene,
            msaa: self.msaa,
            perceptual_edges: self.vector2d.perceptual_edges,
            vector,
            sprites_address: res.buffer_address(buffer),
            sprite_count: count as u32,
            space_address: res.buffer_address(space_buffer),
            space_vertices,
            space_textured,
            space_shapes: scene == DemoScene::Space && !self.space3d.shape_draws.is_empty(),
            space_shadow_maps,
            space_sun_maps: if scene == DemoScene::Space {
                self.space3d.sun_draws.len() as u32
            } else {
                0
            },
            space_compute,
            space_reflect,
            space_rough,
            space_path,
            space_edges,
            space_counters,
            space_ray,
            space_sun,
            space_reuse,
            space_bench,
            space_field,
            lights_address: res.buffer_address(light_buffer),
            light_count: light_count as u32,
            objects_address: res.buffer_address(object_buffer),
            blobs_address: res.buffer_address(blob_buffer),
            object_count,
            ambient: if scene == DemoScene::File {
                self.scene.ambient
            } else {
                crate::lights::AMBIENT
            },
            lab_backdrop: scene == DemoScene::Lab
                || (scene == DemoScene::File
                    && self.scene.background == reyvec_frame::Background::Lab),
            time,
            aspect,
            extent,
            space_extent: if scene == DemoScene::Space {
                self.space3d.space_scale.apply(extent)
            } else {
                extent
            },
            space_camera,
        }
    }

    /// Есть ли в этом кадре копирования новых фигур (для тестов).
    #[cfg(test)]
    pub(crate) fn has_uploads(&self) -> bool {
        !self.uploads.is_empty()
    }

    /// Добавляет в граф проходы кадра. Обычно «сцена» рисует всё во временную картинку (с
    /// MSAA и сведением), а «вывод» переносит её в `target` вместе со светом и свечением.
    /// Если в кадре только «3D» ([`Self::direct_space`], 7.20а), временной картинки и прохода
    /// «сцена» нет: при разрешении 3D 100 % «освещение 3D» красит прямо `target`, иначе
    /// «вывод» растягивает в него картинку «цвет 3D» (raymarch_upscale.slang).
    pub fn add_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        target: ImageHandle,
    ) {
        // Новые фигуры попадают на видеокарту первым делом (своим проходом, чтобы его
        // время было видно на панели).
        if !self.uploads.is_empty() {
            graph.add_pass("загрузка фигур", &[], move |p| {
                // SAFETY: проход вне рисования; буферы живы, пока выполняется кадр
                // (старые удаляются отложенно).
                unsafe { VectorRenderer::record_uploads(p.device, p.cmd, &self.uploads) };
            });
        }
        if self.direct_space(frame) {
            // При разрешении 3D 100 % освещение красит прямо в окно, иначе «вывод» растягивает.
            let (_, _, _, color, _, _) =
                self.add_space_passes(graph, bindless, frame, Some(target));
            if let Some(color) = color {
                let bloom = (frame.scene == DemoScene::Space && self.light2d.glow)
                    .then(|| self.add_bloom_passes(graph, bindless, frame, color, None));
                self.add_direct_output(graph, bindless, frame, color, bloom, target);
            }
            return;
        }
        let scene = graph.create("кадр сцены", frame.extent, self.scene_format);
        // Со сглаживанием сцена рисуется в картинку с несколькими точками на пиксель. Точки
        // усредняет в обычный кадр сцены сама видеокарта в конце прохода «сцена» (быстро:
        // картинка MSAA не пишется в память). Для краёв «как в редакторах» усредняет свой
        // проход «сведение MSAA» (resolve.slang): так дороже, особенно на встроенной видеокарте.
        let msaa = (frame.msaa != Msaa::Off).then(|| {
            graph.create_multisampled(
                "кадр сцены MSAA",
                frame.extent,
                self.scene_format,
                frame.msaa.samples(),
            )
        });
        let layout = bindless.pipeline_layout;
        let target_image = msaa.unwrap_or(scene);
        let own_resolve = msaa.filter(|_| frame.perceptual_edges);
        let hardware_resolve = msaa.filter(|_| !frame.perceptual_edges);
        // Трафарет нужен заливке через трафарет. Он есть у прохода всегда, чтобы все
        // конвейеры сцены были собраны под один и тот же проход.
        let stencil = graph.create_multisampled(
            "трафарет сцены",
            frame.extent,
            self.vector2d.stencil_format,
            frame.msaa.samples(),
        );
        // Слои векторных фигур: каждый рисуется своим проходом в свою картинку
        // (прозрачный фон, то же сглаживание и тот же трафарет), а потом накладывается
        // в проходе, где он стоит. Вложенные слои идут раньше внешних. Картинка слоя
        // размером с прямоугольник, который занимают его фигуры (а не с кадр): её
        // очистка и сведение MSAA стоят пропорционально площади, а на встроенной
        // видеокарте это главная цена слоя.
        let mut layers: Vec<LayerImage> = Vec::new();
        if let Some(vector) = frame.vector {
            for &layer in self.vector2d.vector.layer_order(&vector) {
                let rect = self
                    .vector2d
                    .vector
                    .layer_rect(&vector, layer, frame.extent);
                let size = layer_image_size(rect.extent, frame.extent);
                let image = graph.create("слой", size, LAYER_FORMAT);
                let ms = (frame.msaa != Msaa::Off).then(|| {
                    graph.create_multisampled("слой MSAA", size, LAYER_FORMAT, frame.msaa.samples())
                });
                let mut uses = vec![
                    (ms.unwrap_or(image), Access::ColorAttachment),
                    (stencil, Access::StencilAttachment),
                ];
                if ms.is_some() {
                    uses.push((image, Access::ColorAttachment));
                }
                let children = layer_images(
                    &layers,
                    &self.vector2d.vector.layer_children(&vector, layer as usize),
                );
                uses.extend(children.iter().map(|l| (l.image, Access::Sampled)));
                graph.add_pass("слой", &uses, move |p| {
                    let textures = layer_textures(p, &children);
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинки слоя в раскладку цели рисования, а
                    // вложенные слои в чтение; буферы кадра живы, пока он рисуется.
                    unsafe {
                        begin_scene_pass(
                            d,
                            cmd,
                            p.view(ms.unwrap_or(image)),
                            ms.map(|_| p.view(image)),
                            Some(p.view(stencil)),
                            frame.extent,
                            rect.offset,
                            Some(vk::Rect2D::default().extent(rect.extent)),
                            [0.0; 4],
                        );
                        bindless.bind(d, cmd);
                        self.vector2d.vector.record(
                            d,
                            cmd,
                            layout,
                            vector,
                            layer as usize,
                            &textures,
                            rect,
                            rect.offset,
                        );
                        d.cmd_end_rendering(cmd);
                    }
                });
                layers.push(LayerImage { layer, image, rect });
            }
        }
        let scene_children = match frame.vector {
            Some(vector) => layer_images(&layers, &self.vector2d.vector.layer_children(&vector, 0)),
            None => Vec::new(),
        };

        // Слои, фигуры которых отбрасывают тень: их силуэты читает маска теней.
        let shadow_images = match frame.vector {
            Some(vector) => layer_images(&layers, self.vector2d.vector.shadow_layers(&vector)),
            None => Vec::new(),
        };
        let field = frame
            .scene
            .uses_field()
            .then(|| self.add_field_passes(graph, bindless, frame, shadow_images));
        let light = field
            .filter(|_| frame.scene.uses_lights())
            .map(|f| self.add_light_pass(graph, bindless, frame, f));

        // Частицы (6.6): расчёт до прохода «сцена» (по шагу на каждый шаг логики), рисование
        // в нём поверх фигур.
        let center = [
            self.vector2d.camera.center.x as f32,
            self.vector2d.camera.center.y as f32,
        ];
        let zoom = self.vector2d.camera.zoom as f32;
        let particle_draw = |glow: bool| {
            self.particles2d
                .particle_steps
                .last()
                .filter(|f| f.span.count > 0)
                .map(|f| {
                    (
                        crate::particles::push(f, center, frame.aspect, zoom, glow),
                        self.particles2d.particles.draw_buffer,
                    )
                })
        };
        let particle_glow = particle_draw(true);
        let particle_draw = particle_draw(false);
        if self
            .particles2d
            .particle_steps
            .iter()
            .any(|f| f.span.count > 0)
        {
            graph.add_pass("частицы", &[], move |p| {
                for f in &self.particles2d.particle_steps {
                    let push = crate::particles::push(f, center, frame.aspect, zoom, false);
                    // SAFETY: проход вне рисования; кольцо и буфер загрузки кадра живы,
                    // пока видеокарта выполняет кадр.
                    unsafe {
                        crate::particles::record_update(
                            p.device,
                            p.cmd,
                            layout,
                            self.particles2d.particle_update,
                            &push,
                            f.span.count,
                            f.build_list
                                .then_some(self.particles2d.particles.draw_buffer),
                        );
                    }
                }
            });
        }

        // Сцена «3D» (7.3): лучи шагают своим проходом в буфер геометрии (по точке на
        // пиксель и без MSAA: шагание — самое дорогое), а «сцена» его освещает.
        let gbuffer = (frame.scene == DemoScene::Space)
            .then(|| self.add_space_passes(graph, bindless, frame, None));

        let mut uses = vec![
            (target_image, Access::ColorAttachment),
            (stencil, Access::StencilAttachment),
        ];
        if let Some((g, s, e, color, tint, reflect)) = gbuffer {
            if let Some(c) = color {
                uses.push((c, Access::Sampled));
            } else {
                uses.push((g, Access::Sampled));
                uses.push((s, Access::Sampled));
                if let Some(r) = reflect {
                    uses.push((r, Access::Sampled));
                }
                if let Some(e) = e {
                    uses.push((e, Access::Sampled));
                }
                if let Some(((m, c), _)) = tint {
                    uses.push((m, Access::Sampled));
                    uses.push((c, Access::Sampled));
                }
            }
        }
        if let Some(f) = field {
            uses.push((f, Access::Sampled));
        }
        if hardware_resolve.is_some() {
            uses.push((scene, Access::ColorAttachment));
        }
        uses.extend(scene_children.iter().map(|l| (l.image, Access::Sampled)));

        graph.add_pass("сцена", &uses, move |p| {
            let mut triangle_push = [0u8; 8];
            triangle_push[..4].copy_from_slice(&frame.time.to_ne_bytes());
            triangle_push[4..].copy_from_slice(&frame.aspect.to_ne_bytes());
            let mut sprite_push = [0u8; 16];
            sprite_push[..8].copy_from_slice(&frame.sprites_address.to_ne_bytes());
            sprite_push[8..12].copy_from_slice(&frame.aspect.to_ne_bytes());
            let textures = layer_textures(p, &scene_children);
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл картинку сцены в раскладку цели рисования, а слои в
            // чтение; конвейеры и буфер спрайтов живы, пока видеокарта рисует этот кадр.
            unsafe {
                begin_scene_pass(
                    d,
                    cmd,
                    p.view(target_image),
                    hardware_resolve.map(|_| p.view(scene)),
                    Some(p.view(stencil)),
                    p.extent(scene),
                    vk::Offset2D::default(),
                    None,
                    CLEAR_COLOR,
                );
                bindless.bind(d, cmd);
                if frame.scene == DemoScene::Gpu {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.basic.triangle);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &triangle_push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if frame.scene.uses_field() {
                    let field_texture = field
                        .filter(|_| self.light2d.light_field)
                        .map(|f| p.texture(f));
                    let push = sdf_push(
                        frame.time,
                        frame.extent,
                        self.vector2d.camera,
                        field_texture,
                        frame.scene.uses_lights(),
                        !frame.scene.has_demo_shapes(),
                        frame.lab_backdrop,
                    );
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.basic.sdf);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if let Some((_, _, _, Some(c), _, _)) = gbuffer {
                    // Растяжение уменьшенной сцены «3D» на весь кадр (7.14).
                    let push = space_push(
                        &frame.space_camera,
                        frame.extent,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            target: p.texture(c),
                            ..SpaceSlots::default()
                        },
                        0,
                    );
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.space3d.space_upscale,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                } else if let Some((g, s, e, None, tint, reflect)) = gbuffer {
                    let push = space_push(
                        &frame.space_camera,
                        frame.extent,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: p.texture(g),
                            shadows: shadow_slot(p, s, reflect),
                            target: e.map_or(0, |e| p.texture(e)),
                            meshes: tint.map_or(0, |(t, _)| tint_slot(p, t)),
                            ..SpaceSlots::default()
                        },
                        (u32::from(e.is_some()) * SPACE_FLAG_EDGES) | tint.map_or(0, |(_, b)| b),
                    );
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.space3d.space_shade,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if frame.object_count > 0 {
                    let push = object_push(frame, self.vector2d.camera, 0);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.light2d.object);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 6, frame.object_count, 0, 0);
                }
                if let Some(vector) = frame.vector {
                    let full = vk::Rect2D::default().extent(p.extent(scene));
                    self.vector2d.vector.record(
                        d,
                        cmd,
                        layout,
                        vector,
                        0,
                        &textures,
                        full,
                        vk::Offset2D::default(),
                    );
                }
                if let Some((push, list)) = particle_draw {
                    // Сколько рисовать, видеокарта записала сама (только живые обычные).
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.particles2d.particle_draw,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    let args = crate::particles::DRAW_ARGS_NORMAL;
                    d.cmd_draw_indirect(cmd, list, args, 1, 16);
                }
                if frame.sprite_count > 0 {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.basic.sprites);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &sprite_push);
                    d.cmd_draw(cmd, 6, frame.sprite_count, 0, 0);
                }
                d.cmd_end_rendering(cmd);
            }
        });

        if let Some(m) = own_resolve {
            graph.add_pass(
                "сведение MSAA",
                &[(m, Access::Sampled), (scene, Access::ColorAttachment)],
                move |p| {
                    let mut push = [0u8; 12];
                    push[..4].copy_from_slice(&p.texture(m).to_ne_bytes());
                    push[4..8].copy_from_slice(&frame.msaa.samples().as_raw().to_ne_bytes());
                    push[8..].copy_from_slice(&u32::from(frame.perceptual_edges).to_ne_bytes());
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинку MSAA в чтение, а кадр сцены в цель рисования.
                    unsafe {
                        begin_color_pass(d, cmd, p.view(scene), p.extent(scene));
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.resolve);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_draw(cmd, 3, 1, 0, 0);
                        d.cmd_end_rendering(cmd);
                    }
                },
            );
        }

        let light = light.zip(field);
        // Свечение читает готовый кадр сцены, поэтому идёт после его сведения.
        // У сцены «3D» (8.16) картинки света нет: свет уже в кадре, свечение берёт его
        // яркие места как есть (светящиеся материалы, блики, шарики ламп).
        let bloom = if frame.scene == DemoScene::Space {
            self.light2d
                .glow
                .then(|| self.add_bloom_passes(graph, bindless, frame, scene, None))
        } else {
            light
                .filter(|_| self.light2d.glow)
                .map(|(l, _)| self.add_bloom_passes(graph, bindless, frame, scene, Some(l)))
        };
        let mut uses = vec![(scene, Access::Sampled), (target, Access::ColorAttachment)];
        if let Some((l, f)) = light {
            uses.push((l, Access::Sampled));
            uses.push((f, Access::Sampled));
        }
        if let Some(b) = bloom {
            uses.push((b, Access::Sampled));
        }
        let dither = self.light2d.dither;
        graph.add_pass("вывод", &uses, move |p| {
            let mut push = [0u8; 32];
            push[..4].copy_from_slice(&p.texture(scene).to_ne_bytes());
            if let Some((l, f)) = light {
                push[4..8].copy_from_slice(&p.texture(l).to_ne_bytes());
                push[8..12].copy_from_slice(&1u32.to_ne_bytes());
                push[12..16].copy_from_slice(&p.texture(f).to_ne_bytes());
            }
            let mut flags = 0u32;
            if let Some(b) = bloom {
                push[16..20].copy_from_slice(&p.texture(b).to_ne_bytes());
                flags |= PRESENT_GLOW;
            }
            if dither {
                flags |= PRESENT_DITHER;
            }
            push[20..24].copy_from_slice(&flags.to_ne_bytes());
            push[24..28].copy_from_slice(&GLOW_STRENGTH.to_ne_bytes());
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл сцену в чтение, а цель в раскладку рисования.
            unsafe {
                begin_color_pass(d, cmd, p.view(target), p.extent(target));
                bindless.bind(d, cmd);
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.present);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                // Искры светятся сами: поверх освещённого кадра, уровень их не затемняет.
                if let Some((push, list)) = particle_glow {
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.particles2d.particle_glow,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    let args = crate::particles::DRAW_ARGS_GLOW;
                    d.cmd_draw_indirect(cmd, list, args, 1, 16);
                }
                d.cmd_end_rendering(cmd);
            }
        });
    }

    fn destroy_pipelines(&mut self, ctx: &GpuContext) {
        // SAFETY: вызывается, когда видеокарта не использует конвейеры; null допустим.
        unsafe {
            ctx.device.destroy_pipeline(self.basic.triangle, None);
            ctx.device.destroy_pipeline(self.basic.sprites, None);
            ctx.device.destroy_pipeline(self.present, None);
            ctx.device.destroy_pipeline(self.resolve, None);
            ctx.device.destroy_pipeline(self.basic.sdf, None);
            ctx.device.destroy_pipeline(self.space3d.space_march, None);
            ctx.device.destroy_pipeline(self.space3d.space_mesh, None);
            for p in self.space3d.space_mesh_ms {
                ctx.device.destroy_pipeline(p, None);
            }
            for p in self.space3d.space_mesh_color {
                ctx.device.destroy_pipeline(p, None);
            }
            ctx.device
                .destroy_pipeline(self.space3d.space_mesh_shadow, None);
            ctx.device.destroy_pipeline(self.space3d.space_cone, None);
            ctx.device.destroy_pipeline(self.space3d.space_shadow, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shadow_rt, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_march_compute, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_find, None);
            ctx.device.destroy_pipeline(self.space3d.space_edges, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_shadows, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_edge_shadow_rays, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_field_bake, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_sun_bake, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_sun_envelope, None);
            ctx.device.destroy_pipeline(self.space3d.bench_plain, None);
            ctx.device.destroy_pipeline(self.space3d.bench_tensor, None);
            ctx.device.destroy_pipeline(self.space3d.space_shade, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_small, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_post_aa, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_reflect, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_reflect_blur, None);
            ctx.device.destroy_pipeline(self.space3d.space_path, None);
            ctx.device.destroy_pipeline(self.space3d.space_restir, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_denoise, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_upscale, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_present, None);
            ctx.device
                .destroy_pipeline(self.space3d.space_shade_present, None);
            ctx.device.destroy_pipeline(self.light2d.light, None);
            ctx.device.destroy_pipeline(self.light2d.object, None);
            ctx.device.destroy_pipeline(self.light2d.object_mask, None);
            ctx.device.destroy_pipeline(self.light2d.bloom_down, None);
            ctx.device.destroy_pipeline(self.light2d.bloom_up, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_update, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_draw, None);
            ctx.device
                .destroy_pipeline(self.particles2d.particle_glow, None);
            for name in FIELD_SHADERS {
                ctx.device
                    .destroy_pipeline(*self.light2d.field.slot(name), None);
            }
        }
        if let Some(counted) = self.space3d.space_counted.take() {
            counted.destroy(ctx);
        }
        self.basic.triangle = vk::Pipeline::null();
        self.basic.sdf = vk::Pipeline::null();
        self.space3d.space_march = vk::Pipeline::null();
        self.space3d.space_mesh = vk::Pipeline::null();
        self.space3d.space_mesh_ms = [vk::Pipeline::null(); 2];
        self.space3d.space_mesh_color = [vk::Pipeline::null(); 3];
        self.space3d.space_mesh_shadow = vk::Pipeline::null();
        self.space3d.space_cone = vk::Pipeline::null();
        self.space3d.space_shadow = vk::Pipeline::null();
        self.space3d.space_shadow_rt = vk::Pipeline::null();
        self.space3d.space_march_compute = vk::Pipeline::null();
        self.space3d.space_edge_find = vk::Pipeline::null();
        self.space3d.space_edges = vk::Pipeline::null();
        self.space3d.space_edge_shadows = vk::Pipeline::null();
        self.space3d.space_edge_shadow_rays = vk::Pipeline::null();
        self.space3d.space_field_bake = vk::Pipeline::null();
        self.space3d.space_sun_bake = vk::Pipeline::null();
        self.space3d.space_sun_envelope = vk::Pipeline::null();
        self.space3d.bench_plain = vk::Pipeline::null();
        self.space3d.bench_tensor = vk::Pipeline::null();
        self.space3d.space_shade = vk::Pipeline::null();
        self.space3d.space_shade_small = vk::Pipeline::null();
        self.space3d.space_post_aa = vk::Pipeline::null();
        self.space3d.space_reflect = vk::Pipeline::null();
        self.space3d.space_reflect_blur = vk::Pipeline::null();
        self.space3d.space_path = vk::Pipeline::null();
        self.space3d.space_restir = vk::Pipeline::null();
        self.space3d.space_denoise = vk::Pipeline::null();
        self.space3d.space_upscale = vk::Pipeline::null();
        self.space3d.space_present = vk::Pipeline::null();
        self.space3d.space_shade_present = vk::Pipeline::null();
        self.light2d.light = vk::Pipeline::null();
        self.light2d.object = vk::Pipeline::null();
        self.light2d.object_mask = vk::Pipeline::null();
        self.light2d.bloom_down = vk::Pipeline::null();
        self.light2d.bloom_up = vk::Pipeline::null();
        self.particles2d.particle_update = vk::Pipeline::null();
        self.particles2d.particle_draw = vk::Pipeline::null();
        self.particles2d.particle_glow = vk::Pipeline::null();
        self.light2d.field = FieldPipelines::default();
        self.basic.sprites = vk::Pipeline::null();
        self.present = vk::Pipeline::null();
        self.resolve = vk::Pipeline::null();
        self.vector2d.vector.destroy(ctx);
    }

    /// Уничтожает конвейеры. Текстуры и буферы уходят вместе с [`GpuResources`].
    pub fn destroy(mut self, ctx: &GpuContext) {
        self.destroy_pipelines(ctx);
        if let Some(mut boxes) = self.space3d.ray_boxes.take() {
            boxes.destroy(ctx);
        }
    }
}

/// Картинка слоя векторных фигур в графе кадра.
#[derive(Clone, Copy)]
struct LayerImage {
    layer: u32,
    image: ImageHandle,
    /// Где в ней нарисованы фигуры слоя.
    rect: vk::Rect2D,
}

/// Размер картинки слоя с прямоугольником `rect`: с запасом до кратного 128 пикселям
/// (чтобы слой, который двигается и меняет размер, чаще брал из пула ту же картинку), но
/// не больше кадра `frame`.
fn layer_image_size(rect: vk::Extent2D, frame: vk::Extent2D) -> vk::Extent2D {
    let up = |v: u32, max: u32| v.div_ceil(128).saturating_mul(128).min(max).max(v);
    vk::Extent2D {
        width: up(rect.width, frame.width),
        height: up(rect.height, frame.height),
    }
}

/// Картинки слоёв `wanted` из уже нарисованных `layers`.
fn layer_images(layers: &[LayerImage], wanted: &[u32]) -> Vec<LayerImage> {
    layers
        .iter()
        .copied()
        .filter(|l| wanted.contains(&l.layer))
        .collect()
}

/// Картинки по номеру слоя (для [`VectorRenderer::record`]).
fn layer_textures(p: &PassContext, layers: &[LayerImage]) -> Vec<Option<LayerTexture>> {
    let len = layers
        .iter()
        .map(|l| l.layer as usize + 1)
        .max()
        .unwrap_or(0);
    let mut out = vec![None; len];
    for l in layers {
        out[l.layer as usize] = Some(LayerTexture {
            texture: p.texture(l.image),
            rect: l.rect,
        });
    }
    out
}

/// Постоянные сцены «свет» в раскладке `Push` из `sdf_demo.slang` (первые 24 байта такие же
/// у `light_mask.slang`): время, отношение сторон, центр и приближение камеры, высота кадра
/// в пикселях, затем картинка поля расстояний (если линии фона берутся из неё).
fn sdf_push(
    time: f32,
    extent: vk::Extent2D,
    camera: reyvec_vector::Camera2D,
    field: Option<u32>,
    lit: bool,
    no_shapes: bool,
    lab: bool,
) -> [u8; 32] {
    let aspect = extent.width as f32 / extent.height.max(1) as f32;
    let values = [
        time,
        aspect,
        camera.center.x as f32,
        camera.center.y as f32,
        camera.zoom as f32,
        extent.height.max(1) as f32,
    ];
    let mut push = [0u8; 32];
    for (i, v) in values.into_iter().enumerate() {
        push[4 * i..4 * i + 4].copy_from_slice(&v.to_ne_bytes());
    }
    push[24..28].copy_from_slice(&field.unwrap_or(0).to_ne_bytes());
    let flags = u32::from(field.is_some())
        | (u32::from(lit) << 1)
        | (u32::from(no_shapes) << 2)
        | (u32::from(lab) << 3);
    push[28..32].copy_from_slice(&flags.to_ne_bytes());
    push
}

/// Константы сцены «3D» в раскладке `Push` из `include/space.slang`: столбцы обратной
/// матрицы камеры, глаз, время, адрес сцены (7.2), соотношение сторон, высота кадра, флаги
/// и номера картинок в общем списке текстур: буфера геометрии (7.3) и теней (7.4).
/// Картинки и буферы, которые читают и пишут проходы сцены «3D» (поля `Push` в
/// `include/space.slang`).
/// Что дают проходы сцены «3D» (add_space_passes): буфер геометрии, тени, цвет краёв,
/// цвет при уменьшенном разрешении или прямом выводе и (8.14б2) полигоны с их цветом и
/// флаги их чтения для освещения.
type SpacePasses = (
    ImageHandle,
    ImageHandle,
    Option<ImageHandle>,
    Option<ImageHandle>,
    Option<((ImageHandle, ImageHandle), u32)>,
    Option<ImageHandle>,
);

/// Номер теней для освещения (Л1): картинка теней в младших 16 битах, картинка отражений
/// плюс 1 — в старших (0 — отражений нет; shadow_slot и reflect_slot в space.slang).
fn shadow_slot(p: &PassContext, shadows: ImageHandle, reflect: Option<ImageHandle>) -> u32 {
    p.texture(shadows) | reflect.map_or(0, |r| (p.texture(r) + 1) << 16)
}

/// Номер полигонов для освещения с текстурами (8.14б2): картинка полигонов в младших 16
/// битах, их цвета — в старших (как mesh_slot и tint_slot в include/mesh.slang).
fn tint_slot(p: &PassContext, (meshes, colors): (ImageHandle, ImageHandle)) -> u32 {
    p.texture(meshes) | (p.texture(colors) << 16)
}

#[derive(Clone, Copy, Default)]
struct SpaceSlots {
    gbuffer: u32,
    shadows: u32,
    target: u32,
    cone: u32,
    meshes: u32,
    edges: vk::DeviceAddress,
}

/// Копирует картинку `from` (раскладка TRANSFER_SRC_OPTIMAL) в `to` (TRANSFER_DST_OPTIMAL)
/// целиком; размер обеих — `extent`.
///
/// # Safety
/// `cmd` записывается; картинки живы до конца кадра и в этих раскладках.
unsafe fn copy_whole(
    d: &ash::Device,
    cmd: vk::CommandBuffer,
    from: vk::Image,
    to: vk::Image,
    extent: vk::Extent2D,
) {
    let layers = vk::ImageSubresourceLayers::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .layer_count(1);
    let region = vk::ImageCopy::default()
        .src_subresource(layers)
        .dst_subresource(layers)
        .extent(vk::Extent3D {
            width: extent.width,
            height: extent.height,
            depth: 1,
        });
    // SAFETY: условия функции.
    unsafe {
        d.cmd_copy_image(
            cmd,
            from,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            to,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        );
    }
}

fn space_push(
    camera: &reyvec_sdf::Camera3D,
    extent: vk::Extent2D,
    time: f32,
    scene: vk::DeviceAddress,
    slots: SpaceSlots,
    flags: u32,
) -> [u8; 128] {
    let aspect = extent.width as f32 / extent.height.max(1) as f32;
    let inv = camera.inverse_view_proj(aspect).to_cols_array();
    let mut values = [0f32; 20];
    values[..16].copy_from_slice(&inv);
    values[16..19].copy_from_slice(&camera.eye.to_array());
    values[19] = time;
    let mut push = [0u8; 128];
    for (i, v) in values.into_iter().enumerate() {
        push[4 * i..4 * i + 4].copy_from_slice(&v.to_ne_bytes());
    }
    push[80..88].copy_from_slice(&scene.to_ne_bytes());
    push[88..92].copy_from_slice(&aspect.to_ne_bytes());
    push[92..96].copy_from_slice(&(extent.height.max(1) as f32).to_ne_bytes());
    let words = [
        flags,
        slots.gbuffer,
        slots.shadows,
        slots.target,
        slots.cone,
        slots.meshes,
    ];
    for (i, w) in words.into_iter().enumerate() {
        push[96 + 4 * i..100 + 4 * i].copy_from_slice(&w.to_ne_bytes());
    }
    push[120..128].copy_from_slice(&slots.edges.to_ne_bytes());
    push
}

/// Константы для `sdf_object.slang` (4.5): записи объектов, камера и режим (0 — цвет
/// в кадр сцены, 1 — доля закрытой точки в маску теней).
fn object_push(frame: FrameData, camera: reyvec_vector::Camera2D, mode: u32) -> [u8; 40] {
    let mut push = [0u8; 40];
    push[..8].copy_from_slice(&frame.objects_address.to_ne_bytes());
    push[8..16].copy_from_slice(&frame.blobs_address.to_ne_bytes());
    let values = [
        camera.center.x as f32,
        camera.center.y as f32,
        frame.aspect,
        camera.zoom as f32,
    ];
    for (i, v) in values.into_iter().enumerate() {
        push[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_ne_bytes());
    }
    push[32..36].copy_from_slice(&mode.to_ne_bytes());
    push
}

/// Конвейер SDF-объектов для маски теней: доля закрытой точки объединяется с маской,
/// как силуэты слоёв (`a + b − a·b`).
fn build_object_mask(
    ctx: &GpuContext,
    res: &GpuResources,
    shaders: &ShaderLibrary,
) -> Result<vk::Pipeline, GpuError> {
    let pair = shaders.get("sdf_object");
    graphics_pipeline_stencil(
        &ctx.device,
        res.bindless.pipeline_layout,
        &pair.vs,
        &pair.fs,
        field_format("light_mask"),
        Blend::Screen,
        vk::SampleCountFlags::TYPE_1,
        None,
    )
}

/// Формат картинки света (4.3): свет может быть ярче 1, поэтому с плавающей точкой.
const LIGHT_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
/// Буфер геометрии сцены «3D» (7.3): расстояние вдоль луча (32 бита, чтобы дальние точки
/// не теряли точность), материал и нормаль — упакованы в 8 байт на точку (7.20б,
/// `pack_gbuffer` в space.slang; было RGBA32F, 16 байт): его читают тени, поиск краёв,
/// края и освещение, и на встроенной видеокарте это заметная доля их времени.
const GBUFFER_FORMAT: vk::Format = vk::Format::R32G32_UINT;
/// Длины, с которых начинать лучи сцены «3D» (7.8): по точке на квадрат
/// [`CONE_TILE`]×[`CONE_TILE`] пикселей.
const CONE_FORMAT: vk::Format = vk::Format::R32_SFLOAT;
/// Глубина прохода «полигоны 3D» (7.6ж). D32 видеокарты умеют все.
const MESH_DEPTH_FORMAT: vk::Format = vk::Format::D32_SFLOAT;
/// Картинка «полигоны 3D» (7.18е2): упакованная точка — расстояние, материал и нормаль в
/// 8 байтах (`pack_mesh` в space.slang), вдвое меньше прежнего RGBA32F: с образцами MSAA
/// 2× цвет занимает столько же байт, сколько было без них (глубина D32 и 4× — больше).
const MESH_FORMAT: vk::Format = vk::Format::R32G32_UINT;
/// Картинка «цвет полигонов 3D» (8.14б2): цвет текстуры точки полигона. sRGB: 8 бит на
/// канал без полос в тёмном, видеокарта сама переводит в линейный при чтении.
const MESH_COLOR_FORMAT: vk::Format = vk::Format::R8G8B8A8_SRGB;
/// Флаг сцены «3D»: у картинки полигонов образцы MSAA (7.18е2); с [`SPACE_FLAG_MESH_X4`]
/// их четыре, без — два. Какой образец берёт луч края — таблица с бита
/// [`MESH_SAMPLE_SHIFT`] (как в space.slang).
const SPACE_FLAG_MESH_MS: u32 = 16;
const SPACE_FLAG_MESH_X4: u32 = 32;
const MESH_SAMPLE_SHIFT: u32 = 8;
/// Точки лучей краёв в пикселе, от его середины (как SUBPIXEL и SUBPIXEL_PAIR в
/// raymarch_edges.slang).
const EDGE_RAYS_4: [[f32; 2]; 4] = [
    [-0.125, -0.375],
    [0.375, -0.125],
    [0.125, 0.375],
    [-0.375, 0.125],
];
const EDGE_RAYS_2: [[f32; 2]; 2] = [[0.25, 0.25], [-0.25, -0.25]];
/// Стандартные точки образцов MSAA Vulkan (standardSampleLocations), от середины пикселя.
const SAMPLES_2: [[f32; 2]; 2] = [[0.25, 0.25], [-0.25, -0.25]];
const SAMPLES_4: [[f32; 2]; 4] = [
    [-0.125, -0.375],
    [0.375, -0.125],
    [-0.375, 0.125],
    [0.125, 0.375],
];

/// Образцы картинки полигонов (7.18е2) для лучей краёв: при `pairs` лучей два, иначе
/// четыре; столько же образцов, если видеокарта умеет (`counts`), иначе другое число
/// (тогда каждый луч берёт ближайший к своей точке образец), а без MSAA — без них.
/// Ответ — число образцов и флаги для констант.
fn mesh_samples(counts: vk::SampleCountFlags, pairs: bool) -> (Msaa, u32) {
    let (want, other) = if pairs {
        (Msaa::X2, Msaa::X4)
    } else {
        (Msaa::X4, Msaa::X2)
    };
    let Some(msaa) = [want, other]
        .into_iter()
        .find(|m| counts.contains(m.samples()))
    else {
        return (Msaa::Off, 0);
    };
    let rays: &[[f32; 2]] = if pairs { &EDGE_RAYS_2 } else { &EDGE_RAYS_4 };
    let (samples, x4): (&[[f32; 2]], u32) = if msaa == Msaa::X4 {
        (&SAMPLES_4, SPACE_FLAG_MESH_X4)
    } else {
        (&SAMPLES_2, 0)
    };
    let mut flags = SPACE_FLAG_MESH_MS | x4;
    for (k, r) in rays.iter().enumerate() {
        let distance = |s: &[f32; 2]| (s[0] - r[0]).powi(2) + (s[1] - r[1]).powi(2);
        let nearest = (0..samples.len())
            .min_by(|&a, &b| distance(&samples[a]).total_cmp(&distance(&samples[b])))
            .unwrap_or(0) as u32;
        flags |= nearest << (MESH_SAMPLE_SHIFT + 2 * k as u32);
    }
    (msaa, flags)
}
/// Флаг сцены «3D»: у «реймарчинга» есть буфер геометрии полигонов (как в raymarch.slang).
const SPACE_FLAG_MESHES: u32 = 1;
/// Флаг сцены «3D»: края форм сглажены (7.6о), «сцена» берёт их цвет из картинки краёв.
const SPACE_FLAG_EDGES: u32 = 2;
/// Флаг сцены «3D»: края по два луча на пиксель вместо четырёх (7.15) — при уменьшенном
/// разрешении 3D, где растяжение и так смягчает края (как в space.slang).
const SPACE_FLAG_EDGE_PAIRS: u32 = 4;
/// Флаг сцены «3D»: тени ламп от треугольников по картам теней (7.9б); номер картинки
/// карт — в старших 16 битах флагов (как в space.slang).
const SPACE_FLAG_SHADOW_MAP: u32 = 8;
/// Флаг вывода «3D» прямо в окно (7.20а): шум против полос, как у обычного «вывода», — у
/// растяжения в проходе «вывод» (raymarch_upscale.slang) и у «освещения 3D» при 100 %
/// (raymarch_shade.slang).
const SPACE_FLAG_DITHER: u32 = 64;
/// Флаг «вывода» прямого вывода «3D»: в поле `cone` — картинка свечения (8.16,
/// UPSCALE_FLAG_GLOW в raymarch_upscale.slang).
const UPSCALE_FLAG_GLOW: u32 = 256;
/// Освещение умножает цвет материалов с текстурой на «цвет полигонов 3D» (8.14б2): её
/// номер — старшие 16 бит `meshes` в константах.
const SPACE_FLAG_MESH_COLOR: u32 = 128;
/// Карта тени лампы (7.9б): расстояние от лампы до ближней поверхности.
const SHADOW_MAP_FORMAT: vk::Format = vk::Format::R32_SFLOAT;
/// Сторона карты тени лампы, точек.
const SHADOW_MAP_SIZE: u32 = 1024;
/// Цвет краёв форм сцены «3D» (7.6о); прозрачность 0 — пиксель не на краю.
const EDGE_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
/// Картинка отражений (Л1, raymarch_reflect.slang): цвет может быть ярче 1.
const REFLECT_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
/// Флаг прохода отражений (Л2, REFLECT_FLAG_ROUGH в raymarch_reflect.slang): у
/// шероховатых — луч на квадрат 2×2, остальное даст размытие.
const REFLECT_FLAG_ROUGH: u32 = 64;
/// Флаг размытия отражений (raymarch_reflect_blur.slang): по столбцу, а не по строке.
const REFLECT_BLUR_VERTICAL: u32 = 2;
/// Сторона квадрата пикселей, который накрывает один конус (как в raymarch_cone.slang).
const CONE_TILE: u32 = 8;
/// Освещённая сцена «3D» в уменьшенном разрешении (7.14), до растяжения на кадр.
/// Флаг прохода «путь 3D»: режим «качество», путь от буфера геометрии (PATH_LIVE в
/// raymarch_path.slang).
const PATH_LIVE: u32 = 16;
/// Флаг прохода «путь 3D»: прямой свет первой точки — ReSTIR DI (PATH_RESTIR).
const PATH_RESTIR: u32 = 32;
/// Флаг прохода «путь 3D»: свет для шумодава отдельно от цвета первой точки (PATH_SPLIT).
const PATH_SPLIT: u32 = 64;
/// Флаг прохода «путь 3D»: отражённый свет первой точки — ReSTIR GI (PATH_GI).
const PATH_GI: u32 = 128;
/// Флаг прохода ReSTIR: «ReSTIR GI: соседи» вместо «кандидатов» (как в raymarch_restir.slang).
const RESTIR_GI_NEIGHBORS: u32 = 1;
/// Флаг прохода «путь 3D»: кэш света (PATH_CACHE в raymarch_path.slang).
const PATH_CACHE: u32 = 256;
/// Флаг прохода «путь 3D»: новый отскок ReSTIR GI у одного пикселя квадрата 2×2 за кадр;
/// группы запуска — по месту в квадрате, их число по сторонам чётное (PATH_GI_QUARTER).
const PATH_GI_QUARTER: u32 = 512;
/// Флаг прохода «путь 3D»: карта кэша солнца готова, её номер — в старших 16 битах флагов
/// (PATH_SUN_STATIC в raymarch_path.slang).
const PATH_SUN_STATIC: u32 = 1024;
/// Флаги «ReSTIR: кандидаты» для «кэш света: сводка»: свести, стереть (raymarch_restir.slang).
const CACHE_RESOLVE: u32 = 2;
const CACHE_CLEAR: u32 = 4;
/// Ячеек кэша света и сколько их в строке сетки запуска сводки (CACHE_SIZE, CACHE_ROW).
const CACHE_ENTRIES: u32 = 1 << 21;
const CACHE_ROW: u32 = 2048;
/// Виды проходов шумодава (как DENOISE_* в raymarch_denoise.slang) и число размытий.
const DENOISE_TEMPORAL: u32 = 1;
const DENOISE_ATROUS: u32 = 2;
const DENOISE_COMPOSE: u32 = 3;
const DENOISE_PASSES: u32 = 4;
const SPACE_COLOR_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;
/// Тени сцены «3D» (7.4): солнце, затенение в углах и две лампы — доли от 0 до 1.
const SHADOW3D_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

/// Формат картинок свечения: яркость выше белого нужна, прозрачность нет.
const BLOOM_FORMAT: vk::Format = vk::Format::R16G16B16A16_SFLOAT;

/// Сколько ступеней в цепочке свечения: от половины кадра до 1/32 (у 1920×1009 это
/// 60×32 точки, свечение расходится примерно на десятую часть экрана).
const BLOOM_LEVELS: usize = 5;

/// С какой яркости начинается свечение (1 — белый; плавно с 0,5 ниже).
const GLOW_THRESHOLD: f32 = 1.0;

/// Сила свечения при выводе. Цепочка складывает все ступени, поэтому их сумма примерно
/// в BLOOM_LEVELS раз ярче ярких мест.
const GLOW_STRENGTH: f32 = 0.08;

/// Флаги вывода (`present.slang`).
const PRESENT_GLOW: u32 = 1;
const PRESENT_DITHER: u32 = 2;

/// Размеры ступеней свечения для кадра `frame`: половина, четверть, … (не меньше 1).
fn bloom_sizes(frame: vk::Extent2D) -> Vec<vk::Extent2D> {
    (1..=BLOOM_LEVELS as u32)
        .map(|k| field_size(frame, 1 << k))
        .collect()
}

/// Во сколько раз картинка света меньше кадра по каждой стороне (поле может быть ещё
/// меньше, свет читает его со смешиванием соседних точек).
const LIGHT_DOWNSCALE: u32 = 2;

/// Шейдеры поля расстояний (4.2) по порядку проходов.
const FIELD_SHADERS: [&str; 5] = [
    "light_mask",
    "light_mask_layer",
    "jfa_seed",
    "jfa_step",
    "jfa_field",
];

/// Во сколько раз поле расстояний меньше кадра по каждой стороне на видеокарте этого
/// типа. Jump flooding упирается в память: на встроенной Radeon поле в половину кадра
/// стоило 4 мс (узкое место света 2), в четверть — вчетверо меньше точек. Мягким теням
/// такой точности хватает; резкие края рисует векторный слой.
pub(crate) fn field_downscale_for(kind: AdapterKind) -> u32 {
    match kind {
        AdapterKind::Integrated => 4,
        _ => 2,
    }
}

/// Формат картинки, в которую рисует шейдер поля `name`: маска — 8 бит, семена — две
/// координаты пикселя (половинные числа точны до 2048, а поле не шире), поле — одно
/// число со знаком.
fn field_format(name: &str) -> vk::Format {
    match name {
        "light_mask" | "light_mask_layer" => vk::Format::R8_UNORM,
        "jfa_seed" | "jfa_step" => vk::Format::R16G16_SFLOAT,
        _ => vk::Format::R16_SFLOAT,
    }
}

/// Прямоугольник кадра `rect` в точках маски, которая в `downscale` раз меньше кадра
/// (с округлением наружу), внутри маски размером `size`.
fn mask_rect(rect: vk::Rect2D, downscale: u32, size: vk::Extent2D) -> vk::Rect2D {
    let ds = downscale.max(1) as i32;
    let x0 = rect.offset.x.max(0) / ds;
    let y0 = rect.offset.y.max(0) / ds;
    let x1 = ((rect.offset.x + rect.extent.width as i32 + ds - 1) / ds).min(size.width as i32);
    let y1 = ((rect.offset.y + rect.extent.height as i32 + ds - 1) / ds).min(size.height as i32);
    vk::Rect2D {
        offset: vk::Offset2D { x: x0, y: y0 },
        extent: vk::Extent2D {
            width: (x1 - x0).max(1) as u32,
            height: (y1 - y0).max(1) as u32,
        },
    }
}

/// Размер поля расстояний для кадра `frame`, если поле в `downscale` раз меньше.
fn field_size(frame: vk::Extent2D, downscale: u32) -> vk::Extent2D {
    vk::Extent2D {
        width: frame.width.div_ceil(downscale).max(1),
        height: frame.height.div_ceil(downscale).max(1),
    }
}

/// Шаги jump flooding для картинки `size`: от половины большей стороны (степень двойки)
/// до 1, и ещё раз 1 (как `reyvec_sdf::jump_flood`).
fn jfa_steps(size: vk::Extent2D) -> Vec<i32> {
    let mut steps = Vec::new();
    let mut step = size.width.max(size.height).next_power_of_two() / 2;
    while step >= 1 {
        steps.push(step as i32);
        step /= 2;
    }
    steps.push(1);
    steps
}

/// Конвейеры поля расстояний.
#[derive(Default)]
struct FieldPipelines {
    mask: vk::Pipeline,
    /// Силуэты слоёв, отбрасывающих тень, поверх маски.
    mask_layer: vk::Pipeline,
    seed: vk::Pipeline,
    step: vk::Pipeline,
    field: vk::Pipeline,
}

impl FieldPipelines {
    fn slot(&mut self, name: &str) -> &mut vk::Pipeline {
        match name {
            "light_mask" => &mut self.mask,
            "light_mask_layer" => &mut self.mask_layer,
            "jfa_seed" => &mut self.seed,
            "jfa_step" => &mut self.step,
            _ => &mut self.field,
        }
    }
}

fn build(
    ctx: &GpuContext,
    res: &GpuResources,
    shaders: &ShaderLibrary,
    name: &str,
    format: vk::Format,
    msaa: Msaa,
    stencil: Option<vk::Format>,
) -> Result<vk::Pipeline, GpuError> {
    let pair = shaders.get(name);
    let blend = match name {
        "sprite" => Blend::Alpha,
        // Силуэты слоёв объединяются с маской: a + b − a·b.
        "light_mask_layer" => Blend::Screen,
        // SDF-объекты с мягким краем поверх фона.
        "sdf_object" => Blend::Alpha,
        // Частицы: мягкие кружки поверх сцены.
        "particles" => Blend::Alpha,
        _ => Blend::Opaque,
    };
    graphics_pipeline_stencil(
        &ctx.device,
        res.bindless.pipeline_layout,
        &pair.vs,
        &pair.fs,
        format,
        blend,
        msaa.samples(),
        stencil.map(|format| Stencil {
            format,
            // Полигоны сцены «3D» (7.6ж) — с глубиной, остальным трафарет не нужен.
            usage: if name == "mesh3d" || name == "mesh_shadow" {
                StencilUse::Depth
            } else {
                StencilUse::Ignore
            },
        }),
    )
}

/// Конвейер «полигоны 3D» с цветом текстур (8.14б2, `mesh3d_color.slang`): две цели —
/// упакованная точка и цвет полигонов.
fn build_mesh_color(
    ctx: &GpuContext,
    res: &GpuResources,
    shaders: &ShaderLibrary,
    msaa: Msaa,
) -> Result<vk::Pipeline, GpuError> {
    let pair = shaders.get("mesh3d_color");
    crate::pipeline::graphics_pipeline_targets(
        &ctx.device,
        res.bindless.pipeline_layout,
        &pair.vs,
        &pair.fs,
        &[MESH_FORMAT, MESH_COLOR_FORMAT],
        Blend::Opaque,
        msaa.samples(),
        Some(Stencil {
            format: MESH_DEPTH_FORMAT,
            usage: StencilUse::Depth,
        }),
    )
}

/// Формат трафарета для прохода сцены: первый, который видеокарта умеет как цель рисования.
/// Только трафарет (S8) экономнее всего; AMD не умеет D24S8, поэтому есть и D32S8.
/// Формат кадра сцены: [`COMPACT_SCENE_FORMAT`], если видеокарта умеет в него рисовать
/// со смешиванием, читать его в шейдере и делать MSAA со всеми числами точек `msaa_counts`;
/// иначе [`LAYER_FORMAT`].
fn pick_scene_format(ctx: &GpuContext, msaa_counts: vk::SampleCountFlags) -> vk::Format {
    let format = COMPACT_SCENE_FORMAT;
    // SAFETY: physical получен из этого экземпляра.
    let features = unsafe {
        ctx.instance()
            .get_physical_device_format_properties(ctx.physical, format)
    }
    .optimal_tiling_features;
    let needed = vk::FormatFeatureFlags::COLOR_ATTACHMENT
        | vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND
        | vk::FormatFeatureFlags::SAMPLED_IMAGE;
    // SAFETY: physical получен из этого экземпляра.
    let samples = unsafe {
        ctx.instance().get_physical_device_image_format_properties(
            ctx.physical,
            format,
            vk::ImageType::TYPE_2D,
            vk::ImageTiling::OPTIMAL,
            vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            vk::ImageCreateFlags::empty(),
        )
    }
    .map_or(vk::SampleCountFlags::empty(), |p| p.sample_counts);
    if features.contains(needed) && samples.contains(msaa_counts) {
        format
    } else {
        LAYER_FORMAT
    }
}

/// Числа образцов MSAA для картинки «полигоны 3D» (7.18е2): рисовать в неё с глубиной и
/// читать её целыми числами в шейдере; только при стандартных точках образцов — лучи
/// краёв знают, где они. Пусто — без образцов.
fn pick_mesh_counts(ctx: &GpuContext, limits: &vk::PhysicalDeviceLimits) -> vk::SampleCountFlags {
    if limits.standard_sample_locations == vk::FALSE {
        return vk::SampleCountFlags::empty();
    }
    let image = |format, usage| {
        // SAFETY: physical получен из этого экземпляра.
        unsafe {
            ctx.instance().get_physical_device_image_format_properties(
                ctx.physical,
                format,
                vk::ImageType::TYPE_2D,
                vk::ImageTiling::OPTIMAL,
                usage,
                vk::ImageCreateFlags::empty(),
            )
        }
        .map_or(vk::SampleCountFlags::empty(), |p| p.sample_counts)
    };
    limits.framebuffer_color_sample_counts
        & limits.framebuffer_depth_sample_counts
        & limits.sampled_image_integer_sample_counts
        & image(
            MESH_FORMAT,
            vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
        )
        & image(
            MESH_DEPTH_FORMAT,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
        )
        & (vk::SampleCountFlags::TYPE_2 | vk::SampleCountFlags::TYPE_4)
}

pub(crate) fn pick_stencil_format(ctx: &GpuContext) -> Result<vk::Format, GpuError> {
    let candidates = [
        vk::Format::S8_UINT,
        vk::Format::D24_UNORM_S8_UINT,
        vk::Format::D32_SFLOAT_S8_UINT,
    ];
    candidates
        .into_iter()
        .find(|&f| {
            // SAFETY: physical получен из этого экземпляра.
            let props = unsafe {
                ctx.instance()
                    .get_physical_device_format_properties(ctx.physical, f)
            };
            props
                .optimal_tiling_features
                .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
        })
        .ok_or_else(|| {
            GpuError::NoSuitableAdapter(
                "видеокарта не умеет ни один формат трафарета (S8, D24S8, D32S8)".into(),
            )
        })
}

/// Шахматная доска `size × size` с клетками по `cell` пикселей, RGBA8 sRGB.
pub(crate) fn checker_pixels(size: u32, cell: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let light = ((x / cell) + (y / cell)).is_multiple_of(2);
            let c: [u8; 4] = if light {
                [235, 225, 250, 255]
            } else {
                [90, 60, 150, 255]
            };
            out.extend_from_slice(&c);
        }
    }
    out
}

/// Белый круг с мягким краем, прозрачный снаружи, RGBA8.
pub(crate) fn disk_pixels(size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let r = size as f32 * 0.5;
    let edge = 1.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - r;
            let dy = y as f32 + 0.5 - r;
            // Расстояние до границы круга: SDF круга. Плавный переход на краю = сглаживание.
            let sdf = (dx * dx + dy * dy).sqrt() - (r - edge);
            let alpha = (0.5 - sdf / edge).clamp(0.0, 1.0);
            out.extend_from_slice(&[255, 255, 255, (alpha * 255.0).round() as u8]);
        }
    }
    out
}

/// Красная рамка по краю окна (ошибка шейдера): слева, справа, сверху, снизу.
fn error_frame(aspect: f32, white: TextureId, out: &mut Vec<Sprite>) {
    let w = 0.03;
    let red = [1.0, 0.05, 0.05, 1.0];
    let bars = [
        ([-aspect + w / 2.0, 0.0], [w, 2.0]),
        ([aspect - w / 2.0, 0.0], [w, 2.0]),
        ([0.0, 1.0 - w / 2.0], [2.0 * aspect, w]),
        ([0.0, -1.0 + w / 2.0], [2.0 * aspect, w]),
    ];
    for (pos, size) in bars {
        out.push(Sprite {
            pos,
            size,
            tint: red,
            rotation: 0.0,
            texture: white.0,
            sampler: SamplerKind::Nearest as u32,
            pad: 0,
        });
    }
}

fn hue_to_rgb(h: f32) -> [f32; 3] {
    let f = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        1.0 - (k.min(4.0 - k).clamp(0.0, 1.0))
    };
    [f(5.0), f(3.0), f(1.0)]
}

/// Частицы новых событий игры: каждое событие даёт их один раз, хотя лежит в нескольких
/// снимках подряд (`EventCursor`, Д.6).
fn event_particles(
    events: &[(u64, reyvec_frame::GameEvent)],
    cursor: &mut reyvec_frame::EventCursor,
) -> Vec<crate::particles::Particle> {
    cursor
        .fresh(events)
        .into_iter()
        .flat_map(|(step, i, event)| crate::particles::burst(&event, step * 31 + i as u64))
        .collect()
}

/// Откуда бьёт фонтан для замера: чуть выше героя или из середины экрана.
fn fountain_at(player: Option<[f64; 2]>, camera: reyvec_vector::Camera2D) -> [f32; 2] {
    match player {
        Some(p) => [p[0] as f32, p[1] as f32 + 0.3],
        None => [camera.center.x as f32, camera.center.y as f32],
    }
}

/// Значки над моделями (И.9б): точка над верхом каждой на экране и видна ли она из
/// камеры. Луч идёт от ближней плоскости камеры через эту точку экрана — так и для
/// плоской камеры. Стены проверяются у каждого [`MARK_TURNS`]-го значка за кадр (у
/// своей четверти в кадре `turn`), остальные берут ответ прошлых кадров `before`: на
/// заводе 96 значков стоят около 1,2 мс процессора, четверть — около 0,3 мс. Значок
/// прячется за стеной с опозданием до трёх кадров.
fn space_marks(
    space: &reyvec_space::SpaceScene,
    frame: &reyvec_space::SpaceFrame,
    camera: &reyvec_sdf::Camera3D,
    time: f32,
    aspect: f32,
    (before, turn): (&[SpaceMark], usize),
) -> Vec<SpaceMark> {
    let sight = frame.sight();
    let on_screen = |p: [f32; 2]| p[0].abs() <= 1.2 && p[1].abs() <= 1.2;
    space
        .model_tops(time)
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let point = m.top + glam::Vec3::Y * MARK_LIFT;
            let at = camera.project(point, aspect).map(|p| [p.x, p.y]);
            let old = before
                .get(i)
                .filter(|b| b.name == m.name && (i + turn) % MARK_TURNS != 0);
            // За краем экрана лучи не нужны: значка там всё равно нет.
            let seen = at.is_some_and(|p| {
                on_screen(p)
                    && match old {
                        // Прошлый ответ годится, только если тогда стены проверяли.
                        Some(b) if b.at.is_some_and(on_screen) => b.seen,
                        _ => {
                            let (origin, _) = camera.ray(p, aspect);
                            sight.mark_seen(point, origin)
                        }
                    }
            });
            SpaceMark {
                name: m.name,
                at,
                seen,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_rect_in_mask_points_rounds_outward() {
        let r = |x, y, width, height| vk::Rect2D {
            offset: vk::Offset2D { x, y },
            extent: vk::Extent2D { width, height },
        };
        let size = vk::Extent2D {
            width: 480,
            height: 253,
        };
        assert_eq!(mask_rect(r(10, 21, 7, 4), 4, size), r(2, 5, 3, 2));
        assert_eq!(mask_rect(r(8, 20, 8, 4), 4, size), r(2, 5, 2, 1));
        // У края кадра не выходит за маску.
        assert_eq!(mask_rect(r(1900, 1000, 20, 9), 4, size), r(475, 250, 5, 3));
    }

    #[test]
    fn bloom_levels_halve_down_to_a_thirty_second() {
        let frame = vk::Extent2D {
            width: 1920,
            height: 1009,
        };
        let sizes: Vec<(u32, u32)> = bloom_sizes(frame)
            .iter()
            .map(|s| (s.width, s.height))
            .collect();
        assert_eq!(
            sizes,
            [(960, 505), (480, 253), (240, 127), (120, 64), (60, 32)]
        );
        // Даже у крошечного кадра ступени не пропадают до нуля.
        let tiny = bloom_sizes(vk::Extent2D {
            width: 3,
            height: 1,
        });
        assert!(tiny.iter().all(|s| s.width >= 1 && s.height >= 1));
    }

    #[test]
    fn field_is_half_size_and_steps_reach_one() {
        let frame = vk::Extent2D {
            width: 1920,
            height: 1009,
        };
        let size = field_size(frame, field_downscale_for(AdapterKind::Discrete));
        assert_eq!((size.width, size.height), (960, 505));
        let small = field_size(frame, field_downscale_for(AdapterKind::Integrated));
        assert_eq!((small.width, small.height), (480, 253));
        assert_eq!(jfa_steps(small).len(), 10);
        assert_eq!(jfa_steps(size), [512, 256, 128, 64, 32, 16, 8, 4, 2, 1, 1]);
        let tiny = field_size(
            vk::Extent2D {
                width: 1,
                height: 1,
            },
            4,
        );
        assert_eq!((tiny.width, tiny.height), (1, 1));
        assert_eq!(jfa_steps(tiny), [1]);
    }

    #[test]
    fn msaa_defaults_and_cycle() {
        assert_eq!(Msaa::for_adapter(AdapterKind::Integrated), Msaa::X2);
        assert_eq!(Msaa::for_adapter(AdapterKind::Discrete), Msaa::X4);
        assert_eq!(Msaa::for_adapter(AdapterKind::Cpu), Msaa::X4);
        let mut m = Msaa::Off;
        let mut seen = Vec::new();
        for _ in 0..4 {
            m = m.next();
            seen.push(m);
        }

        assert_eq!(seen, [Msaa::X2, Msaa::X4, Msaa::X8, Msaa::Off]);
        // Видеокарта без 2×: берётся ближайшее меньшее.
        let no_x2 = vk::SampleCountFlags::TYPE_1 | vk::SampleCountFlags::TYPE_4;
        assert_eq!(Msaa::X2.supported(no_x2), Msaa::Off);
        assert_eq!(Msaa::X8.supported(no_x2), Msaa::X4);
        assert_eq!(Msaa::from_name("2"), Some(Msaa::X2));
    }

    /// Режим «треугольники» сам (8.20д): только на встроенной видеокарте.
    #[test]
    fn space_triangles_by_adapter() {
        assert!(space_triangles_for_adapter(AdapterKind::Integrated));
        assert!(!space_triangles_for_adapter(AdapterKind::Discrete));
        assert!(!space_triangles_for_adapter(AdapterKind::Cpu));
    }

    /// Разрешение 3D (7.14): на встроенной половина, у нечётных сторон с запасом.
    #[test]
    fn space_scale_by_adapter() {
        assert_eq!(
            SpaceScale::for_adapter(AdapterKind::Integrated),
            SpaceScale::Half
        );
        assert_eq!(
            SpaceScale::for_adapter(AdapterKind::Discrete),
            SpaceScale::Full
        );
        let e = vk::Extent2D {
            width: 1921,
            height: 1081,
        };
        assert_eq!(SpaceScale::Full.apply(e), e);
        let half = SpaceScale::Half.apply(e);
        assert_eq!((half.width, half.height), (961, 541));
        let three = SpaceScale::ThreeQuarters.apply(e);
        assert_eq!((three.width, three.height), (1441, 811));
    }

    #[test]
    fn layer_images_are_rect_sized_with_headroom() {
        let e = |width, height| vk::Extent2D { width, height };
        let frame = e(1920, 1009);
        assert_eq!(layer_image_size(e(1, 1), frame), e(128, 128));
        assert_eq!(layer_image_size(e(130, 128), frame), e(256, 128));
        // Не больше кадра, но и не меньше прямоугольника.
        assert_eq!(layer_image_size(e(1900, 1000), frame), e(1920, 1009));
        assert_eq!(layer_image_size(e(100, 50), e(90, 40)), e(100, 50));
    }

    #[test]
    fn sprite_layout_matches_std430() {
        assert_eq!(SPRITE_SIZE, 48);
        let s = Sprite {
            pos: [1.0, 2.0],
            size: [3.0, 4.0],
            tint: [0.5; 4],
            rotation: 0.25,
            texture: 7,
            sampler: 1,
            pad: 0,
        };
        let b = s.to_bytes();
        assert_eq!(&b[0..4], &1.0f32.to_ne_bytes());
        assert_eq!(&b[36..40], &7u32.to_ne_bytes());
        assert_eq!(&b[40..44], &1u32.to_ne_bytes());
    }

    #[test]
    fn checker_alternates() {
        let px = checker_pixels(32, 16);
        let at = |x: usize, y: usize| px[(y * 32 + x) * 4];
        assert_ne!(at(0, 0), at(16, 0));
        assert_eq!(at(0, 0), at(16, 16));
    }

    #[test]
    fn disk_is_opaque_inside_and_clear_outside() {
        let px = disk_pixels(64);
        let alpha = |x: usize, y: usize| px[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha(32, 32), 255);
        assert_eq!(alpha(0, 0), 0);
    }

    #[test]
    fn hues_are_bright() {
        assert_eq!(hue_to_rgb(0.0), [1.0, 0.0, 0.0]);
        let [r, g, b] = hue_to_rgb(1.0 / 3.0);
        assert!(g > 0.99 && r < 0.01 && b < 0.01);
    }
}
