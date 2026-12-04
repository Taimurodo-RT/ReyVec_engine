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
    /// Для встроенного примера не нужна (её даёт игра, [`crate::GamePort::example_file`]).
    pub scene_dir: Option<std::path::PathBuf>,
    /// Текст файла объёмной сцены «3D» (RON, этап 7.5). Без него — пример `scenes/3d/space.ron`.
    pub space: Option<std::sync::Arc<str>>,
    /// Папка файла сцены «3D»: от неё считаются пути к моделям glTF (8.14). Без неё — от
    /// рабочей папки.
    pub space_dir: Option<std::path::PathBuf>,
}

impl UserFiles {
    /// Текст сцены «из файла» и папка, от которой считать пути в нём.
    /// Своего файла нет — пример игры (`game`, обычно «первая комната»).
    pub fn scene_text<'a>(
        &'a self,
        game: &dyn crate::GamePort,
    ) -> (&'a str, Option<&'a std::path::Path>) {
        match &self.scene {
            Some(text) => (text, self.scene_dir.as_deref()),
            None => {
                let (text, dir) = game.example_file();
                (text, Some(dir))
            }
        }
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
    space_view: reyvec_sdf::view3d::ViewCullStats,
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
    space: reyvec_sdf::SpaceScene,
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
                space: reyvec_sdf::SpaceScene::default(),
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

    /// Первые файлы сцен (из `files` или примеры): хозяин зовёт сразу после
    /// [`Self::new`], игра принимает их миры.
    pub fn load_files(&mut self, game: &mut dyn crate::GamePort, files: &UserFiles) {
        let (text, dir) = files.scene_text(game);
        self.set_scene_file(game, text, dir);
        self.set_space_file(
            game,
            files
                .space
                .as_deref()
                .unwrap_or(reyvec_sdf::space_file::EXAMPLE),
            files.space_dir.as_deref(),
        );
    }

    /// Читает текст файла сцены для сцены «из файла». Если в нём ошибка, остаётся прошлая
    /// сцена, а ошибка видна через [`Demo::scene_error`]. Новые формы фигур нарезаются
    /// здесь же и едут на видеокарту в следующем кадре.
    pub fn set_scene_file(
        &mut self,
        game: &mut dyn crate::GamePort,
        text: &str,
        dir: Option<&std::path::Path>,
    ) {
        let _zone = crate::cpu_zone!("файл сцены");
        let accepted = game.set_file(text, dir, &mut self.vector2d.vector_demo.library);
        if let Some(accepted) = accepted {
            self.on_accepted(accepted);
        }
    }

    /// Читает текст файла сцены «3D» (7.5); пути к моделям glTF — от папки `dir`. Если в
    /// нём ошибка, остаётся прошлая сцена, а ошибка видна через [`Demo::space_error`].
    pub fn set_space_file(
        &mut self,
        game: &mut dyn crate::GamePort,
        text: &str,
        dir: Option<&std::path::Path>,
    ) {
        match reyvec_sdf::SpaceScene::parse_in(text, dir) {
            Ok(space) => {
                tracing::info!(
                    "Сцена 3D из файла: предметов {}, моделей {}",
                    space.object_count(),
                    space.mesh_count()
                );
                for note in &space.notes {
                    tracing::info!("Сцена 3D: {note}");
                }
                // Камера из файла ставится, когда её запись поменялась (или появилась):
                // правка остального файла не сбивает полёт.
                if space.camera != self.space3d.space.camera {
                    self.space3d.space_camera = space.home_camera();
                }
                // Физика (9.15) — заново: предметы с телом снова на местах из файла.
                if !game.space_accept(&space) {
                    return;
                }
                self.space3d.space = space;
                // Сетки форм — заново, когда понадобятся (режим «треугольники»).
                self.space3d.space_meshes = None;
                self.space3d.space_meshes_job = None;
                self.space3d.space_meshes_stale = true;
                self.space3d.field_textures_stale = true;
            }
            Err(e) => game.space_reject(e),
        }
    }

    /// Запускает в фоне постройку сеток форм сцены (8.20а), если они нужны (включён режим
    /// «треугольники») и ещё не строились для этой сцены. Без режима не строятся: это
    /// секунды работы всех ядер процессора. Прежняя постройка, если не закончилась, просто
    /// досчитает и будет забыта.
    fn start_space_meshes(&mut self) {
        if !self.space3d.space_triangles || !self.space3d.space_meshes_stale {
            return;
        }
        self.space3d.space_meshes_stale = false;
        let shapes = self.space3d.space.frame(0.0).shapes;
        // Меняющиеся во времени формы (8.20е) остаются лучам: сетка строится один раз.
        let skip = self.space3d.space.morphing();
        self.space3d.space_meshes = None;
        self.space3d.space_meshes_job = std::thread::Builder::new()
            .name("сетки 3D".into())
            .spawn(move || {
                let started = std::time::Instant::now();
                let settings = reyvec_sdf::shape_mesh::MeshSettings::default();
                let meshes = reyvec_sdf::shape_mesh::mesh_shapes_except(&shapes, &settings, &skip);
                tracing::info!(
                    "Сетки 3D: форм {}, с сеткой {}, разных сеток {}, треугольников {} ({:.0} мс)",
                    shapes.len(),
                    meshes.instances.iter().flatten().count(),
                    meshes.unique,
                    meshes.triangles,
                    started.elapsed().as_secs_f64() * 1000.0
                );
                meshes
            })
            .map_err(|e| tracing::warn!("Сетки 3D: поток не запустился: {e}"))
            .ok();
    }

    /// Забирает готовые сетки форм сцены, если фоновая постройка закончилась.
    fn poll_space_meshes(&mut self) {
        self.start_space_meshes();
        if self
            .space3d
            .space_meshes_job
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
            && let Some(job) = self.space3d.space_meshes_job.take()
        {
            match job.join() {
                Ok(meshes) => {
                    self.space3d.space_meshes = Some(meshes);
                    self.space3d.space_meshes_generation += 1;
                }
                Err(_) => tracing::warn!("Сетки 3D: постройка упала"),
            }
        }
    }

    /// Режим «треугольники» для 3D (8.20б). По умолчанию — по видеокарте
    /// ([`space_triangles_for_adapter`], 8.20д).
    pub fn space_triangles(&self) -> bool {
        self.space3d.space_triangles
    }

    /// Включает и выключает режим «треугольники» со следующего кадра.
    pub fn set_space_triangles(&mut self, on: bool) {
        self.space3d.space_triangles = on;
    }

    /// Буфер сеток из форм на видеокарте: убирает прежний, если сетки сменились, и
    /// грузит новые, когда они построены.
    fn sync_shape_buffer(&mut self, ctx: &GpuContext, res: &mut GpuResources) {
        let current = self
            .space3d
            .space_meshes
            .as_ref()
            .map(|_| self.space3d.space_meshes_generation);
        if self.space3d.shape_buffer.as_ref().map(|b| b.source) != current
            && let Some(old) = self.space3d.shape_buffer.take()
        {
            res.destroy_buffer(old.id);
        }
        let Some(meshes) = self.space3d.space_meshes.as_ref() else {
            return;
        };
        if self.space3d.shape_buffer.is_some() || meshes.meshes.is_empty() {
            return;
        }
        let (words, ranges) = crate::space::shape_mesh_words(&meshes.meshes);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let made = res
            .create_buffer(
                ctx,
                bytes.len() as u64,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS
                    | vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuOnly,
                "сетки из форм 3D",
            )
            .and_then(|id| match res.upload_buffer(ctx, id, &bytes) {
                Ok(()) => Ok(id),
                Err(e) => {
                    res.destroy_buffer(id);
                    Err(e)
                }
            });
        match made {
            Ok(id) => {
                let bounds = meshes
                    .meshes
                    .iter()
                    .map(|m| {
                        let (lo, hi) = m.positions.iter().fold(
                            (glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN)),
                            |(lo, hi), &p| (lo.min(p), hi.max(p)),
                        );
                        let c = (lo + hi) * 0.5;
                        (c, (hi - c).length())
                    })
                    .collect();
                self.space3d.shape_buffer = Some(ShapeBuffer {
                    id,
                    ranges,
                    bounds,
                    source: current.unwrap_or(0),
                });
            }
            Err(e) => {
                tracing::warn!("Сетки 3D: буфер не создан: {e}");
                // Не пытаться каждый кадр: сетки забываются до следующей сцены.
                self.space3d.space_meshes = None;
            }
        }
    }

    /// Идёт ли режим «треугольники»: включён и сетки сцены на видеокарте.
    fn triangles_on(&self) -> bool {
        self.space3d.space_triangles && self.space3d.shape_buffer.is_some()
    }

    /// Ждёт фоновую постройку сеток (тесты: кадр снимается сразу после чтения файла).
    #[cfg(test)]
    pub(crate) fn wait_space_meshes(&mut self) {
        self.start_space_meshes();
        if let Some(job) = self.space3d.space_meshes_job.take()
            && let Ok(meshes) = job.join()
        {
            self.space3d.space_meshes = Some(meshes);
            self.space3d.space_meshes_generation += 1;
        }
    }

    /// Сетки форм сцены «3D», если уже построены.
    pub fn space_meshes(&self) -> Option<&reyvec_sdf::shape_mesh::SceneMeshes> {
        self.space3d.space_meshes.as_ref()
    }

    /// Загружает текстуры моделей сцены «3D» (8.14б2), если сцена сменилась, и убирает
    /// прежние. Ответ — номер картинки каждой текстуры сцены в общем списке (None — не
    /// загрузилась: материал рисуется своим цветом, причина в журнале).
    fn sync_space_textures(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
    ) -> Vec<Option<u32>> {
        let same = self.space3d.space_textures.len() == self.space3d.space.textures.len()
            && self
                .space3d
                .space_textures
                .iter()
                .zip(&self.space3d.space.textures)
                .all(|((old, _), new)| std::sync::Arc::ptr_eq(old, new));
        if !same {
            for (_, id) in self.space3d.space_textures.drain(..) {
                if let Some(id) = id {
                    res.destroy_texture(id);
                }
            }
            for (k, t) in self.space3d.space.textures.iter().enumerate() {
                let name = format!("текстура модели {}", k + 1);
                let id = match res
                    .create_texture_levels(ctx, t.width, t.height, &t.levels, true, &name)
                {
                    Ok(id) => Some(id),
                    Err(e) => {
                        tracing::warn!("Сцена 3D: {name} не загрузилась: {e}");
                        None
                    }
                };
                self.space3d.space_textures.push((t.clone(), id));
            }
        }
        self.space3d
            .space_textures
            .iter()
            .map(|(_, id)| id.map(|id| id.0))
            .collect()
    }

    /// Загружает картинки кирпичей поля сцены «3D» (8.15), если сцена сменилась, и
    /// убирает прежние. Номер картинки кирпич узнаёт сам (`Brick::set_texture`): его
    /// программа читает номер при сборке кадра. Не загрузился — модель без тени, причина
    /// в журнале.
    fn sync_space_bricks(&mut self, ctx: &GpuContext, res: &mut GpuResources) {
        let same = self.space3d.space_bricks.len() == self.space3d.space.bricks.len()
            && self
                .space3d
                .space_bricks
                .iter()
                .zip(&self.space3d.space.bricks)
                .all(|((old, _), new)| old == new);
        if same {
            return;
        }
        for (_, id) in self.space3d.space_bricks.drain(..) {
            if let Some(id) = id {
                res.destroy_texture(id);
            }
        }
        for (k, brick) in self.space3d.space.bricks.iter().enumerate() {
            let b = &brick.0;
            let (width, height) = b.image_size();
            let [nx, ny, nz] = b.size();
            let name = format!("кирпич поля {} ({nx}×{ny}×{nz})", k + 1);
            let made = res
                .create_texture_format(
                    ctx,
                    width,
                    height,
                    vk::Format::R16_SFLOAT,
                    vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                    &name,
                )
                .and_then(|id| {
                    let extent = vk::Extent2D { width, height };
                    match res.upload_texture_bytes(ctx, id, extent, &b.bytes()) {
                        Ok(()) => Ok(id),
                        Err(e) => {
                            res.destroy_texture(id);
                            Err(e)
                        }
                    }
                });
            let id = match made {
                Ok(id) => {
                    b.set_texture(id.0);
                    Some(id)
                }
                Err(e) => {
                    tracing::warn!("Сцена 3D: {name} не загрузился, модель без тени: {e}");
                    None
                }
            };
            self.space3d.space_bricks.push((brick.clone(), id));
        }
    }

    /// Тени моделей от плоскостей граней, как до 8.15 (для сравнения с кирпичами поля).
    pub fn plane_shadows(&self) -> bool {
        self.space3d.space_plane_shadows
    }

    /// Включает тени моделей от плоскостей граней (выключено — от кирпичей поля).
    pub fn set_plane_shadows(&mut self, on: bool) {
        self.space3d.space_plane_shadows = on;
    }

    /// Взрыв в сцене «3D» (9.15, клавиша Y): в двух метрах перед камерой. Если камера
    /// смотрит на землю картой высот не дальше [`BLAST_REACH`] (10.17), взрыв — там, где
    /// взгляд встретил землю, и оставляет воронку. Возвращает, сколько тел задело
    /// (`None` — в сцене нет ни физики, ни земли).
    pub fn space_blast(&mut self, game: &mut dyn crate::GamePort) -> Option<usize> {
        let c = &self.space3d.space_camera;
        let (eye, dir) = (c.eye, c.forward());
        let ground = self
            .space3d
            .space
            .terrain_rays()
            .and_then(|t| t.ray(eye.to_array(), dir.to_array(), BLAST_REACH).0);
        let Some(t) = ground else {
            let at = eye + dir * 2.0;
            return game.space_blast(at.to_array(), 2.0, 8.0);
        };
        let at = eye + dir * t;
        self.space_edit_terrain(
            game,
            reyvec_terrain::TerrainEdit::Crater {
                at: [at.x, at.z],
                radius: CRATER_RADIUS,
                depth: CRATER_DEPTH,
            },
        );
        // Тела раскидывает из точки чуть над землёй: снизу их подбрасывает.
        let from = at + glam::Vec3::Y * 0.5;
        Some(
            game.space_blast(from.to_array(), CRATER_RADIUS * 1.6, 8.0)
                .unwrap_or(0),
        )
    }

    /// Правка земли сцены «3D» (10.17): у себя (лучи — только задетые куски) и в потоке
    /// физики. Возвращает, изменилась ли земля.
    pub fn space_edit_terrain(
        &mut self,
        game: &mut dyn crate::GamePort,
        edit: reyvec_terrain::TerrainEdit,
    ) -> bool {
        if !self.space3d.space.edit_terrain(&edit) {
            return false;
        }
        game.space_edit_terrain(edit);
        true
    }

    /// Человечек в сцене «3D» (9.17, клавиша U): встать там, где камера, или уйти в
    /// полёт. Сцене без тел физика строится тут же (неподвижный мир из форм). Возвращает,
    /// ходим ли теперь; ошибка — мир столкновений не построился.
    pub fn space_walk_toggle(&mut self, game: &mut dyn crate::GamePort) -> Result<bool, String> {
        if game.space_walking() {
            game.space_stop_walk();
            return Ok(false);
        }
        game.space_ensure(&self.space3d.space, self.space3d.space_time)?;
        game.space_start_walk(self.space3d.space_camera.eye.to_array());
        Ok(true)
    }

    /// Мир столкновений сцены «3D» есть: сцене без тел он строится по запросу (9.19,
    /// отладочный показ F6). Показ собирает хозяин у игры около
    /// [`Self::space_camera`] не дальше [`SPACE_DEBUG_RADIUS`].
    pub fn space_ensure_physics(&mut self, game: &mut dyn crate::GamePort) -> Result<(), String> {
        game.space_ensure(&self.space3d.space, self.space3d.space_time)
    }

    /// E (9.17б): нажать кнопку, на которую смотрит камера. Имя нажатой кнопки.
    pub fn space_press(&mut self, game: &mut dyn crate::GamePort) -> Option<String> {
        let c = &self.space3d.space_camera;
        let (eye, dir) = (c.eye.to_array(), c.forward().to_array());
        game.space_press(eye, dir)
    }

    /// Где глаза человечка (9.17); `None` — не ходим.
    pub fn space_walker_eye(&self, game: &dyn crate::GamePort) -> Option<[f32; 3]> {
        game.space_walker_eye(self.space3d.space_time?)
    }

    /// Экраны интерфейса в мире сцены «3D» (И.7): имя экрана и размер картинки.
    pub fn space_screens(&self) -> Vec<(String, [u32; 2])> {
        self.space3d
            .space
            .screens
            .iter()
            .map(|s| (s.ui.clone(), s.pixels))
            .collect()
    }

    /// Экран интерфейса в мире под точкой картинки сцены `screen` (x, y от −1 до 1,
    /// y вверх; И.7б): имя экрана и точка на его картинке в пикселях. `aspect` —
    /// ширина картинки сцены, делённая на высоту.
    pub fn space_screen_at(&self, screen: [f32; 2], aspect: f32) -> Option<(String, [f32; 2])> {
        let time = self.space3d.space_time?;
        let (origin, dir) = self.space3d.space_camera.ray(screen, aspect);
        let hit = self.space3d.space.screen_at(time, origin, dir)?;
        let s = &self.space3d.space.screens[hit.screen];
        let px = [
            hit.uv[0] * s.pixels[0] as f32,
            hit.uv[1] * s.pixels[1] as f32,
        ];
        Some((s.ui.clone(), px))
    }

    /// Где экран под точкой картинки сцены `screen` (как у [`Self::space_screen_at`]) в
    /// последнем кадре: для «поднести к лицу» (И.7в).
    pub fn space_screen_face_at(
        &self,
        screen: [f32; 2],
        aspect: f32,
    ) -> Option<reyvec_sdf::ScreenFace> {
        let time = self.space3d.space_time?;
        let (origin, dir) = self.space3d.space_camera.ray(screen, aspect);
        let hit = self.space3d.space.screen_at(time, origin, dir)?;
        self.space3d.space.screen_face(hit.screen, time)
    }

    /// Считать ли значки над моделями сцены «3D» (И.9б) со следующего кадра.
    pub fn set_space_marks(&mut self, on: bool) {
        self.space3d.space_marks_on = on;
        if !on {
            self.space3d.space_marks.clear();
        }
    }

    /// Значки над моделями сцены «3D» в последнем кадре (И.9б), по одному на модель в
    /// порядке файла. Пусто — не просили или кадр был не сценой «3D».
    pub fn space_marks(&self) -> &[SpaceMark] {
        if self.space3d.space_time.is_some() {
            &self.space3d.space_marks
        } else {
            &[]
        }
    }

    /// То, что в руке, в сцене «3D» (И.7г): `lift` — насколько достано (0 — убрано),
    /// `face` — насколько поднесено к лицу; оба от 0 до 1, со следующего кадра.
    pub fn set_space_hand(&mut self, lift: f32, face: f32) {
        self.space3d.space_hand = [lift, face];
    }

    /// Есть ли в сцене «3D» экран в руке (И.7г).
    pub fn space_has_held_screen(&self) -> bool {
        self.space3d.space.has_held_screen()
    }

    /// Сколько предметов в сцене «3D».
    pub fn space_objects(&self) -> usize {
        self.space3d.space.object_count()
    }

    /// Включена ли сетка отсева в последнем объёмном кадре: в сцене «3D» её выключает
    /// `culling: false` в файле, у 2.5D-вида она есть всегда.
    pub fn space_culling(&self) -> bool {
        self.space3d.space_culled
    }

    /// Список пикселей краёв (7.6о) кадра `slot` для кадра размера `extent`: создаётся
    /// при первой надобности и пересоздаётся, когда кадр стал больше. Вместе с ним —
    /// буфер на заголовок списка, куда проход «края 3D: поиск» копирует начало списка со счётчиками
    /// пикселей для панели (7.18б, 7.19а). `None` — не вышло (тогда края не сглаживаются).
    fn edge_list(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
        extent: vk::Extent2D,
    ) -> Option<(vk::DeviceAddress, vk::Buffer, vk::Buffer)> {
        // Заголовок, две половины по пикселю кадра (include/edges.slang, 8.11б), доли
        // света ненадёжных пикселей и список работ их лучей (по 4 слова на пиксель края,
        // 8.25).
        let size = EDGE_HEADER as u64 * 4
            + 2 * u64::from(extent.width) * u64::from(extent.height) * 4
            + 8 * u64::from(MAX_EDGE_PIXELS) * 4;
        let entry = self.space3d.space_edge_lists.get_mut(slot)?;
        if entry.is_some_and(|(_, have)| have < size)
            && let Some((id, _)) = entry.take()
        {
            res.destroy_buffer(id);
        }
        if entry.is_none() {
            match res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::INDIRECT_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::GpuOnly,
                &format!("края 3D, кадр {slot}"),
            ) {
                Ok(id) => *entry = Some((id, size)),
                Err(e) => {
                    tracing::warn!("буфер краёв 3D: {e}");
                    return None;
                }
            }
        }
        let (id, _) = (*entry)?;
        let count = self.space3d.space_edge_counts.get_mut(slot)?;
        if count.is_none() {
            match res.create_buffer(
                ctx,
                EDGE_HEADER as u64 * 4,
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                &format!("число краёв 3D, кадр {slot}"),
            ) {
                Ok(id) => {
                    // Панель читает буфер до первого кадра ячейки: пусть там будет 0, а не
                    // старая память (память видна процессору сразу, HOST_COHERENT).
                    res.write_buffer(id, 0, &[0; EDGE_HEADER * 4]);
                    *count = Some(id);
                }
                Err(e) => {
                    tracing::warn!("буфер числа краёв 3D: {e}");
                    return None;
                }
            }
        }
        let count = (*count)?;
        Some((
            res.buffer_address(id),
            res.buffer_raw(id)?,
            res.buffer_raw(count)?,
        ))
    }

    /// Число пикселей края в последнем законченном кадре ячейки `slot` (счётчик списка
    /// краёв, скопированный проходом «края 3D: поиск»). Кадр ячейки должен быть закончен
    /// (его забор дождались). `None` — списка краёв у ячейки нет.
    pub fn edge_pixels(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        self.edge_word(res, slot, 3)
    }

    /// Сколько из них «ненадёжных» (7.19а, проход «края 3D» считает им свои лучи тени);
    /// условия — как у [`Self::edge_pixels`].
    pub fn edge_unreliable(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        // С четырьмя и с двумя лучами (8.11б).
        Some(self.edge_word(res, slot, 4)? + self.edge_word(res, slot, 7)?)
    }

    /// Сколько пикселей края получили два луча вместо четырёх (8.11б: уменьшенное
    /// разрешение или «края: два луча вдали»); условия — как у [`Self::edge_pixels`].
    pub fn edge_pairs(&self, res: &GpuResources, slot: usize) -> Option<u32> {
        Some(self.edge_word(res, slot, 7)? + self.edge_word(res, slot, 8)?)
    }

    /// Слово `index` начала списка краёв, скопированного для процессора.
    fn edge_word(&self, res: &GpuResources, slot: usize, index: usize) -> Option<u32> {
        let id = (*self.space3d.space_edge_counts.get(slot)?)?;
        let bytes = res.read_buffer(id, EDGE_HEADER * 4)?;
        Some(u32::from_ne_bytes(
            bytes.get(index * 4..index * 4 + 4)?.try_into().ok()?,
        ))
    }

    /// Счётчики последнего кадра сцены «3D» или 2.5D-вида для панели (7.18б); `None` —
    /// последний кадр был не объёмный.
    pub fn space_stats(&self) -> Option<SpaceStats> {
        self.space3d.space_stats
    }

    /// Запечённое поле расстояний сцены «3D» (7.10б): включено ли и умеет ли видеокарта.
    pub fn space_field(&self) -> (bool, bool) {
        (
            self.space3d.space_field.enabled,
            self.space3d.space_field_bake != vk::Pipeline::null(),
        )
    }

    /// Включает или выключает запечённое поле со следующего кадра (включённое
    /// считается заново целиком).
    pub fn set_space_field(&mut self, on: bool) {
        self.space3d.space_field.enabled = on;
        self.space3d.space_field.window.reset();
        self.space3d.space_field.skip();
    }

    /// Затенение в углах из поля (7.10г): включено ли и можно ли (поле включено).
    pub fn space_ao_field(&self) -> (bool, bool) {
        let (on, can) = self.space_field();
        (self.space3d.space_field.ao_from_field, on && can)
    }

    /// Дальние пробы затенения в углах берут число поля вместо расчёта форм.
    pub fn set_space_ao_field(&mut self, on: bool) {
        self.space3d.space_field.ao_from_field = on;
    }

    /// Буфер запечённого поля (для проверки в тестах: читается после кадра).
    pub(crate) fn space_field_buffer(
        &self,
    ) -> Option<(BufferId, reyvec_sdf::field3d::FieldWindow)> {
        Some((
            self.space3d.space_field.buffer()?,
            self.space3d.space_field.window.clone(),
        ))
    }

    /// Сглаживание краёв форм сцены «3D» (7.6о): включено ли и умеет ли видеокарта.
    pub fn space_smooth(&self) -> (bool, bool) {
        (
            self.space3d.space_smooth,
            self.space3d.space_edges != vk::Pipeline::null(),
        )
    }

    /// Выдавливание через поле слоя в сцене «3D» (опыт 7.18б): включено ли и есть ли в
    /// кадре выдавленные фигуры верхнего уровня, которые подменяются.
    pub fn space_extrude_field(&self) -> (bool, bool) {
        (
            self.space3d.space_extrude_field,
            self.space3d.field_shapes.1 > 0,
        )
    }

    /// Включает или выключает выдавливание через поле слоя со следующего кадра.
    pub fn set_space_extrude_field(&mut self, on: bool) {
        self.space3d.space_extrude_field = on;
    }

    /// Сколько фигур последнего кадра сцены «3D» нарисовано через поле слоя (7.18б).
    pub fn field_shapes(&self) -> usize {
        self.space3d.field_shapes.0
    }

    /// Опыт 7.18б: выдавленные фигуры верхнего уровня сцены «3D» (`Paint{Move{Extrude}}`,
    /// как их отдаёт файл сцены) рисуются через примитив «поле слоя» с полем на сетке
    /// самого профиля — картинка та же, путь другой: поле читается из картинки, а не из
    /// слов сцены. Шар-граница у поля та же, что у выдавливания (по прямоугольнику
    /// профиля), так что отсев и пересчёт поля 7.10 не меняются. Выдавливания внутри
    /// объединений и вырезаний не трогаются: опыту хватает верхнего уровня, а
    /// материал-оценка поля в выборе ближайшей части не проверена.
    fn swap_extrudes(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        frame: &mut reyvec_sdf::SpaceFrame,
    ) {
        use reyvec_sdf::Shape3;
        if self.space3d.field_textures_stale || !self.space3d.space_extrude_field {
            for (id, _) in self.space3d.field_textures.drain().map(|(_, v)| v) {
                res.destroy_texture(id);
            }
            self.space3d.field_textures_stale = false;
        }
        let (mut swapped, mut candidates) = (0, 0);
        for shape in &mut frame.shapes {
            let Shape3::Paint { shape: moved, .. } = shape else {
                continue;
            };
            let Shape3::Move { shape: inner, .. } = moved.as_mut() else {
                continue;
            };
            let Shape3::Extrude {
                profile,
                depth,
                round,
            } = inner.as_ref()
            else {
                continue;
            };
            candidates += 1;
            if !self.space3d.space_extrude_field {
                continue;
            }
            let (depth, round) = (*depth, *round);
            let Some(field) = self.field_for(ctx, res, profile) else {
                break;
            };
            **inner = Shape3::Field {
                field,
                depth,
                round,
            };
            swapped += 1;
        }
        self.space3d.field_shapes = (swapped, candidates);
    }

    /// Поле слоя для профиля (7.18б): из кэша или новая картинка R16G16_SFLOAT на сетке
    /// профиля. Если видеокарта картинку не дала, опыт выключается с записью в журнал.
    fn field_for(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        profile: &reyvec_sdf::profile2d::Profile,
    ) -> Option<reyvec_sdf::shape3d::FieldRef> {
        use reyvec_sdf::layer_field::LayerField;
        use reyvec_sdf::shape3d::FieldRef;
        // Один контур с другой клеткой — другие слова: в ключе и контур, и шаг.
        let key = (profile.path().to_owned(), profile.words()[2]);
        if let Some((_, field)) = self.space3d.field_textures.get(&key) {
            return Some(field.clone());
        }
        let mut field = LayerField::from_profile(profile, EXTRUDE_FIELD_BAND);
        // Тест 7.18б проверяет и бесконечный путь поля уровня 7.18в: поле без
        // прямоугольника фигуры, без шара-границы.
        #[cfg(test)]
        if crate::headless::tests::FIELD_NO_RECT.get() {
            field = field.without_rect();
        }
        let (nx, ny) = field.size();
        let extent = vk::Extent2D {
            width: nx,
            height: ny,
        };
        let made = res
            .create_texture_format(
                ctx,
                nx,
                ny,
                vk::Format::R16G16_SFLOAT,
                vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                &format!("поле слоя {nx}×{ny}"),
            )
            .and_then(
                |id| match res.upload_texture_bytes(ctx, id, extent, field.bytes()) {
                    Ok(()) => Ok(id),
                    Err(e) => {
                        res.destroy_texture(id);
                        Err(e)
                    }
                },
            );
        match made {
            Ok(id) => {
                field.set_texture(id.0);
                let field = FieldRef(std::sync::Arc::new(field));
                self.space3d.field_textures.insert(key, (id, field.clone()));
                Some(field)
            }
            Err(e) => {
                tracing::warn!("поле слоя не создано, выдавливание через поле выключено: {e}");
                self.space3d.space_extrude_field = false;
                None
            }
        }
    }

    /// Включает или выключает сглаживание краёв форм сцены «3D».
    pub fn set_space_smooth(&mut self, on: bool) {
        self.space3d.space_smooth = on;
    }

    /// Сглаживание 3D по картинке вместо лучей краёв (8.12а).
    pub fn post_aa(&self) -> bool {
        self.space3d.post_aa
    }

    /// Включает и выключает 8.12а.
    pub fn set_post_aa(&mut self, on: bool) {
        self.space3d.post_aa = on;
    }

    /// Отражения у блестящих материалов (Л1).
    pub fn reflections(&self) -> bool {
        self.space3d.reflections
    }

    /// Включает и выключает отражения (Л1).
    pub fn set_reflections(&mut self, on: bool) {
        self.space3d.reflections = on;
    }

    /// Размытые отражения шероховатых материалов (Л2).
    pub fn glossy(&self) -> bool {
        self.space3d.glossy
    }

    /// Включает и выключает размытые отражения (Л2): выключенные — везде резкие.
    pub fn set_glossy(&mut self, on: bool) {
        self.space3d.glossy = on;
    }

    /// Эталон 3D (трассировка путей с накоплением) включён.
    pub fn path_ref(&self) -> bool {
        self.space3d.path_ref.enabled
    }

    /// Включает и выключает эталон 3D.
    pub fn set_path_ref(&mut self, on: bool) {
        self.space3d.path_ref.enabled = on && self.space3d.space_path != vk::Pipeline::null();
    }

    /// Режим «качество» (трассировка путей каждый кадр) включён.
    pub fn path_live(&self) -> bool {
        self.space3d.path_ref.live
    }

    /// Включает и выключает режим «качество».
    pub fn set_path_live(&mut self, on: bool) {
        self.space3d.path_ref.live = on && self.space3d.space_path != vk::Pipeline::null();
    }

    /// Сколько отскоков у путей эталона и режима «качество» (тесты: 0 — только прямой свет).
    pub fn set_path_bounces(&mut self, bounces: u32) {
        self.space3d.path_ref.bounces = bounces;
    }

    /// Шумодав режима «качество» включён.
    pub fn path_denoise(&self) -> bool {
        self.space3d.path_ref.denoise
    }

    /// Включает и выключает шумодав режима «качество».
    pub fn set_path_denoise(&mut self, on: bool) {
        self.space3d.path_ref.denoise = on;
    }

    /// ReSTIR DI в режиме «качество» включён.
    pub fn path_restir(&self) -> bool {
        self.space3d.path_ref.restir
    }

    /// Включает и выключает ReSTIR DI.
    pub fn set_path_restir(&mut self, on: bool) {
        self.space3d.path_ref.restir = on;
    }

    /// ReSTIR GI в режиме «качество» включён.
    pub fn path_gi(&self) -> bool {
        self.space3d.path_ref.gi
    }

    /// Включает и выключает ReSTIR GI.
    pub fn set_path_gi(&mut self, on: bool) {
        self.space3d.path_ref.gi = on;
    }

    /// ReSTIR GI: новый отскок у одного пикселя из 4 за кадр.
    pub fn path_gi_quarter(&self) -> bool {
        self.space3d.path_ref.gi_quarter
    }

    /// Включает и выключает отскок ReSTIR GI у одного пикселя из 4.
    pub fn set_path_gi_quarter(&mut self, on: bool) {
        self.space3d.path_ref.gi_quarter = on;
    }

    /// Кэш света в режиме «качество» включён.
    pub fn path_cache(&self) -> bool {
        self.space3d.path_ref.cache
    }

    /// Включает и выключает кэш света.
    pub fn set_path_cache(&mut self, on: bool) {
        self.space3d.path_ref.cache = on;
    }

    /// Сколько кадров эталон 3D уже накопил; `None` — он выключен.
    pub fn path_samples(&self) -> Option<u32> {
        self.space3d.path_ref.samples()
    }

    /// Идёт ли в кадре сглаживание по картинке: включено и шейдер собран.
    fn post_aa_on(&self) -> bool {
        self.space3d.space_smooth
            && self.space3d.post_aa
            && self.space3d.space_post_aa != vk::Pipeline::null()
    }

    /// Поле уровня до перебора объектов (7.18д3) или, для сравнения, в общем переборе.
    #[cfg(test)]
    pub(crate) fn set_level_field_apart(&mut self, on: bool) {
        self.level25d.level_field_apart = on;
    }

    /// Длинный шаг в пустоте (7.18д4): у клеток сетки отсева своё свободное расстояние.
    pub fn space_free(&self) -> bool {
        self.space3d.space_free
    }

    /// Включает или выключает длинный шаг в пустоте (выключенный — как до 7.18д4, для
    /// сравнения картинки и времени).
    pub fn set_space_free(&mut self, on: bool) {
        self.space3d.space_free = on;
    }

    /// Сетка отсева по плотным коробкам предметов (8.8а).
    pub fn space_boxes(&self) -> bool {
        self.space3d.space_boxes
    }

    /// Сетка по коробкам или по шарам, как до 8.8а (для сравнения времени).
    pub fn set_space_boxes(&mut self, on: bool) {
        self.space3d.space_boxes = on;
    }

    /// Шаг луча отсеивает предметы и по коробке (М.1в).
    pub fn space_object_boxes(&self) -> bool {
        self.space3d.space_object_boxes
    }

    /// Коробки предметов в шаге луча или только шары, как до М.1в (для сравнения).
    pub fn set_space_object_boxes(&mut self, on: bool) {
        self.space3d.space_object_boxes = on;
    }

    /// Тени через RT-ядра (опыт Р1): `None` — видеокарта не умеет, иначе включены ли.
    pub fn space_rt(&self) -> Option<bool> {
        self.rt_ready().then_some(self.space3d.space_rt)
    }

    /// Включает или выключает тени через RT-ядра со следующего кадра (без RT-ядер — ничего).
    pub fn set_space_rt(&mut self, on: bool) {
        self.space3d.space_rt = on && self.rt_ready();
    }

    fn rt_ready(&self) -> bool {
        self.space3d.ray_boxes.is_some() && self.space3d.space_shadow_rt != vk::Pipeline::null()
    }

    /// Замер фильтра на тензорных ядрах (опыт Р4): включён ли, какой размер картинки
    /// (номер в [`crate::tensor_bench::BENCH_SIZES`]) и есть ли тензорные ядра.
    pub fn tensor_bench(&self) -> (bool, usize, bool) {
        (
            self.space3d.tensor_bench.enabled,
            self.space3d.tensor_bench.size,
            self.space3d.bench_tensor != vk::Pipeline::null(),
        )
    }

    /// Включает или выключает замер фильтра и выбирает размер картинки.
    pub fn set_tensor_bench(&mut self, on: bool, size: usize) {
        self.space3d.tensor_bench.enabled = on && self.space3d.bench_plain != vk::Pipeline::null();
        self.space3d.tensor_bench.size = size.min(crate::tensor_bench::BENCH_SIZES.len() - 1);
    }

    /// Буферы ответов замера фильтра (обычные и тензорные ядра) и размер (для теста).
    #[cfg(test)]
    pub(crate) fn tensor_bench_answers(
        &self,
    ) -> Option<(
        crate::resources::BufferId,
        crate::resources::BufferId,
        (u32, u32),
    )> {
        self.space3d.tensor_bench.answers()
    }

    /// Тени из прошлого кадра, пока камера стоит (опыт Р3): включены ли.
    pub fn shadow_reuse(&self) -> bool {
        self.space3d.shadow_reuse.enabled
    }

    /// Включает или выключает тени из прошлого кадра со следующего кадра.
    pub fn set_shadow_reuse(&mut self, on: bool) {
        self.space3d.shadow_reuse.enabled = on;
    }

    /// Кэш солнца (опыт Р2): `None` — конвейера печи нет, иначе включён ли.
    pub fn sun_cache(&self) -> Option<bool> {
        (self.space3d.space_sun_bake != vk::Pipeline::null())
            .then_some(self.space3d.sun_cache.enabled)
    }

    /// Включает или выключает кэш солнца со следующего кадра (включённый печётся заново,
    /// у выключенного картинка и буферы освобождаются).
    pub fn set_sun_cache(&mut self, on: bool) {
        self.space3d.sun_cache.enabled = on && self.space3d.space_sun_bake != vk::Pipeline::null();
        // Тесты рисуют один кадр: карта меньше и печётся в нём целиком.
        #[cfg(test)]
        {
            self.space3d.sun_cache.side = 2048;
            self.space3d.sun_cache.per_frame = 16;
        }
    }

    /// Замер «краёв 3D» по частям (8.1).
    pub fn edge_probe(&self) -> EdgeProbe {
        self.space3d.edge_probe
    }

    /// Картинки экранов интерфейса в мире (И.7) для следующих кадров: имя экрана (`ui`
    /// у `Screen` в файле сцены) и номер картинки в общем списке текстур.
    pub fn set_world_screens(&mut self, screens: Vec<(String, u32)>) {
        self.space3d.world_screens = screens;
    }

    /// Выбирает, что проход «края 3D» пропускает для замера (со следующего кадра).
    pub fn set_edge_probe(&mut self, probe: EdgeProbe) {
        self.space3d.edge_probe = probe;
    }

    /// Складки без доп. лучей в «краях 3D» (8.2).
    pub fn edge_creases(&self) -> bool {
        self.space3d.edge_creases
    }

    /// Включает и выключает складки без доп. лучей (выключено — как до 8.2).
    pub fn set_edge_creases(&mut self, on: bool) {
        self.space3d.edge_creases = on;
    }

    /// Точные тени краёв только у границы тени (8.2б).
    pub fn edge_shadow_reuse(&self) -> bool {
        self.space3d.edge_shadow_reuse
    }

    /// Включает и выключает 8.2б (выключено — точные тени у всех ненадёжных краёв).
    pub fn set_edge_shadow_reuse(&mut self, on: bool) {
        self.space3d.edge_shadow_reuse = on;
    }

    /// Края: два луча вдали (8.11б).
    pub fn edge_far(&self) -> bool {
        self.space3d.edge_far > 0.0
    }

    /// 8.11б с другим порогом (метров; 0 — выключено), для подбора порога в тестах.
    pub fn set_edge_far_meters(&mut self, meters: f32) {
        self.space3d.edge_far = meters;
    }

    /// Нормаль всегда по всей сцене (7.18д5) — для сравнения с обычной.
    #[cfg(test)]
    pub(crate) fn set_full_normal(&mut self, on: bool) {
        self.space3d.full_normal = on;
    }

    /// Кадр треугольниками без карт теней ламп (7.18е) — где они дают тень.
    #[cfg(test)]
    pub(crate) fn set_no_shadow_maps(&mut self, on: bool) {
        self.space3d.no_shadow_maps = on;
    }

    /// Ближняя проба затенения в углах по формам и треугольниками (8.20г) — для сравнения.
    #[cfg(test)]
    pub(crate) fn set_exact_near_ao(&mut self, on: bool) {
        self.space3d.exact_near_ao = on;
    }

    /// Картинка полигонов без образцов MSAA (7.18е2) — для сравнения.
    #[cfg(test)]
    pub(crate) fn set_no_mesh_msaa(&mut self, on: bool) {
        self.space3d.no_mesh_msaa = on;
    }

    /// Кадр «3D» через картинку сцены, как до 7.20а, — для сравнения.
    #[cfg(test)]
    pub(crate) fn set_no_direct(&mut self, on: bool) {
        self.space3d.no_direct = on;
    }

    /// Образцы картинки полигонов, которые видеокарта умеет (7.18е2).
    #[cfg(test)]
    pub(crate) fn mesh_counts(&self) -> vk::SampleCountFlags {
        self.space3d.mesh_counts
    }

    /// Счётчики лучей 3D (7.18д2): включены ли и умеет ли видеокарта.
    pub fn space_counters(&self, ctx: &GpuContext) -> (bool, bool) {
        (self.space3d.space_counters_on, ctx.ray_counters)
    }

    /// Включает или выключает счётчики лучей 3D со следующего кадра. Конвейеры со
    /// счётчиками собираются при первом включении (короткая пауза); если не собрались,
    /// счётчики остаются выключенными.
    pub fn set_space_counters(
        &mut self,
        ctx: &GpuContext,
        res: &GpuResources,
        shaders: &ShaderLibrary,
        on: bool,
    ) -> Result<(), GpuError> {
        if on && ctx.ray_counters && self.space3d.space_counted.is_none() {
            self.space3d.space_counted = Some(CountedPipelines::build(ctx, res, shaders)?);
        }
        self.space3d.space_counters_on = on && ctx.ray_counters;
        Ok(())
    }

    /// Буфер счётчиков лучей кадра `slot` и его копия для процессора: создаются при
    /// первой надобности. `None` — не вышло (кадр тогда не считает).
    fn counter_buffers(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        slot: usize,
    ) -> Option<(vk::DeviceAddress, vk::Buffer, vk::Buffer)> {
        let entry = self.space3d.space_counter_buffers.get_mut(slot)?;
        if entry.is_none() {
            let size = crate::counters::COUNTER_BYTES;
            let gpu = res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::STORAGE_BUFFER
                    | vk::BufferUsageFlags::TRANSFER_DST
                    | vk::BufferUsageFlags::TRANSFER_SRC,
                BufferMemory::GpuOnly,
                &format!("счётчики лучей 3D, кадр {slot}"),
            );
            let gpu = match gpu {
                Ok(id) => id,
                Err(e) => {
                    tracing::warn!("буфер счётчиков лучей 3D: {e}");
                    return None;
                }
            };
            match res.create_buffer(
                ctx,
                size,
                vk::BufferUsageFlags::TRANSFER_DST,
                BufferMemory::GpuToCpu,
                &format!("счётчики лучей 3D для процессора, кадр {slot}"),
            ) {
                Ok(host) => *entry = Some((gpu, host)),
                Err(e) => {
                    res.destroy_buffer(gpu);
                    tracing::warn!("буфер счётчиков лучей 3D для процессора: {e}");
                    return None;
                }
            }
        }
        let (gpu, host) = (*entry)?;
        Some((
            res.buffer_address(gpu),
            res.buffer_raw(gpu)?,
            res.buffer_raw(host)?,
        ))
    }

    /// Счётчики лучей последнего законченного кадра ячейки `slot` (его забор дождались);
    /// `None` — тот кадр не считал.
    pub(crate) fn ray_counts(
        &self,
        res: &GpuResources,
        slot: usize,
    ) -> Option<(
        [crate::counters::RayCounts; crate::counters::RAY_PASSES],
        crate::counters::EdgeCounts,
    )> {
        if !self
            .space3d
            .space_counted_slots
            .get(slot)
            .copied()
            .unwrap_or(false)
        {
            return None;
        }
        let (_, host) = (*self.space3d.space_counter_buffers.get(slot)?)?;
        let bytes = res.read_buffer(host, crate::counters::COUNTER_BYTES as usize)?;
        Some(crate::counters::sum_bytes(&bytes))
    }

    /// 2.5D-вид уровня из файла (7.9): включён ли.
    pub fn level_view(&self) -> bool {
        self.level25d.level_view
    }

    /// Облёт 2.5D-вида для осмотра: повернуть ещё на `yaw` градусов влево-вправо и
    /// `pitch` вверх-вниз. Наклон держится между видом прямо сбоку снизу и почти сверху.
    pub fn orbit_level(&mut self, yaw: f32, pitch: f32) {
        let [y, p] = self.level25d.level_orbit;
        self.level25d.level_orbit = [
            (y + yaw).clamp(-LEVEL_ORBIT_YAW, LEVEL_ORBIT_YAW),
            (p + pitch).clamp(-LEVEL_ORBIT_DOWN, LEVEL_ORBIT_UP),
        ];
    }

    /// Как рисуется 2.5D-вид (7.9б).
    pub fn level_render(&self) -> crate::level3d::LevelRender {
        self.level25d.level_render
    }

    /// Меняет способ рисования 2.5D-вида со следующего кадра.
    pub fn set_level_render(&mut self, render: crate::level3d::LevelRender) {
        self.level25d.level_render = render;
    }

    /// Возвращает 2.5D-вид из облёта к обычному.
    pub fn reset_level_orbit(&mut self) {
        self.level25d.level_orbit = [0.0, 0.0];
    }

    /// Поле уровня 2.5D-вида для панели (7.18в).
    pub fn level_field_status(&self) -> crate::level3d::LevelFieldStatus {
        self.level25d.level.field_status()
    }

    /// Готовое поле уровня — на видеокарту и в 2.5D-вид (7.18в). Если запрос устарел
    /// или картинки не создались, поле не нужно.
    fn install_level_field(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        ticket: u64,
        result: crate::demo_load::LevelFieldResult,
        took: std::time::Duration,
    ) {
        let Some(baked) = result else {
            self.level25d.level.field_failed(ticket, None);
            return;
        };
        // Устаревшее поле (мир сменился, вид выключен, набор уже другой) не грузится.
        if !self.level25d.level.field_pending(ticket) {
            return;
        }
        let (mut field, stats) = *baked;
        let (nx, ny) = field.size();
        let extent = vk::Extent2D {
            width: nx,
            height: ny,
        };
        let mut made = Vec::with_capacity(2);
        let mut upload = |format: vk::Format, bytes: &[u8], name: &str| {
            let id = res.create_texture_format(
                ctx,
                nx,
                ny,
                format,
                vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
                &format!("{name} {nx}×{ny}"),
            )?;
            made.push(id);
            res.upload_texture_bytes(ctx, id, extent, bytes)?;
            Ok::<_, crate::GpuError>(id)
        };
        let ids = upload(vk::Format::R16G16_SFLOAT, field.bytes(), "поле уровня").and_then(|a| {
            let m = upload(
                vk::Format::R16_UNORM,
                field.material_bytes().unwrap_or(&[]),
                "материалы поля уровня",
            )?;
            Ok([a, m])
        });
        match ids {
            Ok([a, m]) => {
                field.set_texture(a.0);
                field.set_material_texture(m.0);
                let field = reyvec_sdf::shape3d::FieldRef(std::sync::Arc::new(field));
                let ms = took.as_secs_f64() * 1000.0;
                if self.level25d.level.install_field(ticket, field, stats, ms) {
                    self.level25d.level_field_textures.push((ticket, [a, m]));
                } else {
                    res.destroy_texture(a);
                    res.destroy_texture(m);
                }
            }
            Err(e) => {
                tracing::warn!("картинки поля уровня не созданы: {e}");
                for id in made {
                    res.destroy_texture(id);
                }
                self.level25d
                    .level
                    .field_failed(ticket, Some("видеокарта не дала картинку поля"));
            }
        }
    }

    /// Кадр 2.5D-вида: в режиме «поле» — с запеканием поля уровня, в фоне или (без потока
    /// загрузки: снимки, тесты) прямо здесь, тогда кадр собирается заново уже с полем.
    /// Возвращает кадр и сколько пеклось прямо здесь.
    fn level_frame(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
    ) -> (crate::level3d::LevelFrame, std::time::Duration) {
        if let Some(old) = self.level25d.level_clear_from
            && self.scene.generation != old
        {
            self.level25d.level_clear_from = None;
            self.level25d.level.clear();
        }
        for (ticket, result, took) in self.loading.take_level_fields() {
            self.install_level_field(ctx, res, ticket, result, took);
        }
        let mut made = self.level25d.level.frame(
            &self.scene,
            &self.vector2d.vector_demo.library,
            self.level25d.level_render,
        );
        let mut inline = std::time::Duration::ZERO;
        if let Some((ticket, bake)) = self.level25d.level.take_field_request()
            && let Err(bake) = self.loading.submit_level_field(ticket, bake)
        {
            // Первый кадр больше не нужен; поле в нём держало бы готовое поле, и следующий
            // кадр не смог бы перепечь его на месте.
            drop(made);
            let _zone = crate::cpu_zone!("поле уровня в кадре");
            let started = std::time::Instant::now();
            let result = bake.run().map(Box::new);
            let took = started.elapsed();
            self.install_level_field(ctx, res, ticket, result, took);
            inline = started.elapsed();
            made = self.level25d.level.frame(
                &self.scene,
                &self.vector2d.vector_demo.library,
                self.level25d.level_render,
            );
        }
        // Картинки полей, которые больше не готовы (новый мир, новое поле), — удалить.
        let keep = self.level25d.level.baked_ticket();
        self.level25d.level_field_textures.retain(|(ticket, ids)| {
            let kept = Some(*ticket) == keep;
            if !kept {
                for id in ids {
                    res.destroy_texture(*id);
                }
            }
            kept
        });
        // Куски, перепечённые на месте (7.18г), — в картинки готового поля до проходов 3D.
        let patches = self.level25d.level.take_field_patches();
        if !patches.is_empty() && !self.patch_level_field(ctx, res, &patches) {
            // Картинка разошлась бы с полем: кадр без поля, оно печётся заново.
            tracing::warn!("куски поля уровня не загружены, поле печётся заново");
            self.level25d.level.drop_field();
            made = self.level25d.level.frame(
                &self.scene,
                &self.vector2d.vector_demo.library,
                self.level25d.level_render,
            );
        }
        (made, inline)
    }

    /// Готовит загрузку кусков поля уровня `patches` в его картинки: буфер-источник и
    /// области копий (сама копия — проход «правка поля уровня»). `false` — не вышло.
    fn patch_level_field(
        &mut self,
        ctx: &GpuContext,
        res: &mut GpuResources,
        patches: &[crate::level3d::FieldPatch],
    ) -> bool {
        let Some(ticket) = self.level25d.level.baked_ticket() else {
            return true;
        };
        let areas: Vec<[u32; 4]> = patches
            .iter()
            .filter(|p| p.ticket == ticket)
            .map(|p| p.area)
            .collect();
        if areas.is_empty() {
            return true;
        }
        let (Some(field), Some((_, [a, m]))) = (
            self.level25d.level.baked_field(),
            self.level25d
                .level_field_textures
                .iter()
                .find(|(t, _)| *t == ticket),
        ) else {
            return false;
        };
        let (Some(field_image), Some(material_image)) =
            (res.texture_image(*a), res.texture_image(*m))
        else {
            return false;
        };
        let (field_regions, end) = crate::resources::patch_regions(&areas, 4, 0);
        let (material_regions, size) = crate::resources::patch_regions(&areas, 2, end);
        let mut bytes = vec![0u8; size as usize];
        for ((area, f), mr) in areas.iter().zip(&field_regions).zip(&material_regions) {
            let (texels, materials) = field.area_bytes(*area);
            let at = f.buffer_offset as usize;
            bytes[at..at + texels.len()].copy_from_slice(&texels);
            let at = mr.buffer_offset as usize;
            bytes[at..at + materials.len()].copy_from_slice(&materials);
        }
        let staging = match res.create_buffer(
            ctx,
            size.max(16),
            vk::BufferUsageFlags::TRANSFER_SRC,
            BufferMemory::CpuToGpu,
            "куски поля уровня",
        ) {
            Ok(id) => id,
            Err(e) => {
                tracing::warn!("буфер кусков поля уровня не создан: {e}");
                return false;
            }
        };
        res.write_buffer(staging, 0, &bytes);
        let Some(src) = res.buffer_raw(staging) else {
            return false;
        };
        // Удаляется, когда видеокарта закончит этот кадр.
        res.destroy_buffer(staging);
        self.level25d.level_patch = Some(LevelPatch {
            src,
            images: vec![
                (field_image, field_regions),
                (material_image, material_regions),
            ],
        });
        true
    }

    /// Правка снимка мира перед каждым кадром 2.5D-вида (тесты перепекания поля).
    #[cfg(test)]
    pub(crate) fn set_level_edit(&mut self, edit: Option<fn(&mut reyvec_frame::Scene)>) {
        self.level25d.level_edit = edit;
    }

    /// Включает или выключает 2.5D-вид уровня со следующего кадра. Игра не меняется.
    pub fn set_level_view(&mut self, on: bool) {
        if on && !self.level25d.level_view {
            self.level25d.level.clear();
            self.level25d.level_clear_from = None;
        }
        self.level25d.level_view = on;
    }

    /// Разрешение сцены «3D» (7.14).
    pub fn space_scale(&self) -> SpaceScale {
        self.space3d.space_scale
    }

    /// Меняет разрешение сцены «3D» со следующего кадра.
    pub fn set_space_scale(&mut self, scale: SpaceScale) {
        self.space3d.space_scale = scale;
    }

    /// Отсев по взгляду в последнем кадре сцены «3D»: сколько объектов осталось из
    /// скольких (`None` — выключен, `view_culling: false`).
    pub fn space_in_view(&self) -> Option<reyvec_sdf::view3d::ViewCullStats> {
        self.space3d
            .space_view_culled
            .then_some(self.space3d.space_view)
    }

    /// Сетка отсева последнего кадра сцены «3D»: клетка, размеры, длины списков
    /// (`None` — сетки не было).
    pub fn space_grid(&self) -> Option<crate::space::GridStats> {
        self.space3d.space_grid
    }

    /// Лучи сцены «3D» вычислительным шейдером (опыт 7.6м): попросил ли файл
    /// (нет `compute: false`) и шли ли так лучи последнего кадра.
    pub fn space_compute(&self) -> (bool, bool) {
        (
            self.space3d.space.compute,
            self.space3d.space_compute_running,
        )
    }

    /// Другой файл сцены (N в песочнице, 6.13): как [`Self::set_scene_file`], но персонаж
    /// встаёт на место из нового файла, а не остаётся там, где был.
    pub fn switch_scene_file(
        &mut self,
        game: &mut dyn crate::GamePort,
        text: &str,
        dir: Option<&std::path::Path>,
    ) {
        let accepted = game.switch_file(text, dir, &mut self.vector2d.vector_demo.library);
        if let Some(accepted) = accepted {
            self.on_accepted(accepted);
        }
    }

    /// Новый мир сцены из файла принят: поле 2.5D-вида перепекается целиком (другой
    /// уровень) или считает выходы плит заново (правка того же файла).
    fn on_accepted(&mut self, accepted: reyvec_frame::Accepted) {
        if accepted.fresh {
            // Другой уровень: поле прежнего не правится по кускам, а печётся заново — с
            // первого снимка нового мира.
            self.level25d.level_clear_from = Some(accepted.old_generation);
        } else {
            // Правка файла: прежние выходы плит из поля — не мигание, счёт заново.
            self.level25d.level.scene_edited();
        }
    }

    /// Новый мир сцены из файла, который хозяин забрал у игры из потока загрузки
    /// ([`crate::WorldFeed::accepted`]). Зовётся до кадра, даже если кадр не рисуется:
    /// иначе поле 2.5D-вида не узнало бы о другом уровне.
    pub fn accept_world(
        &mut self,
        accepted: Option<reyvec_frame::Accepted>,
        last_load: Option<reyvec_frame::SceneLoadTime>,
    ) {
        if let Some(accepted) = accepted {
            self.on_accepted(accepted);
            if let Some(load) = last_load {
                self.loading.note_scene(load);
            }
        }
    }

    /// Забирает готовое из потоков загрузки: фигуры картины и уровней детализации.
    fn poll_loading(&mut self) {
        self.loading.poll(&mut self.vector2d.vector_demo.library);
        // Память удалённых фигур (старая картина, ненужные формы сцены) освобождается
        // в потоке загрузки.
        self.loading.discard(&mut self.vector2d.vector_demo.library);
    }

    /// Окно: логика сцены из файла шагает в своём потоке 60 раз в секунду, а кадр
    /// сглаживает движение между шагами; файл сцены, картина и уровни детализации
    /// режутся в потоках загрузки. Без этого (снимки, тесты) всё делается прямо в кадре,
    /// чтобы кадр был повторяемым.
    pub fn use_threads(&mut self, game: &mut dyn crate::GamePort) {
        self.loading.start(&mut self.vector2d.vector_demo.library);
        game.use_threads(&self.vector2d.vector_demo.library);
    }

    /// Проверка загрузки (5.4): новая тяжёлая картина на стене сцены «из файла». В фоне
    /// (`background`) или, для сравнения, прямо в кадре.
    pub fn load_picture(&mut self, background: bool) {
        self.loading
            .load_picture(&mut self.vector2d.vector_demo.library, background);
    }

    /// Свет и SDF-объекты прошлого кадра: сколько в сцене и сколько ушло в кадр (5.5в).
    pub fn cull_stats(&self) -> crate::CullStats {
        self.cull
    }

    /// Что показывает строка «Загрузка» на панели.
    pub fn load_stats(&self) -> crate::demo_load::LoadStats {
        let library = &self.vector2d.vector_demo.library;
        crate::demo_load::LoadStats {
            memory: crate::demo_load::ShapeMemory {
                live: library.live(),
                removed: library.removed_count(),
                gpu: self.vector2d.vector.mesh_memory(),
            },
            ..self.loading.stats()
        }
    }

    /// Свои действия игры сцены из файла, которая рисуется сейчас (9.13в).
    pub fn file_actions(&self) -> std::sync::Arc<Vec<reyvec_frame::GameActionDesc>> {
        self.scene.actions.clone()
    }

    /// Физика сцены из файла для панели (6.13), если в сцене есть тела.
    pub fn physics_stats(&self) -> Option<reyvec_frame::PhysicsStats> {
        self.scene.physics
    }

    /// Земля сцены из файла для панели (10.7), если в сцене есть земля.
    pub fn earth_stats(&self) -> Option<reyvec_frame::EarthInfo> {
        self.scene.earth
    }

    /// Вода сцены из файла для панели (10.5), если в сцене есть водоёмы.
    pub fn water_stats(&self) -> Option<reyvec_frame::WaterInfo> {
        self.scene.water
    }

    /// Камера идёт за персонажем игрока.
    pub fn follow(&self) -> bool {
        self.follow
    }

    /// Включает или выключает камеру за персонажем.
    pub fn set_follow(&mut self, on: bool) {
        self.follow = on;
        self.follow_time = None;
    }

    /// Сценарий игры для кадров без окна: герой встаёт в `play.start`, нажатия идут по
    /// времени, мир шагает шагами логики до момента кадра.
    pub fn set_play(&mut self, game: &mut dyn crate::GamePort, play: crate::HeadlessPlay) {
        self.particles2d.fountain = play.fountain;
        game.set_play(reyvec_frame::PlayScript {
            start: play.start,
            inputs: play.inputs,
        });
    }

    /// Мир сцены из файла к моменту `time`; шаги по сценарию дают частицы: каждый шаг —
    /// свой шаг расчёта на видеокарте, иначе в кадре через секунду не было бы ни полёта,
    /// ни отскока.
    fn take_flat(
        &mut self,
        scene: std::sync::Arc<reyvec_frame::Scene>,
        steps: Vec<reyvec_frame::PlayStep>,
        playing: bool,
    ) {
        self.scene = scene;
        self.playing = playing;
        for step in steps {
            let mut emitted = event_particles(&step.events, &mut self.event_cursor);
            if self.particles2d.fountain {
                let at = fountain_at(step.player, self.vector2d.camera);
                let seed = (step.time * 1000.0) as u64;
                emitted.extend(crate::particles::fountain(at, step.dt, seed));
            }
            self.particles2d
                .particle_queue
                .push((step.time, step.dt, emitted));
        }
    }

    /// Шаги расчёта частиц этого кадра (6.6): новые частицы из событий игры и фонтана,
    /// твёрдое уровня на экране. Частицы есть только в сцене «из файла».
    fn prepare_particles(
        &mut self,
        res: &mut GpuResources,
        slot: usize,
        time: f32,
        scene: DemoScene,
        aspect: f32,
    ) {
        if scene != DemoScene::File {
            self.particles2d.particle_steps.clear();
            self.particles2d.particle_queue.clear();
            self.particles2d.particle_time = None;
            return;
        }
        let now = f64::from(time);
        let steps = if self.playing {
            std::mem::take(&mut self.particles2d.particle_queue)
        } else {
            // В окне: один шаг на кадр длиной в время между кадрами.
            let dt = self
                .particles2d
                .particle_time
                .map_or(0.0, |t| (now - t).clamp(0.0, 0.1)) as f32;
            let mut emitted = event_particles(&self.scene.events, &mut self.event_cursor);
            if self.particles2d.fountain {
                let at = fountain_at(
                    self.scene
                        .player
                        .map(|p| [f64::from(p.at[0]), f64::from(p.at[1])]),
                    self.vector2d.camera,
                );
                emitted.extend(crate::particles::fountain(at, dt, (now * 1000.0) as u64));
            }
            vec![(now, dt, emitted)]
        };
        self.particles2d.particle_time = Some(now);
        // Препятствия для частиц (9.5): только то, что рядом с экраном (с запасом на
        // полёт), по клеткам сетки.
        let view = crate::cull::ViewRect::new(
            [
                self.vector2d.camera.center.x as f32,
                self.vector2d.camera.center.y as f32,
            ],
            self.vector2d.camera.zoom as f32,
            aspect,
        );
        let margin = 0.5;
        let world = crate::particle_world::ParticleWorld::build(
            &self.scene.obstacles,
            [view.lo[0] - margin, view.lo[1] - margin],
            [view.hi[0] + margin, view.hi[1] + margin],
        );
        self.particles2d.particle_obstacles = (world.len() as u32, world.dropped as u32);
        self.particles2d.particle_steps =
            self.particles2d
                .particles
                .prepare(res, slot, steps, &world, crate::particles::GRAVITY);
    }

    /// Частицы в работе (для панели и проверок).
    pub fn particle_stats(&self) -> crate::ParticleStats {
        crate::ParticleStats {
            live: self
                .particles2d
                .particle_steps
                .last()
                .map_or(0, |f| f.span.count),
            dropped: self.particles2d.particles.dropped,
            fountain: self.particles2d.fountain,
            obstacles: self.particles2d.particle_obstacles.0,
            obstacles_dropped: self.particles2d.particle_obstacles.1,
        }
    }

    /// Включает фонтан частиц со следующего кадра.
    pub fn set_fountain(&mut self, on: bool) {
        self.particles2d.fountain = on;
    }

    /// Где камера: середина и приближение (для проверок кадров без окна).
    pub fn camera_view(&self) -> ([f64; 2], f64) {
        (
            [self.vector2d.camera.center.x, self.vector2d.camera.center.y],
            self.vector2d.camera.zoom,
        )
    }

    /// Скрипты сцены из файла (6.9), если они есть.
    pub fn script_info(&self) -> Option<reyvec_frame::ScriptInfo> {
        let s = &self.scene.scripts;
        (s.files > 0).then(|| s.clone())
    }

    /// Твёрдое сцены из файла в рисуемом кадре (показ столкновений в консоли).
    pub fn file_solids(&self) -> &[reyvec_frame::Collider] {
        &self.scene.solids
    }

    /// Точка уровня `at` (единицы сцены) на экране (И.9): x, y от -1 до 1, y вверх, при
    /// соотношении сторон `aspect` — в плоском виде через камеру, в 2.5D-виде (7.9) через
    /// его камеру на передней плоскости твёрдого. `None` — позади камеры.
    pub fn level_point(&self, at: [f32; 2], aspect: f32) -> Option<[f32; 2]> {
        let center = [self.vector2d.camera.center.x, self.vector2d.camera.center.y];
        if self.level25d.level_view {
            let s = crate::level3d::LEVEL_SCALE;
            let cam = crate::level3d::camera(
                center,
                self.vector2d.camera.zoom,
                self.level25d.level_orbit,
            );
            let p = cam.project(
                glam::Vec3::new(at[0] * s, at[1] * s, crate::level3d::SOLID_FRONT),
                aspect,
            )?;
            return Some([p.x, p.y]);
        }
        let zoom = self.vector2d.camera.zoom;
        let sx = ((f64::from(at[0]) - center[0]) * zoom) as f32;
        let sy = ((f64::from(at[1]) - center[1]) * zoom) as f32;
        Some([sx / aspect.max(1e-6), sy])
    }

    /// Цели и враги сцены из файла в рисуемом кадре (И.9): плашки над ними.
    pub fn file_targets(&self) -> &[reyvec_frame::TargetView] {
        &self.scene.targets
    }

    /// Снимок сцены из файла, который рисуется сейчас.
    pub fn file_player(&self) -> Option<reyvec_frame::PlayerView> {
        self.scene.player
    }

    /// Камера за персонажем: пока он в рамке посередине экрана, камера стоит; вышел —
    /// камера плавно догоняет, чтобы он снова был у края рамки.
    fn follow_player(&mut self, time: f32) {
        // Тряска прошлого кадра снимается: камера догоняет героя от своего места.
        self.vector2d.camera.center.x -= self.shake_offset[0];
        self.vector2d.camera.center.y -= self.shake_offset[1];
        self.shake_offset = [0.0, 0.0];
        let Some(p) = self.scene.player.filter(|_| self.follow) else {
            self.follow_time = None;
            return;
        };
        // В первом кадре камера сразу встаёт на место.
        let dt = self
            .follow_time
            .map_or(1.0, |t| f64::from((time - t).clamp(0.0, 0.1)));
        self.follow_time = Some(time);
        let z = self.vector2d.camera.zoom;
        let c = self.vector2d.camera.center;
        let (px, py) = (f64::from(p.at[0]), f64::from(p.at[1]));
        let target = |c: f64, p: f64, below: f64, above: f64| {
            if p < c - below / z {
                p + below / z
            } else if p > c + above / z {
                p - above / z
            } else {
                c
            }
        };
        let tx = target(c.x, px, FOLLOW_X, FOLLOW_X);
        let ty = target(c.y, py, FOLLOW_BELOW, FOLLOW_ABOVE);
        let k = 1.0 - (-FOLLOW_RATE * dt).exp();
        self.vector2d.camera.center.x += (tx - c.x) * k;
        self.vector2d.camera.center.y += (ty - c.y) * k;
        // Тряска от попадания (6.5): быстрые колебания с затухающим размахом.
        let amp = f64::from(self.scene.shake);
        if amp > 0.0 {
            let t = f64::from(time);
            self.shake_offset = [amp * (t * 71.0).sin(), amp * (t * 53.0 + 1.3).cos()];
            self.vector2d.camera.center.x += self.shake_offset[0];
            self.vector2d.camera.center.y += self.shake_offset[1];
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
                self.space3d.space.set_hand(reyvec_sdf::Hand {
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
                    reyvec_sdf::view3d::cull_frame(&mut frame, view_proj, !level, mirrors);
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
                    let frustum = reyvec_sdf::view3d::Frustum::new(view);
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

    /// Кадр, где нет ничего, кроме сцены «3D» (2.5D-вид уровня, 7.20а): ни векторов, ни
    /// SDF-предметов, ни спрайтов, ни частиц. Тогда картинка сцены с MSAA, её сведение и
    /// копирование в окно не нужны: при уменьшенном разрешении 3D «вывод» растягивает
    /// освещённую картинку «3D» прямо в окно, при 100 % «освещение 3D» красит окно само.
    /// Сглаживать MSAA в таком кадре нечего — один треугольник на весь экран.
    fn direct_space(&self, frame: FrameData) -> bool {
        #[cfg(test)]
        if self.space3d.no_direct {
            return false;
        }
        frame.scene == DemoScene::Space
            && frame.vector.is_none()
            && frame.object_count == 0
            && frame.sprite_count == 0
            && self
                .particles2d
                .particle_steps
                .iter()
                .all(|f| f.span.count == 0)
            && self.space3d.space_present != vk::Pipeline::null()
            && self.space3d.space_shade_present != vk::Pipeline::null()
    }

    /// Проход «вывод» прямого вывода «3D» (7.20а, только при уменьшенном разрешении 3D):
    /// растяжение картинки «цвет 3D» с шумом против полос прямо в окно, одним треугольником.
    fn add_direct_output<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        color: ImageHandle,
        bloom: Option<ImageHandle>,
        target: ImageHandle,
    ) {
        let layout = bindless.pipeline_layout;
        let flags = (u32::from(self.light2d.dither) * SPACE_FLAG_DITHER)
            | (u32::from(bloom.is_some()) * UPSCALE_FLAG_GLOW);
        let mut uses = vec![(color, Access::Sampled), (target, Access::ColorAttachment)];
        if let Some(b) = bloom {
            uses.push((b, Access::Sampled));
        }
        graph.add_pass("вывод", &uses, move |p| {
            let push = space_push(
                &frame.space_camera,
                frame.extent,
                frame.time,
                frame.space_address,
                SpaceSlots {
                    target: p.texture(color),
                    cone: bloom.map_or(0, |b| p.texture(b)),
                    ..SpaceSlots::default()
                },
                flags,
            );
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл картинку «цвет 3D» в чтение, а окно в цель рисования;
            // конвейер и буфер сцены этого кадра живы, пока кадр рисуется.
            unsafe {
                begin_color_pass(d, cmd, p.view(target), p.extent(target));
                bindless.bind(d, cmd);
                d.cmd_bind_pipeline(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    self.space3d.space_present,
                );
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        });
    }

    /// Шумодав режима «качество» (путь ReSTIR, шаг 5, raymarch_denoise.slang): свет `light`
    /// копится по времени (память — буфер `path.history`), потом размывается с оглядкой на
    /// края (SVGF, DENOISE_PASSES проходов с шагом 1, 2, 4…) и умножается на цвет первой
    /// точки `albedo` с дымкой в картинку `out`. Без памяти (шумодав выключен, свет разделён
    /// ради ReSTIR GI) — только сборка.
    #[allow(clippy::too_many_arguments)]
    fn add_denoise_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        path: crate::path_ref::PathFrame,
        gbuffer: ImageHandle,
        light: ImageHandle,
        albedo: ImageHandle,
        out: ImageHandle,
    ) {
        let layout = bindless.pipeline_layout;
        let camera = frame.space_camera;
        let ext = frame.space_extent;
        let pipeline = self.space3d.space_denoise;
        // (имя, вход, выход, вид прохода и шаг)
        let mut steps = Vec::new();
        let mut from = light;
        // Без шумодава (path.history == 0, а свет разделён ради ReSTIR GI) — только сборка.
        let passes = if path.history != 0 {
            let timed = graph.create("свет 3D: время", ext, SPACE_COLOR_FORMAT);
            steps.push(("шумодав: время", light, timed, DENOISE_TEMPORAL));
            from = timed;
            DENOISE_PASSES
        } else {
            0
        };
        for k in 0..passes {
            let to = graph.create("свет 3D: размытый", ext, SPACE_COLOR_FORMAT);
            steps.push((
                "шумодав: размытие",
                from,
                to,
                DENOISE_ATROUS | (1 << k) << 8,
            ));
            from = to;
        }
        steps.push(("шумодав: сборка", from, out, DENOISE_COMPOSE));
        for (name, src, dst, flags) in steps {
            let compose = flags == DENOISE_COMPOSE;
            let mut uses = vec![
                (gbuffer, Access::ComputeSampled),
                (src, Access::ComputeSampled),
                (dst, Access::ComputeWrite),
            ];
            if compose {
                uses.push((albedo, Access::ComputeSampled));
            }
            let temporal = flags == DENOISE_TEMPORAL;
            graph.add_pass(name, &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: if compose { p.texture(albedo) } else { 0 },
                        target: p.storage(dst),
                        cone: p.texture(src),
                        meshes: path.count,
                        edges: path.history,
                    },
                    flags,
                );
                // Память читал и писал этот же проход прошлого кадра.
                let order = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл входы в чтение, а выход в запись; буфер памяти
                // удаляется только отложенно, барьер упорядочивает его с прошлым кадром;
                // буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    if temporal {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&order),
                        );
                    }
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
        }
    }

    /// Проходы сцены «3D» до освещения: лучи, тени, края и (при уменьшенном разрешении или
    /// прямом выводе в окно `direct`, 7.20а) освещение. Оно красит свою картинку «цвет 3D»,
    /// а при прямом выводе и разрешении 100 % — сразу окно (с шумом против полос).
    /// Возвращает буфер геометрии, тени, края и картинку «цвет 3D», если она есть.
    fn add_space_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        direct: Option<ImageHandle>,
    ) -> SpacePasses {
        let layout = bindless.pipeline_layout;
        let camera = frame.space_camera;
        let ext = frame.space_extent;
        // Куски поля уровня, перепечённые в этом кадре (7.18г), — до всех лучей кадра.
        if let Some(patch) = &self.level25d.level_patch {
            graph.add_pass("правка поля уровня", &[], move |p| {
                // SAFETY: проход вне рисования; картинки поля живы, пока поле готово
                // (удаляются отложенно), буфер-источник — до конца кадра.
                unsafe {
                    crate::resources::record_texture_patches(
                        p.device,
                        p.cmd,
                        patch.src,
                        &patch.images,
                    );
                }
            });
        }
        // Запечённое поле расстояний (7.10б): кубики у сдвинутых предметов и вошедшие
        // в слои при полёте камеры — до всех лучей кадра.
        if let Some(field) = frame.space_field {
            let bake = self.space3d.space_field_bake;
            let copies = self.space3d.space_field.copies.clone();
            graph.add_pass("поле", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер жив, пока жива сцена; буферы
                // поля и задания кадра живы, пока кадр выполняется.
                unsafe {
                    crate::field::SpaceField::record(
                        p.device, p.cmd, bindless, layout, bake, &field, &copies,
                    );
                }
            });
        }
        // Замер фильтра (опыт Р4): одна и та же работа обычными и тензорными ядрами.
        if let Some(bench) = frame.space_bench {
            let plain = self.space3d.bench_plain;
            graph.add_pass("фильтр: обычные ядра", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер и буферы замера живы (удаляются
                // отложенно).
                unsafe {
                    crate::tensor_bench::TensorBench::record(
                        p.device, p.cmd, layout, plain, &bench, false,
                    );
                }
            });
            let tensor = self.space3d.bench_tensor;
            if tensor != vk::Pipeline::null() {
                graph.add_pass("фильтр: тензорные ядра", &[], move |p| {
                    // SAFETY: как у прохода выше.
                    unsafe {
                        crate::tensor_bench::TensorBench::record(
                            p.device, p.cmd, layout, tensor, &bench, true,
                        );
                    }
                });
            }
        }
        // Кэш солнца (опыт Р2): квадраты карты неподвижного — до теней и краёв.
        if let Some(sun) = frame.space_sun {
            let bake = self.space3d.space_sun_bake;
            let envelope = self.space3d.space_sun_envelope;
            graph.add_pass("кэш солнца", &[], move |p| {
                // SAFETY: проход вне рисования; конвейер жив, пока жива сцена; картинка и
                // буферы кэша удаляются отложенно, после конца кадра.
                unsafe {
                    crate::sun_cache::SunCache::record(
                        p.device, p.cmd, bindless, layout, bake, envelope, &sun,
                    );
                }
            });
        }
        // Эталон 3D: вместо всех проходов — трассировка путей, сумма копится в буфере.
        if let Some(path) = frame.space_path.filter(|p| !p.live) {
            let out = graph.create("эталон 3D", ext, SPACE_COLOR_FORMAT);
            let pipeline = self.space3d.space_path;
            graph.add_pass(
                "эталон 3D",
                &[(out, Access::ComputeWrite)],
                move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            target: p.storage(out),
                            meshes: path.count,
                            edges: path.sums,
                            ..SpaceSlots::default()
                        },
                        path.bounces,
                    );
                    // Сумму читал и писал этот же проход прошлого кадра.
                    let order = [vk::MemoryBarrier2::default()
                        .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                        .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                        .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                        .dst_access_mask(
                            vk::AccessFlags2::SHADER_STORAGE_READ
                                | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                        )];
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинку в запись; буфер суммы удаляется только
                    // отложенно, буфер сцены этого кадра жив, пока кадр рисуется; барьер
                    // упорядочивает сумму с прошлым кадром.
                    unsafe {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&order),
                        );
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                },
            );
            return (out, out, None, Some(out), None, None);
        }
        // Предварительное шагание конусами (7.8): точка на квадрат 8×8 пикселей.
        let tiles = vk::Extent2D {
            width: ext.width.div_ceil(CONE_TILE),
            height: ext.height.div_ceil(CONE_TILE),
        };
        let cone = graph.create("конусы 3D", tiles, CONE_FORMAT);
        graph.add_pass(
            "лучи 3D грубо",
            &[(cone, Access::ColorAttachment)],
            move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots::default(),
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинку конусов в цель рисования; буфер сцены
                // и буфер счётчиков этого кадра живы, пока кадр рисуется.
                unsafe {
                    // Первый проход лучей кадра: счётчики (7.18д2) — с нуля.
                    if let Some((_, buffer, _)) = frame.space_counters {
                        crate::counters::record_reset(d, cmd, buffer);
                    }
                    begin_color_pass(d, cmd, p.view(cone), tiles);
                    bindless.bind(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_cone, |c| c.0.cone);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            },
        );
        // Полигональные модели (7.6ж): растеризация с глубиной в свой буфер геометрии
        // той же раскладки. «Реймарчинг» не шагает дальше них и берёт их точку, если
        // луч ни во что не попал раньше.
        //
        // С образцами MSAA (7.18е2) по числу лучей краёв: каждый луч края берёт свой
        // образец, и край призмы получает столько же ступеней, сколько край формы SDF.
        let pairs = ext != frame.extent;
        #[cfg(not(test))]
        let mesh_counts = self.space3d.mesh_counts;
        #[cfg(test)]
        let mesh_counts = if self.space3d.no_mesh_msaa {
            vk::SampleCountFlags::empty()
        } else {
            self.space3d.mesh_counts
        };
        let (mesh_msaa, mesh_flags) = if frame.space_edges.is_some() {
            mesh_samples(mesh_counts, pairs)
        } else {
            (Msaa::Off, 0)
        };
        let mesh_pipeline = match mesh_msaa {
            Msaa::X2 => self.space3d.space_mesh_ms[0],
            Msaa::X4 => self.space3d.space_mesh_ms[1],
            _ => self.space3d.space_mesh,
        };
        let (mesh_msaa, mesh_flags, mesh_pipeline) = if mesh_pipeline == vk::Pipeline::null() {
            (Msaa::Off, 0, self.space3d.space_mesh)
        } else {
            (mesh_msaa, mesh_flags, mesh_pipeline)
        };
        // Текстуры цвета (8.14б2): тот же проход с второй целью «цвет полигонов 3D».
        let color_pipeline = match mesh_msaa {
            Msaa::X2 => self.space3d.space_mesh_color[1],
            Msaa::X4 => self.space3d.space_mesh_color[2],
            _ => self.space3d.space_mesh_color[0],
        };
        let textured = frame.space_textured && color_pipeline != vk::Pipeline::null();
        let shape_draws = if frame.scene == DemoScene::Space {
            self.space3d.shape_draws.clone()
        } else {
            Vec::new()
        };
        let meshes = (frame.space_vertices > 0 || frame.space_shapes).then(|| {
            let samples = mesh_msaa.samples();
            let meshes = graph.create_multisampled("полигоны 3D", ext, MESH_FORMAT, samples);
            let colors = textured.then(|| {
                graph.create_multisampled("цвет полигонов 3D", ext, MESH_COLOR_FORMAT, samples)
            });
            let depth =
                graph.create_multisampled("глубина полигонов 3D", ext, MESH_DEPTH_FORMAT, samples);
            let mut uses = vec![
                (meshes, Access::ColorAttachment),
                (depth, Access::StencilAttachment),
            ];
            if let Some(c) = colors {
                uses.push((c, Access::ColorAttachment));
            }
            let mesh_pipeline = if colors.is_some() {
                color_pipeline
            } else {
                mesh_pipeline
            };
            graph.add_pass("полигоны 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots::default(),
                    0,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки в цели рисования; буфер сцены
                // этого кадра жив, пока кадр рисуется.
                unsafe {
                    // Нули: бит попадания упакованной точки — 0 (pack_mesh). Цвет
                    // полигонов читается только там, где полигоны есть.
                    match colors {
                        Some(c) => begin_depth_pass_targets(
                            d,
                            cmd,
                            &[p.view(meshes), p.view(c)],
                            p.view(depth),
                            ext,
                            [0.0, 0.0, 0.0, 0.0],
                        ),
                        None => begin_depth_pass(
                            d,
                            cmd,
                            p.view(meshes),
                            p.view(depth),
                            ext,
                            [0.0, 0.0, 0.0, 0.0],
                        ),
                    }
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, mesh_pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    if frame.space_vertices > 0 {
                        d.cmd_draw(cmd, frame.space_vertices, 1, 0, 0);
                    }
                    // Сетки из форм (8.20б): место 0 — модели, у сеток места с 1.
                    for &[first, count, instances, first_instance] in &shape_draws {
                        d.cmd_draw(cmd, count, instances, first, first_instance);
                    }
                    d.cmd_end_rendering(cmd);
                }
            });
            (meshes, colors)
        });
        // Полигоны и их цвет (8.14б2), если в кадре есть текстуры.
        let tint = meshes.and_then(|(m, c)| c.map(|c| (m, c)));
        let meshes = meshes.map(|(m, _)| m);
        // Флаги чтения полигонов для «реймарчинга» и «краёв 3D».
        let mesh_bits = if meshes.is_some() {
            SPACE_FLAG_MESHES | mesh_flags
        } else {
            0
        };
        // Для освещения с текстурами (8.14б2): какие образцы полигонов есть, и что их цвет
        // — в старших 16 битах номера полигонов (tint_slot).
        let tint_bits = if tint.is_some() {
            SPACE_FLAG_MESHES | mesh_flags | SPACE_FLAG_MESH_COLOR
        } else {
            0
        };
        let gbuffer = graph.create("буфер геометрии 3D", ext, GBUFFER_FORMAT);
        if frame.space_compute {
            // Опыт 7.6м: те же лучи вычислительным шейдером, прямо в картинку буфера
            // геометрии (её читают тени и освещение как обычно).
            let mut uses = vec![
                (cone, Access::ComputeSampled),
                (gbuffer, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("реймарчинг", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        target: p.storage(gbuffer),
                        cone: p.texture(cone),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        ..SpaceSlots::default()
                    },
                    mesh_bits,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл конусы (и полигоны) в чтение, буфер геометрии в
                // запись; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_march_compute, |c| c.0.march_compute);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
        } else {
            let mut march_uses = vec![(cone, Access::Sampled), (gbuffer, Access::ColorAttachment)];
            if let Some(m) = meshes {
                march_uses.push((m, Access::Sampled));
            }
            graph.add_pass("реймарчинг", &march_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        cone: p.texture(cone),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        ..SpaceSlots::default()
                    },
                    mesh_bits,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в цель рисования; буфер сцены
                // этого кадра жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(gbuffer), ext);
                    bindless.bind(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_march, |c| c.0.march);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            });
        }
        // Режим «качество» (путь ReSTIR, шаг 2): от точки буфера геометрии — путь света,
        // по одному на пиксель; тени, отражения и освещение быстрого режима не нужны.
        if let Some(path) = frame.space_path.filter(|p| p.live) {
            let out = graph.create("путь 3D", ext, SPACE_COLOR_FORMAT);
            let pipeline = self.space3d.space_path;
            let uses = [
                (gbuffer, Access::ComputeSampled),
                (out, Access::ComputeWrite),
            ];
            // Запасы читают и пишут оба прохода, этот кадр и прошлый: барьер перед каждым.
            let order = || {
                [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )]
            };
            if let Some(clear) = path.cache {
                // Кэш света (шаг 5б): добавленное прошлым кадром — в среднее, старое —
                // освободить; картинка — только для размера (от него зависит, где таблица).
                let restir = self.space3d.space_restir;
                let flags = CACHE_RESOLVE | if clear { CACHE_CLEAR } else { 0 };
                graph.add_pass(
                    "кэш света: сводка",
                    &[(out, Access::ComputeWrite)],
                    move |p| {
                        let push = space_push(
                            &camera,
                            ext,
                            frame.time,
                            frame.space_address,
                            SpaceSlots {
                                target: p.storage(out),
                                meshes: path.count,
                                edges: path.sums,
                                ..SpaceSlots::default()
                            },
                            flags,
                        );
                        let barrier = order();
                        let (d, cmd) = (p.device, p.cmd);
                        // SAFETY: буфер запасов удаляется только отложенно, барьер упорядочивает
                        // таблицу с «путём 3D» прошлого кадра; буфер сцены этого кадра жив.
                        unsafe {
                            d.cmd_pipeline_barrier2(
                                cmd,
                                &vk::DependencyInfo::default().memory_barriers(&barrier),
                            );
                            bindless.bind_compute(d, cmd);
                            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                            d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                            d.cmd_dispatch(cmd, CACHE_ROW / 8, CACHE_ENTRIES / CACHE_ROW / 8, 1);
                        }
                    },
                );
            }
            if path.restir {
                let restir = self.space3d.space_restir;
                graph.add_pass("ReSTIR: кандидаты", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: p.texture(gbuffer),
                            target: p.storage(out),
                            meshes: path.count,
                            edges: path.sums,
                            ..SpaceSlots::default()
                        },
                        0,
                    );
                    let barrier = order();
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл буфер геометрии в чтение; буфер запасов удаляется
                    // только отложенно, буфер сцены этого кадра жив, пока кадр рисуется;
                    // барьер упорядочивает запасы с прошлым кадром.
                    unsafe {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&barrier),
                        );
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                });
            }
            // С шумодавом (шаг 5) и с ReSTIR GI (шаг 4) путь пишет свет без цвета первой
            // точки и отдельно цвет с дымкой; картинку собирает «шумодав: сборка».
            let denoise = path.history != 0;
            let split = (denoise || path.gi).then(|| {
                (
                    graph.create("свет 3D", ext, SPACE_COLOR_FORMAT),
                    graph.create("цвет первой точки 3D", ext, SPACE_COLOR_FORMAT),
                )
            });
            let mut path_uses = vec![(gbuffer, Access::ComputeSampled)];
            match split {
                Some((light, albedo)) => {
                    path_uses.push((light, Access::ComputeWrite));
                    path_uses.push((albedo, Access::ComputeWrite));
                }
                None => path_uses.push((out, Access::ComputeWrite)),
            }
            let flags = path.bounces
                | PATH_LIVE
                | if path.restir { PATH_RESTIR } else { 0 }
                | if path.gi { PATH_GI } else { 0 }
                | if path.cache.is_some() { PATH_CACHE } else { 0 }
                | if path.gi_quarter { PATH_GI_QUARTER } else { 0 }
                | if split.is_some() { PATH_SPLIT } else { 0 }
                // Кэш солнца (R5е): та же карта, что у «теней 3D», картинка вне графа.
                | frame
                    .space_sun
                    .filter(|s| s.ready)
                    .map_or(0, |s| PATH_SUN_STATIC | (s.slot << 16));
            graph.add_pass("путь 3D", &path_uses, move |p| {
                let (target, aux) = match split {
                    Some((light, albedo)) => (p.storage(light), p.storage(albedo)),
                    None => (p.storage(out), 0),
                };
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        target,
                        cone: aux,
                        meshes: path.count,
                        edges: path.sums,
                        ..SpaceSlots::default()
                    },
                    flags,
                );
                let barrier = order();
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии в чтение, а картинку в запись; буфер
                // сцены этого кадра жив, пока кадр рисуется; буфер запасов (если есть)
                // удаляется только отложенно, барьер упорядочивает его с «кандидатами».
                unsafe {
                    if path.restir || path.gi || path.cache.is_some() {
                        d.cmd_pipeline_barrier2(
                            cmd,
                            &vk::DependencyInfo::default().memory_barriers(&barrier),
                        );
                    }
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(
                        cmd,
                        ext.width.div_ceil(16) * 2,
                        ext.height.div_ceil(16) * 2,
                        1,
                    );
                }
            });
            if let Some((mut light, albedo)) = split {
                if path.gi {
                    // ReSTIR GI: запасы соседей, луч видимости, свет — к свету пути.
                    let gathered = graph.create("свет 3D: с отражённым", ext, SPACE_COLOR_FORMAT);
                    let uses = [
                        (gbuffer, Access::ComputeSampled),
                        (light, Access::ComputeSampled),
                        (gathered, Access::ComputeWrite),
                    ];
                    let restir = self.space3d.space_restir;
                    graph.add_pass("ReSTIR GI: соседи", &uses, move |p| {
                        let push = space_push(
                            &camera,
                            ext,
                            frame.time,
                            frame.space_address,
                            SpaceSlots {
                                gbuffer: p.texture(gbuffer),
                                target: p.storage(gathered),
                                cone: p.texture(light),
                                meshes: path.count,
                                edges: path.sums,
                                ..SpaceSlots::default()
                            },
                            RESTIR_GI_NEIGHBORS,
                        );
                        let barrier = order();
                        let (d, cmd) = (p.device, p.cmd);
                        // SAFETY: граф перевёл буфер геометрии и свет пути в чтение, а выход
                        // в запись; буфер запасов удаляется только отложенно, барьер
                        // упорядочивает его с «путём 3D»; буфер сцены этого кадра жив.
                        unsafe {
                            d.cmd_pipeline_barrier2(
                                cmd,
                                &vk::DependencyInfo::default().memory_barriers(&barrier),
                            );
                            bindless.bind_compute(d, cmd);
                            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, restir);
                            d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                            d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                        }
                    });
                    light = gathered;
                }
                self.add_denoise_passes(graph, bindless, frame, path, gbuffer, light, albedo, out);
            }
            return (gbuffer, out, None, Some(out), None, None);
        }
        // Тени и затенение в углах (7.4): мягкие, поэтому в половинном разрешении —
        // точка на квадрат 2×2 пикселя, вчетверо меньше лучей (7.6б). «Сцена»
        // растягивает их обратно с оглядкой на глубину и нормаль.
        let half = vk::Extent2D {
            width: ext.width.div_ceil(2),
            height: ext.height.div_ceil(2),
        };
        // Карты теней ламп от треугольников (7.9б): квадраты рядом в одной картинке.
        let (sun_draws, lamp_draws) = if frame.space_sun_maps > 0 {
            (
                self.space3d.sun_draws.clone(),
                self.space3d.lamp_draws.clone(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let shadow_maps = (frame.space_shadow_maps > 0 || frame.space_sun_maps > 0).then(|| {
            let lamps = frame.space_shadow_maps;
            let count = lamps + frame.space_sun_maps;
            let size = vk::Extent2D {
                width: SHADOW_MAP_SIZE * count,
                height: SHADOW_MAP_SIZE,
            };
            let maps = graph.create("карты теней ламп", size, SHADOW_MAP_FORMAT);
            let depth = graph.create("глубина карт теней", size, MESH_DEPTH_FORMAT);
            graph.add_pass(
                "карты теней ламп",
                &[
                    (maps, Access::ColorAttachment),
                    (depth, Access::StencilAttachment),
                ],
                move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots::default(),
                        0,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл картинки в цели рисования; буфер сцены
                    // этого кадра жив, пока кадр рисуется.
                    unsafe {
                        begin_depth_pass(
                            d,
                            cmd,
                            p.view(maps),
                            p.view(depth),
                            size,
                            [1e9, 0.0, 0.0, 0.0],
                        );
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.space3d.space_mesh_shadow,
                        );
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        // Экземпляр: квадрат карты — с 20-го бита, место сетки — ниже
                        // (mesh_shadow.slang).
                        for k in 0..count {
                            let viewport = vk::Viewport::default()
                                .x((k * SHADOW_MAP_SIZE) as f32)
                                .width(SHADOW_MAP_SIZE as f32)
                                .height(SHADOW_MAP_SIZE as f32)
                                .max_depth(1.0);
                            d.cmd_set_viewport(cmd, 0, &[viewport]);
                            if frame.space_vertices > 0 {
                                d.cmd_draw(cmd, frame.space_vertices, 1, 0, k << 20);
                            }
                            // Сетки из форм: в квадраты ламп сцены «3D» и солнца.
                            let draws = match k.checked_sub(lamps) {
                                Some(c) => sun_draws.get(c as usize),
                                None => lamp_draws.get(k as usize),
                            };
                            if let Some(draws) = draws {
                                for &[first, count, instances, first_instance] in draws {
                                    d.cmd_draw(
                                        cmd,
                                        count,
                                        instances,
                                        first,
                                        (k << 20) | first_instance,
                                    );
                                }
                            }
                        }
                        d.cmd_end_rendering(cmd);
                    }
                },
            );
            maps
        });
        // Флаг и номер картинки карт теней для «теней 3D» и «краёв 3D».
        // Кэш солнца (опыт Р2) — та же карта солнца, только своя картинка вне графа.
        let sun_static = frame.space_sun.filter(|s| s.ready).map(|s| s.slot);
        let map_flags = move |p: &PassContext| match (shadow_maps, sun_static) {
            (Some(m), _) => SPACE_FLAG_SHADOW_MAP | (p.texture(m) << 16),
            (None, Some(slot)) => SPACE_FLAG_SHADOW_MAP | (slot << 16),
            (None, None) => 0,
        };
        // Деревья коробок для теней через RT-ядра (опыт Р1) — до «теней 3D».
        if let (Some((slot, boxes, count)), Some(rt)) =
            (frame.space_ray, self.space3d.ray_boxes.as_ref())
        {
            graph.add_pass("коробки RT", &[], move |p| {
                // SAFETY: проход вне рисования; буфер сцены кадра жив, пока кадр рисуется, и
                // создан с ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR; ячейка `slot`
                // принадлежит этому кадру, прошлый её кадр закончен.
                unsafe { rt.record_build(p.device, p.cmd, slot, boxes, count) };
            });
        }
        let shadows = graph.create("тени 3D", half, SHADOW3D_FORMAT);
        // Тени из прошлого кадра (опыт Р3): прошлая картинка — вне графа; кадр начинается
        // с её копии, если камера стоит, и в конце копирует в неё свои тени.
        let reuse = frame.space_reuse.filter(|r| r.extent == half);
        let history = reuse.map(|r| {
            let initial = if r.written {
                Access::TransferDst.state()
            } else {
                crate::graph::ImageState::UNDEFINED
            };
            graph.import(
                "тени 3D: прошлый кадр",
                r.image,
                r.view,
                r.extent,
                SHADOW3D_FORMAT,
                initial,
                None,
            )
        });
        let load = reuse.is_some_and(|r| r.reuse);
        if let Some(h) = history.filter(|_| load) {
            graph.add_pass(
                "тени 3D: прошлый кадр",
                &[(h, Access::TransferSrc), (shadows, Access::TransferDst)],
                move |p| {
                    // SAFETY: граф перевёл картинки в раскладки копирования; размеры равны.
                    unsafe { copy_whole(p.device, p.cmd, p.image(h), p.image(shadows), half) };
                },
            );
        }
        let mut uses = vec![
            (gbuffer, Access::Sampled),
            (shadows, Access::ColorAttachment),
        ];
        if let Some(m) = shadow_maps {
            uses.push((m, Access::Sampled));
        }
        graph.add_pass("тени 3D", &uses, move |p| {
            let push = space_push(
                &camera,
                ext,
                frame.time,
                frame.space_address,
                SpaceSlots {
                    gbuffer: p.texture(gbuffer),
                    ..SpaceSlots::default()
                },
                map_flags(p),
            );
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл буфер геометрии в чтение, а тени в цель
            // рисования; буфер сцены этого кадра жив, пока кадр рисуется.
            unsafe {
                if load {
                    crate::pipeline::begin_color_pass_load(d, cmd, p.view(shadows), half);
                } else {
                    begin_color_pass(d, cmd, p.view(shadows), half);
                }
                bindless.bind(d, cmd);
                let pipeline = match (frame.space_counters, frame.space_ray) {
                    (Some(c), Some(_)) => c.0.shadow_rt,
                    (Some(c), None) => c.0.shadow,
                    (None, Some(_)) => self.space3d.space_shadow_rt,
                    (None, None) => self.space3d.space_shadow,
                };
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        });
        if let Some(h) = history {
            graph.add_pass(
                "тени 3D: запомнить",
                &[(shadows, Access::TransferSrc), (h, Access::TransferDst)],
                move |p| {
                    // SAFETY: граф перевёл картинки в раскладки копирования; размеры равны.
                    unsafe { copy_whole(p.device, p.cmd, p.image(shadows), p.image(h), half) };
                },
            );
        }
        // Отражения (Л1): из каждой блестящей точки буфера геометрии — луч по зеркальному
        // направлению; цвет того, что он встретил, смешивают с поверхностью «края 3D» и
        // «освещение 3D».
        let rough = frame.space_rough;
        let reflect = frame.space_reflect.then(|| {
            let image = graph.create("отражения 3D", ext, REFLECT_FORMAT);
            let mut uses = vec![
                (gbuffer, Access::ComputeSampled),
                (image, Access::ComputeWrite),
            ];
            if let Some(m) = shadow_maps {
                uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("отражения 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        target: p.storage(image),
                        ..SpaceSlots::default()
                    },
                    map_flags(p) | (u32::from(rough) * REFLECT_FLAG_ROUGH),
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии (и карты теней) в чтение, а картинку
                // отражений в запись; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.space3d.space_reflect,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                }
            });
            if !rough {
                return image;
            }
            // Размытые отражения (Л2): по строке, потом по столбцу, с оглядкой на края.
            let along = graph.create("отражения 3D: по строке", ext, REFLECT_FORMAT);
            let blurred = graph.create("отражения 3D: размытые", ext, REFLECT_FORMAT);
            for (src, dst, vertical) in [(image, along, false), (along, blurred, true)] {
                let mut uses = vec![
                    (gbuffer, Access::ComputeSampled),
                    (src, Access::ComputeSampled),
                    (dst, Access::ComputeWrite),
                ];
                if vertical {
                    uses.push((image, Access::ComputeSampled));
                }
                graph.add_pass("отражения 3D: размытие", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            gbuffer: p.texture(gbuffer),
                            target: p.storage(dst),
                            cone: p.texture(src),
                            meshes: p.texture(image),
                            ..SpaceSlots::default()
                        },
                        u32::from(vertical) * REFLECT_BLUR_VERTICAL,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл буфер геометрии и резкие отражения в чтение, а
                    // цель в запись; буфер сцены этого кадра жив, пока кадр рисуется.
                    unsafe {
                        bindless.bind_compute(d, cmd);
                        d.cmd_bind_pipeline(
                            cmd,
                            vk::PipelineBindPoint::COMPUTE,
                            self.space3d.space_reflect_blur,
                        );
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    }
                });
            }
            blurred
        });
        // Сглаживание краёв форм (7.6о): поиск пикселей краёв, потом по четыре луча
        // внутри каждого. «Сцена» берёт готовый цвет краёв из картинки краёв.
        let edges = frame.space_edges.map(|(list, list_buffer, count_buffer)| {
            let pairs = if ext == frame.extent {
                0
            } else {
                SPACE_FLAG_EDGE_PAIRS
            };
            let edges = graph.create("края 3D", ext, EDGE_FORMAT);
            // Слово 6 заголовка: замер (8.1), бит складок (8.2а, EDGE_CREASES) и бит
            // теней у границы (8.2б, EDGE_SHADOW_REUSE).
            let probe = self.space3d.edge_probe.word()
                | if self.space3d.edge_creases { 0x100 } else { 0 }
                | if self.space3d.edge_shadow_reuse {
                    0x200
                } else {
                    0
                };
            let far = self.space3d.edge_far;
            // Поиск краёв читает и образцы полигонов (7.18е2): пиксель, где они
            // расходятся, — край, даже если буфер геометрии у соседей одинаков.
            // Тени — для счётчиков краёв (8.11а): вариант со счётчиками освещает пиксель
            // и соседа за краем, чтобы узнать, виден ли край глазом.
            let mut find_uses = vec![
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                find_uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("края 3D: поиск", &find_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: p.texture(shadows),
                        target: p.storage(edges),
                        meshes: meshes.map_or(0, |m| p.texture(m)),
                        edges: list,
                        ..SpaceSlots::default()
                    },
                    mesh_bits | pairs,
                );
                // Начало списка: 0 групп, размеры запуска 1 и 1, 0 пикселей всего, 0
                // ненадёжных и 0 надёжных (7.19а), замер краёв по частям (8.1), одно слово
                // не занято.
                let mut header = [0u32; EDGE_HEADER];
                header[1] = 1;
                header[2] = 1;
                header[6] = probe;
                // Размеры запуска «края 3D: тени» (8.22): групп ненадёжных, 1, 1.
                header[11] = 1;
                header[12] = 1;
                // Размеры запуска «лучей теней краёв» (8.25): групп по 64 работы, 1, 1.
                header[EDGE_TASK_GROUPS_WORD as usize + 1] = 1;
                header[EDGE_TASK_GROUPS_WORD as usize + 2] = 1;
                // Порог «края: два луча вдали» (8.11б), 0 — выключено. Порог задан для
                // высоты 1080: при меньшей пиксель накрывает больше, порог растёт так же.
                header[9] = (far * 1080.0 / ext.height.max(1) as f32).to_bits();
                let start: Vec<u8> = header.iter().flat_map(|w| w.to_ne_bytes()).collect();
                // Список этого кадра в прошлый раз читали проход «края 3D» и копия
                // счётчика для процессора.
                let before_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT
                            | vk::PipelineStageFlags2::COPY,
                    )
                    .src_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ
                            | vk::AccessFlags2::TRANSFER_READ,
                    )
                    .dst_stage_mask(vk::PipelineStageFlags2::COPY)
                    .dst_access_mask(vk::AccessFlags2::TRANSFER_WRITE)];
                let after_reset = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE,
                    )];
                let after = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT
                            | vk::PipelineStageFlags2::COPY,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ
                            | vk::AccessFlags2::TRANSFER_READ,
                    )];
                // Начало списка (со счётчиками пикселей) — процессору, для панели
                // (7.18б); читается, когда кадр закончен.
                let count_copy = [vk::BufferCopy::default().size(EDGE_HEADER as u64 * 4)];
                let to_host = [vk::BufferMemoryBarrier2::default()
                    .buffer(count_buffer)
                    .size(vk::WHOLE_SIZE)
                    .src_stage_mask(vk::PipelineStageFlags2::COPY)
                    .src_access_mask(vk::AccessFlags2::TRANSFER_WRITE)
                    .dst_stage_mask(vk::PipelineStageFlags2::HOST)
                    .dst_access_mask(vk::AccessFlags2::HOST_READ)
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл буфер геометрии (и полигоны) в чтение, а
                // картинку краёв в запись; список краёв и буфер сцены этого кадра
                // живы, пока кадр рисуется; барьеры выше упорядочивают список с
                // прошлым кадром и со следующим проходом.
                unsafe {
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&before_reset),
                    );
                    d.cmd_update_buffer(cmd, list_buffer, 0, &start);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after_reset),
                    );
                    bindless.bind_compute(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_edge_find, |c| c.0.edge_find);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch(cmd, ext.width.div_ceil(8), ext.height.div_ceil(8), 1);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&after),
                    );
                    d.cmd_copy_buffer(cmd, list_buffer, count_buffer, &count_copy);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().buffer_memory_barriers(&to_host),
                    );
                }
            });
            // Точные тени ненадёжных пикселей края (8.22, 8.25): отдельный проход перед
            // «краями 3D» из двух запусков. Первый решает, какие доли света можно взять из
            // картинки теней, и собирает остальные в общий список работ; второй пускает
            // лучи по списку, поток на работу. Доли света — в списке краёв, «края 3D»
            // читают их оттуда.
            let mut shadow_uses = vec![
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                shadow_uses.push((m, Access::ComputeSampled));
            }
            if let Some((_, c)) = tint {
                shadow_uses.push((c, Access::ComputeSampled));
            }
            if let Some(m) = shadow_maps {
                shadow_uses.push((m, Access::ComputeSampled));
            }
            graph.add_pass("края 3D: тени", &shadow_uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: p.texture(shadows),
                        target: p.storage(edges),
                        meshes: tint.map_or_else(
                            || meshes.map_or(0, |m| p.texture(m)),
                            |t| tint_slot(p, t),
                        ),
                        edges: list,
                        ..SpaceSlots::default()
                    },
                    mesh_bits | tint_bits | pairs | map_flags(p),
                );
                // Список работ записан первым запуском — второй читает его и размеры
                // запуска; доли света — дальше, «краям 3D».
                let written = [vk::MemoryBarrier2::default()
                    .src_stage_mask(vk::PipelineStageFlags2::COMPUTE_SHADER)
                    .src_access_mask(vk::AccessFlags2::SHADER_STORAGE_WRITE)
                    .dst_stage_mask(
                        vk::PipelineStageFlags2::COMPUTE_SHADER
                            | vk::PipelineStageFlags2::DRAW_INDIRECT,
                    )
                    .dst_access_mask(
                        vk::AccessFlags2::SHADER_STORAGE_READ
                            | vk::AccessFlags2::SHADER_STORAGE_WRITE
                            | vk::AccessFlags2::INDIRECT_COMMAND_READ,
                    )];
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки в чтение, а картинку краёв в запись;
                // список краёв записан (барьер в проходе поиска) и жив весь кадр; барьеры
                // выше упорядочивают запуски между собой и с «краями 3D».
                unsafe {
                    bindless.bind_compute(d, cmd);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.space3d.space_edge_shadows,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch_indirect(cmd, list_buffer, EDGE_SHADOW_GROUPS_WORD * 4);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&written),
                    );
                    let rays = frame
                        .space_counters
                        .map_or(self.space3d.space_edge_shadow_rays, |c| {
                            c.0.edge_shadow_rays
                        });
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, rays);
                    d.cmd_dispatch_indirect(cmd, list_buffer, EDGE_TASK_GROUPS_WORD * 4);
                    d.cmd_pipeline_barrier2(
                        cmd,
                        &vk::DependencyInfo::default().memory_barriers(&written),
                    );
                }
            });
            let mut uses = vec![
                (cone, Access::ComputeSampled),
                (gbuffer, Access::ComputeSampled),
                (shadows, Access::ComputeSampled),
                (edges, Access::ComputeWrite),
            ];
            if let Some(m) = meshes {
                uses.push((m, Access::ComputeSampled));
            }
            if let Some((_, c)) = tint {
                uses.push((c, Access::ComputeSampled));
            }
            if let Some(m) = shadow_maps {
                uses.push((m, Access::ComputeSampled));
            }
            if let Some(r) = reflect {
                uses.push((r, Access::ComputeSampled));
            }
            graph.add_pass("края 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: shadow_slot(p, shadows, reflect),
                        target: p.storage(edges),
                        cone: p.texture(cone),
                        meshes: tint.map_or_else(
                            || meshes.map_or(0, |m| p.texture(m)),
                            |t| tint_slot(p, t),
                        ),
                        edges: list,
                    },
                    mesh_bits | tint_bits | pairs | map_flags(p),
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки в чтение, а картинку краёв в запись;
                // список краёв записан (барьер в прошлом проходе) и жив весь кадр.
                unsafe {
                    bindless.bind_compute(d, cmd);
                    let pipeline = frame
                        .space_counters
                        .map_or(self.space3d.space_edges, |c| c.0.edges);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_dispatch_indirect(cmd, list_buffer, 0);
                }
            });
            edges
        });
        // Счётчики лучей (7.18д2) — процессору, после последнего прохода лучей.
        if let Some((_, gpu, host)) = frame.space_counters {
            graph.add_pass("счётчики 3D", &[], move |p| {
                // SAFETY: проход вне рисования; оба буфера этого кадра живы, пока он
                // рисуется, и созданы с нужными флагами (counter_buffers).
                unsafe { crate::counters::record_copy(p.device, p.cmd, gpu, host) };
            });
        }
        // Уменьшенное разрешение (7.14): освещение здесь же, в своей картинке того же
        // размера; «сцена» растянет её на весь кадр. При прямом выводе (7.20а) — всегда:
        // при разрешении 100 % освещение красит само окно, иначе «вывод» растянет картинку
        // прямо в окно.
        // Сглаживание по картинке (8.12а) читает освещённую картинку, поэтому освещение
        // тогда всегда красит «цвет 3D», а не окно.
        let post_aa = frame.scene == DemoScene::Space && self.post_aa_on();
        // Свечение 3D (8.16) тоже читает освещённую картинку.
        let glow = frame.scene == DemoScene::Space && self.light2d.glow;
        let window = direct.filter(|_| ext == frame.extent && !post_aa && !glow);
        let lit = (direct.is_some() || ext != frame.extent || post_aa).then(|| {
            let color = window.unwrap_or_else(|| graph.create("цвет 3D", ext, SPACE_COLOR_FORMAT));
            let mut uses = vec![
                (gbuffer, Access::Sampled),
                (shadows, Access::Sampled),
                (color, Access::ColorAttachment),
            ];
            if let Some(e) = edges {
                uses.push((e, Access::Sampled));
            }
            if let Some((m, c)) = tint {
                uses.push((m, Access::Sampled));
                uses.push((c, Access::Sampled));
            }
            if let Some(r) = reflect {
                uses.push((r, Access::Sampled));
            }
            let (pipeline, dither) = match window {
                Some(_) => (
                    self.space3d.space_shade_present,
                    u32::from(self.light2d.dither) * SPACE_FLAG_DITHER,
                ),
                None => (self.space3d.space_shade_small, 0),
            };
            graph.add_pass("освещение 3D", &uses, move |p| {
                let push = space_push(
                    &camera,
                    ext,
                    frame.time,
                    frame.space_address,
                    SpaceSlots {
                        gbuffer: p.texture(gbuffer),
                        shadows: shadow_slot(p, shadows, reflect),
                        target: edges.map_or(0, |e| p.texture(e)),
                        meshes: tint.map_or(0, |t| tint_slot(p, t)),
                        ..SpaceSlots::default()
                    },
                    (u32::from(edges.is_some()) * SPACE_FLAG_EDGES) | dither | tint_bits,
                );
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл картинки 3D в чтение, а цвет (или окно) в цель
                // рисования; буфер сцены этого кадра жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(color), ext);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            });
            color
        });
        let lit = match lit {
            Some(lit) if post_aa => {
                let smooth = graph.create("цвет 3D сглаженный", ext, SPACE_COLOR_FORMAT);
                let uses = [
                    (lit, Access::Sampled),
                    (gbuffer, Access::Sampled),
                    (smooth, Access::ColorAttachment),
                ];
                let pipeline = self.space3d.space_post_aa;
                graph.add_pass("сглаживание 3D", &uses, move |p| {
                    let push = space_push(
                        &camera,
                        ext,
                        frame.time,
                        frame.space_address,
                        SpaceSlots {
                            target: p.texture(lit),
                            gbuffer: p.texture(gbuffer),
                            ..SpaceSlots::default()
                        },
                        0,
                    );
                    let (d, cmd) = (p.device, p.cmd);
                    // SAFETY: граф перевёл освещённую картинку в чтение, а сглаженную в
                    // цель рисования; конвейер жив, пока кадр рисуется.
                    unsafe {
                        begin_color_pass(d, cmd, p.view(smooth), ext);
                        bindless.bind(d, cmd);
                        d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                        d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                        d.cmd_draw(cmd, 3, 1, 0, 0);
                        d.cmd_end_rendering(cmd);
                    }
                });
                Some(smooth)
            }
            other => other,
        };
        let color = lit.filter(|_| window.is_none());
        (
            gbuffer,
            shadows,
            edges,
            color,
            tint.map(|t| (t, tint_bits)),
            reflect,
        )
    }

    /// Проходы поля расстояний сцены «свет» (4.2): «маска» рисует фигуры, отбрасывающие
    /// тень, в уменьшенном разрешении (SDF-фигуры сцены и силуэты слоёв `shadows` из их
    /// готовых картинок); «поле» строит из неё расстояния jump flooding.
    /// Возвращает картинку поля (расстояние со знаком в единицах сцены).
    fn add_field_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        shadows: Vec<LayerImage>,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        let size = field_size(frame.extent, self.light2d.field_downscale);
        let mask = graph.create("маска теней", size, field_format("light_mask"));
        let seeds = [
            graph.create("семена поля", size, field_format("jfa_seed")),
            graph.create("семена поля", size, field_format("jfa_seed")),
        ];
        let field = graph.create("поле расстояний", size, field_format("jfa_field"));
        let camera = self.vector2d.camera;
        // Одна команда рисования на весь экран: треугольник, без буферов.
        let draw =
            move |p: &PassContext, target: ImageHandle, pipeline: vk::Pipeline, push: &[u8]| {
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл цель в раскладку рисования, а прочитанные картинки — в
                // чтение; конвейер жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(target), size);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            };
        let downscale = self.light2d.field_downscale;
        let mut uses = vec![(mask, Access::ColorAttachment)];
        uses.extend(shadows.iter().map(|l| (l.image, Access::Sampled)));
        graph.add_pass("маска", &uses, move |p| {
            let push = sdf_push(frame.time, frame.extent, camera, None, false, false, false);
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл маску в раскладку рисования, а картинки слоёв (уже
            // нарисованные) в чтение; конвейеры живы, пока кадр рисуется.
            unsafe {
                // Очистка нулём: «ничего не закрыто». Цвет фона кадра (не ноль) сделал бы
                // каждую точку маски чуть закрытой, то есть краем, и поле стало бы почти
                // нулевым везде (так было в сцене «слизь и магия», где маску не
                // перекрывают SDF-фигуры сцены «свет»).
                begin_color_pass_with(d, cmd, p.view(mask), size, [0.0; 4]);
                bindless.bind(d, cmd);
                // Сначала SDF-фигуры сцены на всю маску (в сценах «слизь и магия» и «лаборатория мага» их нет,
                // маска просто очищена), потом SDF-объекты и силуэты слоёв поверх.
                if frame.scene.has_demo_shapes() {
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.field.mask,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push[..24]);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if frame.object_count > 0 {
                    let push = object_push(frame, camera, 1);
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.object_mask,
                    );
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 6, frame.object_count, 0, 0);
                }
                if !shadows.is_empty() {
                    d.cmd_bind_pipeline(
                        cmd,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.light2d.field.mask_layer,
                    );
                }
                for l in &shadows {
                    let mut push = [0u8; 24];
                    push[..4].copy_from_slice(&p.texture(l.image).to_ne_bytes());
                    push[4..8].copy_from_slice(&(downscale as f32).to_ne_bytes());
                    push[8..12].copy_from_slice(&l.rect.offset.x.to_ne_bytes());
                    push[12..16].copy_from_slice(&l.rect.offset.y.to_ne_bytes());
                    push[16..20].copy_from_slice(&(l.rect.extent.width as f32).to_ne_bytes());
                    push[20..].copy_from_slice(&(l.rect.extent.height as f32).to_ne_bytes());
                    d.cmd_set_scissor(cmd, 0, &[mask_rect(l.rect, downscale, size)]);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                d.cmd_end_rendering(cmd);
            }
        });
        graph.add_pass(
            "поле",
            &[(mask, Access::Sampled), (seeds[0], Access::ColorAttachment)],
            move |p| {
                draw(
                    p,
                    seeds[0],
                    self.light2d.field.seed,
                    &p.texture(mask).to_ne_bytes(),
                );
            },
        );
        let mut current = 0;
        for step in jfa_steps(size) {
            let (src, dst) = (seeds[current], seeds[1 - current]);
            graph.add_pass(
                "поле",
                &[(src, Access::Sampled), (dst, Access::ColorAttachment)],
                move |p| {
                    let mut push = [0u8; 8];
                    push[..4].copy_from_slice(&p.texture(src).to_ne_bytes());
                    push[4..].copy_from_slice(&step.to_ne_bytes());
                    draw(p, dst, self.light2d.field.step, &push);
                },
            );
            current = 1 - current;
        }
        let last = seeds[current];
        // Сколько единиц сцены в пикселе поля: высота экрана — 2 единицы при приближении 1.
        let scene_per_pixel = 2.0 / (size.height as f32 * camera.zoom as f32);
        graph.add_pass(
            "поле",
            &[
                (last, Access::Sampled),
                (mask, Access::Sampled),
                (field, Access::ColorAttachment),
            ],
            move |p| {
                let mut push = [0u8; 12];
                push[..4].copy_from_slice(&p.texture(last).to_ne_bytes());
                push[4..8].copy_from_slice(&p.texture(mask).to_ne_bytes());
                push[8..].copy_from_slice(&scene_per_pixel.to_ne_bytes());
                draw(p, field, self.light2d.field.field, &push);
            },
        );
        field
    }

    /// Проход «свет» сцены «лампы и тени» (4.3): в разрешении поля для каждой точки
    /// складывает свет всех источников с мягкими тенями по полю `field`. Возвращает
    /// картинку света, на которую «вывод» умножает кадр.
    /// Проходы свечения (4.4): «свечение» уменьшает освещённый кадр цепочкой картинок
    /// (половина кадра, четверть, … до [`BLOOM_LEVELS`] ступеней), оставляя только то,
    /// что ярче [`GLOW_THRESHOLD`], и собирает цепочку обратно с размытием. Возвращает
    /// картинку в половину кадра, которую вывод добавляет к кадру.
    fn add_bloom_passes<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        scene: ImageHandle,
        light: Option<ImageHandle>,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        let sizes = bloom_sizes(frame.extent);
        let down: Vec<ImageHandle> = sizes
            .iter()
            .map(|&size| graph.create("свечение вниз", size, BLOOM_FORMAT))
            .collect();
        let draw = move |p: &PassContext,
                         target: ImageHandle,
                         size: vk::Extent2D,
                         pipeline: vk::Pipeline,
                         push: &[u8]| {
            let (d, cmd) = (p.device, p.cmd);
            // SAFETY: граф перевёл цель в раскладку рисования, а прочитанные картинки — в
            // чтение; конвейер жив, пока кадр рисуется.
            unsafe {
                begin_color_pass(d, cmd, p.view(target), size);
                bindless.bind(d, cmd);
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline);
                d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, push);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_rendering(cmd);
            }
        };
        let texel = |size: vk::Extent2D| [1.0 / size.width as f32, 1.0 / size.height as f32];
        for (i, &size) in sizes.iter().enumerate() {
            let target = down[i];
            let source = if i == 0 { scene } else { down[i - 1] };
            let mut uses = vec![(source, Access::Sampled), (target, Access::ColorAttachment)];
            if let (0, Some(light)) = (i, light) {
                uses.push((light, Access::Sampled));
            }
            let pipeline = self.light2d.bloom_down;
            graph.add_pass("свечение", &uses, move |p| {
                let mut push = [0u8; 24];
                push[..4].copy_from_slice(&p.texture(source).to_ne_bytes());
                if let (0, Some(light)) = (i, light) {
                    push[4..8].copy_from_slice(&p.texture(light).to_ne_bytes());
                }
                // Шаг: 0 — кадр со светом, 1 — уменьшение, 2 — кадр без картинки света.
                let mode = match (i, light) {
                    (0, Some(_)) => 0u32,
                    (0, None) => 2,
                    _ => 1,
                };
                push[8..12].copy_from_slice(&mode.to_ne_bytes());
                push[12..16].copy_from_slice(&GLOW_THRESHOLD.to_ne_bytes());
                let t = texel(size);
                push[16..20].copy_from_slice(&t[0].to_ne_bytes());
                push[20..24].copy_from_slice(&t[1].to_ne_bytes());
                draw(p, target, size, pipeline, &push);
            });
        }
        // Обратно: каждая ступень = своя картинка шага вниз + растянутая ступень меньше.
        let mut small = down[down.len() - 1];
        for i in (0..sizes.len() - 1).rev() {
            let size = sizes[i];
            let same = down[i];
            let target = graph.create("свечение вверх", size, BLOOM_FORMAT);
            let pipeline = self.light2d.bloom_up;
            let from = small;
            graph.add_pass(
                "свечение",
                &[
                    (from, Access::Sampled),
                    (same, Access::Sampled),
                    (target, Access::ColorAttachment),
                ],
                move |p| {
                    let mut push = [0u8; 16];
                    push[..4].copy_from_slice(&p.texture(from).to_ne_bytes());
                    push[4..8].copy_from_slice(&p.texture(same).to_ne_bytes());
                    let t = texel(size);
                    push[8..12].copy_from_slice(&t[0].to_ne_bytes());
                    push[12..16].copy_from_slice(&t[1].to_ne_bytes());
                    draw(p, target, size, pipeline, &push);
                },
            );
            small = target;
        }
        small
    }

    fn add_light_pass<'a>(
        &'a self,
        graph: &mut RenderGraph<'a>,
        bindless: &'a Bindless,
        frame: FrameData,
        field: ImageHandle,
    ) -> ImageHandle {
        let layout = bindless.pipeline_layout;
        // Свет мельче кадра вдвое на любой видеокарте, даже если поле мельче: при
        // растяжении из четверти кадра резкие края теней шли лесенкой (узкое место 5).
        let size = field_size(frame.extent, LIGHT_DOWNSCALE);
        let light = graph.create("свет", size, LIGHT_FORMAT);
        let camera = self.vector2d.camera;
        graph.add_pass(
            "свет",
            &[(field, Access::Sampled), (light, Access::ColorAttachment)],
            move |p| {
                let mut push = [0u8; 48];
                push[..8].copy_from_slice(&frame.lights_address.to_ne_bytes());
                push[8..12].copy_from_slice(&frame.light_count.to_ne_bytes());
                push[12..16].copy_from_slice(&p.texture(field).to_ne_bytes());
                let values = [
                    camera.center.x as f32,
                    camera.center.y as f32,
                    frame.aspect,
                    camera.zoom as f32,
                    frame.ambient[0],
                    frame.ambient[1],
                    frame.ambient[2],
                ];
                for (i, v) in values.into_iter().enumerate() {
                    push[16 + 4 * i..20 + 4 * i].copy_from_slice(&v.to_ne_bytes());
                }
                let (d, cmd) = (p.device, p.cmd);
                // SAFETY: граф перевёл поле в чтение, а картинку света в цель рисования;
                // буфер источников этого кадра жив, пока кадр рисуется.
                unsafe {
                    begin_color_pass(d, cmd, p.view(light), size);
                    bindless.bind(d, cmd);
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, self.light2d.light);
                    d.cmd_push_constants(cmd, layout, vk::ShaderStageFlags::ALL, 0, &push);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                    d.cmd_end_rendering(cmd);
                }
            },
        );
        light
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
    space: &reyvec_sdf::SpaceScene,
    frame: &reyvec_sdf::SpaceFrame,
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
